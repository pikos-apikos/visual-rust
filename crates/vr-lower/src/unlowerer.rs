use vr_spans::{Diagnostic, DiagnosticOrigin, Span};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnlowerError {
    pub diagnostics: Vec<Diagnostic>,
}

/// Deterministic `.rs -> .vr` unlowerer restricted to the supported M0 Rust image.
///
/// Unsupported Rust constructs return structured `UnsupportedRust` diagnostics
/// carrying exact `.rs` byte spans. Comments and string/character literals are
/// masked prior to scanning so literals like `println!("unsafe ")` or `// unsafe`
/// are never falsely flagged.
#[derive(Debug, Default)]
pub struct Unlowerer;

const UNSUPPORTED_KEYWORDS: &[(&str, &str)] = &[
    ("unsafe", "unsafe blocks, functions, traits, and impls"),
    ("extern", "extern blocks and ABIs"),
    ("mod", "nested mod declarations"),
    ("const", "const items and const generics"),
    ("static", "static items"),
    ("ref", "ref / ref mut pattern bindings"),
    ("loop", "loop expressions/statements"),
    ("dyn", "trait objects (dyn Trait)"),
];

impl Unlowerer {
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// Validates that `rs_source` lies within the supported M0 Rust image and unlowers it to `.vr`.
    ///
    /// # Errors
    /// Returns `UnlowerError` with structured `UnsupportedRust` diagnostics if any
    /// unsupported Rust construct is detected.
    pub fn unlower(&self, rs_source: &str) -> Result<String, UnlowerError> {
        let masked = mask_comments_and_literals(rs_source);
        let mut diagnostics = Vec::new();

        // 1. Word-boundary single-keyword scan over masked Rust source.
        for &(kw, description) in UNSUPPORTED_KEYWORDS {
            if let Some(span) = find_word(&masked, kw) {
                diagnostics.push(
                    Diagnostic::error(
                        DiagnosticOrigin::Unlower,
                        format!("UnsupportedRust: {description} are not supported in M0"),
                        span,
                    )
                    .with_code("VR3001"),
                );
            }
        }

        // 2. Multi-token constructs: `if let`, `for<`, `*const`, `*mut`, and type-position `impl`.
        if let Some(span) = find_two_words(&masked, "if", "let") {
            diagnostics.push(
                Diagnostic::error(
                    DiagnosticOrigin::Unlower,
                    "UnsupportedRust: if let expressions/statements are not supported in M0",
                    span,
                )
                .with_code("VR3001"),
            );
        }

        if let Some(span) = find_word_followed_by_char(&masked, "for", b'<') {
            diagnostics.push(
                Diagnostic::error(
                    DiagnosticOrigin::Unlower,
                    "UnsupportedRust: higher-ranked trait bounds (HRTBs) are not supported in M0",
                    span,
                )
                .with_code("VR3001"),
            );
        }

        for (kw, desc) in [
            ("const", "raw pointers (*const T)"),
            ("mut", "raw pointers (*mut T)"),
        ] {
            if let Some(span) = find_star_keyword(&masked, kw) {
                diagnostics.push(
                    Diagnostic::error(
                        DiagnosticOrigin::Unlower,
                        format!("UnsupportedRust: {desc} are not supported in M0"),
                        span,
                    )
                    .with_code("VR3001"),
                );
            }
        }

        if let Some(span) = find_type_position_impl(&masked) {
            diagnostics.push(
                Diagnostic::error(
                    DiagnosticOrigin::Unlower,
                    "UnsupportedRust: impl Trait existential types are not supported in M0",
                    span,
                )
                .with_code("VR3001"),
            );
        }

        if !diagnostics.is_empty() {
            diagnostics.sort_by_key(|d| d.spans.first().map_or(0, |s| s.span.start));
            return Err(UnlowerError { diagnostics });
        }

        if masked.trim().is_empty() {
            return Ok(String::new());
        }

        Err(UnlowerError {
            diagnostics: vec![
                Diagnostic::error(
                    DiagnosticOrigin::Unlower,
                    "UnsupportedRust: full Rust AST unlowering is scheduled for Milestone 1",
                    Span::new(0, rs_source.len()),
                )
                .with_code("VR3002"),
            ],
        })
    }
}

fn is_ident_char(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

fn is_word_boundary_left(src: &str, start: usize) -> bool {
    src.get(..start)
        .and_then(|prefix| prefix.chars().next_back())
        .is_none_or(|c| !is_ident_char(c))
}

fn is_word_boundary_right(src: &str, end: usize) -> bool {
    src.get(end..)
        .and_then(|suffix| suffix.chars().next())
        .is_none_or(|c| !is_ident_char(c))
}

fn find_word(src: &str, word: &str) -> Option<Span> {
    let mut search_from = 0;
    while let Some(rel) = src.get(search_from..)?.find(word) {
        let start = search_from + rel;
        let end = start + word.len();
        if is_word_boundary_left(src, start) && is_word_boundary_right(src, end) {
            return Some(Span::new(start, end));
        }
        search_from = start + 1;
    }
    None
}

fn find_two_words(src: &str, first: &str, second: &str) -> Option<Span> {
    let bytes = src.as_bytes();
    let mut search_from = 0;
    while let Some(rel) = src.get(search_from..)?.find(first) {
        let start = search_from + rel;
        let first_end = start + first.len();
        if is_word_boundary_left(src, start) && is_word_boundary_right(src, first_end) {
            let mut idx = first_end;
            while idx < bytes.len() && bytes[idx].is_ascii_whitespace() {
                idx += 1;
            }
            if src.get(idx..).is_some_and(|rest| rest.starts_with(second)) {
                let second_end = idx + second.len();
                if is_word_boundary_right(src, second_end) {
                    return Some(Span::new(start, second_end));
                }
            }
        }
        search_from = start + 1;
    }
    None
}

fn find_word_followed_by_char(src: &str, word: &str, ch: u8) -> Option<Span> {
    let bytes = src.as_bytes();
    let mut search_from = 0;
    while let Some(rel) = src.get(search_from..)?.find(word) {
        let start = search_from + rel;
        let end = start + word.len();
        if is_word_boundary_left(src, start) && is_word_boundary_right(src, end) {
            let mut idx = end;
            while idx < bytes.len() && bytes[idx].is_ascii_whitespace() {
                idx += 1;
            }
            if bytes.get(idx) == Some(&ch) {
                return Some(Span::new(start, idx + 1));
            }
        }
        search_from = start + 1;
    }
    None
}

fn find_star_keyword(src: &str, kw: &str) -> Option<Span> {
    let bytes = src.as_bytes();
    let mut search_from = 0;
    while let Some(rel) = src.get(search_from..)?.find('*') {
        let start = search_from + rel;
        let mut idx = start + 1;
        while idx < bytes.len() && bytes[idx].is_ascii_whitespace() {
            idx += 1;
        }
        if src.get(idx..).is_some_and(|rest| rest.starts_with(kw)) {
            let end = idx + kw.len();
            if is_word_boundary_right(src, end) {
                return Some(Span::new(start, end));
            }
        }
        search_from = start + 1;
    }
    None
}

fn find_type_position_impl(src: &str) -> Option<Span> {
    let bytes = src.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let after_marker = if bytes[i] == b':' && bytes.get(i + 1) != Some(&b':') {
            Some(i + 1)
        } else if bytes[i] == b'-' && bytes.get(i + 1) == Some(&b'>') {
            Some(i + 2)
        } else {
            None
        };
        if let Some(mut idx) = after_marker {
            while idx < bytes.len() && bytes[idx].is_ascii_whitespace() {
                idx += 1;
            }
            if src.get(idx..).is_some_and(|rest| rest.starts_with("impl")) {
                let end = idx + 4;
                if is_word_boundary_right(src, end) {
                    return Some(Span::new(idx, end));
                }
            }
        }
        i += 1;
    }
    None
}

/// Replaces the contents of Rust line comments, nested block comments, string
/// literals (including raw strings), and char literals with ASCII spaces while
/// preserving exact byte offsets.
fn mask_comments_and_literals(src: &str) -> String {
    let bytes = src.as_bytes();
    let mut out = bytes.to_vec();
    let mut i = 0;

    while i < bytes.len() {
        let b = bytes[i];
        let next = bytes.get(i + 1).copied();

        // Line comment: // ... \n
        if b == b'/' && next == Some(b'/') {
            while i < bytes.len() && bytes[i] != b'\n' {
                out[i] = b' ';
                i += 1;
            }
            continue;
        }

        // Nested block comment: /* ... */
        if b == b'/' && next == Some(b'*') {
            let mut depth: usize = 1;
            out[i] = b' ';
            out[i + 1] = b' ';
            i += 2;
            while i < bytes.len() && depth > 0 {
                if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
                    depth += 1;
                    out[i] = b' ';
                    out[i + 1] = b' ';
                    i += 2;
                } else if bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'/') {
                    depth -= 1;
                    out[i] = b' ';
                    out[i + 1] = b' ';
                    i += 2;
                } else {
                    if bytes[i] != b'\n' {
                        out[i] = b' ';
                    }
                    i += 1;
                }
            }
            continue;
        }

        // Raw string literal: r"...", r#"..."#, etc.
        if b == b'r' {
            let mut k = i + 1;
            while bytes.get(k) == Some(&b'#') {
                k += 1;
            }
            if bytes.get(k) == Some(&b'"') {
                let hashes = k - (i + 1);
                for slot in out.iter_mut().take(k + 1).skip(i) {
                    *slot = b' ';
                }
                i = k + 1;
                while i < bytes.len() {
                    let cur = bytes[i];
                    if cur != b'\n' {
                        out[i] = b' ';
                    }
                    i += 1;
                    if cur == b'"' {
                        let mut matched = 0;
                        while matched < hashes && bytes.get(i + matched) == Some(&b'#') {
                            matched += 1;
                        }
                        if matched == hashes {
                            for slot in out.iter_mut().take(i + hashes).skip(i) {
                                *slot = b' ';
                            }
                            i += hashes;
                            break;
                        }
                    }
                }
                continue;
            }
        }

        // Regular string literal: "..."
        if b == b'"' {
            out[i] = b' ';
            i += 1;
            while i < bytes.len() {
                let cur = bytes[i];
                if cur != b'\n' {
                    out[i] = b' ';
                }
                i += 1;
                if cur == b'\\' && i < bytes.len() {
                    if bytes[i] != b'\n' {
                        out[i] = b' ';
                    }
                    i += 1;
                } else if cur == b'"' {
                    break;
                }
            }
            continue;
        }

        // Char literal: 'a', '\'', '\n', '\u{...}' (avoiding Rust lifetimes like 'a)
        if b == b'\'' {
            if let Some(end_idx) = match_char_literal_end(bytes, i) {
                for slot in out.iter_mut().take(end_idx).skip(i) {
                    *slot = b' ';
                }
                i = end_idx;
                continue;
            }
        }

        i += 1;
    }

    String::from_utf8(out).unwrap_or_else(|_| " ".repeat(src.len()))
}

fn match_char_literal_end(bytes: &[u8], start: usize) -> Option<usize> {
    let first = *bytes.get(start + 1)?;
    if first == b'\\' {
        // Escaped char literal: '\'', '\n', '\x7f', '\u{...}'
        let escaped = *bytes.get(start + 2)?;
        if escaped == b'\'' && bytes.get(start + 3) == Some(&b'\'') {
            return Some(start + 4);
        }
        let mut idx = start + 3;
        while idx < bytes.len() && bytes[idx] != b'\n' {
            if bytes[idx] == b'\'' {
                return Some(idx + 1);
            }
            idx += 1;
        }
        None
    } else if bytes.get(start + 2) == Some(&b'\'') {
        Some(start + 3)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_unsupported_rust_with_exact_spans() {
        let rs = "fn bad() {\n    unsafe { }\n    if let Some(x) = opt { }\n}\n";
        let res = Unlowerer::new().unlower(rs);
        assert!(res.is_err());
        if let Err(UnlowerError { diagnostics }) = res {
            assert_eq!(diagnostics.len(), 2);
            assert_eq!(diagnostics[0].code.as_deref(), Some("VR3001"));
            assert!(diagnostics[0].message.contains("unsafe"));
            let unsafe_span = diagnostics[0].spans[0].span;
            assert_eq!(rs.get(unsafe_span.start..unsafe_span.end), Some("unsafe"));

            let if_let_span = diagnostics[1].spans[0].span;
            assert_eq!(rs.get(if_let_span.start..if_let_span.end), Some("if let"));
        }
    }

    #[test]
    fn rejects_newline_separated_unsafe_and_ref_patterns() {
        let rs = "fn f() { unsafe\n{} }\n";
        let res = Unlowerer::new().unlower(rs);
        assert!(res.is_err());
        if let Err(UnlowerError { diagnostics }) = res {
            assert_eq!(diagnostics.len(), 1);
            assert_eq!(diagnostics[0].code.as_deref(), Some("VR3001"));
            let span = diagnostics[0].spans[0].span;
            assert_eq!(rs.get(span.start..span.end), Some("unsafe"));
        }

        let rs_ref = "fn g(x: Option<i32>) { match x { Some(ref v) => {} None => {} } }\n";
        let res_ref = Unlowerer::new().unlower(rs_ref);
        assert!(matches!(
            res_ref,
            Err(UnlowerError { ref diagnostics })
                if diagnostics.len() == 1 && diagnostics[0].code.as_deref() == Some("VR3001")
        ));
    }

    #[test]
    fn ignores_unsupported_keywords_inside_comments_strings_and_escaped_char_quotes() {
        let rs = "\
// unsafe extern mod loop if let ref
/* nested /* unsafe */ comment */
fn ok() {
    let q = '\\'';
    println!(\"unsafe extern if let loop ref\");
    let raw = r#\"unsafe { }\"#;
}
";
        let res = Unlowerer::new().unlower(rs);
        // Should reach VR3002 (M1 AST unlowerer pending), NOT VR3001 (false unsafe match).
        assert!(matches!(
            res,
            Err(UnlowerError { ref diagnostics })
                if diagnostics.len() == 1 && diagnostics[0].code.as_deref() == Some("VR3002")
        ));
    }

    #[test]
    fn allows_empty_and_comment_only_module() {
        assert_eq!(
            Unlowerer::new().unlower("   \n// unsafe comment\n"),
            Ok(String::new())
        );
    }

    #[test]
    fn unicode_identifier_containing_keyword_is_not_falsely_flagged() {
        let rs = "fn main() { let \u{03b1}unsafe = 1; }";
        let res = Unlowerer::new().unlower(rs);
        assert!(matches!(
            res,
            Err(UnlowerError { ref diagnostics })
                if diagnostics.len() == 1 && diagnostics[0].code.as_deref() == Some("VR3002")
        ));
    }
}
