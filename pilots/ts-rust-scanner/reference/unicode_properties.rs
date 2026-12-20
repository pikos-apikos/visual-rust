/// Unicode identifier, whitespace, line-break, and escape predicates (native Rust reference).
use super::char_codes::{is_ascii_ident_part, is_ascii_ident_start, is_ascii_ws, is_line_break};

pub fn is_ident_start(ch: char) -> bool {
    is_ascii_ident_start(ch) || ch.is_alphabetic()
}

pub fn is_ident_part(ch: char) -> bool {
    is_ascii_ident_part(ch) || ch.is_alphanumeric()
}

pub fn is_whitespace_char(ch: char) -> bool {
    is_ascii_ws(ch) || ch.is_whitespace()
}

pub fn is_line_break_char(ch: char) -> bool {
    is_line_break(ch)
}

pub fn is_valid_escape_lead(ch: char) -> bool {
    matches!(
        ch,
        'n' | 'r' | 't' | '\\' | '"' | '\'' | '`' | 'u' | 'x' | '0' | '/'
    )
}
