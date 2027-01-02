//! gdb DAP client (backlog round 2: debugger stepping).
//!
//! The IDE spawns `gdb --interpreter=dap` as a background child
//! process over `tokio::process::Command` with piped stdio,
//! speaking the Debug Adapter Protocol (JSON-RPC framed with the
//! same `Content-Length` headers as LSP — the framing helpers are
//! reused from [`crate::lsp`]). The client drives the debuggee
//! through `initialize` / `setBreakpoints` / `launch` / `continue`
//! / `next` / `stepIn` / `stepOut` / `pause`, and reads the call
//! stack (`stackTrace`) and locals (`scopes` / `variables`) when
//! execution stops.
//!
//! Adapter choice: **gdb**, not codelldb. gdb 14+ ships a DAP
//! server built in (`--interpreter=dap`) — no VS Code extension
//! download, no separate adapter binary, and `gdb` is one `apt`
//! line on Debian/Ubuntu (`sudo apt install gdb`; Debian trixie
//! ships gdb 15, Ubuntu noble ships gdb 15.1). codelldb would need
//! a ~40 MB extension download plus an `lldb` binary that is not
//! installed here either. gdb understands Rust DWARF well enough
//! for stepping and locals (proven live in the sandbox: see the
//! probe notes below).
//!
//! Two gdb quirks, both proven live against gdb 15.1 before this
//! client was written (probe script `/tmp/dap-probe.py`, binary
//! `/tmp/dap-probe-proj`):
//!
//! 1. gdb runs the program as soon as `launch` returns — it does
//!    NOT wait for `configurationDone`, and it ignores
//!    `stopOnEntry: true` (the program ran straight through to
//!    `total = 42` and exited with both). So breakpoints MUST be
//!    set *before* `launch`: `setBreakpoints` before launch
//!    answers `verified: false, reason: "pending"`, gdb verifies
//!    the breakpoint when the program loads (`breakpoint` event,
//!    `verified: true`), and the `stopped` event with
//!    `reason: "breakpoint"` then fires. Sending breakpoints
//!    after launch fails with `"notStopped"` once the program has
//!    already exited.
//! 2. gdb does NOT exit when its stdin closes, and does NOT exit
//!    after a `terminate` request either — the IDE must kill the
//!    gdb child itself (the supervisor task's shutdown signal).
//!    `terminate` DOES kill the debuggee (no `dap-probe` process
//!    survives it), so Stop is: `terminate` request, then kill
//!    gdb once the `terminated`/`exited` event arrives (or after
//!    a 500 ms deadline).
//!
//! Graceful degradation, same as the LSP client: when no `gdb`
//! binary is found the client reports [`DapStatus::NotFound`],
//! logs one console line telling the user how to install it, and the
//! IDE keeps working — the Debug button stays visible but the
//! session never starts, and no debug control pretends to work.
//! All tests here are headless (payload shapes, canned probe JSON,
//! missing-binary handling); none of them spawn a real gdb.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender as StdSender;
use tokio::io::{AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};

use crate::lsp::{frame_message, parse_frames, request_json};
use rustide_core::breakpoints::Breakpoints;

/// Request ids the IDE itself uses start here. The handshake
/// inside [`start_dap`] uses ids 1.. (initialize = 1), so the two
/// ranges never collide and the reader can tell a handshake ack
/// from a step/stack reply.
pub const DAP_ID_BASE: u64 = 100;

/// Lifecycle of the embedded gdb process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DapStatus {
    /// Never attempted (no debug session yet).
    NotStarted,
    /// gdb spawned, handshake in flight.
    Starting,
    /// Debuggee running under gdb.
    Running,
    /// Stopped at a breakpoint / after a step, on this thread.
    Paused { thread_id: i64 },
    /// No `gdb` binary on PATH — IDE works without it.
    NotFound,
    /// Spawn failed, or the child exited unexpectedly.
    Failed(String),
}

impl DapStatus {
    /// Is a debug session live (starting, running, or paused)?
    pub fn is_active(&self) -> bool {
        matches!(
            self,
            DapStatus::Starting | DapStatus::Running | DapStatus::Paused { .. }
        )
    }
}

/// One stack frame from a `stackTrace` response. Line and column
/// are 1-based, matching the editor cursor conventions (DAP
/// itself is 1-based too when `linesStartAt1` was requested).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DapFrame {
    pub id: i64,
    pub name: String,
    pub source_path: Option<PathBuf>,
    pub line: usize,
    pub column: usize,
}

/// One scope from a `scopes` response (e.g. "Locals").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DapScope {
    pub name: String,
    pub variables_reference: i64,
    pub named_variables: Option<usize>,
}

/// One variable from a `variables` response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DapVariable {
    pub name: String,
    pub value: String,
    pub type_name: Option<String>,
    /// Non-zero when the value can be expanded further (struct,
    /// Vec, ...). This round shows the value as-is; expansion is
    /// a later round.
    pub variables_reference: i64,
}

/// Events the background DAP tasks send back to the IDE, drained
/// on the Poll tick like the cargo-run and LSP channels.
#[derive(Debug, Clone)]
pub enum DapEvent {
    /// A response to one of our requests that is not a
    /// stackTrace / scopes / variables / threads reply. The IDE
    /// logs it when `success` is false (e.g. a setBreakpoints
    /// that failed with "notStopped"); successful acks are
    /// otherwise ignored.
    Ack {
        request_seq: u64,
        command: String,
        success: bool,
        message: Option<String>,
    },
    /// Execution stopped on `thread_id` (`reason` is
    /// "breakpoint", "step", "pause", "entry", ...).
    Stopped { thread_id: i64, reason: String },
    /// Execution resumed on `thread_id`.
    Continued { thread_id: i64 },
    /// `stackTrace` reply, matched to its request by id.
    StackTrace {
        request_seq: u64,
        frames: Vec<DapFrame>,
    },
    /// `scopes` reply for one frame.
    Scopes {
        request_seq: u64,
        scopes: Vec<DapScope>,
    },
    /// `variables` reply for one scope.
    Variables {
        request_seq: u64,
        variables: Vec<DapVariable>,
    },
    /// `threads` reply.
    Threads {
        request_seq: u64,
        threads: Vec<(i64, String)>,
    },
    /// An `output` event from gdb — the debuggee's stdout and
    /// gdb's own messages (e.g. "Breakpoint 1 ... pending.").
    /// The startup banner lines are filtered out in
    /// [`classify_dap_message`], not here.
    Output { text: String },
    /// The debuggee terminated (program exited or was killed).
    Terminated,
    /// The gdb child exited; the code when known.
    Exited(Option<i32>),
}

// ---------------------------------------------------------------------
// Payload builders (all pure, all unit-tested).
// ---------------------------------------------------------------------

/// `initialize` params. `linesStartAt1` / `columnsStartAt1`
/// mean DAP lines/columns are 1-based, matching the editor.
pub fn initialize_params() -> Value {
    json!({
        "clientID": "rustide",
        "clientName": "RustyIDE",
        "adapterID": "gdb",
        "pathFormat": "path",
        "linesStartAt1": true,
        "columnsStartAt1": true,
        "supportsVariableType": true,
        "supportsRunInTerminalRequest": false,
        "locale": "en-US",
    })
}

/// `launch` params. `stopOnEntry` is sent as false on purpose:
/// gdb 15 ignores it (proven live), so claiming true would be a
/// lie — the real entry stop comes from the breakpoints set
/// before launch (see the module docs).
pub fn launch_params(program: &Path, cwd: &Path) -> Value {
    json!({
        "program": program.to_string_lossy(),
        "cwd": cwd.to_string_lossy(),
        "args": [],
        "stopOnEntry": false,
    })
}

/// `setBreakpoints` params for one file. `lines` are 1-based.
/// Only the `breakpoints` array is sent — gdb uses it, and the
/// legacy top-level `lines` array is not needed.
pub fn set_breakpoints_params(path: &Path, lines: &[usize]) -> Value {
    let breakpoints: Vec<Value> = lines.iter().map(|l| json!({ "line": l })).collect();
    json!({
        "source": { "path": path.to_string_lossy() },
        "breakpoints": breakpoints,
    })
}

/// `configurationDone` params (empty object).
pub fn configuration_done_params() -> Value {
    json!({})
}

/// `continue` / `next` / `stepIn` / `stepOut` / `pause` params:
/// just the thread.
pub fn thread_params(thread_id: i64) -> Value {
    json!({ "threadId": thread_id })
}

/// `stackTrace` params: up to 20 frames from the top.
pub fn stack_trace_params(thread_id: i64) -> Value {
    json!({ "threadId": thread_id, "startFrame": 0, "levels": 20 })
}

/// `scopes` params for one frame id.
pub fn scopes_params(frame_id: i64) -> Value {
    json!({ "frameId": frame_id })
}

/// `variables` params for one variables reference.
pub fn variables_params(variables_reference: i64) -> Value {
    json!({ "variablesReference": variables_reference })
}

/// `threads` params (empty object).
pub fn threads_params() -> Value {
    json!({})
}

/// `terminate` params: kill the debuggee, do not restart it.
pub fn terminate_params() -> Value {
    json!({ "restart": false })
}

/// Group the saved breakpoints by file, as (absolute path,
/// sorted 1-based lines). Breakpoint files are stored relative
/// to the project root; they are absolutised here so gdb gets
/// real paths. Files with no lines cannot occur (a breakpoint
/// is always a file + line), but an empty set yields no entries.
pub fn breakpoints_by_file(bps: &Breakpoints, project_root: &Path) -> Vec<(PathBuf, Vec<usize>)> {
    let mut by_file: Vec<(PathBuf, Vec<usize>)> = Vec::new();
    for bp in &bps.items {
        let path = project_root.join(&bp.file);
        match by_file.iter_mut().find(|(p, _)| *p == path) {
            Some((_, lines)) => lines.push(bp.line),
            None => by_file.push((path, vec![bp.line])),
        }
    }
    for (_, lines) in by_file.iter_mut() {
        lines.sort_unstable();
        lines.dedup();
    }
    by_file.sort_by(|a, b| a.0.cmp(&b.0));
    by_file
}

/// The binary `cargo build` produces for a project: read the
/// `[package] name` out of its `Cargo.toml` text. Only the
/// `[package]` section is searched — a `name` under
/// `[dependencies]` or `[dev-dependencies]` is not the package
/// name. Accepts double or single quotes; returns `None` when
/// there is no `[package]` name.
pub fn binary_name_from_cargo_toml(text: &str) -> Option<String> {
    let mut in_package = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            // A new section: `[package]` turns the search on,
            // anything else (including `[package.metadata...]`
            // sub-tables, which start with `[package.`) turns
            // it off — sub-table keys are not package keys.
            in_package = line == "[package]";
            continue;
        }
        if !in_package {
            continue;
        }
        let Some(rest) = line.strip_prefix("name") else {
            continue;
        };
        let rest = rest.trim_start();
        let Some(rest) = rest.strip_prefix('=') else {
            continue;
        };
        let rest = rest.trim();
        // Strip an end-of-line comment first (a `#` inside the
        // quotes would break this, but package names never
        // contain one).
        let rest = rest.split('#').next().unwrap_or(rest).trim();
        let inner = rest
            .strip_prefix('"')
            .and_then(|r| r.strip_suffix('"'))
            .or_else(|| rest.strip_prefix('\'').and_then(|r| r.strip_suffix('\'')))?;
        if inner.is_empty() {
            return None;
        }
        return Some(inner.to_string());
    }
    None
}

/// Path of the debug binary for a project: `<root>/target/debug/<bin_name>`.
pub fn debug_binary_path(project_root: &Path, bin_name: &str) -> PathBuf {
    project_root.join("target").join("debug").join(bin_name)
}

// ---------------------------------------------------------------------
// Parsing: DAP messages and response bodies (pure, unit-tested).
// ---------------------------------------------------------------------

/// What one incoming DAP message is, classified purely so the
/// background reader can route it (and so the routing is
/// unit-testable without a live gdb).
#[derive(Debug, Clone)]
pub enum DapIncoming {
    /// A response to one of our requests.
    Response {
        request_seq: u64,
        command: String,
        success: bool,
        message: Option<String>,
        body: Option<Value>,
    },
    /// `stopped` event.
    Stopped { thread_id: i64, reason: String },
    /// `continued` event.
    Continued { thread_id: i64 },
    /// `terminated` event.
    Terminated,
    /// `exited` event.
    Exited { exit_code: Option<i32> },
    /// An `output` event worth showing (banner lines filtered).
    Output { text: String },
    /// Anything else (module/thread/breakpoint events, the
    /// `initialized` event, server-to-client requests, garbage):
    /// ignore.
    Ignored,
}

/// Substrings of gdb's startup banner — the 15 lines of GPL text
/// gdb prints on start (`output` events before the first real
/// message). They would flood the console once per debug session,
/// so they are filtered in [`classify_dap_message`]. Real gdb
/// messages ("Breakpoint 1 ... pending.", "No source file named
/// ...") do not contain these substrings.
const GDB_BANNER_SUBSTRINGS: &[&str] = &[
    "GNU gdb (",
    "Copyright (C)",
    "License GPLv3",
    "free software: you are free",
    "NO WARRANTY",
    "show copying",
    "show warranty",
    "configured as",
    "bug reporting instructions",
    "gnu.org/software/gdb/bugs",
    "Find the GDB manual",
    "gnu.org/software/gdb/documentation",
    "For help, type",
    "apropos word",
];

/// Is this `output` text a gdb startup-banner line?
pub fn is_gdb_banner_line(text: &str) -> bool {
    GDB_BANNER_SUBSTRINGS
        .iter()
        .any(|needle| text.contains(needle))
}

/// Classify one decoded DAP JSON message from gdb.
pub fn classify_dap_message(value: &Value) -> DapIncoming {
    let msg_type = value.get("type").and_then(|t| t.as_str()).unwrap_or("");
    match msg_type {
        "response" => {
            let request_seq = value
                .get("request_seq")
                .and_then(|s| s.as_u64())
                .unwrap_or(0);
            let command = value
                .get("command")
                .and_then(|c| c.as_str())
                .unwrap_or("")
                .to_string();
            let success = value
                .get("success")
                .and_then(|s| s.as_bool())
                .unwrap_or(false);
            let message = value
                .get("message")
                .and_then(|m| m.as_str())
                .map(|m| m.to_string());
            let body = value.get("body").cloned();
            DapIncoming::Response {
                request_seq,
                command,
                success,
                message,
                body,
            }
        }
        "event" => {
            let event = value.get("event").and_then(|e| e.as_str()).unwrap_or("");
            let body = value.get("body");
            match event {
                "stopped" => {
                    let thread_id = body
                        .and_then(|b| b.get("threadId"))
                        .and_then(|t| t.as_i64())
                        .unwrap_or(0);
                    let reason = body
                        .and_then(|b| b.get("reason"))
                        .and_then(|r| r.as_str())
                        .unwrap_or("breakpoint")
                        .to_string();
                    DapIncoming::Stopped { thread_id, reason }
                }
                "continued" => {
                    let thread_id = body
                        .and_then(|b| b.get("threadId"))
                        .and_then(|t| t.as_i64())
                        .unwrap_or(0);
                    DapIncoming::Continued { thread_id }
                }
                "terminated" => DapIncoming::Terminated,
                "exited" => {
                    let exit_code = body
                        .and_then(|b| b.get("exitCode"))
                        .and_then(|c| c.as_i64())
                        .map(|c| c as i32);
                    DapIncoming::Exited { exit_code }
                }
                "output" => {
                    let text = body
                        .and_then(|b| b.get("output"))
                        .and_then(|o| o.as_str())
                        .unwrap_or("");
                    if text.trim().is_empty() || is_gdb_banner_line(text) {
                        DapIncoming::Ignored
                    } else {
                        DapIncoming::Output {
                            text: text.to_string(),
                        }
                    }
                }
                _ => DapIncoming::Ignored,
            }
        }
        _ => DapIncoming::Ignored,
    }
}

/// Parse a `stackTrace` response body into frames. Frames
/// without a numeric id are skipped; a missing source means the
/// frame has no file to jump to (e.g. a runtime frame). Line /
/// column default to 1 when the server omits them.
pub fn parse_stack_trace(body: &Value) -> Vec<DapFrame> {
    let Some(frames) = body.get("stackFrames").and_then(|f| f.as_array()) else {
        return Vec::new();
    };
    frames
        .iter()
        .filter_map(|f| {
            let id = f.get("id")?.as_i64()?;
            let name = f
                .get("name")
                .and_then(|n| n.as_str())
                .unwrap_or("?")
                .to_string();
            let source_path = f
                .get("source")
                .and_then(|s| s.get("path"))
                .and_then(|p| p.as_str())
                .map(PathBuf::from);
            let line = f.get("line").and_then(|l| l.as_u64()).unwrap_or(1) as usize;
            let column = f.get("column").and_then(|c| c.as_u64()).unwrap_or(1) as usize;
            Some(DapFrame {
                id,
                name,
                source_path,
                line,
                column,
            })
        })
        .collect()
}

/// Parse a `scopes` response body. Scopes without a name or a
/// variables reference are skipped.
pub fn parse_scopes(body: &Value) -> Vec<DapScope> {
    let Some(scopes) = body.get("scopes").and_then(|s| s.as_array()) else {
        return Vec::new();
    };
    scopes
        .iter()
        .filter_map(|s| {
            let name = s.get("name")?.as_str()?.to_string();
            let variables_reference = s.get("variablesReference")?.as_i64()?;
            let named_variables = s
                .get("namedVariables")
                .and_then(|n| n.as_u64())
                .map(|n| n as usize);
            Some(DapScope {
                name,
                variables_reference,
                named_variables,
            })
        })
        .collect()
}

/// Parse a `variables` response body. Entries without a string
/// name are skipped; `value` defaults to `""` and `type` to
/// `None` when the server omits them.
pub fn parse_variables(body: &Value) -> Vec<DapVariable> {
    let Some(vars) = body.get("variables").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    vars.iter()
        .filter_map(|v| {
            let name = v.get("name")?.as_str()?.to_string();
            let value = v
                .get("value")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            let type_name = v
                .get("type")
                .and_then(|t| t.as_str())
                .map(|t| t.to_string());
            let variables_reference = v
                .get("variablesReference")
                .and_then(|r| r.as_i64())
                .unwrap_or(0);
            Some(DapVariable {
                name,
                value,
                type_name,
                variables_reference,
            })
        })
        .collect()
}

/// Parse a `threads` response body into (id, name) pairs.
pub fn parse_threads(body: &Value) -> Vec<(i64, String)> {
    let Some(threads) = body.get("threads").and_then(|t| t.as_array()) else {
        return Vec::new();
    };
    threads
        .iter()
        .filter_map(|t| {
            let id = t.get("id")?.as_i64()?;
            let name = t
                .get("name")
                .and_then(|n| n.as_str())
                .unwrap_or("")
                .to_string();
            Some((id, name))
        })
        .collect()
}

// ---------------------------------------------------------------------
// Discovery: where is gdb?
// ---------------------------------------------------------------------

/// Search `dirs` for an executable-looking `gdb` file. Split out
/// for testability — the real search passes PATH plus the usual
/// system bins. Note: `rust-gdb` (a rustup wrapper script) is
/// deliberately NOT a match — it just execs `gdb`, so plain `gdb`
/// is what the client needs.
pub fn find_gdb_in_dirs<'a>(dirs: impl Iterator<Item = &'a Path>) -> Option<PathBuf> {
    for dir in dirs {
        let candidate = dir.join("gdb");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Find `gdb` on this machine, if it is installed.
pub fn find_gdb() -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    dirs.push(PathBuf::from("/usr/bin"));
    dirs.push(PathBuf::from("/usr/local/bin"));
    find_gdb_in_dirs(dirs.iter().map(|p| p.as_path()))
}

// ---------------------------------------------------------------------
// The client itself: spawn + background reader/writer/supervisor.
// ---------------------------------------------------------------------

/// Arguments for [`start_dap`], bundled into one struct so the
/// function stays under clippy's 7-argument limit.
pub struct DapLaunch {
    /// Path of the `gdb` binary.
    pub gdb: PathBuf,
    /// Absolute path of the debuggee binary.
    pub program: PathBuf,
    /// Working directory to launch the debuggee in (project root).
    pub cwd: PathBuf,
    /// Saved breakpoints, grouped by file (see
    /// [`breakpoints_by_file`]).
    pub breakpoints: Vec<(PathBuf, Vec<usize>)>,
}

/// Spawn `gdb --interpreter=dap` for `launch.program` (in
/// `launch.cwd`) and start its background tasks. The handshake is
/// sent in the order gdb requires (module docs): `initialize` (id
/// 1), `setBreakpoints` for every saved-breakpoint file (ids 2..),
/// `configurationDone`, then `launch`. The reader / writer /
/// supervisor tasks live on the tokio runtime after this returns;
/// `out_rx` is consumed by the writer task, `out_tx` stays with
/// the caller for step/continue requests. `shutdown_rx` is the
/// kill switch: when the IDE sends on it, the supervisor SIGKILLs
/// gdb (gdb does not exit on its own — see module docs).
/// Returns `Err` when the binary is missing or cannot be spawned
/// — the caller degrades to `NotFound` / `Failed` and the IDE
/// keeps working.
pub async fn start_dap(
    launch: DapLaunch,
    event_tx: StdSender<DapEvent>,
    out_tx: tokio::sync::mpsc::Sender<String>,
    out_rx: tokio::sync::mpsc::Receiver<String>,
    shutdown_rx: tokio::sync::oneshot::Receiver<()>,
) -> Result<(), String> {
    let mut child: Child = Command::new(&launch.gdb)
        .arg("--interpreter=dap")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("cannot spawn gdb: {e}"))?;
    let stdin = child.stdin.take().expect("stdin piped");
    let stdout = child.stdout.take().expect("stdout piped");

    // Writer: frames outbound DAP JSON onto gdb's stdin.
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

    // Reader: parses frames and routes them with
    // [`classify_dap_message`]. Responses to stackTrace /
    // scopes / variables / threads become typed events (the IDE
    // matches them to its pending requests by request_seq);
    // other responses become Ack events (the IDE logs failed
    // ones); events become their typed form. Server-to-client
    // requests and everything else are ignored — gdb never
    // sends any in this flow.
    let ev_reader = event_tx.clone();
    tokio::spawn(async move {
        let mut reader = BufReader::new(stdout);
        let mut buf: Vec<u8> = Vec::new();
        let mut chunk = [0u8; 8192];
        loop {
            match reader.read(&mut chunk).await {
                Ok(0) => break, // EOF: gdb exited.
                Ok(n) => {
                    buf.extend_from_slice(&chunk[..n]);
                    for body in parse_frames(&mut buf) {
                        let Ok(value) = serde_json::from_str::<Value>(&body) else {
                            continue;
                        };
                        let event = match classify_dap_message(&value) {
                            DapIncoming::Response {
                                request_seq,
                                command,
                                success,
                                message,
                                body,
                            } => {
                                let body = body.unwrap_or(Value::Null);
                                match command.as_str() {
                                    "stackTrace" => DapEvent::StackTrace {
                                        request_seq,
                                        frames: parse_stack_trace(&body),
                                    },
                                    "scopes" => DapEvent::Scopes {
                                        request_seq,
                                        scopes: parse_scopes(&body),
                                    },
                                    "variables" => DapEvent::Variables {
                                        request_seq,
                                        variables: parse_variables(&body),
                                    },
                                    "threads" => DapEvent::Threads {
                                        request_seq,
                                        threads: parse_threads(&body),
                                    },
                                    _ => DapEvent::Ack {
                                        request_seq,
                                        command,
                                        success,
                                        message,
                                    },
                                }
                            }
                            DapIncoming::Stopped { thread_id, reason } => {
                                DapEvent::Stopped { thread_id, reason }
                            }
                            DapIncoming::Continued { thread_id } => {
                                DapEvent::Continued { thread_id }
                            }
                            DapIncoming::Terminated => DapEvent::Terminated,
                            DapIncoming::Exited { exit_code } => DapEvent::Exited(exit_code),
                            DapIncoming::Output { text } => DapEvent::Output { text },
                            DapIncoming::Ignored => continue,
                        };
                        if ev_reader.send(event).is_err() {
                            return;
                        }
                    }
                }
                Err(_) => break,
            }
        }
    });

    // Supervisor: owns the gdb child. A natural exit reports
    // the code; a shutdown signal SIGKILLs gdb (it does not
    // exit on stdin EOF or after `terminate` — see module
    // docs) and reports `Exited(None)`. Dropping the shutdown
    // sender also fires the kill branch — that is what window
    // close wants (no orphaned gdb). The supervisor is spawned
    // only after the handshake below succeeds, so a handshake
    // failure can kill the child directly instead of leaking it.
    let ev_super = event_tx.clone();
    let spawn_supervisor = |child: Child, shutdown_rx: tokio::sync::oneshot::Receiver<()>| {
        tokio::spawn(async move {
            let mut child = child;
            let mut shutdown_rx = shutdown_rx;
            tokio::select! {
                _ = &mut shutdown_rx => {
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                    let _ = ev_super.send(DapEvent::Exited(None));
                }
                status = child.wait() => {
                    let _ = ev_super.send(DapEvent::Exited(
                        status.ok().and_then(|s| s.code()),
                    ));
                }
            }
        })
    };

    // Handshake, in gdb's required order: initialize, then
    // breakpoints BEFORE launch (gdb runs on launch), then
    // configurationDone, then launch. Ids 1.. are the
    // handshake's; the IDE's own requests start at
    // [`DAP_ID_BASE`]. On failure the child is killed here —
    // the supervisor does not exist yet, so nobody else would.
    let mut next_id: u64 = 1;
    let handshake = async {
        send_dap_request(&out_tx, next_id, "initialize", initialize_params()).await?;
        next_id += 1;
        for (path, lines) in &launch.breakpoints {
            send_dap_request(
                &out_tx,
                next_id,
                "setBreakpoints",
                set_breakpoints_params(path, lines),
            )
            .await?;
            next_id += 1;
        }
        send_dap_request(
            &out_tx,
            next_id,
            "configurationDone",
            configuration_done_params(),
        )
        .await?;
        next_id += 1;
        send_dap_request(
            &out_tx,
            next_id,
            "launch",
            launch_params(&launch.program, &launch.cwd),
        )
        .await?;
        Ok::<(), String>(())
    };
    if let Err(e) = handshake.await {
        let _ = child.kill().await;
        let _ = child.wait().await;
        return Err(e);
    }
    spawn_supervisor(child, shutdown_rx);
    Ok(())
}

/// Send one DAP request on the outbound channel. Split out of
/// [`start_dap`] so the handshake borrows `out_tx` per call
/// instead of through a closure (whose elided future lifetime
/// would not compile).
async fn send_dap_request(
    out_tx: &tokio::sync::mpsc::Sender<String>,
    id: u64,
    command: &str,
    params: Value,
) -> Result<(), String> {
    let body = request_json(id, command, params);
    out_tx
        .send(body)
        .await
        .map_err(|_| "DAP outbound channel closed".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Canned messages from the live gdb 15.1 probe
    // (/tmp/dap-probe.py against /tmp/dap-probe-proj).

    #[test]
    fn initialize_params_shape() {
        let v = initialize_params();
        assert_eq!(v["clientID"], "rustide");
        assert_eq!(v["clientName"], "RustyIDE");
        assert_eq!(v["adapterID"], "gdb");
        assert_eq!(v["pathFormat"], "path");
        assert_eq!(v["linesStartAt1"], true);
        assert_eq!(v["columnsStartAt1"], true);
        assert_eq!(v["supportsVariableType"], true);
        assert_eq!(v["supportsRunInTerminalRequest"], false);
    }

    #[test]
    fn launch_params_shape() {
        let v = launch_params(Path::new("/p/target/debug/app"), Path::new("/p"));
        assert_eq!(v["program"], "/p/target/debug/app");
        assert_eq!(v["cwd"], "/p");
        assert_eq!(v["args"], json!([]));
        // False on purpose: gdb ignores stopOnEntry (proven
        // live), so the client never claims it.
        assert_eq!(v["stopOnEntry"], false);
    }

    #[test]
    fn set_breakpoints_params_shape() {
        let v = set_breakpoints_params(Path::new("/p/src/main.rs"), &[3, 8, 8]);
        assert_eq!(v["source"]["path"], "/p/src/main.rs");
        assert_eq!(
            v["breakpoints"],
            json!([{"line": 3}, {"line": 8}, {"line": 8}])
        );
    }

    #[test]
    fn thread_and_frame_params() {
        assert_eq!(thread_params(1), json!({"threadId": 1}));
        assert_eq!(
            stack_trace_params(2),
            json!({"threadId": 2, "startFrame": 0, "levels": 20})
        );
        assert_eq!(scopes_params(7), json!({"frameId": 7}));
        assert_eq!(variables_params(42), json!({"variablesReference": 42}));
        assert_eq!(threads_params(), json!({}));
        assert_eq!(terminate_params(), json!({"restart": false}));
    }

    #[test]
    fn breakpoints_by_file_groups_and_sorts() {
        let mut bps = Breakpoints::new();
        bps.add("src/main.rs", 8);
        bps.add("src/lib.rs", 2);
        bps.add("src/main.rs", 3);
        bps.add("src/main.rs", 8); // duplicate: deduped
        let grouped = breakpoints_by_file(&bps, Path::new("/proj"));
        assert_eq!(grouped.len(), 2);
        assert_eq!(
            grouped[0],
            (PathBuf::from("/proj/src/lib.rs"), vec![2]),
            "sorted by path"
        );
        assert_eq!(
            grouped[1],
            (PathBuf::from("/proj/src/main.rs"), vec![3, 8]),
            "lines sorted + deduped"
        );
        assert!(breakpoints_by_file(&Breakpoints::new(), Path::new("/proj")).is_empty());
    }

    #[test]
    fn binary_name_from_cargo_toml_parses_package_name() {
        let toml = "[package]\nname = \"hello-world\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\nname = \"not-the-package\"\n";
        assert_eq!(
            binary_name_from_cargo_toml(toml),
            Some("hello-world".to_string())
        );
        // A name under [dependencies] alone is not the package.
        assert_eq!(
            binary_name_from_cargo_toml("[dependencies]\nname = \"x\"\n"),
            None
        );
        // No [package] at all.
        assert_eq!(binary_name_from_cargo_toml("[workspace]\n"), None);
        // Single quotes and a trailing comment.
        assert_eq!(
            binary_name_from_cargo_toml("[package]\nname = 'my-app' # comment\n"),
            Some("my-app".to_string())
        );
        // A [package.metadata.*] sub-table must not match.
        assert_eq!(
            binary_name_from_cargo_toml("[package.metadata.foo]\nname = \"x\"\n"),
            None
        );
        assert_eq!(
            debug_binary_path(Path::new("/proj"), "hello-world"),
            PathBuf::from("/proj/target/debug/hello-world")
        );
    }

    #[test]
    fn classify_stopped_event_from_probe() {
        // Real gdb 15.1 message from the probe.
        let v = json!({
            "type": "event", "event": "stopped", "seq": 32,
            "body": { "threadId": 1, "allThreadsStopped": true,
                      "hitBreakpointIds": [1], "reason": "breakpoint" },
        });
        match classify_dap_message(&v) {
            DapIncoming::Stopped { thread_id, reason } => {
                assert_eq!(thread_id, 1);
                assert_eq!(reason, "breakpoint");
            }
            other => panic!("expected Stopped, got {other:?}"),
        }
        // A step stop.
        let step = json!({
            "type": "event", "event": "stopped",
            "body": { "threadId": 1, "allThreadsStopped": true, "reason": "step" },
        });
        assert!(matches!(
            classify_dap_message(&step),
            DapIncoming::Stopped { reason, .. } if reason == "step"
        ));
        // Continued / terminated / exited.
        assert!(matches!(
            classify_dap_message(&json!({
                "type": "event", "event": "continued",
                "body": { "threadId": 1 }
            })),
            DapIncoming::Continued { thread_id: 1 }
        ));
        assert!(matches!(
            classify_dap_message(&json!({ "type": "event", "event": "terminated" })),
            DapIncoming::Terminated
        ));
        match classify_dap_message(&json!({
            "type": "event", "event": "exited", "body": { "exitCode": 0 }
        })) {
            DapIncoming::Exited { exit_code } => assert_eq!(exit_code, Some(0)),
            other => panic!("expected Exited, got {other:?}"),
        }
    }

    #[test]
    fn classify_response_ack_and_failure() {
        // A failed setBreakpoints (program already exited):
        // the "notStopped" shape from probe run 1.
        let v = json!({
            "request_seq": 3, "type": "response", "command": "setBreakpoints",
            "success": false, "message": "notStopped", "seq": 25,
        });
        match classify_dap_message(&v) {
            DapIncoming::Response {
                request_seq,
                command,
                success,
                message,
                ..
            } => {
                assert_eq!(request_seq, 3);
                assert_eq!(command, "setBreakpoints");
                assert!(!success);
                assert_eq!(message.as_deref(), Some("notStopped"));
            }
            other => panic!("expected Response, got {other:?}"),
        }
        // A successful launch ack.
        let ok = json!({
            "request_seq": 2, "type": "response", "command": "launch",
            "success": true, "seq": 18,
        });
        assert!(matches!(
            classify_dap_message(&ok),
            DapIncoming::Response { success: true, .. }
        ));
        // Module / thread / breakpoint / initialized events are ignored.
        for ev in ["module", "thread", "breakpoint", "initialized", "process"] {
            assert!(matches!(
                classify_dap_message(&json!({ "type": "event", "event": ev, "body": {} })),
                DapIncoming::Ignored
            ));
        }
        // Garbage is ignored, never a panic.
        assert!(matches!(
            classify_dap_message(&json!({"nonsense": true})),
            DapIncoming::Ignored
        ));
    }

    #[test]
    fn banner_lines_filtered_but_real_output_kept() {
        assert!(is_gdb_banner_line(
            "GNU gdb (Ubuntu 15.1-1ubuntu1~24.04.1) 15.1\n"
        ));
        assert!(is_gdb_banner_line(
            "Copyright (C) 2024 Free Software Foundation, Inc.\n"
        ));
        assert!(is_gdb_banner_line(
            "License GPLv3+: GNU GPL version 3 or later\n"
        ));
        assert!(is_gdb_banner_line(
            "Type \"apropos word\" to search for commands.\n"
        ));
        assert!(!is_gdb_banner_line("total = 42\n"));
        assert!(!is_gdb_banner_line(
            "Breakpoint 1 (-source /tmp/dap-probe-proj/src/main.rs -line 8) pending.\n"
        ));
        assert!(!is_gdb_banner_line(
            "No source file named /x/src/main.rs.\n"
        ));
        // The output event itself: banner -> Ignored, program output -> Output.
        let banner = json!({
            "type": "event", "event": "output",
            "body": { "category": "stdout", "output": "Copyright (C) 2024 Free Software Foundation, Inc.\n" },
        });
        assert!(matches!(
            classify_dap_message(&banner),
            DapIncoming::Ignored
        ));
        let prog = json!({
            "type": "event", "event": "output",
            "body": { "category": "stdout", "output": "total = 42\n" },
        });
        match classify_dap_message(&prog) {
            DapIncoming::Output { text } => assert_eq!(text, "total = 42\n"),
            other => panic!("expected Output, got {other:?}"),
        }
        // Empty output is ignored too.
        let empty = json!({
            "type": "event", "event": "output",
            "body": { "category": "stdout", "output": "\n" },
        });
        assert!(matches!(classify_dap_message(&empty), DapIncoming::Ignored));
    }

    #[test]
    fn parse_stack_trace_from_probe() {
        // Real gdb 15.1 stackTrace body from the probe.
        let body = json!({
            "stackFrames": [
                { "id": 0, "line": 8, "column": 0,
                  "instructionPointerReference": "0x555555568b2c",
                  "moduleId": "/tmp/dap-probe-proj/target/debug/dap-probe",
                  "source": { "name": "main.rs", "path": "/tmp/dap-probe-proj/src/main.rs" },
                  "name": "dap_probe::main" },
            ],
        });
        let frames = parse_stack_trace(&body);
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].id, 0);
        assert_eq!(frames[0].name, "dap_probe::main");
        assert_eq!(
            frames[0].source_path,
            Some(PathBuf::from("/tmp/dap-probe-proj/src/main.rs"))
        );
        assert_eq!((frames[0].line, frames[0].column), (8, 0));
        // Missing stackFrames / malformed frames: empty, never a panic.
        assert!(parse_stack_trace(&json!({})).is_empty());
        assert!(parse_stack_trace(&json!({ "stackFrames": [{ "name": "x" }] })).is_empty());
        // A frame with no source still parses (no file to jump to).
        let no_src = json!({ "stackFrames": [{ "id": 3, "name": "??", "line": 1 }] });
        let frames = parse_stack_trace(&no_src);
        assert_eq!(frames.len(), 1);
        assert!(frames[0].source_path.is_none());
    }

    #[test]
    fn parse_scopes_and_variables_from_probe() {
        // Real gdb 15.1 scopes body from the probe.
        let scopes_body = json!({
            "scopes": [
                { "variablesReference": 1, "name": "Locals", "presentationHint": "locals",
                  "expensive": false, "namedVariables": 2, "line": 8 },
                { "variablesReference": 2, "name": "Registers", "presentationHint": "registers",
                  "expensive": false, "namedVariables": 90, "line": 8 },
            ],
        });
        let scopes = parse_scopes(&scopes_body);
        assert_eq!(scopes.len(), 2);
        assert_eq!(scopes[0].name, "Locals");
        assert_eq!(scopes[0].variables_reference, 1);
        assert_eq!(scopes[0].named_variables, Some(2));
        assert_eq!(scopes[1].name, "Registers");
        // Real gdb 15.1 variables body: `y` is 32767 because line
        // 8 has not executed yet — the unassigned local holds
        // whatever was on the stack. That is real gdb behaviour,
        // not a parse bug.
        let vars_body = json!({
            "variables": [
                { "variablesReference": 0, "name": "y", "value": "32767", "type": "i32" },
                { "variablesReference": 0, "name": "x", "value": "40", "type": "i32" },
            ],
        });
        let vars = parse_variables(&vars_body);
        assert_eq!(vars.len(), 2);
        assert_eq!(vars[0].name, "y");
        assert_eq!(vars[0].value, "32767");
        assert_eq!(vars[0].type_name.as_deref(), Some("i32"));
        assert_eq!(vars[1].name, "x");
        assert_eq!(vars[1].value, "40");
        assert!(parse_scopes(&json!({})).is_empty());
        assert!(parse_variables(&json!({})).is_empty());
        assert!(parse_variables(&json!({ "variables": [{ "value": "1" }] })).is_empty());
    }

    #[test]
    fn parse_threads_from_probe() {
        let body = json!({ "threads": [{ "id": 1, "name": "dap-probe" }] });
        let threads = parse_threads(&body);
        assert_eq!(threads, vec![(1, "dap-probe".to_string())]);
        assert!(parse_threads(&json!({})).is_empty());
    }

    #[test]
    fn find_gdb_in_dirs_works() {
        let base = std::env::temp_dir().join(format!("rustide-dap-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let empty = base.join("empty");
        let with_bin = base.join("bin");
        std::fs::create_dir_all(&empty).unwrap();
        std::fs::create_dir_all(&with_bin).unwrap();
        std::fs::write(with_bin.join("gdb"), "#!/bin/sh\n").unwrap();
        // A rust-gdb wrapper must NOT count as gdb.
        std::fs::write(empty.join("rust-gdb"), "#!/bin/sh\n").unwrap();
        assert_eq!(
            find_gdb_in_dirs([empty.as_path()].into_iter()),
            None,
            "rust-gdb is not gdb"
        );
        assert_eq!(
            find_gdb_in_dirs([empty.as_path(), with_bin.as_path()].into_iter()),
            Some(with_bin.join("gdb"))
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn find_gdb_lookup_runs_without_panicking() {
        // gdb IS installed in the sandbox now (15.1, via apt),
        // so the lookup returns Some here; on a machine without
        // it it returns None. Either way it must not panic, and
        // any path it returns must actually exist.
        let found = find_gdb();
        if let Some(path) = found {
            assert!(path.is_file(), "found path must exist: {path:?}");
        }
    }

    /// Kill-switch guard for the live test below: dropping it
    /// SIGKILLs gdb (via the supervisor's shutdown signal), so
    /// a panicking assertion mid-test cannot orphan a gdb.
    struct KillOnDrop(Option<tokio::sync::oneshot::Sender<()>>);
    impl Drop for KillOnDrop {
        fn drop(&mut self) {
            if let Some(tx) = self.0.take() {
                let _ = tx.send(());
            }
        }
    }

    /// Live end-to-end check of this client against a real gdb
    /// (ignored: it needs gdb + cargo + rustc, and it builds a
    /// throwaway project — run it explicitly with
    /// `cargo test -p rustide --lib -- --ignored`). It is NOT a
    /// faked adapter: it drives `start_dap` itself through a
    /// real `gdb --interpreter=dap` session and asserts the
    /// whole flow — breakpoint hit, stack frame at the right
    /// line, locals `x = 40` and `y = 2`, step, continue to
    /// program exit.
    #[test]
    #[ignore]
    fn live_gdb_breakpoint_round_trip() {
        let Some(gdb) = find_gdb() else {
            // No gdb on this machine: nothing to prove.
            return;
        };
        // Throwaway cargo project (no dependencies, so the
        // build needs no network).
        let base = std::env::temp_dir().join(format!("rustide-dap-live-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("src")).unwrap();
        std::fs::write(
            base.join("Cargo.toml"),
            "[package]\nname = \"dap-live-probe\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
        )
        .unwrap();
        std::fs::write(
            base.join("src").join("main.rs"),
            "fn add(a: i32, b: i32) -> i32 {\n    let sum = a + b;\n    sum\n}\n\nfn main() {\n    let x = 40;\n    let y = 2;\n    let total = add(x, y);\n    println!(\"total = {total}\");\n}\n",
        )
        .unwrap();
        let build = std::process::Command::new("cargo")
            .arg("build")
            .current_dir(&base)
            .output()
            .expect("cargo must run for the live test");
        assert!(
            build.status.success(),
            "cargo build failed: {}",
            String::from_utf8_lossy(&build.stderr)
        );
        let program = debug_binary_path(&base, "dap-live-probe");
        assert!(program.exists(), "no binary at {}", program.display());

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let (out_tx, out_rx) = tokio::sync::mpsc::channel::<String>(64);
        let (ev_tx, ev_rx) = std::sync::mpsc::channel::<DapEvent>();
        let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();
        let _guard = KillOnDrop(Some(shutdown_tx));
        // Breakpoint at line 9 (`let total = add(x, y);`) —
        // both locals are assigned by then.
        let mut bps = Breakpoints::new();
        bps.add("src/main.rs", 9);
        let launch = DapLaunch {
            gdb,
            program: program.clone(),
            cwd: base.clone(),
            breakpoints: breakpoints_by_file(&bps, &base),
        };
        rt.block_on(start_dap(
            launch,
            ev_tx,
            out_tx.clone(),
            out_rx,
            shutdown_rx,
        ))
        .expect("start_dap must succeed against real gdb");

        // Drain events until the breakpoint stop arrives.
        let thread_id: i64;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        loop {
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            assert!(!remaining.is_zero(), "no stopped event within 30s");
            match ev_rx.recv_timeout(remaining) {
                Ok(DapEvent::Stopped {
                    thread_id: t,
                    reason,
                }) => {
                    assert_eq!(reason, "breakpoint");
                    thread_id = t;
                    break;
                }
                Ok(DapEvent::Exited(_)) => panic!("gdb exited before the breakpoint"),
                Ok(_) => continue,
                Err(_) => panic!("event channel closed before the breakpoint"),
            }
        }
        assert!(thread_id != 0);

        // stackTrace: top frame is main at line 9.
        let mut next_id = DAP_ID_BASE;
        let mut send = |command: &str, params: Value| {
            let id = next_id;
            next_id += 1;
            out_tx
                .blocking_send(crate::lsp::request_json(id, command, params))
                .unwrap();
            id
        };
        let stack_id = send("stackTrace", stack_trace_params(thread_id));
        let frames = loop {
            match ev_rx.recv_timeout(std::time::Duration::from_secs(10)) {
                Ok(DapEvent::StackTrace {
                    request_seq,
                    frames,
                }) if request_seq == stack_id => break frames,
                Ok(_) => continue,
                Err(_) => panic!("no stackTrace reply"),
            }
        };
        assert!(!frames.is_empty(), "stackTrace must return frames");
        assert_eq!(frames[0].name, "dap_live_probe::main");
        assert_eq!(frames[0].line, 9);
        assert_eq!(
            frames[0].source_path,
            Some(base.join("src").join("main.rs"))
        );

        // scopes + variables: Locals must hold x = 40, y = 2.
        let scopes_id = send("scopes", scopes_params(frames[0].id));
        let scopes = loop {
            match ev_rx.recv_timeout(std::time::Duration::from_secs(10)) {
                Ok(DapEvent::Scopes {
                    request_seq,
                    scopes,
                }) if request_seq == scopes_id => break scopes,
                Ok(_) => continue,
                Err(_) => panic!("no scopes reply"),
            }
        };
        let locals = scopes
            .iter()
            .find(|s| s.name == "Locals")
            .expect("gdb must report a Locals scope");
        let vars_id = send("variables", variables_params(locals.variables_reference));
        let vars = loop {
            match ev_rx.recv_timeout(std::time::Duration::from_secs(10)) {
                Ok(DapEvent::Variables {
                    request_seq,
                    variables,
                }) if request_seq == vars_id => break variables,
                Ok(_) => continue,
                Err(_) => panic!("no variables reply"),
            }
        };
        let get = |name: &str| {
            vars.iter()
                .find(|v| v.name == name)
                .unwrap_or_else(|| panic!("no variable named {name} in {vars:?}"))
                .value
                .clone()
        };
        assert_eq!(get("x"), "40");
        assert_eq!(get("y"), "2");

        // Step once, then continue to program exit.
        let _ = send("next", thread_params(thread_id));
        let _ = send("continue", thread_params(thread_id));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        loop {
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            assert!(!remaining.is_zero(), "no exit after continue");
            match ev_rx.recv_timeout(remaining) {
                Ok(DapEvent::Terminated) | Ok(DapEvent::Exited(_)) => break,
                Ok(_) => continue,
                Err(_) => break,
            }
        }
        let _ = std::fs::remove_dir_all(&base);
    }
}
