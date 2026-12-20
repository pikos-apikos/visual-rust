/// Context-sensitive rescanning helpers (native Rust reference baseline).
use super::regexp::scan_regex_literal;
use super::token_kinds::{LanguageVariant, ScanFault, ScanFaultKind, TokenKind, TokenRecord};

pub fn rescan_slash_token(chars: &[char], start: usize) -> (TokenRecord, Option<ScanFault>) {
    let total = chars.len();
    if start >= total || chars[start] != '/' {
        return (
            TokenRecord {
                kind: TokenKind::Invalid,
                start,
                stop: start,
                has_error: true,
                unterminated: false,
            },
            None,
        );
    }

    let (stop, closed) = scan_regex_literal(chars, start);
    if closed {
        return (
            TokenRecord {
                kind: TokenKind::Regex,
                start,
                stop,
                has_error: false,
                unterminated: false,
            },
            None,
        );
    }

    (
        TokenRecord {
            kind: TokenKind::Invalid,
            start,
            stop,
            has_error: true,
            unterminated: true,
        },
        Some(ScanFault {
            kind: ScanFaultKind::UnterminatedRegex,
            start,
            stop,
        }),
    )
}

pub fn rescan_template_continuation(
    chars: &[char],
    start: usize,
) -> (TokenRecord, Option<ScanFault>) {
    let total = chars.len();
    if start >= total || chars[start] != '}' {
        return (
            TokenRecord {
                kind: TokenKind::Invalid,
                start,
                stop: start,
                has_error: true,
                unterminated: false,
            },
            None,
        );
    }

    let mut pos = start + 1;
    let mut closed = false;
    while pos < total && !closed {
        let c = chars[pos];
        if c == '\\' && pos + 1 < total {
            pos += 2;
        } else if c == '`' {
            pos += 1;
            closed = true;
        } else if c == '$' && pos + 1 < total && chars[pos + 1] == '{' {
            pos += 2;
            closed = true;
        } else {
            pos += 1;
        }
    }

    if closed {
        return (
            TokenRecord {
                kind: TokenKind::Template,
                start,
                stop: pos,
                has_error: false,
                unterminated: false,
            },
            None,
        );
    }

    (
        TokenRecord {
            kind: TokenKind::Invalid,
            start,
            stop: pos,
            has_error: true,
            unterminated: true,
        },
        Some(ScanFault {
            kind: ScanFaultKind::UnterminatedTemplate,
            start,
            stop: pos,
        }),
    )
}

pub fn rescan_jsx_text(
    chars: &[char],
    start: usize,
    variant: LanguageVariant,
) -> Option<TokenRecord> {
    if !variant.is_jsx() {
        return None;
    }
    let total = chars.len();
    if start >= total {
        return None;
    }
    let mut pos = start;
    while pos < total && chars[pos] != '<' && chars[pos] != '{' {
        pos += 1;
    }
    if pos == start {
        return None;
    }
    Some(TokenRecord {
        kind: TokenKind::JsxText,
        start,
        stop: pos,
        has_error: false,
        unterminated: false,
    })
}
