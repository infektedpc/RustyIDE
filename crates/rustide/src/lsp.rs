//! rust-analyzer LSP client (spec section 8, Milestone 4).
//!
//! The IDE spawns `rust-analyzer` as a background child process
//! over `tokio::process::Command` with piped stdio, speaking
//! JSON-RPC framed with standard LSP `Content-Length` headers.
//! After a `.ui.rs` regeneration (or a handler injection) the IDE
//! notifies the server with `textDocument/didChange` /
//! `workspace/didChangeWatchedFiles`, so autocomplete knows about
//! the new `Message` variants and `self.ui` fields without waiting
//! for filesystem watchers. `textDocument/publishDiagnostics`
//! notifications come back as [`LspDiagnostic`]s for the bottom
//! Diagnostics tab.
//!
//! Graceful degradation is a first-class requirement, not an
//! afterthought: **rust-analyzer is NOT installed in the sandbox**
//! (and may be missing on a user's machine too). When the binary
//! cannot be found, the client reports `LspStatus::NotFound`,
//! logs one line in the console, and the IDE keeps working —
//! no crash, no gate failure, no retry storm. All tests here are
//! headless (framing round-trips, payload shapes, missing-binary
//! handling); none of them spawn a real rust-analyzer.
//!
//! What is NOT here yet (spec section 8, stretch): triggering
//! `textDocument/completion` on `.` / `::` keystrokes. The client
//! can already send arbitrary requests through the outbound
//! channel, so completion is a later-milestone wiring job, not a
//! new client.

use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender as StdSender;
use tokio::io::{AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};

/// Lifecycle of the embedded rust-analyzer process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LspStatus {
    /// Never attempted (no project open yet).
    NotStarted,
    /// Spawn in flight.
    Starting,
    /// Child running, `initialize` sent.
    Running,
    /// No `rust-analyzer` binary on PATH — IDE works without it.
    NotFound,
    /// Spawn failed, or the child exited.
    Failed(String),
}

/// One diagnostic from `textDocument/publishDiagnostics`.
/// Line and column are 1-based, matching [`ConsoleLine`]
/// conventions (LSP itself is 0-based; converted on parse).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LspDiagnostic {
    pub file: PathBuf,
    pub line: usize,
    pub col: usize,
    /// LSP severity: 1 = Error, 2 = Warning, 3 = Information,
    /// 4 = Hint. Defaults to 1 when the server omits it.
    pub severity: u8,
    pub message: String,
}

/// Events the background LSP tasks send back to the IDE, drained
/// on the Poll tick like the cargo-run channel.
#[derive(Debug, Clone)]
pub enum LspEvent {
    Diagnostic(LspDiagnostic),
    Exited(Option<i32>),
}

// ---------------------------------------------------------------------
// Framing: LSP Content-Length headers.
// ---------------------------------------------------------------------

/// Frame one JSON-RPC body the way LSP requires it.
pub fn frame_message(body: &str) -> Vec<u8> {
    let mut out = format!("Content-Length: {}\r\n\r\n", body.len()).into_bytes();
    out.extend_from_slice(body.as_bytes());
    out
}

/// Drain every complete frame out of `buf`, leaving a partial
/// frame (split across reads) in place for the next chunk.
/// Returns the decoded bodies in order.
pub fn parse_frames(buf: &mut Vec<u8>) -> Vec<String> {
    let mut out = Vec::new();
    while let Some(header_end) = find_subslice(buf, b"\r\n\r\n") {
        let header = String::from_utf8_lossy(&buf[..header_end]);
        let len: usize = header
            .lines()
            .find_map(|line| {
                let (key, value) = line.split_once(':')?;
                if key.trim().eq_ignore_ascii_case("Content-Length") {
                    value.trim().parse().ok()
                } else {
                    None
                }
            })
            .unwrap_or(0);
        let body_start = header_end + 4;
        if buf.len() < body_start + len {
            break;
        }
        out.push(String::from_utf8_lossy(&buf[body_start..body_start + len]).into_owned());
        buf.drain(..body_start + len);
    }
    out
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// A JSON-RPC notification (no `id`): `{"jsonrpc":"2.0",
/// "method":…, "params":…}`.
pub fn notification_json(method: &str, params: Value) -> String {
    json!({
        "jsonrpc": "2.0",
        "method": method,
        "params": params,
    })
    .to_string()
}

/// A JSON-RPC request (with `id`), for `initialize` and for
/// answering server-to-client requests we do not implement.
pub fn request_json(id: u64, method: &str, params: Value) -> String {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": method,
        "params": params,
    })
    .to_string()
}

// ---------------------------------------------------------------------
// URIs and payload builders (all pure, all unit-tested).
// ---------------------------------------------------------------------

/// `Path` -> `file://` URI. Paths are absolute by construction
/// here (project roots and files under them).
pub fn file_uri(path: &Path) -> String {
    format!("file://{}", path.display())
}

/// `file://` URI -> `Path`. Percent-decodes `%XX` escapes
/// (`%20` -> space); returns `None` for non-`file:` URIs.
pub fn uri_to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let mut out = String::with_capacity(rest.len());
    let mut chars = rest.chars();
    while let Some(ch) = chars.next() {
        if ch == '%' {
            let hi = chars.next()?.to_digit(16)?;
            let lo = chars.next()?.to_digit(16)?;
            out.push((hi * 16 + lo) as u8 as char);
        } else {
            out.push(ch);
        }
    }
    Some(PathBuf::from(out))
}

/// `initialize` params: the project root as `rootUri` plus a
/// `workspaceFolders` entry. Capabilities are deliberately
/// minimal — this client only needs synchronization + diagnostics.
pub fn initialize_params(root: &Path) -> Value {
    let uri = file_uri(root);
    json!({
        "processId": null,
        "rootUri": uri,
        "capabilities": {
            "textDocument": {
                "synchronization": { "didSave": true },
                "publishDiagnostics": { "relatedInformation": true },
            },
        },
        "workspaceFolders": [{ "uri": uri, "name": root.file_name().map(|n| n.to_string_lossy().into_owned()) }],
    })
}

/// `textDocument/didOpen` params for one file's full text.
pub fn did_open_params(uri: &str, text: &str) -> Value {
    json!({
        "textDocument": {
            "uri": uri,
            "languageId": "rust",
            "version": 1,
            "text": text,
        },
    })
}

/// `textDocument/didChange` params (full-document sync).
pub fn did_change_params(uri: &str, version: i32, text: &str) -> Value {
    json!({
        "textDocument": { "uri": uri, "version": version },
        "contentChanges": [{ "text": text }],
    })
}

/// `workspace/didChangeWatchedFiles` params for the given paths.
pub fn did_change_watched_files_params(paths: &[PathBuf]) -> Value {
    let changes: Vec<Value> = paths
        .iter()
        .map(|p| {
            json!({
                "uri": file_uri(p),
                "type": 2, // Changed
            })
        })
        .collect();
    json!({ "changes": changes })
}

/// Parse a `textDocument/publishDiagnostics` `params` object into
/// diagnostics (1-based line/column). Unknown shapes are skipped,
/// never fatal — a malformed notification must not kill the IDE.
pub fn parse_publish_diagnostics(params: &Value) -> Vec<LspDiagnostic> {
    let Some(uri) = params.get("uri").and_then(|u| u.as_str()) else {
        return Vec::new();
    };
    let Some(file) = uri_to_path(uri) else {
        return Vec::new();
    };
    let Some(diags) = params.get("diagnostics").and_then(|d| d.as_array()) else {
        return Vec::new();
    };
    diags
        .iter()
        .filter_map(|d| {
            let range = d.get("range")?;
            let start = range.get("start")?;
            let line = start.get("line").and_then(|l| l.as_u64())? as usize + 1;
            let col = start.get("character").and_then(|c| c.as_u64())? as usize + 1;
            let severity = d.get("severity").and_then(|s| s.as_u64()).unwrap_or(1) as u8;
            let message = d
                .get("message")
                .and_then(|m| m.as_str())
                .unwrap_or("")
                .to_string();
            Some(LspDiagnostic {
                file: file.clone(),
                line,
                col,
                severity,
                message,
            })
        })
        .collect()
}

// ---------------------------------------------------------------------
// Discovery: where is rust-analyzer?
// ---------------------------------------------------------------------

/// Search `dirs` for an executable-looking `rust-analyzer` file.
/// Split out for testability — the real search passes PATH plus
/// `~/.cargo/bin` and the rustup toolchain bins.
pub fn find_rust_analyzer_in_dirs<'a>(dirs: impl Iterator<Item = &'a Path>) -> Option<PathBuf> {
    for dir in dirs {
        let candidate = dir.join("rust-analyzer");
        if candidate.is_file() {
            return Some(candidate);
        }
        // Windows-style name, harmless on Unix.
        let exe = dir.join("rust-analyzer.exe");
        if exe.is_file() {
            return Some(exe);
        }
    }
    None
}

/// Find `rust-analyzer` on this machine, if it is installed.
pub fn find_rust_analyzer() -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    if let Some(home) = std::env::var_os("HOME") {
        dirs.push(PathBuf::from(&home).join(".cargo").join("bin"));
        // rustup toolchain bins (rust-analyzer installed via a
        // toolchain component lands here).
        if let Ok(entries) =
            std::fs::read_dir(PathBuf::from(&home).join(".rustup").join("toolchains"))
        {
            for entry in entries.flatten() {
                dirs.push(entry.path().join("bin"));
            }
        }
    }
    find_rust_analyzer_in_dirs(dirs.iter().map(|p| p.as_path()))
}

// ---------------------------------------------------------------------
// The client itself: spawn + background reader/writer/monitor.
// ---------------------------------------------------------------------

/// Maximum files to `didOpen` at startup, and the largest file
/// that gets opened (generated `.ui.rs` files are small; a huge
/// vendored file is not worth the memory).
const MAX_STARTUP_OPEN_FILES: usize = 100;
const MAX_OPEN_FILE_BYTES: u64 = 512 * 1024;

/// Collect the Rust files under `root/src` to open at startup.
fn startup_rust_files(root: &Path) -> Vec<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>, cap: usize) {
        if out.len() >= cap {
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(|e| e.path());
        for entry in entries {
            if out.len() >= cap {
                return;
            }
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out, cap);
            } else if path.extension().is_some_and(|e| e == "rs")
                && entry
                    .metadata()
                    .map(|m| m.len() <= MAX_OPEN_FILE_BYTES)
                    .unwrap_or(false)
            {
                out.push(path);
            }
        }
    }
    let mut out = Vec::new();
    walk(&root.join("src"), &mut out, MAX_STARTUP_OPEN_FILES);
    out
}

/// Spawn rust-analyzer for `root` and start its background tasks.
/// Sends `initialize` + `initialized` + `didOpen` for the
/// project's Rust files, then returns the list of files it
/// opened (so the IDE knows which files later `didChange` calls
/// are valid for). The reader / writer / monitor tasks live on
/// the tokio runtime after this returns; `out_rx` is consumed by
/// the writer task, `out_tx` stays with the caller for sending
/// notifications. Returns `Err` when the binary is missing or
/// cannot be spawned — the caller degrades to `NotFound` /
/// `Failed` and the IDE keeps working.
pub async fn start_lsp(
    root: PathBuf,
    event_tx: StdSender<LspEvent>,
    out_tx: tokio::sync::mpsc::Sender<String>,
    out_rx: tokio::sync::mpsc::Receiver<String>,
) -> Result<Vec<PathBuf>, String> {
    let bin = find_rust_analyzer().ok_or_else(|| "rust-analyzer not found on PATH".to_string())?;
    let mut child: Child = Command::new(&bin)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("cannot spawn rust-analyzer: {e}"))?;
    let stdin = child.stdin.take().expect("stdin piped");
    let stdout = child.stdout.take().expect("stdout piped");

    // Writer: frames outbound JSON-RPC onto the child's stdin.
    tokio::spawn(async move {
        let mut stdin = stdin;
        let mut rx = out_rx;
        while let Some(body) = rx.recv().await {
            let frame = frame_message(&body);
            if stdin.write_all(&frame).await.is_err() {
                break;
            }
            if stdin.flush().await.is_err() {
                break;
            }
        }
    });

    // Reader: parses frames, turns publishDiagnostics into
    // events, and answers server-to-client requests we do not
    // implement with a null result (e.g. `client/registerCapability`
    // and `window/workDoneProgress/create`) instead of leaving
    // the server waiting on a reply that never comes.
    let ev_reader = event_tx.clone();
    let out_for_replies = out_tx.clone();
    tokio::spawn(async move {
        let mut reader = BufReader::new(stdout);
        let mut buf: Vec<u8> = Vec::new();
        let mut chunk = [0u8; 8192];
        loop {
            match reader.read(&mut chunk).await {
                Ok(0) => break, // EOF: the child exited.
                Ok(n) => {
                    buf.extend_from_slice(&chunk[..n]);
                    for body in parse_frames(&mut buf) {
                        let Ok(value) = serde_json::from_str::<Value>(&body) else {
                            continue;
                        };
                        let method = value.get("method").and_then(|m| m.as_str()).unwrap_or("");
                        if method == "textDocument/publishDiagnostics" {
                            if let Some(params) = value.get("params") {
                                for diag in parse_publish_diagnostics(params) {
                                    if ev_reader.send(LspEvent::Diagnostic(diag)).is_err() {
                                        return;
                                    }
                                }
                            }
                        } else if let Some(id) = value.get("id") {
                            // A server-to-client request: answer
                            // with a null result.
                            let reply = json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "result": null,
                            })
                            .to_string();
                            let _ = out_for_replies.try_send(reply);
                        }
                    }
                }
                Err(_) => break,
            }
        }
    });

    // Monitor: report the exit code when the child dies.
    let ev_monitor = event_tx.clone();
    tokio::spawn(async move {
        let status = child.wait().await.ok();
        let _ = ev_monitor.send(LspEvent::Exited(status.and_then(|s| s.code())));
    });

    // Handshake, then open the project's Rust files.
    out_tx
        .send(request_json(1, "initialize", initialize_params(&root)))
        .await
        .map_err(|_| "LSP outbound channel closed".to_string())?;
    out_tx
        .send(notification_json("initialized", json!({})))
        .await
        .map_err(|_| "LSP outbound channel closed".to_string())?;
    let opened = startup_rust_files(&root);
    let mut opened_ok = Vec::new();
    for path in &opened {
        if let Ok(text) = std::fs::read_to_string(path) {
            let body = notification_json(
                "textDocument/didOpen",
                did_open_params(&file_uri(path), &text),
            );
            if out_tx.send(body).await.is_err() {
                break;
            }
            opened_ok.push(path.clone());
        }
    }
    // De-duplicate while keeping order (a file can only be
    // opened once per client).
    let mut seen = HashSet::new();
    opened_ok.retain(|p| seen.insert(p.clone()));
    Ok(opened_ok)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_round_trip_and_partial_frames() {
        let body = r#"{"jsonrpc":"2.0","method":"initialized","params":{}}"#;
        let frame = frame_message(body);
        assert!(frame.starts_with(b"Content-Length: "));
        // Whole frame at once.
        let mut buf = frame.clone();
        assert_eq!(parse_frames(&mut buf), vec![body.to_string()]);
        assert!(buf.is_empty());
        // Two frames concatenated.
        let mut buf2 = frame_message(body);
        buf2.extend_from_slice(&frame_message("{\"a\":1}"));
        assert_eq!(
            parse_frames(&mut buf2),
            vec![body.to_string(), "{\"a\":1}".to_string()]
        );
        // Split across reads: header only, then the rest.
        let mut buf3 = frame[..20].to_vec();
        assert!(parse_frames(&mut buf3).is_empty());
        buf3.extend_from_slice(&frame[20..]);
        assert_eq!(parse_frames(&mut buf3), vec![body.to_string()]);
        // Garbage length with no body yet: nothing drained.
        let mut buf4 = b"Content-Length: 100\r\n\r\nshort".to_vec();
        assert!(parse_frames(&mut buf4).is_empty());
    }

    #[test]
    fn notification_and_request_shapes() {
        let n = notification_json(
            "workspace/didChangeWatchedFiles",
            did_change_watched_files_params(&[PathBuf::from("/x/src/main_form.ui.rs")]),
        );
        let v: Value = serde_json::from_str(&n).unwrap();
        assert_eq!(v["jsonrpc"], "2.0");
        assert_eq!(v["method"], "workspace/didChangeWatchedFiles");
        assert_eq!(
            v["params"]["changes"][0]["uri"],
            "file:///x/src/main_form.ui.rs"
        );
        assert_eq!(v["params"]["changes"][0]["type"], 2);
        assert!(v.get("id").is_none(), "notifications carry no id");
        let r = request_json(1, "initialize", initialize_params(Path::new("/proj")));
        let rv: Value = serde_json::from_str(&r).unwrap();
        assert_eq!(rv["id"], 1);
        assert_eq!(rv["params"]["rootUri"], "file:///proj");
    }

    #[test]
    fn did_change_payload_shape() {
        let v = did_change_params("file:///p/src/a.rs", 3, "fn main() {}\n");
        assert_eq!(v["textDocument"]["uri"], "file:///p/src/a.rs");
        assert_eq!(v["textDocument"]["version"], 3);
        assert_eq!(v["contentChanges"][0]["text"], "fn main() {}\n");
        let o = did_open_params("file:///p/src/a.rs", "fn main() {}");
        assert_eq!(o["textDocument"]["languageId"], "rust");
        assert_eq!(o["textDocument"]["version"], 1);
    }

    #[test]
    fn publish_diagnostics_parses_to_one_based_positions() {
        let params = json!({
            "uri": "file:///proj/src/main_form.rs",
            "diagnostics": [
                {
                    "range": { "start": { "line": 23, "character": 12 }, "end": { "line": 23, "character": 20 } },
                    "severity": 1,
                    "message": "mismatched types",
                },
                {
                    "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 0, "character": 4 } },
                    "message": "unused variable",
                },
            ],
        });
        let diags = parse_publish_diagnostics(&params);
        assert_eq!(diags.len(), 2);
        assert_eq!(diags[0].file, PathBuf::from("/proj/src/main_form.rs"));
        assert_eq!((diags[0].line, diags[0].col), (24, 13));
        assert_eq!(diags[0].severity, 1);
        assert_eq!(diags[0].message, "mismatched types");
        // Severity defaults to 1 (Error) when omitted.
        assert_eq!(diags[1].severity, 1);
        assert_eq!((diags[1].line, diags[1].col), (1, 1));
        // Malformed params never panic and yield nothing.
        assert!(parse_publish_diagnostics(&json!({})).is_empty());
        assert!(parse_publish_diagnostics(&json!({"uri": "https://x/y"})).is_empty());
    }

    #[test]
    fn uri_round_trip_with_spaces() {
        let path = PathBuf::from("/home/joel/my app/src/main.rs");
        let uri = file_uri(&path);
        assert_eq!(uri_to_path(&uri), Some(path));
        assert_eq!(
            uri_to_path("file:///a%20b/c.rs"),
            Some(PathBuf::from("/a b/c.rs"))
        );
        assert_eq!(uri_to_path("untitled:Untitled-1"), None);
    }

    #[test]
    fn find_rust_analyzer_in_dirs_works() {
        let base = std::env::temp_dir().join(format!("rustide-lsp-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let empty = base.join("empty");
        let with_bin = base.join("bin");
        std::fs::create_dir_all(&empty).unwrap();
        std::fs::create_dir_all(&with_bin).unwrap();
        std::fs::write(with_bin.join("rust-analyzer"), "#!/bin/sh\n").unwrap();
        assert_eq!(
            find_rust_analyzer_in_dirs([empty.as_path()].into_iter()),
            None
        );
        assert_eq!(
            find_rust_analyzer_in_dirs([empty.as_path(), with_bin.as_path()].into_iter()),
            Some(with_bin.join("rust-analyzer"))
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn find_rust_analyzer_lookup_runs_without_panicking() {
        // rust-analyzer is NOT installed in the sandbox, so the
        // lookup returns None here; on a machine with it installed
        // it returns Some. Either way it must not panic, and any
        // path it returns must actually exist.
        let found = find_rust_analyzer();
        if let Some(path) = found {
            assert!(path.is_file(), "found path must exist: {path:?}");
        }
    }

    #[test]
    fn startup_rust_files_walks_src_only() {
        let base = std::env::temp_dir().join(format!("rustide-lsp-walk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("src").join("sub")).unwrap();
        std::fs::create_dir_all(base.join("other")).unwrap();
        std::fs::write(base.join("src").join("main.rs"), "fn main() {}").unwrap();
        std::fs::write(base.join("src").join("sub").join("x.rs"), "").unwrap();
        std::fs::write(base.join("src").join("notes.txt"), "no").unwrap();
        std::fs::write(base.join("other").join("y.rs"), "").unwrap();
        let files = startup_rust_files(&base);
        assert_eq!(files.len(), 2, "only src/**/*.rs: {files:?}");
        assert!(files.iter().all(|p| p.extension().unwrap() == "rs"));
        let _ = std::fs::remove_dir_all(&base);
    }
}
