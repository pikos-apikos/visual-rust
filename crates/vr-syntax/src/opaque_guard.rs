use vr_spans::Span;

use crate::ast::UseTree;
use crate::lexer::match_rust_char_literal_end;

/// Returns true if `name` is a forbidden inline-assembly macro identifier.
pub fn is_forbidden_asm_ident(name: &str) -> bool {
    matches!(name, "asm" | "global_asm" | "naked_asm")
}

/// Validates that a `UseTree` does not import or alias inline assembly macros
/// (`asm`, `global_asm`, `naked_asm`).
pub fn validate_use_tree_no_asm(tree: &UseTree) -> Option<Span> {
    match tree {
        UseTree::Path(p) => p
            .segments
            .iter()
            .find(|(seg, _)| is_forbidden_asm_ident(seg))
            .map(|(_, sp)| *sp),
        UseTree::Alias { path, .. } => path
            .segments
            .iter()
            .find(|(seg, _)| is_forbidden_asm_ident(seg))
            .map(|(_, sp)| *sp),
        UseTree::Glob { prefix, .. } => prefix
            .segments
            .iter()
            .find(|(seg, _)| is_forbidden_asm_ident(seg))
            .map(|(_, sp)| *sp),
        UseTree::SelfRef { .. } => None,
        UseTree::Group { prefix, items, .. } => {
            if let Some(p) = prefix
                && let Some((_, sp)) = p
                    .segments
                    .iter()
                    .find(|(seg, _)| is_forbidden_asm_ident(seg))
            {
                return Some(*sp);
            }
            items.iter().find_map(validate_use_tree_no_asm)
        }
    }
}

/// Validates an opaque macro invocation path and raw token body against the
/// fail-closed Wave 4 security boundary (forbids `asm!`/`global_asm!`/`naked_asm!`,
/// `unsafe`, `extern`, `*const`, and `*mut`).
pub fn validate_opaque_macro(path: &[String], raw_tokens: &str) -> Option<&'static str> {
    if path.last().is_some_and(|s| is_forbidden_asm_ident(s)) {
        return Some("inline assembly macro (`asm!`/`global_asm!`/`naked_asm!`) is not supported");
    }
    scan_opaque_tokens(raw_tokens)
}

/// Validates an opaque Rust attribute token tree (`#[...]` / `#![...]`) against
/// the fail-closed security boundary (forbids `no_mangle`, `export_name`,
/// `link_section`, `link_name`, `unsafe`, `extern`, `*const`, `*mut`, and `asm!`).
pub fn validate_opaque_attr(raw_tokens: &str) -> Option<&'static str> {
    scan_opaque_tokens(raw_tokens)
}

fn scan_opaque_tokens(src: &str) -> Option<&'static str> {
    let bytes = src.as_bytes();
    let mut pos = 0usize;
    let mut prev_was_star = false;

    while pos < bytes.len() {
        let b = bytes[pos];

        // Skip whitespace
        if b.is_ascii_whitespace() {
            pos += 1;
            continue;
        }

        // Skip line comment (in Rust, only `\n` terminates `//`, never bare `\r`)
        if b == b'/' && bytes.get(pos + 1) == Some(&b'/') {
            pos += 2;
            while pos < bytes.len() && bytes[pos] != b'\n' {
                pos += 1;
            }
            continue;
        }

        // Skip nested block comment
        if b == b'/' && bytes.get(pos + 1) == Some(&b'*') {
            pos += 2;
            let mut depth = 1usize;
            while depth > 0 && pos < bytes.len() {
                if bytes[pos] == b'/' && bytes.get(pos + 1) == Some(&b'*') {
                    depth += 1;
                    pos += 2;
                } else if bytes[pos] == b'*' && bytes.get(pos + 1) == Some(&b'/') {
                    depth -= 1;
                    pos += 2;
                } else {
                    pos += 1;
                }
            }
            continue;
        }

        // Skip raw string literal r#"..."#, br#"..."#, or cr#"..."#
        if (b == b'r' || (matches!(b, b'b' | b'c') && bytes.get(pos + 1) == Some(&b'r')))
            && let Some(end) = skip_raw_string(bytes, pos)
        {
            prev_was_star = false;
            pos = end;
            continue;
        }

        // Skip byte/C string literal b"...", c"...", or string literal "..."
        if b == b'"' || (matches!(b, b'b' | b'c') && bytes.get(pos + 1) == Some(&b'"')) {
            prev_was_star = false;
            pos += if matches!(b, b'b' | b'c') { 2 } else { 1 };
            while pos < bytes.len() {
                let c = bytes[pos];
                pos += 1;
                if c == b'\\' {
                    if pos < bytes.len() {
                        pos += 1;
                    }
                } else if c == b'"' {
                    break;
                }
            }
            continue;
        }

        // Skip byte char literal b'...'
        if b == b'b' && bytes.get(pos + 1) == Some(&b'\'') {
            prev_was_star = false;
            if let Some(end) = match_rust_char_literal_end(src, pos + 1) {
                pos = end;
            } else {
                pos += 2;
            }
            continue;
        }

        // Skip char literal '...' or full lifetime token ('a, 'r, 'br, 'r#ident)
        if b == b'\'' {
            prev_was_star = false;
            if let Some(end) = match_rust_char_literal_end(src, pos) {
                pos = end;
            } else {
                pos += 1;
                if bytes.get(pos) == Some(&b'r')
                    && bytes.get(pos + 1) == Some(&b'#')
                    && src
                        .get(pos + 2..)
                        .and_then(|s| s.chars().next())
                        .is_some_and(|c| c == '_' || c.is_alphabetic())
                {
                    pos += 2;
                }
                if let Some(first) = src.get(pos..).and_then(|s| s.chars().next())
                    && (first == '_' || first.is_alphabetic())
                {
                    pos += first.len_utf8();
                    while let Some(c) = src.get(pos..).and_then(|s| s.chars().next()) {
                        if c == '_' || c.is_alphanumeric() {
                            pos += c.len_utf8();
                        } else {
                            break;
                        }
                    }
                }
            }
            continue;
        }

        // Skip numeric literal together with any trailing identifier suffix (e.g. 0r, 1_r, 0x1r)
        if b.is_ascii_digit() {
            prev_was_star = false;
            pos += 1;
            while let Some(c) = src.get(pos..).and_then(|s| s.chars().next()) {
                if c == '_' || c.is_alphanumeric() {
                    pos += c.len_utf8();
                } else {
                    break;
                }
            }
            continue;
        }

        if b == b'*' {
            prev_was_star = true;
            pos += 1;
            continue;
        }

        // Identifier or keyword (including raw identifier r#ident)
        let is_raw_ident = b == b'r'
            && bytes.get(pos + 1) == Some(&b'#')
            && src
                .get(pos + 2..)
                .and_then(|s| s.chars().next())
                .is_some_and(|c| c == '_' || c.is_alphabetic());
        if is_raw_ident {
            prev_was_star = false;
            pos += 2;
            let ident_start = pos;
            while let Some(c) = src.get(pos..).and_then(|s| s.chars().next()) {
                if c == '_' || c.is_alphanumeric() {
                    pos += c.len_utf8();
                } else {
                    break;
                }
            }
            let ident = &src[ident_start..pos];
            if matches!(
                ident,
                "no_mangle" | "export_name" | "link_section" | "link_name"
            ) {
                return Some("unsafe FFI/linker attribute is not supported");
            }
            if is_forbidden_asm_ident(ident) {
                return Some(
                    "inline assembly macro (`asm!`/`global_asm!`/`naked_asm!`) inside opaque Rust island is not supported",
                );
            }
            continue;
        }

        if let Some(first) = src.get(pos..).and_then(|s| s.chars().next())
            && (first == '_' || first.is_alphabetic())
        {
            let ident_start = pos;
            pos += first.len_utf8();
            while let Some(c) = src.get(pos..).and_then(|s| s.chars().next()) {
                if c == '_' || c.is_alphanumeric() {
                    pos += c.len_utf8();
                } else {
                    break;
                }
            }
            let ident = &src[ident_start..pos];

            if prev_was_star && matches!(ident, "const" | "mut") {
                return Some(
                    "raw pointer (`*const`/`*mut`) inside opaque Rust island is not supported",
                );
            }
            prev_was_star = false;

            if ident == "unsafe" {
                return Some("`unsafe` inside opaque Rust island is not supported");
            }
            if ident == "extern" {
                return Some("`extern` inside opaque Rust island is not supported");
            }
            if matches!(
                ident,
                "no_mangle" | "export_name" | "link_section" | "link_name"
            ) {
                return Some("unsafe FFI/linker attribute is not supported");
            }
            if is_forbidden_asm_ident(ident) {
                return Some(
                    "inline assembly macro (`asm!`/`global_asm!`/`naked_asm!`) inside opaque Rust island is not supported",
                );
            }
            continue;
        }

        prev_was_star = false;
        let step = src
            .get(pos..)
            .and_then(|s| s.chars().next())
            .map_or(1, char::len_utf8);
        pos += step;
    }

    None
}

fn skip_raw_string(bytes: &[u8], start: usize) -> Option<usize> {
    let mut pos = start;
    if matches!(bytes.get(pos), Some(b'b' | b'c')) {
        pos += 1;
    }
    if bytes.get(pos) != Some(&b'r') {
        return None;
    }
    pos += 1;
    let mut hashes = 0usize;
    while bytes.get(pos) == Some(&b'#') {
        hashes += 1;
        pos += 1;
    }
    if bytes.get(pos) != Some(&b'"') {
        return None;
    }
    pos += 1;
    while pos < bytes.len() {
        let c = bytes[pos];
        pos += 1;
        if c == b'"' {
            let mut matched = 0usize;
            while matched < hashes && bytes.get(pos + matched) == Some(&b'#') {
                matched += 1;
            }
            if matched == hashes {
                return Some(pos + hashes);
            }
        }
    }
    Some(pos)
}
