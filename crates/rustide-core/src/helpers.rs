//! Property/code helpers (2026-12-17: "helpers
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

/// Host of an http(s) URL, or `None` when the scheme
/// is not http(s) (scheme match is case-insensitive —
/// `HTTPS://` is a real URL, browsers accept it), the
/// authority carries no host (`https://`, or
/// `https:///path`), or a present port is not a
/// number in 0..=65535 (`https://example.com:abc` —
/// browsers refuse it, so the seam must too, out loud,
/// instead of spawning an opener that errors).
/// Userinfo and port are stripped; an `[IPv6]` host
/// keeps its brackets. An empty port (`example.com:`)
/// is valid URL syntax and stays allowed.
fn http_host(url: &str) -> Option<&str> {
    let rest = url
        .get(..8)
        .filter(|scheme| scheme.eq_ignore_ascii_case("https://"))
        .map(|_| &url[8..])
        .or_else(|| {
            url.get(..7)
                .filter(|scheme| scheme.eq_ignore_ascii_case("http://"))
                .map(|_| &url[7..])
        })?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host_port = authority.rsplit('@').next().unwrap_or_default();
    let (host, port) = if let Some(end) = host_port.strip_prefix('[').and_then(|h| h.find(']')) {
        let after = &host_port[end + 2..];
        let port = if after.is_empty() {
            None
        } else {
            Some(after.strip_prefix(':')?)
        };
        (&host_port[..end + 2], port)
    } else {
        match host_port.split_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (host_port, None),
        }
    };
    if let Some(port) = port {
        if !port.is_empty()
            && !(port.bytes().all(|c| c.is_ascii_digit())
                && port.parse::<u32>().is_ok_and(|p| p <= 65535))
        {
            return None;
        }
    }
    (!host.is_empty() && host != "[]").then_some(host)
}

/// Whether an http(s) URL's authority carries a bad
/// port (see [`http_host`]) — lets [`url_problem`]
/// name the port, not the host, as the fault.
fn http_port_bad(url: &str) -> bool {
    let Some(rest) = url
        .get(..8)
        .filter(|scheme| scheme.eq_ignore_ascii_case("https://"))
        .map(|_| &url[8..])
        .or_else(|| {
            url.get(..7)
                .filter(|scheme| scheme.eq_ignore_ascii_case("http://"))
                .map(|_| &url[7..])
        })
    else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host_port = authority.rsplit('@').next().unwrap_or_default();
    // A host is present but http_host still refused:
    // the port (or junk after an [IPv6] bracket) is why.
    let has_host = !host_port.split(':').next().unwrap_or_default().is_empty();
    has_host && http_host(url).is_none()
}

/// The one external-open rule every seam shares
/// (designer warnings, generated COSMIC `open_url`,
/// generated Qt QML `go()` — the generated copies are
/// self-contained mirrors of this predicate): trimmed
/// http(s) URL with a host and a valid port if one is
/// present, no whitespace/control
/// characters and no backslashes anywhere (browsers
/// reinterpret `\` as `/`, so `https://a\@b` must not
/// slip past the host check). A dotless host is fine
/// here (localhost/intranet open for real); the dot
/// is only a designer hint in [`url_problem`].
pub fn external_url_ok(url: &str) -> bool {
    let url = url.trim();
    !url.is_empty()
        && !url
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '\\')
        && http_host(url).is_some()
}

/// Validate a WebView/URLLabel URL. `None` = fine (or
/// empty — empty means unset, warned elsewhere);
/// `Some(problem)` is shown in Properties, never a
/// silent nothing. Only http(s) opens (same rule as the
/// generated Go/link code, [`external_url_ok`]).
pub fn url_problem(url: &str) -> Option<String> {
    let url = url.trim();
    if url.is_empty() {
        return None;
    }
    if url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Some(
            "URL contains spaces or control characters — remove them or %-encode.".to_string(),
        );
    }
    if url.contains('\\') {
        return Some("URL contains backslashes — use / instead.".to_string());
    }
    let Some(host) = http_host(url) else {
        // Name the actual fault: scheme vs missing host.
        let has_scheme = url
            .get(..8)
            .is_some_and(|s| s.eq_ignore_ascii_case("https://"))
            || url
                .get(..7)
                .is_some_and(|s| s.eq_ignore_ascii_case("http://"));
        return Some(if http_port_bad(url) {
            "URL port must be a number from 0 to 65535.".to_string()
        } else if has_scheme {
            "URL has no host after the scheme.".to_string()
        } else {
            "URL must start with https:// or http:// to open.".to_string()
        });
    };
    if host != "localhost" && !host.starts_with('[') && !host.contains('.') {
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
        // Scheme case is not a fault (browsers accept it);
        // backslashes and control characters are.
        assert_eq!(url_problem("HTTPS://example.com"), None);
        assert!(url_problem("https://example.com\\@evil.example")
            .unwrap()
            .contains("backslashes"));
        assert!(url_problem("https://example.com/\u{7}").is_some());
        assert_eq!(url_problem("http://[::1]:8080/x"), None);
        // A bad port names the port, not the host.
        assert!(url_problem("https://example.com:abc")
            .unwrap()
            .contains("port"));
        assert!(url_problem("https://example.com:99999")
            .unwrap()
            .contains("port"));
        assert_eq!(url_problem("https://example.com:65535"), None);
    }

    #[test]
    fn external_url_ok_is_the_shared_seam_rule() {
        for ok in [
            "https://example.com",
            "HTTPS://Example.COM/start?x=1",
            " http://localhost:8080 ",
            "http://intranet/wiki",
            "https://user@example.com:8443/a#b",
            "http://[::1]:8080/",
            "https://example.com:65535",
            "https://example.com:/path",
        ] {
            assert!(external_url_ok(ok), "{ok:?} should open");
        }
        for refused in [
            "",
            "example.com",
            "ftp://example.com",
            "javascript:alert(1)",
            "https://",
            "https:///path-only",
            "https://?query-only",
            "https://exa mple.com",
            "https://example.com/\nnext",
            // DEL and C1 controls are controls too — the
            // Qt JS mirror must refuse these as well
            // (its regex carries the explicit range).
            "https://example.com/\u{7f}x",
            "https://example.com/\u{85}x",
            "https://example.com\\@evil.example",
            "//example.com",
            "https:example.com",
            "https://example.com:abc",
            "https://example.com:65536",
            "https://example.com:80:90",
            "http://[::1]:99999/",
            "http://[::1]junk/",
        ] {
            assert!(!external_url_ok(refused), "{refused:?} must not open");
        }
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
