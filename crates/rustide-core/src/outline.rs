//! File outline for the Explorer's Outline panel and the editor
//! breadcrumbs (UI restyle round): the top-level items of a Rust
//! source file — structs, fns, enums, traits, impl blocks and
//! their methods — with 1-based line spans, from `syn` (already a
//! core dependency, used by the AST injector).
//!
//! A file that does not parse (mid-typing, or not Rust at all)
//! yields an empty outline — the panels show nothing rather than
//! stale or invented entries. Only the items the user can see in
//! the file are listed; nothing is guessed from names.

use syn::spanned::Spanned;
use syn::Item;

/// What kind of item an outline row is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutlineKind {
    Struct,
    Fn,
    Enum,
    Trait,
    Impl,
    Mod,
    Const,
    Static,
    Type,
}

impl OutlineKind {
    /// Short label for the outline row (`struct App`, `fn update()`).
    pub fn label(self) -> &'static str {
        match self {
            OutlineKind::Struct => "struct",
            OutlineKind::Fn => "fn",
            OutlineKind::Enum => "enum",
            OutlineKind::Trait => "trait",
            OutlineKind::Impl => "impl",
            OutlineKind::Mod => "mod",
            OutlineKind::Const => "const",
            OutlineKind::Static => "static",
            OutlineKind::Type => "type",
        }
    }
}

/// One outline row: kind, name, and the 1-based line span the
/// item covers (inclusive), so the editor can jump to it and the
/// breadcrumbs can say which `fn` the cursor is in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutlineItem {
    pub kind: OutlineKind,
    pub name: String,
    pub line: usize,
    pub end_line: usize,
}

fn span_lines(item: &impl Spanned) -> (usize, usize) {
    let span = item.span();
    (span.start().line, span.end().line)
}

/// The top-level items of `source`, in source order. Impl blocks
/// contribute an `impl Type` row plus one `fn` row per method, so
/// the outline reads like the mockup's (`struct App`, `fn
/// update()`, `fn completion_list()`); inline modules contribute
/// their own items. Returns an empty list when the file does not
/// parse.
pub fn outline_items(source: &str) -> Vec<OutlineItem> {
    let Ok(file) = syn::parse_file(source) else {
        return Vec::new();
    };
    collect_items(&file.items)
}

fn collect_items(items: &[Item]) -> Vec<OutlineItem> {
    let mut out = Vec::new();
    for item in items {
        match item {
            Item::Struct(s) => {
                let (line, end_line) = span_lines(s);
                out.push(OutlineItem {
                    kind: OutlineKind::Struct,
                    name: s.ident.to_string(),
                    line,
                    end_line,
                });
            }
            Item::Fn(f) => {
                let (line, end_line) = span_lines(f);
                out.push(OutlineItem {
                    kind: OutlineKind::Fn,
                    name: f.sig.ident.to_string(),
                    line,
                    end_line,
                });
            }
            Item::Enum(e) => {
                let (line, end_line) = span_lines(e);
                out.push(OutlineItem {
                    kind: OutlineKind::Enum,
                    name: e.ident.to_string(),
                    line,
                    end_line,
                });
            }
            Item::Trait(t) => {
                let (line, end_line) = span_lines(t);
                out.push(OutlineItem {
                    kind: OutlineKind::Trait,
                    name: t.ident.to_string(),
                    line,
                    end_line,
                });
            }
            Item::Impl(i) => {
                let (line, end_line) = span_lines(i);
                out.push(OutlineItem {
                    kind: OutlineKind::Impl,
                    name: type_name(&i.self_ty),
                    line,
                    end_line,
                });
                for method in &i.items {
                    if let syn::ImplItem::Fn(m) = method {
                        let (mline, mend) = span_lines(m);
                        out.push(OutlineItem {
                            kind: OutlineKind::Fn,
                            name: m.sig.ident.to_string(),
                            line: mline,
                            end_line: mend,
                        });
                    }
                }
            }
            Item::Mod(m) => {
                let (line, end_line) = span_lines(m);
                out.push(OutlineItem {
                    kind: OutlineKind::Mod,
                    name: m.ident.to_string(),
                    line,
                    end_line,
                });
                if let Some((_, inner)) = &m.content {
                    out.extend(collect_items(inner));
                }
            }
            Item::Const(c) => {
                let (line, end_line) = span_lines(c);
                out.push(OutlineItem {
                    kind: OutlineKind::Const,
                    name: c.ident.to_string(),
                    line,
                    end_line,
                });
            }
            Item::Static(s) => {
                let (line, end_line) = span_lines(s);
                out.push(OutlineItem {
                    kind: OutlineKind::Static,
                    name: s.ident.to_string(),
                    line,
                    end_line,
                });
            }
            Item::Type(t) => {
                let (line, end_line) = span_lines(t);
                out.push(OutlineItem {
                    kind: OutlineKind::Type,
                    name: t.ident.to_string(),
                    line,
                    end_line,
                });
            }
            _ => {}
        }
    }
    out
}

/// The `fn` item whose line span contains 1-based `line`, if any
/// — the function the cursor is in, for the breadcrumbs. When
/// spans nest, the narrowest (latest-starting) match wins.
pub fn fn_at_line(items: &[OutlineItem], line: usize) -> Option<&OutlineItem> {
    items
        .iter()
        .filter(|it| it.kind == OutlineKind::Fn && line >= it.line && line <= it.end_line)
        .max_by_key(|it| it.line)
}

/// Short name for an `impl` self type (`App` for `impl App`,
/// `Vec<T>` for `impl Vec<T>`).
fn type_name(ty: &syn::Type) -> String {
    match ty {
        syn::Type::Path(p) => p
            .path
            .segments
            .last()
            .map(|s| s.ident.to_string())
            .unwrap_or_else(|| "…".to_string()),
        _ => "…".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"struct App {
    core: Core,
}

impl App {
    fn update(&mut self) {
        let x = 1;
    }

    fn completion_list(&self) {
    }
}

fn main() {
    println!("hi");
}

enum Colour { Red }
"#;

    #[test]
    fn outline_lists_struct_impl_methods_and_fns() {
        let items = outline_items(SAMPLE);
        let labels: Vec<String> = items
            .iter()
            .map(|it| format!("{} {}", it.kind.label(), it.name))
            .collect();
        assert_eq!(
            labels,
            vec![
                "struct App",
                "impl App",
                "fn update",
                "fn completion_list",
                "fn main",
                "enum Colour",
            ]
        );
        // `update` starts on line 6 and its body closes on line 8.
        let update = &items[2];
        assert_eq!(update.line, 6);
        assert_eq!(update.end_line, 8);
    }

    #[test]
    fn fn_at_line_finds_the_enclosing_function() {
        let items = outline_items(SAMPLE);
        // Line 7 is inside `update` (lines 6–8).
        assert_eq!(
            fn_at_line(&items, 7).map(|it| it.name.as_str()),
            Some("update")
        );
        // Line 15 is inside `main`.
        assert_eq!(
            fn_at_line(&items, 15).map(|it| it.name.as_str()),
            Some("main")
        );
        // Line 1 is the struct, not a fn.
        assert_eq!(fn_at_line(&items, 1), None);
    }

    #[test]
    fn unparseable_source_has_an_empty_outline() {
        assert!(outline_items("fn broken( {").is_empty());
        assert!(outline_items("this is not rust at all").is_empty());
        assert!(outline_items("").is_empty());
    }

    #[test]
    fn inline_module_items_are_included() {
        let items = outline_items("mod inner {\n    pub fn helper() {}\n}\n");
        let labels: Vec<String> = items
            .iter()
            .map(|it| format!("{} {}", it.kind.label(), it.name))
            .collect();
        assert_eq!(labels, vec!["mod inner", "fn helper"]);
    }
}
