//! Property/code helpers (Erin, 2026-12-17: "helpers
//! too"): value pickers and validation where Properties
//! was text-only, plus the form-to-code rename helper —
//! renaming a control previews the handler renames it
//! implies (`button1_click` -> `save_click`) and applies
//! them whole-word only, reversibly. Pure functions; the
//! app owns dialogs, files and undo stacks.

use crate::codegen::stub_fn_name_for;
use crate::form::Control;

/// Font families offered as one-click presets in the
/// font editor (typing any installed family still
/// works). Tok Mono first — ours, everywhere.
pub const FONT_FAMILY_PRESETS: &[&str] = &[
    "Tok Mono",
    "DejaVu Sans",
    "DejaVu Serif",
    "DejaVu Sans Mono",
    "Liberation Sans",
];

/// Font sizes (pt) offered as one-click presets.
pub const FONT_SIZE_PRESETS: &[u32] = &[10, 12, 13, 14, 16, 20, 24];

/// Validate a WebView/URLLabel URL. `None` = fine (or
/// empty — empty means unset, warned elsewhere);
/// `Some(problem)` is shown in Properties, never a
/// silent nothing. Only http(s) opens (same rule as the
/// generated Go/link code).
pub fn url_problem(url: &str) -> Option<String> {
    let url = url.trim();
    if url.is_empty() {
        return None;
    }
    if url.chars().any(char::is_whitespace) {
        return Some("URL contains spaces — remove them or %-encode.".to_string());
    }
    let Some(rest) = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
    else {
        return Some("URL must start with https:// or http:// to open.".to_string());
    };
    let host = rest
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default()
        .split('@')
        .next_back()
        .unwrap_or_default()
        .split(':')
        .next()
        .unwrap_or_default();
    if host.is_empty() {
        return Some("URL has no host after the scheme.".to_string());
    }
    if host != "localhost" && !host.contains('.') {
        return Some(format!(
            "Host “{host}” has no dot — did you mean {host}.com or localhost?"
        ));
    }
    None
}

/// One handler rename implied by a control rename.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandlerRename {
    pub event: String,
    pub old_fn: String,
    pub new_fn: String,
    /// Whole-word occurrences in the class source
    /// (definition + calls). Zero = stub does not exist
    /// yet; the next stub insert uses the new name.
    pub occurrences: usize,
}

/// Preview: every event handler rename a control rename
/// from `old_name` to the control's current name
/// implies, counted against the `.class` source. The
/// control passed carries the NEW name.
pub fn rename_preview(old_name: &str, control: &Control, class_source: &str) -> Vec<HandlerRename> {
    let mut old = control.clone();
    old.name = old_name.to_string();
    control
        .kind
        .events()
        .iter()
        .map(|event| {
            let old_fn = stub_fn_name_for(&old, event);
            let new_fn = stub_fn_name_for(control, event);
            HandlerRename {
                event: event.to_string(),
                occurrences: count_whole_word(class_source, &old_fn),
                old_fn,
                new_fn,
            }
        })
        .filter(|rename| rename.old_fn != rename.new_fn)
        .collect()
}

/// Apply handler renames to source, whole-word only:
/// `button1_click` renames, `button1_click_extra` and
/// `my_button1_click` never do. Returns the new source
/// and how many occurrences changed. Applying the
/// swapped pairs reverses it (undo).
pub fn apply_handler_renames(source: &str, renames: &[HandlerRename]) -> (String, usize) {
    let mut out = source.to_string();
    let mut total = 0;
    for rename in renames {
        let (next, count) = replace_whole_word(&out, &rename.old_fn, &rename.new_fn);
        out = next;
        total += count;
    }
    (out, total)
}

fn is_word_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_'
}

/// Every occurrence of `word` as (start, end, is_whole_word),
/// scanning left to right without overlap. One scan shared by
/// counting and replacing so the boundary rule cannot drift.
fn word_occurrences(source: &str, word: &str) -> Vec<(usize, usize, bool)> {
    let mut out = Vec::new();
    if word.is_empty() {
        return out;
    }
    let mut from = 0;
    while let Some(found) = source[from..].find(word) {
        let start = from + found;
        let end = start + word.len();
        let before_ok = source[..start]
            .chars()
            .next_back()
            .is_none_or(|c| !is_word_char(c));
        let after_ok = source[end..]
            .chars()
            .next()
            .is_none_or(|c| !is_word_char(c));
        out.push((start, end, before_ok && after_ok));
        from = end;
    }
    out
}

pub fn count_whole_word(source: &str, word: &str) -> usize {
    word_occurrences(source, word)
        .iter()
        .filter(|(_, _, whole)| *whole)
        .count()
}

fn replace_whole_word(source: &str, word: &str, replacement: &str) -> (String, usize) {
    if word.is_empty() || word == replacement {
        return (source.to_string(), 0);
    }
    let mut out = String::with_capacity(source.len());
    let mut count = 0;
    let mut from = 0;
    for (start, end, whole) in word_occurrences(source, word) {
        out.push_str(&source[from..start]);
        if whole {
            out.push_str(replacement);
            count += 1;
        } else {
            out.push_str(word);
        }
        from = end;
    }
    out.push_str(&source[from..]);
    (out, count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::form::ControlKind;

    #[test]
    fn url_validation_names_the_problem() {
        assert_eq!(url_problem(""), None);
        assert_eq!(url_problem("https://example.com/x?y=1"), None);
        assert_eq!(url_problem("http://localhost:8080"), None);
        assert!(url_problem("example.com").unwrap().contains("https://"));
        assert!(url_problem("https://").unwrap().contains("no host"));
        assert!(url_problem("https://exa mple.com")
            .unwrap()
            .contains("spaces"));
        assert!(url_problem("https://example").unwrap().contains("no dot"));
        assert!(url_problem("ftp://example.com").is_some());
    }

    #[test]
    fn font_presets_lead_with_tok_mono() {
        assert_eq!(FONT_FAMILY_PRESETS[0], "Tok Mono");
        assert!(FONT_SIZE_PRESETS.contains(&13));
    }

    #[test]
    fn rename_preview_counts_and_apply_is_whole_word_and_reversible() {
        let mut control = Control::new("b1", ControlKind::Button, "Save", 0, 0);
        control.name = "Save".to_string();
        let source = "pub fn button1_click() { button1_click(); }\n\
                      fn button1_click_extra() {}\n\
                      fn my_button1_click() {}\n";
        let preview = rename_preview("Button1", &control, source);
        let click = preview.iter().find(|r| r.event == "Click").unwrap();
        assert_eq!(click.old_fn, "button1_click");
        assert_eq!(click.new_fn, "save_click");
        assert_eq!(click.occurrences, 2, "def + call, not the lookalikes");
        let (renamed, count) = apply_handler_renames(source, &preview);
        assert_eq!(count, 2);
        assert!(renamed.contains("pub fn save_click() { save_click(); }"));
        assert!(renamed.contains("button1_click_extra"));
        assert!(renamed.contains("my_button1_click"));
        // Undo = swapped pairs.
        let swapped: Vec<HandlerRename> = preview
            .iter()
            .map(|r| HandlerRename {
                event: r.event.clone(),
                old_fn: r.new_fn.clone(),
                new_fn: r.old_fn.clone(),
                occurrences: r.occurrences,
            })
            .collect();
        let (restored, back) = apply_handler_renames(&renamed, &swapped);
        assert_eq!(back, 2);
        assert_eq!(restored, source);
        // No rename implied when the name did not change.
        assert!(rename_preview("Save", &control, source).is_empty());
    }
}
