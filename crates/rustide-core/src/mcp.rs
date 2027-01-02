//! MCP (Model Context Protocol) in both directions — the way
//! AI assistants hook into connectors, which is what the user
//! asked for ("make it compatable with the way these ai's hook
//! in with the connectors stuff", then "both"):
//!
//! * **Client**: RustyIDE connects to MCP servers (filesystem,
//!   git, database, docs — whatever the user configures) over the
//!   standard stdio transport, discovers their tools with
//!   `tools/list`, and offers them to the chat model. Every
//!   tool call is surfaced in the AI panel; nothing runs
//!   invisibly.
//! * **Server**: RustyIDE itself is an MCP server over stdio
//!   (`rustide --mcp [project]`), so an outside AI can hook
//!   into the project — list/read/write/edit/search files,
//!   diagnostics, build, run tests — the same way connectors
//!   hook into Muse. No GUI needed for these tools: they work
//!   on the project folder directly.
//!
//! Wire format: MCP stdio is newline-delimited JSON-RPC 2.0
//! (one JSON object per line), unlike LSP's Content-Length
//! framing in `lsp.rs`.
//!
//! Safety rails: the server's file tools are jailed to the
//! project root (absolute paths and `..` escapes refused,
//! symlink escapes refused via canonicalisation), and there
//! is deliberately **no shell/command tool** — build and test
//! are fixed cargo commands only.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// MCP protocol revision this implementation speaks. Sent in
/// `initialize` both ways; a peer answering with a different
/// revision is still talked to (the tools subset is stable),
/// but the version is recorded for display.
pub const MCP_PROTOCOL_VERSION: &str = "2024-11-05";

/// How long `initialize` / `tools/list` may take before the
/// server is declared unresponsive (plain error, child killed).
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
/// How long one `tools/call` may take. Generous: a tool may
/// legitimately run a build. Past this the call is reported
/// failed and the connection is dropped (a late reply would
/// desync request ids).
const CALL_TIMEOUT: Duration = Duration::from_secs(120);

// ---------------------------------------------------------------------
// Configuration (stored in the IDE settings file, never in a
// project — see `settings::Settings`).
// ---------------------------------------------------------------------

/// One user-configured MCP server: a display name plus the
/// command that speaks MCP on stdio, exactly the shape MCP
/// client configs use everywhere (`command` + `args`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct McpServerConfig {
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
}

impl McpServerConfig {
    /// Plain refusal when the entry cannot possibly start.
    pub fn validate(&self) -> Result<(), String> {
        if self.name.trim().is_empty() {
            return Err("Give the MCP server a name first.".to_string());
        }
        if self.command.trim().is_empty() {
            return Err(format!(
                "MCP server \"{}\" has no command to run.",
                self.name.trim()
            ));
        }
        Ok(())
    }
}

/// Split an arguments entry (`-y @modelcontextprotocol/server-filesystem /home/user`)
/// into argv pieces. Whitespace separates; single/double
/// quotes group. Deliberately not a shell: no expansion, no
/// pipes — the command is exec'd directly.
pub fn split_command_args(input: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut started = false;
    for ch in input.chars() {
        match quote {
            Some(q) => {
                if ch == q {
                    quote = None;
                } else {
                    cur.push(ch);
                }
            }
            None => match ch {
                '\'' | '"' => {
                    quote = Some(ch);
                    started = true;
                }
                c if c.is_whitespace() => {
                    if started || !cur.is_empty() {
                        out.push(std::mem::take(&mut cur));
                        started = false;
                    }
                }
                c => {
                    cur.push(c);
                    started = true;
                }
            },
        }
    }
    if started || !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// A tool an MCP server offers, as `tools/list` reported it.
#[derive(Debug, Clone, PartialEq)]
pub struct McpTool {
    pub name: String,
    pub description: String,
    /// JSON Schema for the arguments (`inputSchema`), passed
    /// through to the model verbatim.
    pub input_schema: Value,
}

/// The outcome of one `tools/call`: the text content joined,
/// plus the server's own error flag. Transport/protocol
/// failures are `Err` from the client instead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpCallResult {
    pub text: String,
    pub is_error: bool,
}

// ---------------------------------------------------------------------
// Client
// ---------------------------------------------------------------------

/// A connected MCP server. The reader half runs on its own
/// thread feeding a channel, so every request has a real
/// timeout — a hung or dead server is a plain error, never a
/// frozen IDE.
pub struct McpClient {
    /// the user-configured name for this server.
    pub config_name: String,
    /// `serverInfo.name` from the handshake (may differ).
    pub server_name: String,
    /// Protocol revision the server answered with.
    pub protocol_version: String,
    /// Tools discovered at connect time.
    pub tools: Vec<McpTool>,
    writer: Box<dyn Write + Send>,
    lines: Receiver<String>,
    next_id: u64,
    child: Option<Child>,
}

impl McpClient {
    /// Spawn the configured command and run the handshake +
    /// `tools/list`. On any failure the child is killed and
    /// the error says plainly what happened.
    pub fn connect(config: &McpServerConfig) -> Result<Self, String> {
        config.validate()?;
        let mut child = Command::new(config.command.trim())
            .args(&config.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            // Server diagnostics must not corrupt the IDE's own
            // stderr or the protocol stream.
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| {
                format!(
                    "cannot start MCP server \"{}\" ({}): {e}",
                    config.name.trim(),
                    config.command.trim()
                )
            })?;
        let stdin = child.stdin.take().expect("stdin piped");
        let stdout = child.stdout.take().expect("stdout piped");
        match Self::handshake(config.name.trim(), Box::new(stdout), Box::new(stdin)) {
            Ok(mut client) => {
                client.child = Some(child);
                Ok(client)
            }
            Err(msg) => {
                let _ = child.kill();
                let _ = child.wait();
                Err(msg)
            }
        }
    }

    /// Handshake over arbitrary streams (the tests drive this
    /// with a fake in-process server; `connect` is the real
    /// process path).
    pub fn from_streams(
        config_name: &str,
        reader: Box<dyn Read + Send>,
        writer: Box<dyn Write + Send>,
    ) -> Result<Self, String> {
        Self::handshake(config_name, reader, writer)
    }

    fn handshake(
        config_name: &str,
        reader: Box<dyn Read + Send>,
        writer: Box<dyn Write + Send>,
    ) -> Result<Self, String> {
        let (tx, rx) = channel::<String>();
        std::thread::spawn(move || {
            let mut lines = BufReader::new(reader).lines();
            while let Some(Ok(line)) = lines.next() {
                if tx.send(line).is_err() {
                    break;
                }
            }
            // EOF: dropping tx closes the channel, which the
            // request loop reads as "server exited".
        });
        let mut client = Self {
            config_name: config_name.to_string(),
            server_name: String::new(),
            protocol_version: String::new(),
            tools: Vec::new(),
            writer,
            lines: rx,
            next_id: 1,
            child: None,
        };
        let init = client.request(
            "initialize",
            json!({
                "protocolVersion": MCP_PROTOCOL_VERSION,
                "capabilities": {},
                "clientInfo": { "name": "rustide", "version": env!("CARGO_PKG_VERSION") },
            }),
            HANDSHAKE_TIMEOUT,
        )?;
        client.protocol_version = init
            .get("protocolVersion")
            .and_then(|v| v.as_str())
            .unwrap_or("(none reported)")
            .to_string();
        client.server_name = init
            .get("serverInfo")
            .and_then(|s| s.get("name"))
            .and_then(|v| v.as_str())
            .unwrap_or(config_name)
            .to_string();
        client.notify("notifications/initialized", json!({}))?;
        let listed = client.request("tools/list", json!({}), HANDSHAKE_TIMEOUT)?;
        client.tools = parse_tools_list(&listed);
        Ok(client)
    }

    /// Call one tool. Arguments are the model's JSON object,
    /// passed through untouched.
    pub fn call_tool(&mut self, name: &str, arguments: Value) -> Result<McpCallResult, String> {
        let result = self.request(
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
            CALL_TIMEOUT,
        )?;
        Ok(parse_call_result(&result))
    }

    /// Is the child process still running? Stream-backed
    /// clients (tests) report true; death there surfaces as
    /// EOF on the next request.
    pub fn is_alive(&mut self) -> bool {
        match &mut self.child {
            Some(child) => matches!(child.try_wait(), Ok(None)),
            None => true,
        }
    }

    /// Disconnect: close stdin (a well-behaved server exits),
    /// then kill the child so nothing is left running.
    pub fn shutdown(&mut self) {
        let _ = self.writer.flush();
        if let Some(child) = &mut self.child {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.child = None;
    }

    fn notify(&mut self, method: &str, params: Value) -> Result<(), String> {
        self.write_line(&json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        }))
    }

    fn write_line(&mut self, value: &Value) -> Result<(), String> {
        let mut line = value.to_string();
        line.push('\n');
        self.writer
            .write_all(line.as_bytes())
            .and_then(|()| self.writer.flush())
            .map_err(|e| {
                format!(
                    "MCP server \"{}\" is not accepting input ({e}) — it may have exited",
                    self.config_name
                )
            })
    }

    /// One JSON-RPC request/response round trip. Notifications
    /// from the server are skipped; a server-to-client request
    /// (sampling, roots, …) is refused with a proper error
    /// reply — this client does not offer those capabilities.
    fn request(&mut self, method: &str, params: Value, timeout: Duration) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        self.write_line(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        }))?;
        let deadline = Instant::now() + timeout;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(format!(
                    "MCP server \"{}\" did not answer {method} within {}s",
                    self.config_name,
                    timeout.as_secs()
                ));
            }
            let line = match self.lines.recv_timeout(remaining) {
                Ok(line) => line,
                Err(RecvTimeoutError::Timeout) => {
                    return Err(format!(
                        "MCP server \"{}\" did not answer {method} within {}s",
                        self.config_name,
                        timeout.as_secs()
                    ));
                }
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(format!(
                        "MCP server \"{}\" exited while answering {method}",
                        self.config_name
                    ));
                }
            };
            let Ok(msg) = serde_json::from_str::<Value>(&line) else {
                continue; // Not JSON: server noise, skip it.
            };
            // Server-to-client request: refuse politely.
            if msg.get("method").is_some() {
                if let Some(req_id) = msg.get("id") {
                    let _ = self.write_line(&json!({
                        "jsonrpc": "2.0",
                        "id": req_id,
                        "error": {
                            "code": -32601,
                            "message": "rustide MCP client does not support server-initiated requests",
                        },
                    }));
                }
                continue;
            }
            if msg.get("id").and_then(|v| v.as_u64()) != Some(id) {
                continue; // Stale or unrelated reply.
            }
            if let Some(error) = msg.get("error") {
                let message = error
                    .get("message")
                    .and_then(|m| m.as_str())
                    .unwrap_or("unknown MCP error");
                return Err(format!(
                    "MCP server \"{}\" refused {method}: {message}",
                    self.config_name
                ));
            }
            return Ok(msg.get("result").cloned().unwrap_or(Value::Null));
        }
    }
}

impl Drop for McpClient {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Parse a `tools/list` result. Malformed entries are skipped,
/// never fatal — a server with one odd tool still offers the
/// rest.
pub fn parse_tools_list(result: &Value) -> Vec<McpTool> {
    let mut tools = Vec::new();
    if let Some(list) = result.get("tools").and_then(|t| t.as_array()) {
        for entry in list {
            let Some(name) = entry.get("name").and_then(|n| n.as_str()) else {
                continue;
            };
            tools.push(McpTool {
                name: name.to_string(),
                description: entry
                    .get("description")
                    .and_then(|d| d.as_str())
                    .unwrap_or("")
                    .to_string(),
                input_schema: entry
                    .get("inputSchema")
                    .cloned()
                    .unwrap_or_else(|| json!({ "type": "object", "properties": {} })),
            });
        }
    }
    tools
}

/// Parse a `tools/call` result: text content joined with
/// newlines; non-text content (images, resources) is named,
/// not dumped. No content at all falls back to the raw JSON
/// so the model still sees something truthful.
pub fn parse_call_result(result: &Value) -> McpCallResult {
    let is_error = result
        .get("isError")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let mut parts: Vec<String> = Vec::new();
    if let Some(content) = result.get("content").and_then(|c| c.as_array()) {
        for item in content {
            match item.get("type").and_then(|t| t.as_str()) {
                Some("text") => {
                    if let Some(text) = item.get("text").and_then(|t| t.as_str()) {
                        parts.push(text.to_string());
                    }
                }
                Some(other) => parts.push(format!("[{other} content omitted]")),
                None => {}
            }
        }
    }
    let text = if parts.is_empty() {
        match result.get("structuredContent") {
            Some(structured) => structured.to_string(),
            None => result.to_string(),
        }
    } else {
        parts.join("\n")
    };
    McpCallResult { text, is_error }
}

// ---------------------------------------------------------------------
// Server: RustyIDE exposing one project to an outside AI.
// ---------------------------------------------------------------------

/// Cap on files `list_files` returns (with an honest note).
const LIST_FILES_CAP: usize = 1000;
/// Cap on bytes `read_file` returns (truncation is marked).
const READ_FILE_CAP: usize = 256 * 1024;
/// Cap on bytes `write_file` accepts in one call.
const WRITE_FILE_CAP: usize = 1024 * 1024;
/// Cap on search matches returned.
const SEARCH_MATCH_CAP: usize = 100;
/// Directories never walked by list/search.
const SKIP_DIRS: [&str; 4] = ["target", ".git", "node_modules", ".hg"];

/// The project an MCP server session is jailed to.
pub struct McpProjectServer {
    /// Canonicalised project root.
    root: PathBuf,
}

impl McpProjectServer {
    /// Open a project folder as an MCP server root. The folder
    /// must exist; the root is canonicalised once so every
    /// later path check compares real paths.
    pub fn new(root: &Path) -> Result<Self, String> {
        let root = root
            .canonicalize()
            .map_err(|e| format!("cannot open project {}: {e}", root.display()))?;
        if !root.is_dir() {
            return Err(format!("{} is not a folder", root.display()));
        }
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Handle one JSON-RPC message. `None` = notification, no
    /// reply owed. Pure over the project folder (plus cargo
    /// for build/test/diagnostics), so it is unit-testable
    /// without stdio.
    pub fn handle(&self, msg: &Value) -> Option<Value> {
        let id = msg.get("id").cloned();
        let Some(method) = msg.get("method").and_then(|m| m.as_str()) else {
            // A response or garbage: only answer if it carried
            // an id we could be replying to.
            return id.map(|id| rpc_error(id, -32600, "invalid request: no method"));
        };
        let params = msg.get("params").cloned().unwrap_or(Value::Null);
        match method {
            "initialize" => Some(rpc_result(
                id?,
                json!({
                    "protocolVersion": MCP_PROTOCOL_VERSION,
                    "capabilities": { "tools": {} },
                    "serverInfo": {
                        "name": "rustide",
                        "version": env!("CARGO_PKG_VERSION"),
                    },
                    "instructions": format!(
                        "RustyIDE project server for {}. File tools are jailed to the \
                         project root; write_file/edit_file modify files, the rest are \
                         read-only. There is no shell tool: build/run_tests/diagnostics \
                         run fixed cargo commands only.",
                        self.root.display()
                    ),
                }),
            )),
            "ping" => id.map(|id| rpc_result(id, json!({}))),
            "tools/list" => id.map(|id| rpc_result(id, json!({ "tools": mcp_tool_definitions() }))),
            "tools/call" => {
                let id = id?;
                let name = params.get("name").and_then(|n| n.as_str()).unwrap_or("");
                let args = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                match self.call_tool(name, &args) {
                    Ok(text) => Some(rpc_result(
                        id,
                        json!({
                            "content": [{ "type": "text", "text": text }],
                            "isError": false,
                        }),
                    )),
                    // Tool execution failure: MCP carries it as
                    // an isError result the model can read and
                    // react to, not a protocol error.
                    Err(message) if is_known_tool(name) => Some(rpc_result(
                        id,
                        json!({
                            "content": [{ "type": "text", "text": message }],
                            "isError": true,
                        }),
                    )),
                    Err(message) => Some(rpc_error(id, -32602, &message)),
                }
            }
            // Notifications (initialized, cancelled, …) owe no
            // reply; unknown requests get a proper error.
            _ => id.map(|id| rpc_error(id, -32601, &format!("method not found: {method}"))),
        }
    }

    fn call_tool(&self, name: &str, args: &Value) -> Result<String, String> {
        match name {
            "list_files" => self.tool_list_files(),
            "read_file" => self.tool_read_file(arg_str(args, "path")?),
            "write_file" => self.tool_write_file(arg_str(args, "path")?, arg_str(args, "content")?),
            "edit_file" => self.tool_edit_file(
                arg_str(args, "path")?,
                arg_str(args, "old_text")?,
                arg_str(args, "new_text")?,
            ),
            "search" => self.tool_search(arg_str(args, "query")?),
            "diagnostics" => self.tool_diagnostics(),
            "build" => self.tool_cargo(&["build"], "cargo build"),
            "run_tests" => self.tool_cargo(&["test"], "cargo test"),
            other => Err(format!("unknown tool: {other}")),
        }
    }

    /// Resolve a project-relative path inside the jail.
    /// Absolute paths, `..` escapes and symlink escapes are
    /// all refused. For a not-yet-existing file the deepest
    /// existing ancestor is canonicalised and checked, so a
    /// symlinked directory cannot smuggle a write outside.
    fn resolve(&self, rel: &str) -> Result<PathBuf, String> {
        if rel.trim().is_empty() {
            return Err("path is empty".to_string());
        }
        let rel_path = Path::new(rel);
        let mut normalised = PathBuf::new();
        for component in rel_path.components() {
            match component {
                Component::Normal(part) => normalised.push(part),
                Component::CurDir => {}
                Component::ParentDir => {
                    if !normalised.pop() {
                        return Err(format!("path {rel:?} escapes the project root — refused"));
                    }
                }
                Component::RootDir | Component::Prefix(_) => {
                    return Err(format!(
                        "path {rel:?} is absolute — MCP file tools take project-relative paths only"
                    ));
                }
            }
        }
        if normalised.as_os_str().is_empty() {
            return Err(format!("path {rel:?} is the project root itself"));
        }
        // Symlink check on the deepest existing ancestor.
        let mut ancestor = self.root.join(&normalised);
        let mut tail: Vec<std::ffi::OsString> = Vec::new();
        loop {
            match ancestor.canonicalize() {
                Ok(real) => {
                    if !real.starts_with(&self.root) {
                        return Err(format!(
                            "path {rel:?} resolves outside the project root — refused"
                        ));
                    }
                    let mut resolved = real;
                    for part in tail.iter().rev() {
                        resolved.push(part);
                    }
                    return Ok(resolved);
                }
                Err(_) => {
                    let Some(name) = ancestor.file_name().map(|n| n.to_os_string()) else {
                        return Err(format!("path {rel:?} cannot be resolved"));
                    };
                    tail.push(name);
                    if !ancestor.pop() {
                        return Err(format!("path {rel:?} cannot be resolved"));
                    }
                }
            }
        }
    }

    fn tool_list_files(&self) -> Result<String, String> {
        let mut files = Vec::new();
        collect_files(&self.root, &self.root, &mut files);
        files.sort();
        let total = files.len();
        let mut out = files
            .into_iter()
            .take(LIST_FILES_CAP)
            .collect::<Vec<_>>()
            .join("\n");
        if total > LIST_FILES_CAP {
            out.push_str(&format!(
                "\n… and {} more files (list capped at {LIST_FILES_CAP})",
                total - LIST_FILES_CAP
            ));
        }
        if out.is_empty() {
            out = "(no files)".to_string();
        }
        Ok(out)
    }

    fn tool_read_file(&self, rel: &str) -> Result<String, String> {
        let path = self.resolve(rel)?;
        let bytes = std::fs::read(&path).map_err(|e| format!("cannot read {rel}: {e}"))?;
        if bytes.contains(&0) {
            return Err(format!(
                "{rel} looks like a binary file ({} bytes) — read_file is text only",
                bytes.len()
            ));
        }
        let text = String::from_utf8_lossy(&bytes);
        if text.len() > READ_FILE_CAP {
            let mut cut = READ_FILE_CAP;
            while !text.is_char_boundary(cut) {
                cut -= 1;
            }
            return Ok(format!(
                "{}\n… [truncated at {READ_FILE_CAP} of {} bytes]",
                &text[..cut],
                text.len()
            ));
        }
        Ok(text.into_owned())
    }

    fn tool_write_file(&self, rel: &str, content: &str) -> Result<String, String> {
        if content.len() > WRITE_FILE_CAP {
            return Err(format!(
                "content is {} bytes; write_file caps at {WRITE_FILE_CAP}",
                content.len()
            ));
        }
        let path = self.resolve(rel)?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create folders for {rel}: {e}"))?;
        }
        // Re-resolve after creating folders: a folder created
        // through a symlink race must not escape the jail.
        let path = self.resolve(rel)?;
        std::fs::write(&path, content).map_err(|e| format!("cannot write {rel}: {e}"))?;
        Ok(format!("wrote {} bytes to {rel}", content.len()))
    }

    fn tool_edit_file(&self, rel: &str, old_text: &str, new_text: &str) -> Result<String, String> {
        if old_text.is_empty() {
            return Err("old_text is empty — nothing to replace".to_string());
        }
        let path = self.resolve(rel)?;
        let text = std::fs::read_to_string(&path).map_err(|e| format!("cannot read {rel}: {e}"))?;
        let count = text.matches(old_text).count();
        if count == 0 {
            return Err(format!("old_text not found in {rel} — file unchanged"));
        }
        if count > 1 {
            return Err(format!(
                "old_text occurs {count} times in {rel} — include more context so it is unique; file unchanged"
            ));
        }
        let updated = text.replacen(old_text, new_text, 1);
        std::fs::write(&path, &updated).map_err(|e| format!("cannot write {rel}: {e}"))?;
        Ok(format!("edited {rel} ({} bytes now)", updated.len()))
    }

    fn tool_search(&self, query: &str) -> Result<String, String> {
        if query.is_empty() {
            return Err("query is empty".to_string());
        }
        let mut files = Vec::new();
        collect_files(&self.root, &self.root, &mut files);
        files.sort();
        let mut matches: Vec<String> = Vec::new();
        let mut capped = false;
        'outer: for rel in &files {
            let path = self.root.join(rel);
            let Ok(bytes) = std::fs::read(&path) else {
                continue;
            };
            if bytes.len() > 512 * 1024 || bytes.contains(&0) {
                continue;
            }
            let text = String::from_utf8_lossy(&bytes);
            for (i, line) in text.lines().enumerate() {
                if line.contains(query) {
                    if matches.len() >= SEARCH_MATCH_CAP {
                        capped = true;
                        break 'outer;
                    }
                    let shown: String = line.trim().chars().take(200).collect();
                    matches.push(format!("{rel}:{}: {shown}", i + 1));
                }
            }
        }
        if matches.is_empty() {
            return Ok(format!("no matches for {query:?}"));
        }
        let mut out = matches.join("\n");
        if capped {
            out.push_str(&format!(
                "\n… more matches exist (capped at {SEARCH_MATCH_CAP})"
            ));
        }
        Ok(out)
    }

    /// Cargo tools only make sense on a cargo project. Without
    /// this check, `cargo` would walk up and operate on a
    /// parent workspace — the wrong project entirely.
    fn require_cargo_project(&self) -> Result<(), String> {
        if self.root.join("Cargo.toml").is_file() {
            Ok(())
        } else {
            Err(format!(
                "no Cargo.toml in {} — diagnostics/build/run_tests need a cargo project",
                self.root.display()
            ))
        }
    }

    /// Diagnostics via `cargo check --message-format=json`
    /// (the server has no GUI/rust-analyzer session; cargo is
    /// the truth available headlessly, and the tool
    /// description says so).
    fn tool_diagnostics(&self) -> Result<String, String> {
        self.require_cargo_project()?;
        let output = Command::new("cargo")
            .args(["check", "--message-format=json"])
            .current_dir(&self.root)
            .output()
            .map_err(|e| format!("cannot run cargo check: {e}"))?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        let mut seen: Vec<String> = Vec::new();
        for line in stdout.lines() {
            let Ok(value) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            if value.get("reason").and_then(|r| r.as_str()) != Some("compiler-message") {
                continue;
            }
            let Some(message) = value.get("message") else {
                continue;
            };
            let level = message
                .get("level")
                .and_then(|l| l.as_str())
                .unwrap_or("note");
            if level == "note" || level == "help" {
                continue;
            }
            let text = message
                .get("message")
                .and_then(|m| m.as_str())
                .unwrap_or("");
            let span = message
                .get("spans")
                .and_then(|s| s.as_array())
                .and_then(|spans| {
                    spans
                        .iter()
                        .find(|s| s.get("is_primary").and_then(|p| p.as_bool()) == Some(true))
                })
                .or_else(|| {
                    message
                        .get("spans")
                        .and_then(|s| s.as_array())
                        .and_then(|spans| spans.first())
                });
            let location = match span {
                Some(span) => format!(
                    "{}:{}:{}",
                    span.get("file_name")
                        .and_then(|f| f.as_str())
                        .unwrap_or("?"),
                    span.get("line_start").and_then(|l| l.as_u64()).unwrap_or(0),
                    span.get("column_start")
                        .and_then(|c| c.as_u64())
                        .unwrap_or(0),
                ),
                None => "(no location)".to_string(),
            };
            let entry = format!("{level}: {location}: {text}");
            if !seen.contains(&entry) {
                seen.push(entry);
            }
            if seen.len() >= 100 {
                break;
            }
        }
        if seen.is_empty() {
            if output.status.success() {
                return Ok("No diagnostics — cargo check is clean.".to_string());
            }
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(format!(
                "cargo check failed without parseable diagnostics:\n{}",
                tail(&stderr, 4000)
            ));
        }
        Ok(seen.join("\n"))
    }

    /// Fixed cargo commands only (`build` / `test`) — there
    /// is no shell tool, by design.
    fn tool_cargo(&self, args: &[&str], label: &str) -> Result<String, String> {
        self.require_cargo_project()?;
        let output = Command::new("cargo")
            .args(args)
            .current_dir(&self.root)
            .output()
            .map_err(|e| format!("cannot run {label}: {e}"))?;
        let mut combined = String::from_utf8_lossy(&output.stdout).into_owned();
        combined.push_str(&String::from_utf8_lossy(&output.stderr));
        let status = match output.status.code() {
            Some(code) => format!("exit code {code}"),
            None => "killed by signal".to_string(),
        };
        Ok(format!("{label}: {status}\n{}", tail(&combined, 12_000)))
    }
}

fn is_known_tool(name: &str) -> bool {
    matches!(
        name,
        "list_files"
            | "read_file"
            | "write_file"
            | "edit_file"
            | "search"
            | "diagnostics"
            | "build"
            | "run_tests"
    )
}

fn arg_str<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    args.get(key)
        .and_then(|v| v.as_str())
        .ok_or_else(|| format!("missing string argument \"{key}\""))
}

fn rpc_result(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn rpc_error(id: Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message },
    })
}

/// Last `cap` bytes of `text`, on a char boundary, with an
/// honest marker when anything was cut.
fn tail(text: &str, cap: usize) -> String {
    if text.len() <= cap {
        return text.trim_end().to_string();
    }
    let mut start = text.len() - cap;
    while !text.is_char_boundary(start) {
        start += 1;
    }
    format!("… [earlier output cut]\n{}", text[start..].trim_end())
}

/// Recursively collect project-relative file paths, skipping
/// build/VCS directories.
fn collect_files(root: &Path, dir: &Path, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            if !SKIP_DIRS.contains(&name.as_str()) {
                collect_files(root, &path, out);
            }
        } else if let Ok(rel) = path.strip_prefix(root) {
            out.push(rel.to_string_lossy().replace('\\', "/"));
        }
    }
}

/// `tools/list` payload. Read-only vs write is stated in every
/// description and in the standard `annotations.readOnlyHint`,
/// so a client can gate writes if it wants to.
pub fn mcp_tool_definitions() -> Vec<Value> {
    let path_prop = json!({
        "type": "string",
        "description": "Project-relative path (absolute paths and .. escapes are refused)",
    });
    vec![
        json!({
            "name": "list_files",
            "description": "Read-only. List files in the project (target/ and .git skipped), project-relative paths.",
            "inputSchema": { "type": "object", "properties": {} },
            "annotations": { "readOnlyHint": true },
        }),
        json!({
            "name": "read_file",
            "description": "Read-only. Read a text file in the project. Binary files are refused; very large files are truncated with a marker.",
            "inputSchema": {
                "type": "object",
                "properties": { "path": path_prop },
                "required": ["path"],
            },
            "annotations": { "readOnlyHint": true },
        }),
        json!({
            "name": "write_file",
            "description": "WRITE. Create or overwrite a text file in the project (folders are created). Jailed to the project root.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": path_prop,
                    "content": { "type": "string", "description": "Complete new file content" },
                },
                "required": ["path", "content"],
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": true },
        }),
        json!({
            "name": "edit_file",
            "description": "WRITE. Replace one exact, unique occurrence of old_text with new_text in a project file. Refuses when old_text is missing or occurs more than once; file unchanged on refusal.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": path_prop,
                    "old_text": { "type": "string" },
                    "new_text": { "type": "string" },
                },
                "required": ["path", "old_text", "new_text"],
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": true },
        }),
        json!({
            "name": "search",
            "description": "Read-only. Substring search across project text files; returns path:line: text matches (capped).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Literal text to find" },
                },
                "required": ["query"],
            },
            "annotations": { "readOnlyHint": true },
        }),
        json!({
            "name": "diagnostics",
            "description": "Read-only. Compiler diagnostics from `cargo check --message-format=json` (headless truth; no rust-analyzer session in server mode).",
            "inputSchema": { "type": "object", "properties": {} },
            "annotations": { "readOnlyHint": true },
        }),
        json!({
            "name": "build",
            "description": "Runs the fixed command `cargo build` in the project and returns its output tail + exit code. No source files are modified; build artifacts go to target/.",
            "inputSchema": { "type": "object", "properties": {} },
            "annotations": { "readOnlyHint": false, "destructiveHint": false },
        }),
        json!({
            "name": "run_tests",
            "description": "Runs the fixed command `cargo test` in the project and returns its output tail + exit code.",
            "inputSchema": { "type": "object", "properties": {} },
            "annotations": { "readOnlyHint": false, "destructiveHint": false },
        }),
    ]
}

/// Serve MCP over stdio until EOF: one JSON object per line
/// in, one per line out. Nothing else may write to stdout in
/// this mode — diagnostics go to stderr.
pub fn serve_mcp_stdio(
    root: &Path,
    stdin: impl Read,
    mut stdout: impl Write,
) -> Result<(), String> {
    let server = McpProjectServer::new(root)?;
    let reader = BufReader::new(stdin);
    for line in reader.lines() {
        let line = line.map_err(|e| format!("cannot read MCP input: {e}"))?;
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(msg) => server.handle(&msg),
            Err(e) => Some(rpc_error(Value::Null, -32700, &format!("parse error: {e}"))),
        };
        if let Some(reply) = reply {
            writeln!(stdout, "{reply}")
                .and_then(|()| stdout.flush())
                .map_err(|e| format!("cannot write MCP output: {e}"))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_project(tag: &str) -> PathBuf {
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target");
        let dir = base.join(format!("mcp-test-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname = \"mcp-probe\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
        )
        .unwrap();
        std::fs::write(dir.join("src/main.rs"), "fn main() { println!(\"hi\"); }\n").unwrap();
        dir
    }

    fn call(server: &McpProjectServer, id: u64, name: &str, args: Value) -> Value {
        server
            .handle(&json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": "tools/call",
                "params": { "name": name, "arguments": args },
            }))
            .expect("tools/call always replies")
    }

    fn result_text(reply: &Value) -> String {
        reply["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or("")
            .to_string()
    }

    #[test]
    fn split_args_quotes_and_plain() {
        assert_eq!(
            split_command_args("-y @modelcontextprotocol/server-filesystem /home/user"),
            vec![
                "-y",
                "@modelcontextprotocol/server-filesystem",
                "/home/user"
            ]
        );
        assert_eq!(
            split_command_args("--root '/my dir/proj' --flag=\"a b\""),
            vec!["--root", "/my dir/proj", "--flag=a b"]
        );
        assert!(split_command_args("   ").is_empty());
        assert_eq!(split_command_args("''"), vec![""]);
    }

    #[test]
    fn server_handshake_and_tools_list_shape() {
        let dir = temp_project("handshake");
        let server = McpProjectServer::new(&dir).unwrap();
        let init = server
            .handle(&json!({
                "jsonrpc": "2.0", "id": 1, "method": "initialize",
                "params": { "protocolVersion": MCP_PROTOCOL_VERSION, "capabilities": {},
                            "clientInfo": { "name": "test", "version": "0" } },
            }))
            .unwrap();
        assert_eq!(init["result"]["serverInfo"]["name"], "rustide");
        assert_eq!(init["result"]["protocolVersion"], MCP_PROTOCOL_VERSION);
        // Notification: no reply owed.
        assert!(server
            .handle(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))
            .is_none());
        let listed = server
            .handle(&json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }))
            .unwrap();
        let tools = listed["result"]["tools"].as_array().unwrap();
        let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert_eq!(
            names,
            vec![
                "list_files",
                "read_file",
                "write_file",
                "edit_file",
                "search",
                "diagnostics",
                "build",
                "run_tests"
            ]
        );
        // Read-only vs write is machine-visible, and there is
        // no shell tool.
        for tool in tools {
            assert!(tool["inputSchema"]["type"] == "object", "{tool}");
            assert!(tool["annotations"]["readOnlyHint"].is_boolean(), "{tool}");
        }
        assert!(!names
            .iter()
            .any(|n| n.contains("shell") || n.contains("exec")));
        // Unknown method / unknown tool are protocol errors.
        let bad = server
            .handle(&json!({ "jsonrpc": "2.0", "id": 3, "method": "nope/nope" }))
            .unwrap();
        assert_eq!(bad["error"]["code"], -32601);
        let bad_tool = call(&server, 4, "rm_rf", json!({}));
        assert_eq!(bad_tool["error"]["code"], -32602);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn server_file_tools_round_trip() {
        let dir = temp_project("files");
        let server = McpProjectServer::new(&dir).unwrap();

        let listed = result_text(&call(&server, 1, "list_files", json!({})));
        assert!(listed.contains("Cargo.toml"), "{listed}");
        assert!(listed.contains("src/main.rs"), "{listed}");

        let read = result_text(&call(
            &server,
            2,
            "read_file",
            json!({ "path": "src/main.rs" }),
        ));
        assert!(read.contains("println!"), "{read}");

        let wrote = call(
            &server,
            3,
            "write_file",
            json!({ "path": "src/extra.rs", "content": "pub fn extra() {}\n" }),
        );
        assert_eq!(wrote["result"]["isError"], false);
        assert_eq!(
            std::fs::read_to_string(dir.join("src/extra.rs")).unwrap(),
            "pub fn extra() {}\n"
        );

        let edited = call(
            &server,
            4,
            "edit_file",
            json!({ "path": "src/extra.rs", "old_text": "extra", "new_text": "renamed" }),
        );
        assert_eq!(edited["result"]["isError"], false);
        assert!(std::fs::read_to_string(dir.join("src/extra.rs"))
            .unwrap()
            .contains("renamed"));

        // Non-unique and missing old_text refuse, file intact.
        std::fs::write(dir.join("src/dup.rs"), "x x x\n").unwrap();
        let dup = call(
            &server,
            5,
            "edit_file",
            json!({ "path": "src/dup.rs", "old_text": "x", "new_text": "y" }),
        );
        assert_eq!(dup["result"]["isError"], true);
        assert_eq!(
            std::fs::read_to_string(dir.join("src/dup.rs")).unwrap(),
            "x x x\n"
        );
        let missing = call(
            &server,
            6,
            "edit_file",
            json!({ "path": "src/dup.rs", "old_text": "zzz", "new_text": "y" }),
        );
        assert_eq!(missing["result"]["isError"], true);

        let found = result_text(&call(&server, 7, "search", json!({ "query": "renamed" })));
        assert!(found.contains("src/extra.rs:1:"), "{found}");
        let none = result_text(&call(&server, 8, "search", json!({ "query": "qqqq" })));
        assert!(none.contains("no matches"), "{none}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn server_refuses_path_traversal_and_absolute() {
        let dir = temp_project("jail");
        let server = McpProjectServer::new(&dir).unwrap();
        for path in ["../outside.txt", "src/../../outside.txt", "/etc/passwd", ""] {
            let reply = call(&server, 1, "read_file", json!({ "path": path }));
            assert_eq!(
                reply["result"]["isError"], true,
                "path {path:?} must refuse"
            );
            let reply = call(
                &server,
                2,
                "write_file",
                json!({ "path": path, "content": "pwned" }),
            );
            assert_eq!(
                reply["result"]["isError"], true,
                "write {path:?} must refuse"
            );
        }
        assert!(!dir.parent().unwrap().join("outside.txt").exists());
        // A `..` that stays inside is fine.
        let ok = call(
            &server,
            3,
            "read_file",
            json!({ "path": "src/../Cargo.toml" }),
        );
        assert_eq!(ok["result"]["isError"], false);
        // Symlink escape is refused too.
        #[cfg(unix)]
        {
            let outside = dir
                .parent()
                .unwrap()
                .join(format!("mcp-outside-{}.txt", std::process::id()));
            std::fs::write(&outside, "secret").unwrap();
            std::os::unix::fs::symlink(&outside, dir.join("src/link.txt")).unwrap();
            let reply = call(&server, 4, "read_file", json!({ "path": "src/link.txt" }));
            assert_eq!(
                reply["result"]["isError"], true,
                "symlink escape must refuse"
            );
            let _ = std::fs::remove_file(&outside);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn server_diagnostics_without_cargo_project_is_plain() {
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target");
        let dir = base.join(format!("mcp-test-nocargo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let server = McpProjectServer::new(&dir).unwrap();
        let reply = call(&server, 1, "diagnostics", json!({}));
        // cargo check fails there; the failure is reported,
        // never dressed up as "clean".
        assert_eq!(reply["result"]["isError"], true, "{reply}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Fake MCP server on a Unix socket pair: handshake, one
    /// echo tool, one failing tool; optionally dies on call.
    #[cfg(unix)]
    fn fake_server(die_on_call: bool) -> McpClient {
        use std::os::unix::net::UnixStream;
        let (client_end, server_end) = UnixStream::pair().unwrap();
        std::thread::spawn(move || {
            let mut writer = server_end.try_clone().unwrap();
            let reader = BufReader::new(server_end);
            for line in reader.lines() {
                let Ok(line) = line else { break };
                let Ok(msg) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                let Some(method) = msg.get("method").and_then(|m| m.as_str()) else {
                    continue;
                };
                let id = msg.get("id").cloned().unwrap_or(Value::Null);
                let reply = match method {
                    "initialize" => Some(json!({
                        "jsonrpc": "2.0", "id": id,
                        "result": {
                            "protocolVersion": MCP_PROTOCOL_VERSION,
                            "capabilities": { "tools": {} },
                            "serverInfo": { "name": "fake", "version": "1" },
                        },
                    })),
                    "tools/list" => Some(json!({
                        "jsonrpc": "2.0", "id": id,
                        "result": { "tools": [
                            { "name": "echo", "description": "Echo text back",
                              "inputSchema": { "type": "object",
                                  "properties": { "text": { "type": "string" } },
                                  "required": ["text"] } },
                            { "name": "boom", "description": "Always errors",
                              "inputSchema": { "type": "object", "properties": {} } },
                        ] },
                    })),
                    "tools/call" => {
                        if die_on_call {
                            return; // Socket closes: client sees EOF.
                        }
                        let name = msg["params"]["name"].as_str().unwrap_or("");
                        if name == "echo" {
                            let text = msg["params"]["arguments"]["text"].as_str().unwrap_or("");
                            Some(json!({
                                "jsonrpc": "2.0", "id": id,
                                "result": { "content": [
                                    { "type": "text", "text": format!("echo: {text}") }
                                ], "isError": false },
                            }))
                        } else {
                            Some(json!({
                                "jsonrpc": "2.0", "id": id,
                                "result": { "content": [
                                    { "type": "text", "text": "it broke" }
                                ], "isError": true },
                            }))
                        }
                    }
                    _ => None,
                };
                if let Some(reply) = reply {
                    if writeln!(writer, "{reply}").is_err() {
                        break;
                    }
                    let _ = writer.flush();
                }
            }
        });
        let reader = client_end.try_clone().unwrap();
        McpClient::from_streams("fake", Box::new(reader), Box::new(client_end))
            .expect("fake handshake")
    }

    #[cfg(unix)]
    #[test]
    fn client_handshake_list_and_call_against_fake_server() {
        let mut client = fake_server(false);
        assert_eq!(client.server_name, "fake");
        assert_eq!(client.tools.len(), 2);
        assert_eq!(client.tools[0].name, "echo");
        let ok = client
            .call_tool("echo", json!({ "text": "hello" }))
            .unwrap();
        assert_eq!(ok.text, "echo: hello");
        assert!(!ok.is_error);
        let err = client.call_tool("boom", json!({})).unwrap();
        assert!(err.is_error);
        assert_eq!(err.text, "it broke");
    }

    #[cfg(unix)]
    #[test]
    fn client_reports_server_death_plainly() {
        let mut client = fake_server(true);
        let err = client
            .call_tool("echo", json!({ "text": "hi" }))
            .expect_err("dead server must error, not hang");
        assert!(err.contains("exited"), "{err}");
    }

    #[test]
    fn parse_call_result_shapes() {
        let text = parse_call_result(&json!({
            "content": [
                { "type": "text", "text": "one" },
                { "type": "image", "data": "…" },
                { "type": "text", "text": "two" },
            ],
            "isError": false,
        }));
        assert_eq!(text.text, "one\n[image content omitted]\ntwo");
        let structured = parse_call_result(&json!({
            "content": [],
            "structuredContent": { "answer": 42 },
        }));
        assert!(structured.text.contains("42"));
    }
}

/// Live end-to-end proofs against the built `rustide` binary
/// in `--mcp` server mode. Ignored by default: build first
/// (`cargo build -p rustide`), then
/// `cargo test -p rustide-core live_mcp -- --ignored`.
/// `RUSTIDE_BIN` overrides the binary path.
#[cfg(test)]
mod live_tests {
    use super::*;

    fn rustide_binary() -> PathBuf {
        if let Ok(path) = std::env::var("RUSTIDE_BIN") {
            return PathBuf::from(path);
        }
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/debug/rustide")
    }

    fn live_project(tag: &str) -> PathBuf {
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target");
        let dir = base.join(format!("mcp-live-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname = \"mcp-live-probe\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("src/main.rs"),
            "fn main() { println!(\"live\"); }\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn probe() { assert_eq!(2 + 2, 4); }\n}\n",
        )
        .unwrap();
        dir
    }

    #[test]
    #[ignore = "needs the built rustide binary: cargo build -p rustide first"]
    fn live_mcp_server_binary_round_trip() {
        let binary = rustide_binary();
        assert!(
            binary.exists(),
            "{} missing — run `cargo build -p rustide` first",
            binary.display()
        );
        let dir = live_project("server");
        let mut child = Command::new(&binary)
            .arg("--mcp")
            .arg(&dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn rustide --mcp");
        let mut stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, rx) = channel::<String>();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let mut send = |value: Value| {
            writeln!(stdin, "{value}").unwrap();
            stdin.flush().unwrap();
        };
        let recv = |id: u64| -> Value {
            loop {
                let line = rx
                    .recv_timeout(Duration::from_secs(120))
                    .expect("server reply within timeout");
                let msg: Value = serde_json::from_str(&line).expect("JSON reply");
                if msg.get("id").and_then(|v| v.as_u64()) == Some(id) {
                    return msg;
                }
            }
        };

        send(json!({
            "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": { "protocolVersion": MCP_PROTOCOL_VERSION, "capabilities": {},
                        "clientInfo": { "name": "live-test", "version": "0" } },
        }));
        let init = recv(1);
        assert_eq!(init["result"]["serverInfo"]["name"], "rustide");
        send(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));

        send(json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }));
        let listed = recv(2);
        assert_eq!(listed["result"]["tools"].as_array().unwrap().len(), 8);

        let mut call = |id: u64, name: &str, args: Value| -> Value {
            send(json!({
                "jsonrpc": "2.0", "id": id, "method": "tools/call",
                "params": { "name": name, "arguments": args },
            }));
            recv(id)
        };
        let read = call(3, "read_file", json!({ "path": "src/main.rs" }));
        assert!(read["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("live"));
        let escape = call(4, "read_file", json!({ "path": "../Cargo.toml" }));
        assert_eq!(escape["result"]["isError"], true);
        let wrote = call(
            5,
            "write_file",
            json!({ "path": "notes.txt", "content": "from mcp\n" }),
        );
        assert_eq!(wrote["result"]["isError"], false);
        assert_eq!(
            std::fs::read_to_string(dir.join("notes.txt")).unwrap(),
            "from mcp\n"
        );
        let diag = call(6, "diagnostics", json!({}));
        assert_eq!(diag["result"]["isError"], false, "{diag}");
        let build = call(7, "build", json!({}));
        assert!(
            build["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("exit code 0"),
            "{build}"
        );
        let tests = call(8, "run_tests", json!({}));
        assert!(
            tests["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("exit code 0"),
            "{tests}"
        );

        drop(stdin);
        let status = child.wait().expect("server exits on EOF");
        assert!(status.success(), "server exit status {status}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore = "needs the built rustide binary: cargo build -p rustide first"]
    fn live_mcp_client_connects_to_rustide_server() {
        let binary = rustide_binary();
        assert!(
            binary.exists(),
            "{} missing — run `cargo build -p rustide` first",
            binary.display()
        );
        let dir = live_project("client");
        let config = McpServerConfig {
            name: "rustide-self".to_string(),
            command: binary.to_string_lossy().into_owned(),
            args: vec!["--mcp".to_string(), dir.to_string_lossy().into_owned()],
        };
        let mut client = McpClient::connect(&config).expect("connect to rustide --mcp");
        assert_eq!(client.server_name, "rustide");
        assert_eq!(client.tools.len(), 8);
        let listed = client.call_tool("list_files", json!({})).unwrap();
        assert!(!listed.is_error);
        assert!(listed.text.contains("src/main.rs"), "{}", listed.text);
        let escape = client
            .call_tool(
                "write_file",
                json!({ "path": "../evil.txt", "content": "x" }),
            )
            .unwrap();
        assert!(escape.is_error, "traversal write must be refused");
        client.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
