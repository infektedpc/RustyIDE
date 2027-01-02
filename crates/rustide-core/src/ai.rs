//! AI coding assistant core: OpenAI-compatible chat
//! completions with tool calling, context assembly, code
//! actions (explain / fix / generate), proposed-edit diffs.
//!
//! Same provider shape as icon generation (`icon.rs`): one
//! blocking HTTPS POST on a worker thread, the user's own API key
//! from the IDE settings file, provider errors surfaced
//! plainly, no key = a plain refusal naming what is missing.
//! Whole-response, not streaming: ureq reads the reply in one
//! go and the panel shows a working indicator meanwhile.
//!
//! Model-proposed edits are never applied here — this module
//! only produces the proposal and its diff; the app shows
//! Apply / Reject and the editor applies.

use serde_json::{json, Value};

use crate::git::{DiffLine, DiffLineKind};
use crate::mcp::McpTool;
use crate::settings::Settings;

/// Cap on model→tool→model rounds per user message, so a
/// tool loop cannot run forever. Stated in the panel.
pub const MAX_TOOL_ROUNDS: usize = 8;

/// One chat message in OpenAI shape. `content` is `None` for
/// an assistant message that only carries tool calls.
#[derive(Debug, Clone, PartialEq)]
pub struct ChatMessage {
    pub role: String,
    pub content: Option<String>,
    pub tool_calls: Vec<ToolCall>,
    /// For `role == "tool"`: which call this answers.
    pub tool_call_id: Option<String>,
}

impl ChatMessage {
    pub fn system(text: impl Into<String>) -> Self {
        Self::plain("system", text)
    }
    pub fn user(text: impl Into<String>) -> Self {
        Self::plain("user", text)
    }
    pub fn assistant(text: impl Into<String>) -> Self {
        Self::plain("assistant", text)
    }
    fn plain(role: &str, text: impl Into<String>) -> Self {
        Self {
            role: role.to_string(),
            content: Some(text.into()),
            tool_calls: Vec::new(),
            tool_call_id: None,
        }
    }
    pub fn tool_result(tool_call_id: &str, text: impl Into<String>) -> Self {
        Self {
            role: "tool".to_string(),
            content: Some(text.into()),
            tool_calls: Vec::new(),
            tool_call_id: Some(tool_call_id.to_string()),
        }
    }

    fn to_json(&self) -> Value {
        let mut value = json!({
            "role": self.role,
            "content": self.content,
        });
        if !self.tool_calls.is_empty() {
            value["tool_calls"] = Value::Array(
                self.tool_calls
                    .iter()
                    .map(|call| {
                        json!({
                            "id": call.id,
                            "type": "function",
                            "function": {
                                "name": call.name,
                                "arguments": call.arguments,
                            },
                        })
                    })
                    .collect(),
            );
        }
        if let Some(id) = &self.tool_call_id {
            value["tool_call_id"] = json!(id);
        }
        value
    }
}

/// One tool call the model asked for. `name` is the wire name
/// (`server__tool`, see [`ToolDef`]); `arguments` is the raw
/// JSON string the model produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: String,
}

/// A tool offered to the model: an MCP server's tool under a
/// namespaced wire name (OpenAI tool names allow only
/// `[a-zA-Z0-9_-]`, so server/tool names are sanitised into
/// `server__tool`; the originals ride along for execution
/// and display).
#[derive(Debug, Clone, PartialEq)]
pub struct ToolDef {
    pub wire_name: String,
    pub server: String,
    pub tool: String,
    pub description: String,
    pub parameters: Value,
}

/// Build the tool definitions for one connected MCP server.
pub fn tool_defs(server_name: &str, tools: &[McpTool]) -> Vec<ToolDef> {
    tools
        .iter()
        .map(|tool| ToolDef {
            wire_name: format!(
                "{}__{}",
                sanitise_tool_name(server_name),
                sanitise_tool_name(&tool.name)
            ),
            server: server_name.to_string(),
            tool: tool.name.clone(),
            description: tool.description.clone(),
            parameters: tool.input_schema.clone(),
        })
        .collect()
}

fn sanitise_tool_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "tool".to_string()
    } else {
        cleaned
    }
}

/// One piece of context attached to a message (open file,
/// selection, diagnostics). The panel lists these before
/// sending — what is sent is never a surprise.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextPiece {
    pub label: String,
    pub body: String,
}

/// The system prompt: who the assistant is, and the contract
/// for proposed edits (complete file in one fenced block,
/// which the IDE turns into a diff the user approves).
pub const SYSTEM_PROMPT: &str = "You are the coding assistant inside RustyIDE, a Rust IDE. \
Answer concisely and concretely. When asked to fix or generate code for the open file, \
reply with a brief explanation followed by exactly one fenced code block containing the \
COMPLETE new content of the file — the IDE shows it as a diff for the user to approve, \
so never describe edits you have not included in that block. Use the available tools \
when they help; tool results are shown to the user.";

/// Assemble the context pieces into one system message, or
/// `None` when nothing is attached.
pub fn context_message(pieces: &[ContextPiece]) -> Option<ChatMessage> {
    if pieces.is_empty() {
        return None;
    }
    let mut text = String::from("Context from the IDE (attached by the user):\n");
    for piece in pieces {
        text.push_str(&format!("\n--- {} ---\n{}\n", piece.label, piece.body));
    }
    Some(ChatMessage::system(text))
}

/// User prompt for "Explain selection".
pub fn explain_request(has_selection: bool) -> String {
    if has_selection {
        "Explain the selected code: what it does, and anything surprising or fragile in it."
            .to_string()
    } else {
        "Explain the open file: what it does, and anything surprising or fragile in it.".to_string()
    }
}

/// User prompt for "Fix diagnostics".
pub fn fix_request() -> String {
    "Fix the diagnostics listed in the context for the open file. Reply with a brief \
     explanation, then exactly one fenced code block with the complete corrected file."
        .to_string()
}

/// User prompt for "Generate code".
pub fn generate_request(prompt: &str) -> String {
    format!(
        "Generate code for the open file: {}. Reply with a brief explanation, then \
         exactly one fenced code block with the complete new content of the file.",
        prompt.trim()
    )
}

// ---------------------------------------------------------------------
// Request / response
// ---------------------------------------------------------------------

/// One chat request, ready to send. Split from the transport
/// so the shape is unit-testable without a network or a key
/// (same pattern as icon generation).
pub struct ChatRequest {
    pub url: String,
    pub authorization: String,
    pub body: String,
}

/// Build the OpenAI-compatible chat completions request.
/// Refuses plainly when unconfigured.
pub fn build_chat_request(
    settings: &Settings,
    messages: &[ChatMessage],
    tools: &[ToolDef],
) -> Result<ChatRequest, String> {
    if let Some(missing) = settings.chat_missing() {
        return Err(format!(
            "AI coding assistant is not set up: {missing}. Add it in Settings (the gear \
             button, bottom of the icon rail; stored in {}, never in the project).",
            crate::settings::settings_path().display()
        ));
    }
    let mut body = json!({
        "model": settings.chat_model.trim(),
        "messages": messages.iter().map(|m| m.to_json()).collect::<Vec<_>>(),
    });
    if !tools.is_empty() {
        body["tools"] = Value::Array(
            tools
                .iter()
                .map(|tool| {
                    json!({
                        "type": "function",
                        "function": {
                            "name": tool.wire_name,
                            "description": tool.description,
                            "parameters": tool.parameters,
                        },
                    })
                })
                .collect(),
        );
        body["tool_choice"] = json!("auto");
    }
    Ok(ChatRequest {
        url: format!(
            "{}/chat/completions",
            settings.chat_base_url_resolved().trim_end_matches('/')
        ),
        authorization: format!("Bearer {}", settings.api_key.trim()),
        body: body.to_string(),
    })
}

/// What one chat reply carried: text and/or tool calls.
#[derive(Debug, Clone, PartialEq)]
pub struct ChatReply {
    pub content: Option<String>,
    pub tool_calls: Vec<ToolCall>,
}

/// Parse an OpenAI-compatible chat response. Provider errors
/// surface the provider's own message; anything
/// unrecognisable is refused plainly.
pub fn parse_chat_response(body: &str) -> Result<ChatReply, String> {
    let value: Value = serde_json::from_str(body)
        .map_err(|_| "the provider replied with something that is not JSON".to_string())?;
    if let Some(error) = value.get("error") {
        let message = error
            .get("message")
            .and_then(|m| m.as_str())
            .unwrap_or("unknown provider error");
        return Err(format!("the provider refused: {message}"));
    }
    let message = value
        .get("choices")
        .and_then(|c| c.as_array())
        .and_then(|c| c.first())
        .and_then(|c| c.get("message"))
        .ok_or_else(|| "the provider reply has no choices[0].message".to_string())?;
    let content = message
        .get("content")
        .and_then(|c| c.as_str())
        .map(|s| s.to_string());
    let mut tool_calls = Vec::new();
    if let Some(calls) = message.get("tool_calls").and_then(|t| t.as_array()) {
        for call in calls {
            let function = call.get("function");
            let name = function
                .and_then(|f| f.get("name"))
                .and_then(|n| n.as_str())
                .unwrap_or("")
                .to_string();
            if name.is_empty() {
                continue;
            }
            // Arguments are a JSON string in the OpenAI shape;
            // some providers send an object — accept both.
            let arguments = match function.and_then(|f| f.get("arguments")) {
                Some(Value::String(s)) => s.clone(),
                Some(other) => other.to_string(),
                None => "{}".to_string(),
            };
            tool_calls.push(ToolCall {
                id: call
                    .get("id")
                    .and_then(|i| i.as_str())
                    .unwrap_or("")
                    .to_string(),
                name,
                arguments,
            });
        }
    }
    if content.is_none() && tool_calls.is_empty() {
        return Err("the provider reply carried neither text nor tool calls".to_string());
    }
    Ok(ChatReply {
        content,
        tool_calls,
    })
}

/// Send one chat request and parse the reply. Blocking — the
/// app runs this on a worker thread. Whole-response (no
/// streaming); the key travels only in the Authorization
/// header to the configured base URL.
pub fn send_chat(
    settings: &Settings,
    messages: &[ChatMessage],
    tools: &[ToolDef],
) -> Result<ChatReply, String> {
    let request = build_chat_request(settings, messages, tools)?;
    let agent = ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(180))
        .build();
    let response = agent
        .post(&request.url)
        .set("Authorization", &request.authorization)
        .set("Content-Type", "application/json")
        .send_string(&request.body);
    let body = match response {
        Ok(resp) => resp
            .into_string()
            .map_err(|e| format!("cannot read the provider reply: {e}"))?,
        Err(ureq::Error::Status(code, resp)) => {
            let text = resp.into_string().unwrap_or_default();
            return Err(match parse_chat_response(&text) {
                Err(msg) => format!("{msg} (HTTP {code})"),
                Ok(_) => format!("the provider answered HTTP {code}"),
            });
        }
        Err(ureq::Error::Transport(t)) => {
            return Err(format!(
                "cannot reach {} ({t}) — check the chat base URL and the network",
                request.url
            ));
        }
    };
    parse_chat_response(&body)
}

// ---------------------------------------------------------------------
// Tool loop
// ---------------------------------------------------------------------

/// What executing one tool call produced, fed back to the
/// model and shown in the panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolOutcome {
    pub text: String,
    pub is_error: bool,
}

/// Panel-visible events during a turn. Every tool call is
/// announced before it runs and reported after — no invisible
/// tool use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TurnEvent {
    ToolStarted {
        server: String,
        tool: String,
        args_summary: String,
    },
    ToolFinished {
        server: String,
        tool: String,
        result_summary: String,
        is_error: bool,
    },
}

/// Short one-line summary for the panel (full text still goes
/// to the model).
pub fn summarise(text: &str, cap: usize) -> String {
    let one_line: String = text
        .chars()
        .map(|c| if c == '\n' { ' ' } else { c })
        .collect();
    let trimmed = one_line.trim();
    if trimmed.chars().count() <= cap {
        trimmed.to_string()
    } else {
        let cut: String = trimmed.chars().take(cap).collect();
        format!("{cut}…")
    }
}

/// Run one user turn: send, execute any tool calls the model
/// asks for, feed results back, repeat — capped at
/// [`MAX_TOOL_ROUNDS`] tool rounds. `messages` is the full
/// conversation (system + context + history + new user
/// message) and is extended in place with the assistant/tool
/// messages, so the caller can keep it as history. Returns
/// the final assistant text.
/// The send half of a turn (real provider in the app, canned
/// replies in tests).
pub type ChatSend<'a> = &'a mut dyn FnMut(&[ChatMessage], &[ToolDef]) -> Result<ChatReply, String>;
/// The tool-execution half of a turn (MCP clients in the app).
pub type ToolExecute<'a> = &'a mut dyn FnMut(&ToolDef, &ToolCall) -> ToolOutcome;

pub fn run_chat_turn(
    messages: &mut Vec<ChatMessage>,
    tools: &[ToolDef],
    send: ChatSend<'_>,
    execute: ToolExecute<'_>,
    on_event: &mut dyn FnMut(TurnEvent),
) -> Result<String, String> {
    for round in 0..=MAX_TOOL_ROUNDS {
        let reply = send(messages, tools)?;
        messages.push(ChatMessage {
            role: "assistant".to_string(),
            content: reply.content.clone(),
            tool_calls: reply.tool_calls.clone(),
            tool_call_id: None,
        });
        if reply.tool_calls.is_empty() {
            return Ok(reply.content.unwrap_or_default());
        }
        if round == MAX_TOOL_ROUNDS {
            return Err(format!(
                "stopped after {MAX_TOOL_ROUNDS} tool rounds — the model kept \
                 asking for tools without answering. Ask again, or narrow the request."
            ));
        }
        for call in &reply.tool_calls {
            let Some(def) = tools.iter().find(|t| t.wire_name == call.name) else {
                // Unknown tool: tell the model, don't die.
                messages.push(ChatMessage::tool_result(
                    &call.id,
                    format!("error: no such tool \"{}\" is connected", call.name),
                ));
                continue;
            };
            on_event(TurnEvent::ToolStarted {
                server: def.server.clone(),
                tool: def.tool.clone(),
                args_summary: summarise(&call.arguments, 120),
            });
            let outcome = execute(def, call);
            on_event(TurnEvent::ToolFinished {
                server: def.server.clone(),
                tool: def.tool.clone(),
                result_summary: summarise(&outcome.text, 160),
                is_error: outcome.is_error,
            });
            messages.push(ChatMessage::tool_result(&call.id, outcome.text));
        }
    }
    unreachable!("loop returns on or before the cap round")
}

// ---------------------------------------------------------------------
// Code blocks + proposed-edit diff
// ---------------------------------------------------------------------

/// Fenced code blocks in a reply, in order (language tag
/// dropped). An unclosed fence runs to the end of the text.
pub fn extract_code_blocks(text: &str) -> Vec<String> {
    let mut blocks = Vec::new();
    let mut current: Option<Vec<&str>> = None;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            match current.take() {
                Some(lines) => blocks.push(lines.join("\n")),
                None => current = Some(Vec::new()),
            }
        } else if let Some(lines) = &mut current {
            lines.push(line);
        }
    }
    if let Some(lines) = current {
        blocks.push(lines.join("\n"));
    }
    blocks
}

/// The proposed complete-file replacement in a fix/generate
/// reply: its last code block, per the system-prompt
/// contract. `None` when the model returned no block — the
/// panel then shows the text only, nothing to apply.
pub fn proposed_replacement(reply_text: &str) -> Option<String> {
    extract_code_blocks(reply_text).into_iter().last()
}

/// Line diff for the proposed-edit view, in the Git manager's
/// `DiffLine` shape (`+`/`-`/` ` prefixed) so the same
/// colours render it. Common prefix/suffix are trimmed
/// first; the middle goes through an LCS diff, falling back
/// to remove-all/add-all when the middle is huge (the view
/// caps rows honestly either way).
pub fn diff_lines(old: &str, new: &str) -> Vec<DiffLine> {
    let old_lines: Vec<&str> = old.lines().collect();
    let new_lines: Vec<&str> = new.lines().collect();
    let mut prefix = 0;
    while prefix < old_lines.len()
        && prefix < new_lines.len()
        && old_lines[prefix] == new_lines[prefix]
    {
        prefix += 1;
    }
    let mut suffix = 0;
    while suffix < old_lines.len() - prefix
        && suffix < new_lines.len() - prefix
        && old_lines[old_lines.len() - 1 - suffix] == new_lines[new_lines.len() - 1 - suffix]
    {
        suffix += 1;
    }
    let mut out: Vec<DiffLine> = Vec::new();
    for line in &old_lines[..prefix] {
        out.push(DiffLine {
            kind: DiffLineKind::Context,
            text: format!(" {line}"),
        });
    }
    let old_mid = &old_lines[prefix..old_lines.len() - suffix];
    let new_mid = &new_lines[prefix..new_lines.len() - suffix];
    if old_mid.len() > 800 || new_mid.len() > 800 {
        for line in old_mid {
            out.push(DiffLine {
                kind: DiffLineKind::Remove,
                text: format!("-{line}"),
            });
        }
        for line in new_mid {
            out.push(DiffLine {
                kind: DiffLineKind::Add,
                text: format!("+{line}"),
            });
        }
    } else {
        // LCS lengths table over the middle.
        let (n, m) = (old_mid.len(), new_mid.len());
        let mut lcs = vec![vec![0usize; m + 1]; n + 1];
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                lcs[i][j] = if old_mid[i] == new_mid[j] {
                    lcs[i + 1][j + 1] + 1
                } else {
                    lcs[i + 1][j].max(lcs[i][j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < n && j < m {
            if old_mid[i] == new_mid[j] {
                out.push(DiffLine {
                    kind: DiffLineKind::Context,
                    text: format!(" {}", old_mid[i]),
                });
                i += 1;
                j += 1;
            } else if lcs[i + 1][j] >= lcs[i][j + 1] {
                out.push(DiffLine {
                    kind: DiffLineKind::Remove,
                    text: format!("-{}", old_mid[i]),
                });
                i += 1;
            } else {
                out.push(DiffLine {
                    kind: DiffLineKind::Add,
                    text: format!("+{}", new_mid[j]),
                });
                j += 1;
            }
        }
        for line in &old_mid[i..] {
            out.push(DiffLine {
                kind: DiffLineKind::Remove,
                text: format!("-{line}"),
            });
        }
        for line in &new_mid[j..] {
            out.push(DiffLine {
                kind: DiffLineKind::Add,
                text: format!("+{line}"),
            });
        }
    }
    for line in &old_lines[old_lines.len() - suffix..] {
        out.push(DiffLine {
            kind: DiffLineKind::Context,
            text: format!(" {line}"),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp::McpServerConfig;
    use crate::settings::{load_settings_from, save_settings_to};

    fn configured() -> Settings {
        Settings {
            api_key: "sk-test".to_string(),
            chat_model: "chat-model".to_string(),
            ..Settings::default()
        }
    }

    #[test]
    fn chat_request_shape_and_refusals() {
        // No key: plain refusal naming the missing piece.
        let err = match build_chat_request(&Settings::default(), &[], &[]) {
            Ok(_) => panic!("unconfigured settings must refuse"),
            Err(e) => e,
        };
        assert!(err.contains("no API key"), "{err}");

        let settings = configured();
        let messages = vec![
            ChatMessage::system(SYSTEM_PROMPT),
            ChatMessage::user("hello"),
        ];
        let tools = tool_defs(
            "my server",
            &[McpTool {
                name: "read.file".to_string(),
                description: "Read".to_string(),
                input_schema: json!({ "type": "object", "properties": {} }),
            }],
        );
        // Wire name sanitised to the OpenAI alphabet.
        assert_eq!(tools[0].wire_name, "my_server__read_file");
        let req = build_chat_request(&settings, &messages, &tools).unwrap();
        // Chat base URL falls back to the shared provider URL.
        assert_eq!(req.url, "https://api.openai.com/v1/chat/completions");
        assert!(req.authorization.starts_with("Bearer "));
        let body: Value = serde_json::from_str(&req.body).unwrap();
        assert_eq!(body["model"], "chat-model");
        assert_eq!(body["messages"][1]["content"], "hello");
        assert_eq!(body["tools"][0]["function"]["name"], "my_server__read_file");
        assert_eq!(body["tool_choice"], "auto");

        // Explicit chat base URL wins; no tools = no tools key.
        let mut settings = configured();
        settings.chat_base_url = "https://chat.example.test/v1/".to_string();
        let req = build_chat_request(&settings, &messages, &[]).unwrap();
        assert_eq!(req.url, "https://chat.example.test/v1/chat/completions");
        let body: Value = serde_json::from_str(&req.body).unwrap();
        assert!(body.get("tools").is_none());
    }

    #[test]
    fn chat_response_parsing() {
        let reply = parse_chat_response(
            r#"{"choices":[{"message":{"role":"assistant","content":"hi there"}}]}"#,
        )
        .unwrap();
        assert_eq!(reply.content.as_deref(), Some("hi there"));
        assert!(reply.tool_calls.is_empty());

        let reply = parse_chat_response(
            r#"{"choices":[{"message":{"role":"assistant","content":null,
               "tool_calls":[{"id":"call_1","type":"function",
                 "function":{"name":"fs__read","arguments":"{\"path\":\"a.rs\"}"}}]}}]}"#,
        )
        .unwrap();
        assert_eq!(reply.tool_calls.len(), 1);
        assert_eq!(reply.tool_calls[0].name, "fs__read");
        assert!(reply.tool_calls[0].arguments.contains("a.rs"));

        // Object-form arguments (some providers) also parse.
        let reply = parse_chat_response(
            r#"{"choices":[{"message":{"content":null,
               "tool_calls":[{"id":"c","function":{"name":"t","arguments":{"x":1}}}]}}]}"#,
        )
        .unwrap();
        assert!(reply.tool_calls[0].arguments.contains("\"x\""));

        let err = parse_chat_response(r#"{"error":{"message":"bad key"}}"#).unwrap_err();
        assert!(err.contains("bad key"), "{err}");
        assert!(parse_chat_response("not json").is_err());
        assert!(parse_chat_response(r#"{"choices":[]}"#).is_err());
        assert!(parse_chat_response(r#"{"choices":[{"message":{"content":null}}]}"#).is_err());
    }

    #[test]
    fn context_assembly_and_toggles_shape() {
        assert!(context_message(&[]).is_none());
        let msg = context_message(&[
            ContextPiece {
                label: "Open file: src/main.rs".to_string(),
                body: "fn main() {}".to_string(),
            },
            ContextPiece {
                label: "Diagnostics (1)".to_string(),
                body: "error: src/main.rs:1:1: boom".to_string(),
            },
        ])
        .unwrap();
        assert_eq!(msg.role, "system");
        let text = msg.content.unwrap();
        assert!(text.contains("src/main.rs"));
        assert!(text.contains("fn main()"));
        assert!(text.contains("boom"));
    }

    #[test]
    fn tool_loop_executes_reports_and_caps() {
        let tools = tool_defs(
            "fs",
            &[McpTool {
                name: "read".to_string(),
                description: String::new(),
                input_schema: json!({ "type": "object", "properties": {} }),
            }],
        );
        // Round 1: model asks for the tool. Round 2: answers.
        let mut sends = 0;
        let mut send = |_: &[ChatMessage], _: &[ToolDef]| {
            sends += 1;
            if sends == 1 {
                Ok(ChatReply {
                    content: None,
                    tool_calls: vec![ToolCall {
                        id: "c1".to_string(),
                        name: "fs__read".to_string(),
                        arguments: "{\"path\":\"a.rs\"}".to_string(),
                    }],
                })
            } else {
                Ok(ChatReply {
                    content: Some("the file says hi".to_string()),
                    tool_calls: Vec::new(),
                })
            }
        };
        let mut executed = Vec::new();
        let mut execute = |def: &ToolDef, call: &ToolCall| {
            executed.push((def.server.clone(), def.tool.clone(), call.arguments.clone()));
            ToolOutcome {
                text: "file body".to_string(),
                is_error: false,
            }
        };
        let mut events = Vec::new();
        let mut messages = vec![ChatMessage::user("read a.rs")];
        let answer = run_chat_turn(&mut messages, &tools, &mut send, &mut execute, &mut |e| {
            events.push(e)
        })
        .unwrap();
        assert_eq!(answer, "the file says hi");
        assert_eq!(executed.len(), 1);
        assert_eq!(events.len(), 2, "started + finished, both visible");
        // History carries assistant tool-call + tool result.
        assert_eq!(messages.len(), 4);
        assert_eq!(messages[2].role, "tool");
        assert_eq!(messages[2].content.as_deref(), Some("file body"));

        // Unknown tool: fed back as an error result, not fatal.
        let mut sends = 0;
        let mut send = |_: &[ChatMessage], _: &[ToolDef]| {
            sends += 1;
            if sends == 1 {
                Ok(ChatReply {
                    content: None,
                    tool_calls: vec![ToolCall {
                        id: "c9".to_string(),
                        name: "nope__nope".to_string(),
                        arguments: "{}".to_string(),
                    }],
                })
            } else {
                Ok(ChatReply {
                    content: Some("ok".to_string()),
                    tool_calls: Vec::new(),
                })
            }
        };
        let mut messages = vec![ChatMessage::user("hi")];
        let answer = run_chat_turn(
            &mut messages,
            &tools,
            &mut send,
            &mut |_, _| panic!("unknown tool must not execute"),
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(answer, "ok");
        assert!(messages[2]
            .content
            .as_deref()
            .unwrap()
            .contains("no such tool"));

        // Endless tool requests hit the cap plainly.
        let mut send = |_: &[ChatMessage], _: &[ToolDef]| {
            Ok(ChatReply {
                content: None,
                tool_calls: vec![ToolCall {
                    id: "cx".to_string(),
                    name: "fs__read".to_string(),
                    arguments: "{}".to_string(),
                }],
            })
        };
        let mut messages = vec![ChatMessage::user("loop")];
        let err = run_chat_turn(
            &mut messages,
            &tools,
            &mut send,
            &mut |_, _| ToolOutcome {
                text: "again".to_string(),
                is_error: false,
            },
            &mut |_| {},
        )
        .unwrap_err();
        assert!(err.contains(&MAX_TOOL_ROUNDS.to_string()), "{err}");
    }

    #[test]
    fn code_blocks_and_proposed_replacement() {
        let text = "Here:\n```rust\nfn a() {}\n```\nand:\n```\nfn b() {}\n```\ndone";
        assert_eq!(extract_code_blocks(text), vec!["fn a() {}", "fn b() {}"]);
        assert_eq!(proposed_replacement(text).as_deref(), Some("fn b() {}"));
        assert!(proposed_replacement("no code here").is_none());
        // Unclosed fence runs to the end.
        assert_eq!(extract_code_blocks("```rust\nfn c() {}"), vec!["fn c() {}"]);
    }

    #[test]
    fn diff_lines_marks_add_remove_context() {
        let diff = diff_lines("a\nb\nc\n", "a\nB\nc\nd\n");
        let kinds: Vec<DiffLineKind> = diff.iter().map(|l| l.kind).collect();
        assert_eq!(
            kinds,
            vec![
                DiffLineKind::Context,
                DiffLineKind::Remove,
                DiffLineKind::Add,
                DiffLineKind::Context,
                DiffLineKind::Add,
            ]
        );
        assert_eq!(diff[1].text, "-b");
        assert_eq!(diff[2].text, "+B");
        // Identical input: all context, nothing to apply.
        let same = diff_lines("x\n", "x\n");
        assert!(same.iter().all(|l| l.kind == DiffLineKind::Context));
    }

    #[test]
    fn settings_extension_round_trip_and_old_file() {
        let base = std::env::temp_dir().join(format!("rustide-ai-settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let path = base.join("settings.ron");

        // A settings file from before this round (image fields
        // only) loads with chat/MCP defaults.
        std::fs::create_dir_all(&base).unwrap();
        std::fs::write(
            &path,
            "(base_url: \"https://example.test/v1\", model: \"img\", api_key: \"sk-old\")",
        )
        .unwrap();
        let loaded = load_settings_from(&path).unwrap();
        assert_eq!(loaded.chat_model, "gpt-4o-mini");
        assert!(loaded.chat_base_url.is_empty());
        assert!(loaded.mcp_servers.is_empty());
        assert!(loaded.chat_is_configured());

        // New fields round-trip, key rules unchanged.
        let settings = Settings {
            chat_base_url: "https://chat.example.test/v1".to_string(),
            chat_model: "chat-x".to_string(),
            mcp_servers: vec![McpServerConfig {
                name: "files".to_string(),
                command: "npx".to_string(),
                args: vec!["-y".to_string(), "server-filesystem".to_string()],
            }],
            ..configured()
        };
        save_settings_to(&path, &settings).unwrap();
        assert_eq!(load_settings_from(&path).unwrap(), settings);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600, "settings file holds a key");
        }
        let _ = std::fs::remove_dir_all(&base);
    }
}
