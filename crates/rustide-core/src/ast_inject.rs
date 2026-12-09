//! Surgical AST injection for event handlers (spec section 8).
//!
//! When the user double-clicks a widget on the Flex canvas, the IDE
//! must create the widget's `Message` match arm in the user-owned
//! logic file (`src/<form>.rs`) and jump the editor cursor inside
//! it — without touching anything else in that file.
//!
//! The spec's own caveat drives the implementation: `prettyplease`
//! strips standard comments when it re-serializes a whole file, so
//! the file is **never** rewritten through prettyplease. Instead:
//!
//! 1. Parse the file with `syn` and inject the new arm into the
//!    `match` inside `fn update` (a `VisitMut`, as the spec
//!    sketches), capturing the match expression's byte range in
//!    the original source (needs the `span-locations` feature of
//!    `proc-macro2`).
//! 2. Format *only the modified match expression* with
//!    prettyplease (wrapped in a dummy `fn`, then unwrapped and
//!    re-indented to the original match's indentation).
//! 3. Splice the formatted match back into the original text at
//!    its byte range. Every byte outside the match — including
//!    user comments — survives untouched.
//!
//! The injected arm body is `todo!()`, not a `// TODO` comment:
//! comments inside the injected arm would be stripped by
//! prettyplease in step 2 anyway.

use proc_macro2::Span;
use syn::spanned::Spanned;
use syn::{parse_quote, visit_mut::VisitMut, Arm, ExprMatch, File, ImplItemFn, Pat};

/// The user-owned logic file for a form, with the struct / message
/// names substituted. The AST injector targets the `match message`
/// block inside `update`; the `// IDE-INJECTED HANDLERS APPEAR
/// HERE` comment marks where arms go. Same shape as the scaffold
/// template (`scaffold::main_form_rs_content` delegates here for
/// `MainForm`).
pub fn user_logic_template(struct_name: &str, message_enum_name: &str) -> String {
    let stem = crate::scaffold::snake_stem(struct_name);
    let controller = format!("{struct_name}Controller");
    format!(
        "use crate::{stem}_ui::{{{struct_name}, {message_enum_name}}};\n\
         use cosmic::app::Task;\n\
         use cosmic::Element;\n\n\
         #[derive(Default)]\n\
         pub struct {controller} {{\n\
         \x20   pub ui: {struct_name},\n\
         }}\n\n\
         impl {controller} {{\n\
         \x20   pub fn view(&self) -> Element<'_, {message_enum_name}> {{\n\
         \x20       self.ui.view()\n\
         \x20   }}\n\n\
         \x20   pub fn update(&mut self, message: {message_enum_name}) -> Task<{message_enum_name}> {{\n\
         \x20       match message {{\n\
         \x20           // IDE-INJECTED HANDLERS APPEAR HERE\n\
         \x20       }}\n\
         \x20       Task::none()\n\
         \x20   }}\n\
         }}\n"
    )
}

/// Injector state: finds the first `fn update`, then the first
/// `match` inside it, and inserts the missing arm there.
struct MatchArmInjector {
    enum_name: String,
    variant_name: String,
    has_payload: bool,
    /// Byte range of the target `match` in the original source.
    match_range: Option<(usize, usize)>,
    /// The modified match expression, cloned after injection, so
    /// it can be formatted on its own.
    modified_match: Option<ExprMatch>,
    injected: bool,
    /// The arm was already present — nothing was injected.
    already_present: bool,
}

impl MatchArmInjector {
    fn arm_already_present(&self, expr_match: &ExprMatch) -> bool {
        expr_match.arms.iter().any(|arm| {
            let pat_str = quote::quote!(#arm.pat).to_string();
            pat_str.contains(&self.variant_name)
        })
    }
}

impl VisitMut for MatchArmInjector {
    fn visit_impl_item_fn_mut(&mut self, func: &mut ImplItemFn) {
        // Only `fn update`, and only the first one found — a file
        // with two `update` fns is the user's business, not ours.
        if func.sig.ident == "update" && self.match_range.is_none() {
            syn::visit_mut::visit_impl_item_fn_mut(self, func);
        }
    }

    fn visit_expr_match_mut(&mut self, expr_match: &mut ExprMatch) {
        // Only the first match inside `update`: the visitor also
        // reaches matches nested inside arms, which must not be
        // treated as the handler dispatch.
        if self.match_range.is_some() {
            return;
        }
        // Only a dispatch-style match counts: `match message`,
        // `match msg`, `match self.message` — a match on a method
        // call or a literal is some other logic. Descend into
        // those so a dispatch nested inside them is still found.
        if !matches!(expr_match.expr.as_ref(), syn::Expr::Path(_)) {
            syn::visit_mut::visit_expr_match_mut(self, expr_match);
            return;
        }
        let range = expr_match.span().byte_range();
        self.match_range = Some((range.start, range.end));
        if self.arm_already_present(expr_match) {
            self.already_present = true;
            return;
        }
        let enum_ident = syn::Ident::new(&self.enum_name, Span::call_site());
        let var_ident = syn::Ident::new(&self.variant_name, Span::call_site());
        let new_arm: Arm = if self.has_payload {
            parse_quote! {
                #enum_ident::#var_ident(value) => {
                    todo!()
                }
            }
        } else {
            parse_quote! {
                #enum_ident::#var_ident => {
                    todo!()
                }
            }
        };
        // Insert before a wildcard `_ =>` arm if present,
        // otherwise append at the end.
        if let Some(wild_pos) = expr_match
            .arms
            .iter()
            .position(|a| matches!(a.pat, Pat::Wild(_)))
        {
            expr_match.arms.insert(wild_pos, new_arm);
        } else {
            expr_match.arms.push(new_arm);
        }
        self.injected = true;
        self.modified_match = Some(expr_match.clone());
    }
}

/// Ensure the `Enum::Variant` match arm exists in `fn update` of
/// `source`.
///
/// Returns `(new_source, target_line)` where `target_line` is the
/// **0-based line index** of the line containing the arm's
/// `todo!()` — the editor cursor goes there. When the arm
/// already exists, the source is returned unchanged and
/// `target_line` points at the existing arm's `todo!()` line.
///
/// Only the `match` block is reformatted; every other byte of the
/// file (including comments) is preserved verbatim. Errors when
/// the file does not parse, has no `fn update`, or `update`
/// contains no `match` expression.
pub fn ensure_handler_exists(
    source: &str,
    enum_name: &str,
    variant_name: &str,
    has_payload: bool,
) -> Result<(String, usize), syn::Error> {
    let mut syntax_tree: File = syn::parse_str(source)?;
    let mut injector = MatchArmInjector {
        enum_name: enum_name.to_string(),
        variant_name: variant_name.to_string(),
        has_payload,
        match_range: None,
        modified_match: None,
        injected: false,
        already_present: false,
    };
    injector.visit_file_mut(&mut syntax_tree);
    let Some((start, end)) = injector.match_range else {
        // Distinguish "no fn update at all" from "update exists
        // but has no match" in the error message.
        let has_update = syntax_tree.items.iter().any(|item| match item {
            syn::Item::Impl(imp) => imp
                .items
                .iter()
                .any(|i| matches!(i, syn::ImplItem::Fn(f) if f.sig.ident == "update")),
            _ => false,
        });
        return Err(if has_update {
            syn::Error::new(
                Span::call_site(),
                "no `match` expression inside `fn update` — cannot inject handler",
            )
        } else {
            syn::Error::new(
                Span::call_site(),
                "no `fn update` found in this file — cannot inject handler",
            )
        });
    };
    if injector.already_present {
        // Nothing to change: point at the existing arm's body.
        let needle = format!("{enum_name}::{variant_name}");
        let target_line = line_after_needle(source, start, &needle);
        return Ok((source.to_string(), target_line));
    }
    if !injector.injected {
        // The visitor found a match but did not inject — this
        // cannot happen (already_present covers the other case),
        // but fail loudly rather than silently returning the
        // source unchanged.
        return Err(syn::Error::new(
            Span::call_site(),
            "internal error: match found but no arm injected",
        ));
    }
    let modified = injector.modified_match.expect("injected implies a match");
    // Format just the modified match: wrap it in a dummy fn so
    // prettyplease has a File to unparse, then unwrap it again.
    let wrapped: File = parse_quote! {
        fn __rustide_tmp() {
            #modified
        }
    };
    let formatted = prettyplease::unparse(&wrapped);
    let mut formatted_lines: Vec<&str> = formatted.lines().collect();
    // Drop the dummy fn's first line (`fn __rustide_tmp() {`)
    // and its closing `}`.
    if formatted_lines.len() >= 2 {
        formatted_lines.remove(0);
        formatted_lines.pop();
    }
    // The wrapped match is indented 4 spaces by prettyplease;
    // re-indent it to the original match's indentation in the
    // source file (usually 8 spaces, inside `impl` + `fn`).
    // NOTE: the splice point `start` is the `match` keyword
    // itself, so the original line's leading whitespace is
    // already in `source[..start]` — the FIRST line of the
    // replacement gets no indent prepended, only the lines after
    // it do. (Getting this wrong double-indents the `match`
    // line: 8 preserved spaces + 8 prepended ones.)
    let orig_indent = indentation_of_byte(source, start);
    let mut reindented = String::new();
    for (i, line) in formatted_lines.iter().enumerate() {
        let stripped = line.strip_prefix("    ").unwrap_or(line);
        if stripped.trim().is_empty() {
            reindented.push('\n');
        } else {
            if i > 0 {
                reindented.push_str(&orig_indent);
            }
            reindented.push_str(stripped);
            reindented.push('\n');
        }
    }
    // The splice replaces the original match text (which has no
    // trailing newline — it ends at `}`) with the formatted
    // match, minus the trailing newline we added.
    let replacement = reindented.strip_suffix('\n').unwrap_or(&reindented);
    let mut new_source = String::with_capacity(source.len() + replacement.len());
    new_source.push_str(&source[..start]);
    new_source.push_str(replacement);
    new_source.push_str(&source[end..]);
    let needle = format!("{enum_name}::{variant_name}");
    let target_line = line_after_needle(&new_source, start, &needle);
    Ok((new_source, target_line))
}

/// Leading whitespace of the source line containing `byte_offset`.
fn indentation_of_byte(source: &str, byte_offset: usize) -> String {
    let line_start = source[..byte_offset.min(source.len())]
        .rfind('\n')
        .map(|i| i + 1)
        .unwrap_or(0);
    let line = &source[line_start..];
    let indent_len = line.len() - line.trim_start_matches([' ', '\t']).len();
    line[..indent_len].to_string()
}

/// 0-based line index of the line the editor cursor should land
/// on for the arm whose pattern is on the first line at or after
/// `from_byte` containing `needle`: that line itself when it
/// already contains the `todo!()` body — prettyplease collapses
/// a single-expression block arm (`=> { todo!() }`) onto one
/// line, so arm and body share it — otherwise the line after it
/// (the body line of a multi-line arm).
fn line_after_needle(source: &str, from_byte: usize, needle: &str) -> usize {
    let mut line_idx = 0usize;
    let mut byte_pos = 0usize;
    for line in source.lines() {
        let line_end = byte_pos + line.len();
        if line_end >= from_byte && line.contains(needle) {
            if line.contains("todo!()") {
                return line_idx;
            }
            return line_idx + 1;
        }
        byte_pos = line_end + 1; // +1 for the '\n'
        line_idx += 1;
    }
    line_idx.saturating_sub(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The scaffold's user logic file shape: an `update` with an
    /// empty match and a marker comment.
    fn sample_logic() -> String {
        user_logic_template("LoginForm", "LoginFormMessage")
    }

    #[test]
    fn injects_missing_arm_and_points_cursor_inside_it() {
        let src = sample_logic();
        let (out, target) =
            ensure_handler_exists(&src, "LoginFormMessage", "LoginClicked", false).expect("inject");
        assert!(out.contains("LoginFormMessage::LoginClicked"));
        assert!(out.contains("todo!()"));
        // Target line is the line holding todo!() (0-based).
        // prettyplease collapses the single-expression arm onto
        // one line, so the arm pattern shares the line.
        let target_text = out.lines().nth(target).unwrap();
        assert!(target_text.contains("LoginFormMessage::LoginClicked"));
        assert!(target_text.contains("todo!()"));
        // And it parses.
        syn::parse_str::<syn::File>(&out).expect("injected file parses");
        // The marker comment is still there (it was inside the
        // match, prettyplease drops comments — the marker is
        // expected to be gone; what matters is the code around it).
        assert!(out.contains("Task::none()"));
    }

    #[test]
    fn injects_payload_arm_with_value_binding() {
        let src = sample_logic();
        let (out, target) =
            ensure_handler_exists(&src, "LoginFormMessage", "UsernameChanged", true)
                .expect("inject");
        assert!(out.contains("LoginFormMessage::UsernameChanged(value)"));
        let target_text = out.lines().nth(target).unwrap();
        assert!(target_text.contains("todo!()"));
        syn::parse_str::<syn::File>(&out).expect("injected file parses");
    }

    #[test]
    fn existing_arm_is_not_duplicated() {
        let src = sample_logic();
        let (once, _) =
            ensure_handler_exists(&src, "LoginFormMessage", "LoginClicked", false).expect("inject");
        let (twice, target) =
            ensure_handler_exists(&once, "LoginFormMessage", "LoginClicked", false)
                .expect("second call");
        assert_eq!(twice, once, "second call must not change anything");
        assert_eq!(
            once.matches("LoginFormMessage::LoginClicked").count(),
            1,
            "exactly one arm"
        );
        assert!(twice.lines().nth(target).unwrap().contains("todo!()"));
    }

    #[test]
    fn arm_goes_before_the_wildcard_arm() {
        let src = "use crate::login_form_ui::{LoginForm, LoginFormMessage};\n\
             \n\
             pub struct LoginFormController {\n\
             \x20   pub ui: LoginForm,\n\
             }\n\n\
             impl LoginFormController {\n\
             \x20   pub fn update(&mut self, message: LoginFormMessage) {\n\
             \x20       match message {\n\
             \x20           LoginFormMessage::UsernameChanged(value) => {\n\
             \x20               self.ui.username = value;\n\
             \x20           }\n\
             \x20           _ => {}\n\
             \x20       }\n\
             \x20   }\n\
             }\n";
        let (out, _) =
            ensure_handler_exists(src, "LoginFormMessage", "LoginClicked", false).expect("inject");
        let pos_new = out.find("LoginFormMessage::LoginClicked").unwrap();
        let pos_wild = out.find("_ =>").unwrap();
        assert!(pos_new < pos_wild, "new arm must precede the wildcard");
        assert!(out.contains("self.ui.username = value;"));
        syn::parse_str::<syn::File>(&out).expect("injected file parses");
    }

    #[test]
    fn user_comments_elsewhere_survive_byte_identical() {
        // The whole point of the splice: comments outside the
        // match must come out exactly as they went in.
        let src = "// My precious header comment — do not eat me.\n\
             // Copyright 2026, all rights reserved.\n\
             use crate::login_form_ui::{LoginForm, LoginFormMessage};\n\
             \n\
             /// Controller docs.\n\
             pub struct LoginFormController {\n\
             \x20   pub ui: LoginForm, // the form state\n\
             }\n\n\
             impl LoginFormController {\n\
             \x20   // update() handles every message from the form.\n\
             \x20   pub fn update(&mut self, message: LoginFormMessage) {\n\
             \x20       match message {\n\
             \x20           _ => {}\n\
             \x20       }\n\
             \x20       // trailing note after the match\n\
             \x20       Task::none()\n\
             \x20   }\n\
             }\n";
        let (out, _) =
            ensure_handler_exists(src, "LoginFormMessage", "LoginClicked", false).expect("inject");
        for fragment in [
            "// My precious header comment — do not eat me.",
            "// Copyright 2026, all rights reserved.",
            "/// Controller docs.",
            "pub ui: LoginForm, // the form state",
            "// update() handles every message from the form.",
            "// trailing note after the match",
        ] {
            assert!(
                out.contains(fragment),
                "comment lost: {fragment}\n---\n{out}"
            );
        }
        syn::parse_str::<syn::File>(&out).expect("injected file parses");
    }

    #[test]
    fn no_update_fn_is_an_error() {
        let src = "pub struct Foo;\nimpl Foo {\n    pub fn view(&self) {}\n}\n";
        let err = ensure_handler_exists(src, "Msg", "Clicked", false).unwrap_err();
        assert!(err.to_string().contains("fn update"));
    }

    #[test]
    fn update_without_a_match_is_an_error() {
        let src = "pub struct Foo;\nimpl Foo {\n    pub fn update(&mut self, m: Msg) {}\n}\n";
        let err = ensure_handler_exists(src, "Msg", "Clicked", false).unwrap_err();
        assert!(err.to_string().contains("match"));
    }

    #[test]
    fn unparseable_source_is_an_error() {
        let err = ensure_handler_exists("this is not rust at all {{{", "Msg", "Clicked", false)
            .unwrap_err();
        assert!(!err.to_string().is_empty());
    }

    #[test]
    fn user_logic_template_matches_scaffold_shape() {
        let tpl = user_logic_template("MainForm", "MainFormMessage");
        assert!(tpl.contains("pub struct MainFormController"));
        assert!(tpl.contains("use crate::main_form_ui::{MainForm, MainFormMessage};"));
        assert!(tpl.contains("IDE-INJECTED HANDLERS APPEAR HERE"));
        syn::parse_str::<syn::File>(&tpl).expect("template parses");
        // Injection into the template works end to end.
        let (out, target) =
            ensure_handler_exists(&tpl, "MainFormMessage", "BtnPressed", false).expect("inject");
        assert!(out.lines().nth(target).unwrap().contains("todo!()"));
    }
}
