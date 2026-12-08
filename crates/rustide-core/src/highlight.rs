//! Minimal Rust syntax highlighter: tokenises a source string into
//! (byte span, token kind) pairs. The IDE uses it to colour the code
//! view; it is deliberately a lexer, not a parser.

/// Byte span [start, end) into the source.
pub type Span = (usize, usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    Keyword,
    Type,
    String,
    Comment,
    Number,
    Macro,
    Lifetime,
    Plain,
}

const KEYWORDS: &[&str] = &[
    "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern",
    "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub",
    "ref", "return", "self", "Self", "static", "struct", "super", "trait", "true", "type",
    "unsafe", "use", "where", "while",
];

const TYPES: &[&str] = &[
    "i8", "i16", "i32", "i64", "i128", "isize", "u8", "u16", "u32", "u64", "u128", "usize", "f32",
    "f64", "bool", "char", "str", "String", "Vec", "Option", "Result", "Box", "Rc", "Arc",
    "HashMap", "BTreeMap", "VecDeque", "Self",
];

fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

fn is_ident_continue(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Highlight `src`, returning (span, kind) tokens in source order.
/// Whitespace and punctuation come back as `Plain` only when they
/// sit between tokens — in practice the caller colours everything
/// else as plain text, so plain spans are emitted for identifiers
/// that are neither keyword nor type, and for punctuation runs.
pub fn highlight_rust(src: &str) -> Vec<(Span, TokenKind)> {
    let bytes = src.as_bytes();
    let mut out: Vec<(Span, TokenKind)> = Vec::new();
    let mut i = 0;
    let n = bytes.len();
    let push = |out: &mut Vec<(Span, TokenKind)>, start: usize, end: usize, kind: TokenKind| {
        if end > start {
            out.push(((start, end), kind));
        }
    };

    while i < n {
        let b = bytes[i];
        // Line comment.
        if b == b'/' && i + 1 < n && bytes[i + 1] == b'/' {
            let start = i;
            while i < n && bytes[i] != b'\n' {
                i += 1;
            }
            push(&mut out, start, i, TokenKind::Comment);
            continue;
        }
        // Block comment (nested).
        if b == b'/' && i + 1 < n && bytes[i + 1] == b'*' {
            let start = i;
            let mut depth = 0;
            while i + 1 < n {
                if bytes[i] == b'/' && bytes[i + 1] == b'*' {
                    depth += 1;
                    i += 2;
                } else if bytes[i] == b'*' && bytes[i + 1] == b'/' {
                    depth -= 1;
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    i += 1;
                }
            }
            push(&mut out, start, i, TokenKind::Comment);
            continue;
        }
        // String literal (plain, raw r#"..."#, byte b"..." — same scan).
        if b == b'"' || (b == b'r' && i + 1 < n && (bytes[i + 1] == b'"' || bytes[i + 1] == b'#')) {
            let start = i;
            if b == b'r' && bytes[i + 1] == b'#' {
                // Raw string: count the hashes.
                let mut hashes = 0;
                let mut j = i + 1;
                while j < n && bytes[j] == b'#' {
                    hashes += 1;
                    j += 1;
                }
                if j < n && bytes[j] == b'"' {
                    j += 1;
                    let mut closed = false;
                    while j < n {
                        if bytes[j] == b'"' {
                            let mut k = j + 1;
                            let mut h = 0;
                            while h < hashes && k < n && bytes[k] == b'#' {
                                h += 1;
                                k += 1;
                            }
                            if h == hashes {
                                j = k;
                                closed = true;
                                break;
                            }
                        }
                        j += 1;
                    }
                    i = if closed { j } else { n };
                    push(&mut out, start, i, TokenKind::String);
                    continue;
                }
                // Not a raw string after all; fall through to identifier.
            } else if b == b'"' {
                i += 1;
                while i < n {
                    if bytes[i] == b'\\' {
                        i += 2;
                    } else if bytes[i] == b'"' {
                        i += 1;
                        break;
                    } else {
                        i += 1;
                    }
                }
                push(&mut out, start, i, TokenKind::String);
                continue;
            }
            // `r` alone: treat as identifier below.
            if b == b'r' && bytes[i + 1] != b'"' && bytes[i + 1] != b'#' {
                // fall through
            } else if b == b'r' {
                // r"..." without hashes
                i += 1;
                while i < n && bytes[i] != b'"' {
                    i += 1;
                }
                if i < n {
                    i += 1;
                }
                push(&mut out, start, i, TokenKind::String);
                continue;
            }
        }
        // Character literal: 'x', '\n' — but not a lifetime ('a).
        if b == b'\'' && i + 1 < n && !is_ident_start(bytes[i + 1]) {
            let start = i;
            i += 1;
            if i < n && bytes[i] == b'\\' {
                i += 2;
            } else if i < n {
                i += 1;
            }
            if i < n && bytes[i] == b'\'' {
                i += 1;
            }
            push(&mut out, start, i, TokenKind::String);
            continue;
        }
        // Lifetime: 'a, 'static — but a single quoted character
        // followed by a closing quote is a char literal, not a
        // lifetime ('x' vs 'a in &'a str).
        if b == b'\'' && i + 1 < n && is_ident_start(bytes[i + 1]) {
            if i + 2 < n && bytes[i + 2] == b'\'' {
                let start = i;
                i += 3;
                push(&mut out, start, i, TokenKind::String);
                continue;
            }
            let start = i;
            i += 1;
            while i < n && is_ident_continue(bytes[i]) {
                i += 1;
            }
            push(&mut out, start, i, TokenKind::Lifetime);
            continue;
        }
        // Number literal.
        if b.is_ascii_digit() {
            let start = i;
            while i < n
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'.')
            {
                i += 1;
            }
            push(&mut out, start, i, TokenKind::Number);
            continue;
        }
        // Identifier / keyword / type / macro.
        if is_ident_start(b) {
            let start = i;
            while i < n && is_ident_continue(bytes[i]) {
                i += 1;
            }
            let word = &src[start..i];
            let kind = if KEYWORDS.contains(&word) {
                TokenKind::Keyword
            } else if TYPES.contains(&word) {
                TokenKind::Type
            } else if i < n && bytes[i] == b'!' {
                // macro invocation: name! — include the `!`.
                i += 1;
                TokenKind::Macro
            } else {
                TokenKind::Plain
            };
            push(&mut out, start, i, kind);
            continue;
        }
        // Anything else: one plain byte (whitespace, punctuation).
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(src: &str) -> Vec<(String, TokenKind)> {
        highlight_rust(src)
            .into_iter()
            .map(|((s, e), k)| (src[s..e].to_string(), k))
            .collect()
    }

    fn has(src: &str, word: &str, kind: TokenKind) -> bool {
        kinds(src).iter().any(|(w, k)| w == word && *k == kind)
    }

    #[test]
    fn keywords_highlighted() {
        let src = "fn main() { let x = 1; if x == 1 { return; } }";
        assert!(has(src, "fn", TokenKind::Keyword));
        assert!(has(src, "let", TokenKind::Keyword));
        assert!(has(src, "if", TokenKind::Keyword));
        assert!(has(src, "return", TokenKind::Keyword));
    }

    #[test]
    fn struct_and_types() {
        let src = "struct Point { x: i32, y: f64, name: String }";
        assert!(has(src, "struct", TokenKind::Keyword));
        assert!(has(src, "i32", TokenKind::Type));
        assert!(has(src, "f64", TokenKind::Type));
        assert!(has(src, "String", TokenKind::Type));
        assert!(has(src, "Point", TokenKind::Plain));
    }

    #[test]
    fn string_and_comment() {
        let src = "let s = \"hello \\\"world\\\"\"; // a comment\nlet t = \"x\";";
        assert!(has(src, "\"hello \\\"world\\\"\"", TokenKind::String));
        assert!(has(src, "// a comment", TokenKind::Comment));
    }

    #[test]
    fn block_comment() {
        let src = "/* one\n   two */ let x = 1;";
        assert!(has(src, "/* one\n   two */", TokenKind::Comment));
        assert!(has(src, "let", TokenKind::Keyword));
    }

    #[test]
    fn nested_block_comment() {
        let src = "/* outer /* inner */ still comment */ let x = 1;";
        assert!(has(
            src,
            "/* outer /* inner */ still comment */",
            TokenKind::Comment
        ));
    }

    #[test]
    fn numbers() {
        let src = "let a = 42; let b = 0xFF; let c = 1_000.5;";
        assert!(has(src, "42", TokenKind::Number));
        assert!(has(src, "0xFF", TokenKind::Number));
        assert!(has(src, "1_000.5", TokenKind::Number));
    }

    #[test]
    fn macros() {
        let src = "println!(\"hi\"); vec![1, 2];";
        assert!(has(src, "println!", TokenKind::Macro));
        assert!(has(src, "vec!", TokenKind::Macro));
    }

    #[test]
    fn lifetimes() {
        let src = "fn get<'a>(x: &'a str) -> &'a str { x }";
        assert!(has(src, "'a", TokenKind::Lifetime));
        assert!(!has(src, "'static", TokenKind::Lifetime));
        let src2 = "let f: &'static str = \"x\";";
        assert!(has(src2, "'static", TokenKind::Lifetime));
    }

    #[test]
    fn char_literal_not_lifetime() {
        let src = "let c = 'x'; let n = '\\n';";
        assert!(has(src, "'x'", TokenKind::String));
        assert!(has(src, "'\\n'", TokenKind::String));
    }

    #[test]
    fn raw_string() {
        let src = "let s = r#\"raw \"text\" here\"#;";
        assert!(has(src, "r#\"raw \"text\" here\"#", TokenKind::String));
    }

    #[test]
    fn spans_cover_source_in_order() {
        let src = "fn main() {\n    let s = \"hi\"; // done\n}\n";
        let tokens = highlight_rust(src);
        let mut prev_end = 0;
        for ((s, e), _) in &tokens {
            assert!(*s >= prev_end, "tokens out of order");
            assert!(*e > *s);
            assert!(*e <= src.len());
            prev_end = *e;
        }
    }

    #[test]
    fn empty_source() {
        assert!(highlight_rust("").is_empty());
    }

    #[test]
    fn sample_program() {
        let src = r#"// greeter
use std::collections::HashMap;

struct Greeter { name: String }

impl Greeter {
    fn greet(&self) -> String {
        format!("Hello, {}!", self.name)
    }
}

fn main() {
    let g = Greeter { name: "World".to_string() };
    let n = 42;
    println!("{}", g.greet());
}
"#;
        assert!(has(src, "// greeter", TokenKind::Comment));
        assert!(has(src, "use", TokenKind::Keyword));
        assert!(has(src, "struct", TokenKind::Keyword));
        assert!(has(src, "impl", TokenKind::Keyword));
        assert!(has(src, "String", TokenKind::Type));
        assert!(has(src, "\"World\"", TokenKind::String));
        assert!(has(src, "42", TokenKind::Number));
        assert!(has(src, "println!", TokenKind::Macro));
        assert!(has(src, "HashMap", TokenKind::Type));
    }
}
