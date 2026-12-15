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
//! `textDocument/completion` is wired in too (autocomplete
//! round): the IDE sends a completion request when the user
//! types `.` or `::` in the code editor, and the background
//! reader routes the response (ids from
//! [`COMPLETION_ID_BASE`]) back as an [`LspEvent::Completion`]
//! for the completion panel. The trigger / filtering /
//! insertion helpers live here as pure functions so they are
//! unit-tested without a live server.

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
    Completion {
        /// Request id from [`COMPLETION_ID_BASE`] space, so the
        /// IDE can match the reply to the keystroke that asked
        /// for it and ignore stale replies.
        id: u64,
        items: Vec<CompletionItem>,
    },
    /// A response to an editor request (Tier 2 Stage 8:
    /// definition / hover / rename / formatting, ids from
    /// [`EDITOR_ID_BASE`] space). The raw `result` (or the
    /// JSON-RPC `error` message) is carried through; the app
    /// matches the id to what it asked and parses with the
    /// `parse_*_result` helpers below. An error is an event,
    /// never a silent drop — the user asked for something and
    /// gets told why it failed.
    Response {
        id: u64,
        result: Option<Value>,
        error: Option<String>,
    },
    Exited(Option<i32>),
}

/// Request ids for `textDocument/completion` start here.
/// `initialize` uses id 1; completion ids live in their own
/// range so the background reader can tell a completion
/// *response* apart from the initialize response and from
/// server-to-client requests (which carry a `method`).
pub const COMPLETION_ID_BASE: u64 = 1000;

/// Request ids for editor requests (definition / hover /
/// rename / formatting) start here. Completion ids wrap
/// inside `[COMPLETION_ID_BASE, EDITOR_ID_BASE)` so the two
/// spaces can never collide however long the session runs.
pub const EDITOR_ID_BASE: u64 = 2000;

/// One completion item, resolved to the text to insert.
/// `insert_text` is chosen at parse time: `textEdit.newText`
/// first, then `insertText`, then the bare `label`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionItem {
    pub label: String,
    /// LSP `CompletionItemKind` (1 = Text, 2 = Method, 3 =
    /// Function, 5 = Field, 6 = Variable, ...). `None` when
    /// the server omits it.
    pub kind: Option<u8>,
    pub detail: Option<String>,
    pub insert_text: String,
}

/// Display name for an LSP `CompletionItemKind` number.
/// Unknown kinds (including 0 / absent) read as "Item".
pub fn completion_kind_label(kind: u8) -> &'static str {
    match kind {
        1 => "Text",
        2 => "Method",
        3 => "Function",
        4 => "Constructor",
        5 => "Field",
        6 => "Variable",
        7 => "Class",
        8 => "Interface",
        9 => "Module",
        10 => "Property",
        11 => "Unit",
        12 => "Value",
        13 => "Enum",
        14 => "Keyword",
        15 => "Snippet",
        16 => "Color",
        17 => "File",
        18 => "Reference",
        19 => "Folder",
        20 => "Enum Member",
        21 => "Constant",
        22 => "Struct",
        23 => "Event",
        24 => "Operator",
        25 => "Type Parameter",
        _ => "Item",
    }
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
/// `workspaceFolders` entry. Capabilities cover what this
/// client actually uses: synchronization, diagnostics,
/// completion, and (Tier 2 Stage 8) definition, hover,
/// rename and formatting. Rename advertises no
/// `prepareSupport` — the IDE asks for the edit directly and
/// shows the server's refusal when the symbol cannot be
/// renamed. `workspaceEdit.documentChanges` is on so rename
/// may answer with versioned document edits; resource
/// operations (create/rename/delete file) are NOT advertised
/// and are refused visibly if a server sends them anyway.
pub fn initialize_params(root: &Path) -> Value {
    let uri = file_uri(root);
    json!({
        "processId": null,
        "rootUri": uri,
        "capabilities": {
            "workspace": {
                "applyEdit": false,
                "workspaceEdit": { "documentChanges": true },
            },
            "textDocument": {
                "synchronization": { "didSave": true },
                "publishDiagnostics": { "relatedInformation": true },
                "completion": { "completionItem": { "snippetSupport": false } },
                "definition": { "linkSupport": true },
                "hover": { "contentFormat": ["markdown", "plaintext"] },
                "rename": { "prepareSupport": false },
                "formatting": { "dynamicRegistration": false },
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

/// `textDocument/completion` params for one cursor position.
/// `line` / `character` are 0-based, `character` in UTF-16
/// code units (see [`byte_col_to_utf16`]). `trigger_character`
/// is `Some(".")` / `Some("::")` when the request was caused
/// by typing that character (`triggerKind: 2`), `None` for an
/// explicitly invoked completion.
pub fn completion_params(
    uri: &str,
    line: usize,
    character: usize,
    trigger_character: Option<&str>,
) -> Value {
    let context = match trigger_character {
        Some(t) => json!({ "triggerKind": 2, "triggerCharacter": t }),
        None => json!({ "triggerKind": 1 }),
    };
    json!({
        "textDocument": { "uri": uri },
        "position": { "line": line, "character": character },
        "context": context,
    })
}

// ---------------------------------------------------------------------
// Editor requests (Tier 2 Stage 8): definition / hover /
// rename / formatting. Params builders + result parsers, all
// pure and unit-tested without a live server.
// ---------------------------------------------------------------------

/// `textDocument/definition` and `textDocument/hover` params
/// (same TextDocumentPositionParams shape). `line` /
/// `character` are 0-based, `character` in UTF-16 units.
pub fn position_params(uri: &str, line: usize, character: usize) -> Value {
    json!({
        "textDocument": { "uri": uri },
        "position": { "line": line, "character": character },
    })
}

/// `textDocument/rename` params.
pub fn rename_params(uri: &str, line: usize, character: usize, new_name: &str) -> Value {
    json!({
        "textDocument": { "uri": uri },
        "position": { "line": line, "character": character },
        "newName": new_name,
    })
}

/// `textDocument/formatting` params. Spaces, the IDE's tab
/// width — rustfmt reads the project's own config for the
/// rest when rust-analyzer shells out to it.
pub fn formatting_params(uri: &str, tab_size: u16) -> Value {
    json!({
        "textDocument": { "uri": uri },
        "options": { "tabSize": tab_size, "insertSpaces": true },
    })
}

/// One definition target. Line/column are 1-based; `character`
/// keeps the raw 0-based UTF-16 column so the caller can
/// convert against the target line's actual text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LspLocation {
    pub path: PathBuf,
    pub line: usize,
    pub character: usize,
}

fn parse_position(pos: &Value) -> Option<(usize, usize)> {
    let line = pos.get("line")?.as_u64()? as usize;
    let character = pos.get("character")?.as_u64()? as usize;
    Some((line, character))
}

fn parse_location(value: &Value) -> Option<LspLocation> {
    // Location { uri, range } or LocationLink { targetUri,
    // targetRange, targetSelectionRange } — the selection
    // range is the name itself, preferred when present.
    if let Some(uri) = value.get("uri").and_then(|u| u.as_str()) {
        let (line, character) = parse_position(value.get("range")?.get("start")?)?;
        return Some(LspLocation {
            path: uri_to_path(uri)?,
            line: line + 1,
            character,
        });
    }
    let uri = value.get("targetUri")?.as_str()?;
    let range = value
        .get("targetSelectionRange")
        .or_else(|| value.get("targetRange"))?;
    let (line, character) = parse_position(range.get("start")?)?;
    Some(LspLocation {
        path: uri_to_path(uri)?,
        line: line + 1,
        character,
    })
}

/// Parse a `textDocument/definition` result: a single
/// Location, an array of Location / LocationLink, or null
/// (no definition — an honest empty list, not an error).
pub fn parse_definition_result(result: &Value) -> Vec<LspLocation> {
    if let Some(items) = result.as_array() {
        return items.iter().filter_map(parse_location).collect();
    }
    parse_location(result).into_iter().collect()
}

/// Parse a `textDocument/hover` result into display text.
/// Handles MarkupContent (`{kind, value}`), a bare
/// MarkedString, `{language, value}` marked strings, and an
/// array of them (joined with blank lines). Null / empty
/// contents yield `None` — the caller says "no hover info"
/// out loud rather than showing an empty popup.
pub fn parse_hover_result(result: &Value) -> Option<String> {
    fn marked(value: &Value) -> Option<String> {
        if let Some(s) = value.as_str() {
            return Some(s.to_string());
        }
        value
            .get("value")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
    }
    let contents = result.get("contents")?;
    let text = if let Some(items) = contents.as_array() {
        items
            .iter()
            .filter_map(marked)
            .collect::<Vec<_>>()
            .join("\n\n")
    } else {
        marked(contents)?
    };
    let text = text.trim().to_string();
    (!text.is_empty()).then_some(text)
}

/// One LSP TextEdit: replace the 0-based UTF-16 range with
/// `new_text`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextEdit {
    pub start_line: usize,
    pub start_character: usize,
    pub end_line: usize,
    pub end_character: usize,
    pub new_text: String,
}

fn parse_text_edit(value: &Value) -> Option<TextEdit> {
    let range = value.get("range")?;
    let (start_line, start_character) = parse_position(range.get("start")?)?;
    let (end_line, end_character) = parse_position(range.get("end")?)?;
    let new_text = value.get("newText")?.as_str()?.to_string();
    Some(TextEdit {
        start_line,
        start_character,
        end_line,
        end_character,
        new_text,
    })
}

/// Parse a `textDocument/formatting` result: `TextEdit[]` or
/// null (already formatted / nothing to do).
pub fn parse_formatting_result(result: &Value) -> Vec<TextEdit> {
    result
        .as_array()
        .map(|items| items.iter().filter_map(parse_text_edit).collect())
        .unwrap_or_default()
}

/// All edits for one file in a WorkspaceEdit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEdits {
    pub path: PathBuf,
    pub edits: Vec<TextEdit>,
}

/// A parsed WorkspaceEdit (rename result). `unsupported`
/// counts resource operations (create/rename/delete file) —
/// this client does not advertise them, so a nonzero count
/// means the caller must refuse the whole edit visibly
/// rather than apply half a rename.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkspaceEdit {
    pub files: Vec<FileEdits>,
    pub unsupported: usize,
}

/// Parse a `textDocument/rename` result: a WorkspaceEdit in
/// either shape — `changes: { uri: TextEdit[] }` or
/// `documentChanges: [TextDocumentEdit | resource-op, …]`.
/// Null yields an empty edit (the server found nothing to
/// rename); the caller reports that instead of doing nothing
/// silently.
pub fn parse_workspace_edit(result: &Value) -> WorkspaceEdit {
    let mut out = WorkspaceEdit::default();
    if let Some(changes) = result.get("changes").and_then(|c| c.as_object()) {
        // Sort by URI so application order is deterministic.
        let mut uris: Vec<&String> = changes.keys().collect();
        uris.sort();
        for uri in uris {
            if let Some(path) = uri_to_path(uri) {
                let edits = changes[uri]
                    .as_array()
                    .map(|items| items.iter().filter_map(parse_text_edit).collect())
                    .unwrap_or_default();
                out.files.push(FileEdits { path, edits });
            } else {
                out.unsupported += 1;
            }
        }
    }
    if let Some(doc_changes) = result.get("documentChanges").and_then(|d| d.as_array()) {
        for change in doc_changes {
            match change.get("textDocument").and_then(|t| t.get("uri")) {
                Some(uri) => match uri.as_str().and_then(uri_to_path) {
                    Some(path) => {
                        let edits = change
                            .get("edits")
                            .and_then(|e| e.as_array())
                            .map(|items| items.iter().filter_map(parse_text_edit).collect())
                            .unwrap_or_default();
                        out.files.push(FileEdits { path, edits });
                    }
                    None => out.unsupported += 1,
                },
                // No textDocument: a CreateFile / RenameFile /
                // DeleteFile resource operation.
                None => out.unsupported += 1,
            }
        }
    }
    out
}

/// UTF-16 column -> byte column within one line (the inverse
/// of [`byte_col_to_utf16`]). Clamped to the line; a column
/// landing inside a surrogate pair rounds down to the char
/// start, never panics.
pub fn utf16_col_to_byte(line: &str, utf16_col: usize) -> usize {
    let mut units = 0usize;
    for (byte, ch) in line.char_indices() {
        if units >= utf16_col {
            return byte;
        }
        units += ch.len_utf16();
        if units > utf16_col {
            return byte;
        }
    }
    line.len()
}

/// Byte offset of a 0-based (line, UTF-16 character) position
/// in `text`, or `None` when the line is past the end.
fn position_to_byte(text: &str, line: usize, character: usize) -> Option<usize> {
    let mut offset = 0usize;
    for (idx, l) in text.split_inclusive('\n').enumerate() {
        if idx == line {
            let content = l.strip_suffix('\n').unwrap_or(l);
            let content = content.strip_suffix('\r').unwrap_or(content);
            return Some(offset + utf16_col_to_byte(content, character));
        }
        offset += l.len();
    }
    // Position on the empty last line of a text ending in \n.
    if line == text.matches('\n').count() && character == 0 {
        return Some(text.len());
    }
    None
}

/// Apply LSP text edits to `text`. Edits may arrive in any
/// order; they are applied back-to-front so earlier offsets
/// stay valid. Overlapping edits or a position past the end
/// of the text are an `Err` naming the problem — the caller
/// refuses the whole edit rather than applying a corrupt
/// half. (That is also the stale-edit guard: if the buffer
/// changed under the server, positions that no longer fit
/// fail here instead of splicing into the wrong place.)
pub fn apply_text_edits(text: &str, edits: &[TextEdit]) -> Result<String, String> {
    let mut spans: Vec<(usize, usize, &str)> = Vec::with_capacity(edits.len());
    for edit in edits {
        let start =
            position_to_byte(text, edit.start_line, edit.start_character).ok_or_else(|| {
                format!(
                    "edit starts past the end of the file (line {})",
                    edit.start_line + 1
                )
            })?;
        let end = position_to_byte(text, edit.end_line, edit.end_character).ok_or_else(|| {
            format!(
                "edit ends past the end of the file (line {})",
                edit.end_line + 1
            )
        })?;
        if end < start {
            return Err("edit range ends before it starts".to_string());
        }
        spans.push((start, end, edit.new_text.as_str()));
    }
    spans.sort_by_key(|(start, end, _)| (*start, *end));
    for pair in spans.windows(2) {
        if pair[1].0 < pair[0].1 {
            return Err("edits overlap each other".to_string());
        }
    }
    let mut out = text.to_string();
    for (start, end, new_text) in spans.iter().rev() {
        out.replace_range(*start..*end, new_text);
    }
    Ok(out)
}

/// Parse one `CompletionItem` object. Items without a string
/// `label` are skipped by the caller (they are unusable).
fn parse_completion_item(item: &Value) -> Option<CompletionItem> {
    let label = item.get("label")?.as_str()?.to_string();
    let kind = item.get("kind").and_then(|k| k.as_u64()).map(|k| k as u8);
    let detail = item
        .get("detail")
        .and_then(|d| d.as_str())
        .map(|d| d.to_string());
    // Prefer the server's exact replacement text, then its
    // explicit insert text, then the label itself.
    let insert_text = item
        .get("textEdit")
        .and_then(|t| t.get("newText"))
        .and_then(|t| t.as_str())
        .map(|t| t.to_string())
        .or_else(|| {
            item.get("insertText")
                .and_then(|t| t.as_str())
                .map(|t| t.to_string())
        })
        .unwrap_or_else(|| label.clone());
    Some(CompletionItem {
        label,
        kind,
        detail,
        insert_text,
    })
}

/// Parse a `textDocument/completion` *result* value into items.
/// Accepts all three shapes a server may send: a bare array
/// (`CompletionItem[]`), an object (`{ items: [...],
/// isIncomplete: ... }`), and `null` (no completions). Unknown
/// shapes yield an empty list, never a panic.
pub fn parse_completion_result(result: &Value) -> Vec<CompletionItem> {
    if let Some(items) = result.as_array() {
        return items.iter().filter_map(parse_completion_item).collect();
    }
    if let Some(items) = result.get("items").and_then(|i| i.as_array()) {
        return items.iter().filter_map(parse_completion_item).collect();
    }
    Vec::new()
}

/// The editor cursor column is a *byte* index into the line
/// (cosmic-text `Cursor.index`: "first-byte-index of glyph at
/// cursor"), but LSP positions count UTF-16 code units. Convert
/// `byte_col` (clamped to a char boundary, and to the line
/// length) into the UTF-16 count of the line text before it.
/// Pure ASCII text is unchanged by the conversion.
pub fn byte_col_to_utf16(line: &str, byte_col: usize) -> usize {
    let byte_col = byte_col.min(line.len());
    // Walk whole chars so a mid-char byte offset (which the
    // editor never produces, but a caller might) still yields
    // a defined answer instead of a panic.
    let mut end = byte_col;
    while end > 0 && !line.is_char_boundary(end) {
        end -= 1;
    }
    line[..end].encode_utf16().count()
}

/// What, if anything, should trigger a completion request for
/// the text immediately before the cursor? `Some(".")` when
/// the line ends with `.`, `Some("::")` when it ends with
/// `::`, `None` otherwise — including a single `:` (the first
/// colon of a path separator is not a trigger).
pub fn completion_trigger(line_before_cursor: &str) -> Option<&'static str> {
    if line_before_cursor.ends_with("::") {
        Some("::")
    } else if line_before_cursor.ends_with('.') {
        Some(".")
    } else {
        None
    }
}

/// The identifier fragment immediately before the cursor
/// (`"self.ui.user"` -> `"user"`, `"self.ui."` -> `""`).
/// Used to delete the typed prefix when accepting an item,
/// and to filter the list as the user keeps typing.
pub fn partial_word(line_before_cursor: &str) -> &str {
    let bytes = line_before_cursor.as_bytes();
    let mut start = bytes.len();
    while start > 0 {
        let c = bytes[start - 1] as char;
        if c.is_ascii_alphanumeric() || c == '_' {
            start -= 1;
        } else {
            break;
        }
    }
    &line_before_cursor[start..]
}

/// Client-side filter of a completion list by the partial word
/// the user has typed (`"us"` keeps `"username"` and `"use"`,
/// drops `"len"`). Case-sensitive prefix match, in server
/// order — the server already ranked the items.
pub fn filter_completions<'a>(
    items: &'a [CompletionItem],
    prefix: &str,
) -> Vec<&'a CompletionItem> {
    if prefix.is_empty() {
        return items.iter().collect();
    }
    items
        .iter()
        .filter(|i| i.label.starts_with(prefix))
        .collect()
}

/// What one incoming server message is, classified purely so
/// the background reader can route it (and so the routing is
/// unit-testable without a live server).
#[derive(Debug, Clone)]
pub enum Incoming {
    /// `textDocument/publishDiagnostics` notification.
    Diagnostics(Vec<LspDiagnostic>),
    /// A response to one of our `textDocument/completion`
    /// requests (id in [`COMPLETION_ID_BASE`] space).
    CompletionResponse { id: u64, items: Vec<CompletionItem> },
    /// A response to an editor request (id in
    /// [`EDITOR_ID_BASE`] space): definition / hover / rename
    /// / formatting, result or error carried through raw.
    EditorResponse {
        id: u64,
        result: Option<Value>,
        error: Option<String>,
    },
    /// A server-to-client request (has `method` + `id`): the
    /// reader answers it with a null result.
    ServerRequest { id: Value },
    /// Anything else (the `initialize` response, a
    /// notification we do not handle, garbage): ignore.
    Ignored,
}

/// Classify one decoded JSON-RPC body from the server.
pub fn classify_incoming(value: &Value) -> Incoming {
    let method = value.get("method").and_then(|m| m.as_str()).unwrap_or("");
    if method == "textDocument/publishDiagnostics" {
        let diags = value
            .get("params")
            .map(parse_publish_diagnostics)
            .unwrap_or_default();
        return Incoming::Diagnostics(diags);
    }
    if !method.is_empty() {
        if let Some(id) = value.get("id") {
            return Incoming::ServerRequest { id: id.clone() };
        }
        return Incoming::Ignored;
    }
    // No method: a response to one of our requests.
    if let Some(id) = value.get("id").and_then(|i| i.as_u64()) {
        if id >= EDITOR_ID_BASE {
            let error = value.get("error").map(|e| {
                e.get("message")
                    .and_then(|m| m.as_str())
                    .unwrap_or("rust-analyzer returned an error with no message")
                    .to_string()
            });
            return Incoming::EditorResponse {
                id,
                result: value.get("result").cloned(),
                error,
            };
        }
        if id >= COMPLETION_ID_BASE {
            let items = value
                .get("result")
                .map(parse_completion_result)
                .unwrap_or_default();
            return Incoming::CompletionResponse { id, items };
        }
    }
    Incoming::Ignored
}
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

/// Does this `rust-analyzer` candidate actually run?
/// `--version` must exit successfully (a rustup proxy shim
/// without the component exits 1 with "Unknown binary").
pub fn rust_analyzer_works(bin: &Path) -> bool {
    std::process::Command::new(bin)
        .arg("--version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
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
    // A rustup proxy shim named `rust-analyzer` exists even
    // when the component is not installed; spawning it
    // "succeeds" and the child exits at once, which used to
    // surface as a bare "exited (code 1)". Probe --version
    // first so the failure names the actual fix.
    if !rust_analyzer_works(&bin) {
        return Err(format!(
            "{} does not run (rustup shim without the component?) — \
             install it with `rustup component add rust-analyzer`",
            bin.display()
        ));
    }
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

    // Reader: parses frames and routes them with
    // [`classify_incoming`]. Diagnostics become events,
    // completion responses become events (matched to the
    // keystroke that asked for them by id), and server-to-
    // client requests we do not implement are answered with a
    // null result (e.g. `client/registerCapability` and
    // `window/workDoneProgress/create`) instead of leaving
    // the server waiting on a reply that never comes.
    // Responses are never answered — the old code replied
    // null to every message carrying an `id`, which would
    // have answered our own completion responses.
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
                        match classify_incoming(&value) {
                            Incoming::Diagnostics(diags) => {
                                for diag in diags {
                                    if ev_reader.send(LspEvent::Diagnostic(diag)).is_err() {
                                        return;
                                    }
                                }
                            }
                            Incoming::CompletionResponse { id, items } => {
                                if ev_reader.send(LspEvent::Completion { id, items }).is_err() {
                                    return;
                                }
                            }
                            Incoming::EditorResponse { id, result, error } => {
                                if ev_reader
                                    .send(LspEvent::Response { id, result, error })
                                    .is_err()
                                {
                                    return;
                                }
                            }
                            Incoming::ServerRequest { id } => {
                                let reply = json!({
                                    "jsonrpc": "2.0",
                                    "id": id,
                                    "result": null,
                                })
                                .to_string();
                                let _ = out_for_replies.try_send(reply);
                            }
                            Incoming::Ignored => {}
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

    // --- Autocomplete round: completion request/response ---

    #[test]
    fn completion_params_shape() {
        let v = completion_params("file:///p/src/main.rs", 4, 9, Some("."));
        assert_eq!(v["textDocument"]["uri"], "file:///p/src/main.rs");
        assert_eq!(v["position"]["line"], 4);
        assert_eq!(v["position"]["character"], 9);
        assert_eq!(v["context"]["triggerKind"], 2);
        assert_eq!(v["context"]["triggerCharacter"], ".");
        // No trigger character: invoked completion, kind 1.
        let v2 = completion_params("file:///p/src/main.rs", 0, 0, None);
        assert_eq!(v2["context"]["triggerKind"], 1);
        assert!(v2["context"].get("triggerCharacter").is_none());
    }

    #[test]
    fn parse_completion_result_accepts_all_shapes() {
        // Bare array.
        let arr = json!([
            { "label": "username", "kind": 5, "detail": "String" },
            { "label": "len", "kind": 2, "insertText": "len()" },
        ]);
        let items = parse_completion_result(&arr);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].label, "username");
        assert_eq!(items[0].kind, Some(5));
        assert_eq!(items[0].detail.as_deref(), Some("String"));
        assert_eq!(items[0].insert_text, "username");
        assert_eq!(items[1].insert_text, "len()");
        // Object shape with textEdit preferred over insertText.
        let obj = json!({
            "isIncomplete": false,
            "items": [
                { "label": "foo", "kind": 3,
                  "textEdit": { "newText": "foo($0)", "range": {} },
                  "insertText": "foo" },
                { "detail": "no label at all" },
            ],
        });
        let items = parse_completion_result(&obj);
        assert_eq!(items.len(), 1, "label-less items are skipped");
        assert_eq!(items[0].insert_text, "foo($0)");
        // Null and garbage: empty, never a panic.
        assert!(parse_completion_result(&Value::Null).is_empty());
        assert!(parse_completion_result(&json!({"nope": true})).is_empty());
        assert!(parse_completion_result(&json!("garbage")).is_empty());
    }

    #[test]
    fn completion_kind_labels() {
        assert_eq!(completion_kind_label(2), "Method");
        assert_eq!(completion_kind_label(3), "Function");
        assert_eq!(completion_kind_label(5), "Field");
        assert_eq!(completion_kind_label(6), "Variable");
        assert_eq!(completion_kind_label(25), "Type Parameter");
        assert_eq!(completion_kind_label(0), "Item");
        assert_eq!(completion_kind_label(99), "Item");
    }

    #[test]
    fn trigger_detection_fires_only_on_dot_and_double_colon() {
        assert_eq!(completion_trigger("self.ui."), Some("."));
        assert_eq!(completion_trigger("foo::"), Some("::"));
        assert_eq!(completion_trigger("a::b::"), Some("::"));
        assert_eq!(
            completion_trigger("foo:"),
            None,
            "one colon is not a trigger"
        );
        assert_eq!(completion_trigger("self.ui"), None);
        assert_eq!(completion_trigger(""), None);
        assert_eq!(completion_trigger("let x = 1.;"), None, "dot must be last");
    }

    #[test]
    fn partial_word_and_filtering() {
        assert_eq!(partial_word("self.ui.user"), "user");
        assert_eq!(partial_word("self.ui."), "");
        assert_eq!(partial_word("foo::Bar"), "Bar");
        assert_eq!(partial_word("x + y"), "y");
        assert_eq!(partial_word(""), "");
        let items = vec![
            CompletionItem {
                label: "username".into(),
                kind: Some(5),
                detail: None,
                insert_text: "username".into(),
            },
            CompletionItem {
                label: "use".into(),
                kind: Some(14),
                detail: None,
                insert_text: "use".into(),
            },
            CompletionItem {
                label: "len".into(),
                kind: Some(2),
                detail: None,
                insert_text: "len".into(),
            },
        ];
        assert_eq!(filter_completions(&items, "").len(), 3);
        let kept: Vec<&str> = filter_completions(&items, "us")
            .iter()
            .map(|i| i.label.as_str())
            .collect();
        assert_eq!(kept, vec!["username", "use"]);
        assert!(filter_completions(&items, "zzz").is_empty());
    }

    #[test]
    fn byte_col_to_utf16_counts_code_units_not_bytes() {
        assert_eq!(byte_col_to_utf16("self.ui.", 8), 8);
        // 'é' is 2 bytes but 1 UTF-16 unit.
        let line = "héllo";
        assert_eq!(byte_col_to_utf16(line, 3), 2, "h + é = 2 units, 3 bytes");
        assert_eq!(byte_col_to_utf16(line, line.len()), 5);
        // Emoji is 4 bytes, 2 UTF-16 units (surrogate pair).
        let emoji = "a\u{1F600}b";
        assert_eq!(byte_col_to_utf16(emoji, 5), 3, "a + emoji = 3 units");
        // Clamped past the end, and mid-char offsets do not panic.
        assert_eq!(byte_col_to_utf16("ab", 99), 2);
        assert_eq!(
            byte_col_to_utf16(line, 2),
            1,
            "mid-é byte offset rounds down"
        );
    }

    #[test]
    fn classify_incoming_routes_completion_responses() {
        // A completion response: no method, id in completion range.
        let resp = json!({
            "jsonrpc": "2.0",
            "id": 1000,
            "result": [{ "label": "foo", "kind": 3 }],
        });
        match classify_incoming(&resp) {
            Incoming::CompletionResponse { id, items } => {
                assert_eq!(id, 1000);
                assert_eq!(items.len(), 1);
                assert_eq!(items[0].label, "foo");
            }
            other => panic!("expected CompletionResponse, got {other:?}"),
        }
        // The initialize response (id 1) is ignored, not answered.
        let init = json!({ "jsonrpc": "2.0", "id": 1, "result": { "capabilities": {} } });
        assert!(matches!(classify_incoming(&init), Incoming::Ignored));
        // A server-to-client request still gets routed for a null reply.
        let req = json!({ "jsonrpc": "2.0", "id": "abc", "method": "client/registerCapability", "params": {} });
        assert!(matches!(
            classify_incoming(&req),
            Incoming::ServerRequest { .. }
        ));
        // A completion response with a null result is an empty list.
        let null_resp = json!({ "jsonrpc": "2.0", "id": 1001, "result": null });
        match classify_incoming(&null_resp) {
            Incoming::CompletionResponse { items, .. } => assert!(items.is_empty()),
            other => panic!("expected CompletionResponse, got {other:?}"),
        }
    }

    #[test]
    fn editor_request_params_and_capabilities() {
        let caps = initialize_params(Path::new("/proj"));
        let td = &caps["capabilities"]["textDocument"];
        assert_eq!(td["definition"]["linkSupport"], true);
        assert_eq!(td["hover"]["contentFormat"][0], "markdown");
        assert_eq!(td["rename"]["prepareSupport"], false);
        assert!(td["formatting"].is_object());
        assert_eq!(
            caps["capabilities"]["workspace"]["workspaceEdit"]["documentChanges"],
            true
        );
        let pos = position_params("file:///proj/src/main.rs", 4, 9);
        assert_eq!(pos["position"], json!({ "line": 4, "character": 9 }));
        let ren = rename_params("file:///proj/src/main.rs", 4, 9, "start");
        assert_eq!(ren["newName"], "start");
        let fmt = formatting_params("file:///proj/src/main.rs", 4);
        assert_eq!(fmt["options"]["tabSize"], 4);
        assert_eq!(fmt["options"]["insertSpaces"], true);
    }

    #[test]
    fn parse_definition_shapes() {
        // Array of Location.
        let locs = parse_definition_result(&json!([{
            "uri": "file:///proj/src/lib.rs",
            "range": { "start": { "line": 9, "character": 7 },
                       "end": { "line": 9, "character": 11 } },
        }]));
        assert_eq!(
            locs,
            vec![LspLocation {
                path: PathBuf::from("/proj/src/lib.rs"),
                line: 10,
                character: 7,
            }]
        );
        // LocationLink prefers the selection range.
        let links = parse_definition_result(&json!([{
            "targetUri": "file:///proj/src/lib.rs",
            "targetRange": { "start": { "line": 9, "character": 0 },
                             "end": { "line": 12, "character": 1 } },
            "targetSelectionRange": { "start": { "line": 9, "character": 7 },
                                      "end": { "line": 9, "character": 11 } },
        }]));
        assert_eq!(links[0].character, 7);
        // Single Location object, and null.
        let one = parse_definition_result(&json!({
            "uri": "file:///proj/src/main.rs",
            "range": { "start": { "line": 0, "character": 3 },
                       "end": { "line": 0, "character": 7 } },
        }));
        assert_eq!(one.len(), 1);
        assert!(parse_definition_result(&Value::Null).is_empty());
    }

    #[test]
    fn parse_hover_shapes() {
        let md = json!({ "contents": { "kind": "markdown",
                                        "value": "```rust\nfn main()\n```" } });
        assert_eq!(
            parse_hover_result(&md).as_deref(),
            Some("```rust\nfn main()\n```")
        );
        let marked = json!({ "contents": [{ "language": "rust", "value": "fn x()" },
                                           "docs here"] });
        assert_eq!(
            parse_hover_result(&marked).as_deref(),
            Some("fn x()\n\ndocs here")
        );
        assert_eq!(parse_hover_result(&Value::Null), None);
        assert_eq!(
            parse_hover_result(&json!({ "contents": { "kind": "markdown", "value": "  " } })),
            None
        );
    }

    #[test]
    fn parse_and_apply_workspace_edit() {
        // changes shape.
        let edit = parse_workspace_edit(&json!({
            "changes": {
                "file:///proj/src/main.rs": [{
                    "range": { "start": { "line": 0, "character": 3 },
                               "end": { "line": 0, "character": 7 } },
                    "newText": "start",
                }],
                "file:///proj/src/lib.rs": [{
                    "range": { "start": { "line": 1, "character": 4 },
                               "end": { "line": 1, "character": 8 } },
                    "newText": "start",
                }],
            },
        }));
        assert_eq!(edit.unsupported, 0);
        assert_eq!(edit.files.len(), 2);
        // Sorted by URI: lib.rs first.
        assert_eq!(edit.files[0].path, PathBuf::from("/proj/src/lib.rs"));
        let applied = apply_text_edits("fn main() {}\n", &edit.files[1].edits).unwrap();
        assert_eq!(applied, "fn start() {}\n");

        // documentChanges shape + a resource op counted.
        let edit = parse_workspace_edit(&json!({
            "documentChanges": [
                { "textDocument": { "uri": "file:///proj/src/main.rs", "version": 3 },
                  "edits": [{
                      "range": { "start": { "line": 0, "character": 3 },
                                 "end": { "line": 0, "character": 7 } },
                      "newText": "start",
                  }] },
                { "kind": "rename", "oldUri": "file:///proj/src/a.rs",
                  "newUri": "file:///proj/src/b.rs" },
            ],
        }));
        assert_eq!(edit.files.len(), 1);
        assert_eq!(edit.unsupported, 1);
        // Null = empty edit, not a panic.
        assert_eq!(parse_workspace_edit(&Value::Null), WorkspaceEdit::default());
    }

    #[test]
    fn apply_text_edits_order_overlap_and_bounds() {
        let text = "let main = main();\n";
        let mk = |sc: usize, ec: usize| TextEdit {
            start_line: 0,
            start_character: sc,
            end_line: 0,
            end_character: ec,
            new_text: "start".into(),
        };
        // Out-of-order edits apply back-to-front.
        let out = apply_text_edits(text, &[mk(11, 15), mk(4, 8)]).unwrap();
        assert_eq!(out, "let start = start();\n");
        // Overlapping edits refuse.
        assert!(apply_text_edits(text, &[mk(4, 10), mk(8, 12)]).is_err());
        // Past-the-end line refuses (stale edit guard).
        let stale = TextEdit {
            start_line: 40,
            ..mk(0, 1)
        };
        assert!(apply_text_edits(text, &[stale]).is_err());
        // Formatting result parse: null = no edits.
        assert!(parse_formatting_result(&Value::Null).is_empty());
        let edits = parse_formatting_result(&json!([{
            "range": { "start": { "line": 0, "character": 0 },
                       "end": { "line": 0, "character": 5 } },
            "newText": "fn a()",
        }]));
        assert_eq!(edits.len(), 1);
        // UTF-16 <-> byte columns round-trip past an emoji.
        let line = "a\u{1F600}b";
        assert_eq!(utf16_col_to_byte(line, 3), 5);
        assert_eq!(byte_col_to_utf16(line, 5), 3);
        assert_eq!(utf16_col_to_byte(line, 99), line.len());
    }

    #[test]
    fn classify_editor_responses_and_errors() {
        let resp = json!({ "jsonrpc": "2.0", "id": 2000, "result": null });
        match classify_incoming(&resp) {
            Incoming::EditorResponse { id, result, error } => {
                assert_eq!(id, 2000);
                assert_eq!(result, Some(Value::Null));
                assert_eq!(error, None);
            }
            other => panic!("expected EditorResponse, got {other:?}"),
        }
        let err = json!({
            "jsonrpc": "2.0", "id": 2001,
            "error": { "code": -32602, "message": "cannot rename this" },
        });
        match classify_incoming(&err) {
            Incoming::EditorResponse { error, .. } => {
                assert_eq!(error.as_deref(), Some("cannot rename this"));
            }
            other => panic!("expected EditorResponse, got {other:?}"),
        }
    }

    /// Live rust-analyzer round-trip: definition + hover +
    /// rename + formatting against a real server. Ignored by
    /// default (needs rust-analyzer installed and a cargo
    /// project); run with
    /// `cargo test -p rustide live_rust_analyzer -- --ignored`.
    #[tokio::test]
    #[ignore = "needs a real rust-analyzer on PATH"]
    async fn live_rust_analyzer_editor_requests() {
        let root = std::env::temp_dir().join(format!("rustide-lsp-live-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(
            root.join("Cargo.toml"),
            "[package]\nname = \"lsp-live\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
        )
        .unwrap();
        let main = root.join("src/main.rs");
        std::fs::write(
            &main,
            "fn helper() -> i32 { 1 }\nfn main() { let _ = helper(); }\n",
        )
        .unwrap();
        let (ev_tx, ev_rx) = std::sync::mpsc::channel::<LspEvent>();
        let (out_tx, out_rx) = tokio::sync::mpsc::channel::<String>(64);
        let opened = start_lsp(root.clone(), ev_tx, out_tx.clone(), out_rx)
            .await
            .expect("rust-analyzer starts");
        assert!(opened.contains(&main));
        let uri = file_uri(&main);
        // Definition of `helper` at its call site (line 1,
        // character 22), hover there, rename it, format.
        for (id, method, params) in [
            (
                2000,
                "textDocument/definition",
                position_params(&uri, 1, 22),
            ),
            (2001, "textDocument/hover", position_params(&uri, 1, 22)),
            (
                2002,
                "textDocument/rename",
                rename_params(&uri, 1, 22, "assist"),
            ),
            (2003, "textDocument/formatting", formatting_params(&uri, 4)),
        ] {
            out_tx.send(request_json(id, method, params)).await.unwrap();
        }
        let mut seen: std::collections::HashMap<u64, Option<Value>> = Default::default();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while seen.len() < 4 && std::time::Instant::now() < deadline {
            match ev_rx.recv_timeout(std::time::Duration::from_millis(200)) {
                Ok(LspEvent::Response { id, result, error }) => {
                    assert!(error.is_none(), "request {id} errored: {error:?}");
                    seen.insert(id, result);
                }
                Ok(_) => {}
                Err(_) => {}
            }
        }
        assert_eq!(seen.len(), 4, "all four replies arrived: {seen:?}");
        let defs = parse_definition_result(seen[&2000].as_ref().unwrap());
        assert_eq!(defs.len(), 1);
        assert_eq!(defs[0].line, 1);
        assert!(
            parse_hover_result(seen[&2001].as_ref().unwrap()).is_some_and(|h| h.contains("helper"))
        );
        let edit = parse_workspace_edit(seen[&2002].as_ref().unwrap());
        assert_eq!(edit.unsupported, 0);
        assert_eq!(edit.files.len(), 1);
        assert_eq!(edit.files[0].edits.len(), 2, "definition + call site");
        let _ = parse_formatting_result(seen[&2003].as_ref().unwrap());
        let _ = std::fs::remove_dir_all(&root);
    }
}
