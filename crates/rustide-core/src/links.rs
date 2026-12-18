//! Form Links derivation (Erin, 2026-12-17): the Links
//! right-pane tab's graph/list — control -> event ->
//! handler (in the form's `.class` file) -> touched
//! controls. Derived purely from the form model plus a
//! scan of the class source; no new file format, nothing
//! stored. An event with no handler yet is `linked:
//! false` (the UI draws it dashed with ⚠; clicking
//! creates the stub and jumps to `.class`).

use crate::codegen::{snake_ident, stub_fn_name_for};
use crate::form::Form;

/// One control -> event -> handler edge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormLink {
    pub control_id: String,
    pub control_name: String,
    pub event: String,
    /// Handler fn name in the `.class` file
    /// (`button1_click`), whether it exists yet or not.
    pub handler: String,
    /// The handler fn exists in the class source.
    pub linked: bool,
    /// Other controls the handler body statically
    /// obviously touches: mentioned by name, id, or
    /// snake_case name as a whole word inside the fn
    /// body. `(id, name)` pairs, form order, no dupes.
    /// Empty when unlinked or nothing is obvious — never
    /// guessed beyond the mention.
    pub touched: Vec<(String, String)>,
}

/// Derive every link for a form against its `.class`
/// source text (empty string = no class file yet, every
/// event unlinked). Order: form control order, then the
/// kind's event order (default event first).
pub fn derive_links(form: &Form, class_source: &str) -> Vec<FormLink> {
    let mut links = Vec::new();
    for control in &form.controls {
        for event in control.kind.events() {
            let handler = stub_fn_name_for(control, event);
            let body = handler_body(class_source, &handler);
            let touched = match &body {
                Some(body) => form
                    .controls
                    .iter()
                    .filter(|other| other.id != control.id)
                    .filter(|other| {
                        mentions(body, &other.name)
                            || mentions(body, &other.id)
                            || mentions(body, &snake_ident(&other.name))
                    })
                    .map(|other| (other.id.clone(), other.name.clone()))
                    .collect(),
                None => Vec::new(),
            };
            links.push(FormLink {
                control_id: control.id.clone(),
                control_name: control.name.clone(),
                event: event.to_string(),
                handler,
                linked: body.is_some(),
                touched,
            });
        }
    }
    links
}

/// The brace-matched body of `fn <handler>(...)` in the
/// source, or `None` when the fn does not exist. String
/// and char literals are not lexed — a brace inside a
/// string in a handler body can end the scan early,
/// which only ever *loses* touched mentions, never
/// invents them.
fn handler_body<'a>(source: &'a str, handler: &str) -> Option<&'a str> {
    let needle = format!("fn {handler}(");
    let start = source.find(&needle)? + needle.len();
    let open = source[start..].find('{')? + start;
    let mut depth = 0usize;
    for (i, ch) in source[open..].char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&source[open + 1..open + i]);
                }
            }
            _ => {}
        }
    }
    None
}

/// Whole-word identifier mention: `label1` matches in
/// `label1.set_text(..)` and `let x = label1;` but not
/// inside `label12` or `my_label1`.
fn mentions(body: &str, word: &str) -> bool {
    if word.is_empty() {
        return false;
    }
    let ident = |c: char| c.is_ascii_alphanumeric() || c == '_';
    body.match_indices(word).any(|(i, _)| {
        let before_ok = body[..i].chars().next_back().is_none_or(|c| !ident(c));
        let after_ok = body[i + word.len()..]
            .chars()
            .next()
            .is_none_or(|c| !ident(c));
        before_ok && after_ok
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::form::{Control, ControlKind};

    fn form() -> Form {
        let mut form = Form::new("FMain", 640, 480);
        form.controls
            .push(Control::new("c1", ControlKind::Button, "Button1", 10, 10));
        form.controls
            .push(Control::new("c2", ControlKind::Label, "Label1", 10, 60));
        form.controls
            .push(Control::new("c3", ControlKind::TextBox, "NameBox", 10, 110));
        form
    }

    #[test]
    fn links_derive_linked_unlinked_and_touched() {
        let source = "\
pub fn button1_click() {\n    label1.set_text(\"hi\");\n    let n = NameBox.text();\n}\n\
pub fn label1_click() {}\n";
        let links = derive_links(&form(), source);
        // Button: Click/MouseEnter/MouseLeave, default first.
        let click = &links[0];
        assert_eq!(click.control_name, "Button1");
        assert_eq!(click.event, "Click");
        assert_eq!(click.handler, "button1_click");
        assert!(click.linked);
        // Touched: Label1 via snake name, NameBox via name;
        // never the control itself.
        assert_eq!(
            click.touched,
            vec![
                ("c2".to_string(), "Label1".to_string()),
                ("c3".to_string(), "NameBox".to_string()),
            ]
        );
        // Unlinked events are present, flagged, no touches.
        let enter = &links[1];
        assert_eq!(enter.event, "MouseEnter");
        assert_eq!(enter.handler, "button1_mouse_enter");
        assert!(!enter.linked);
        assert!(enter.touched.is_empty());
        // Label1 Click linked with empty body: no touches.
        let label_click = links
            .iter()
            .find(|l| l.control_name == "Label1" && l.event == "Click")
            .unwrap();
        assert!(label_click.linked);
        assert!(label_click.touched.is_empty());
        // Every control x every event, nothing dropped.
        let expected: usize = form().controls.iter().map(|c| c.kind.events().len()).sum();
        assert_eq!(links.len(), expected);
    }

    #[test]
    fn links_no_class_source_all_unlinked() {
        let links = derive_links(&form(), "");
        assert!(!links.is_empty());
        assert!(links.iter().all(|l| !l.linked && l.touched.is_empty()));
    }

    #[test]
    fn links_mentions_are_whole_word_only() {
        // label12 / my_label1 must not count as Label1;
        // nested braces keep the body scan honest.
        let source = "pub fn button1_click() { if true { label12.hide(); } my_label1.show(); }\n\
                      pub fn name_box_change() { c2.set_text(\"x\"); }\n";
        let links = derive_links(&form(), source);
        assert!(links[0].linked);
        assert!(links[0].touched.is_empty(), "{:?}", links[0].touched);
        // Touched by id mention works.
        let change = links
            .iter()
            .find(|l| l.handler == "name_box_change")
            .unwrap();
        assert_eq!(change.touched, vec![("c2".to_string(), "Label1".into())]);
    }
}
