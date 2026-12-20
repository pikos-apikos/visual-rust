//! Character code predicates and deterministic FNV-add checksum helpers.

pub fn is_ascii_ws(ch: char) -> bool {
    ch == ' ' || ch == '\t' || ch == '\r' || ch == '\n'
}

pub fn is_line_break(ch: char) -> bool {
    ch == '\n' || ch == '\r'
}

pub fn is_ascii_digit(ch: char) -> bool {
    ch.is_ascii_digit()
}

pub fn is_hex_digit(ch: char) -> bool {
    ch.is_ascii_hexdigit()
}

pub fn is_ascii_ident_start(ch: char) -> bool {
    ch == '_' || ch == '$' || ch.is_ascii_alphabetic()
}

pub fn is_ascii_ident_part(ch: char) -> bool {
    is_ascii_ident_start(ch) || is_ascii_digit(ch)
}

pub fn is_regex_flag(ch: char) -> bool {
    matches!(ch, 'g' | 'i' | 'm' | 's' | 'u' | 'y' | 'd' | 'v')
}

pub fn is_single_punctuator(ch: char) -> bool {
    matches!(
        ch,
        '(' | ')'
            | '{'
            | '}'
            | '['
            | ']'
            | ';'
            | ','
            | '.'
            | ':'
            | '?'
            | '+'
            | '-'
            | '*'
            | '/'
            | '%'
            | '='
            | '<'
            | '>'
            | '!'
            | '&'
            | '|'
            | '^'
            | '~'
    )
}

pub fn mix_hash(state: u64, kind: u32, start: usize, stop: usize) -> u64 {
    let mut h = state;
    h = h.wrapping_mul(1099511628211).wrapping_add(u64::from(kind));
    h = h
        .wrapping_mul(1099511628211)
        .wrapping_add(u64::try_from(start).unwrap_or(0));
    h = h
        .wrapping_mul(1099511628211)
        .wrapping_add(u64::try_from(stop).unwrap_or(0));
    h
}
