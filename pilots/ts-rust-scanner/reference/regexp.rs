/// Regular expression literal scanning and slash disambiguation (native Rust reference).
use super::char_codes::is_regex_flag;
use super::unicode_properties::is_line_break_char;

pub fn scan_regex_literal(chars: &[char], start: usize) -> (usize, bool) {
    let total = chars.len();
    let mut pos = start + 1;
    let mut in_class = false;
    let mut closed = false;
    let mut failed = false;

    while pos < total && !closed && !failed {
        let c = chars[pos];
        if c == '\\' && pos + 1 < total && !is_line_break_char(chars[pos + 1]) {
            pos += 2;
        } else if c == '[' {
            in_class = true;
            pos += 1;
        } else if c == ']' {
            in_class = false;
            pos += 1;
        } else if c == '/' && !in_class {
            pos += 1;
            closed = true;
        } else if is_line_break_char(c) {
            failed = true;
        } else {
            pos += 1;
        }
    }

    if closed {
        while pos < total && is_regex_flag(chars[pos]) {
            pos += 1;
        }
    }

    (pos, closed)
}

pub fn ident_allows_regex(chars: &[char], start: usize, stop: usize) -> bool {
    let slice = &chars[start..stop];
    matches!(
        slice,
        ['r', 'e', 't', 'u', 'r', 'n']
            | ['t', 'y', 'p', 'e', 'o', 'f']
            | ['t', 'h', 'r', 'o', 'w']
            | ['c', 'a', 's', 'e']
            | ['i', 'n']
            | ['o', 'f']
    )
}
