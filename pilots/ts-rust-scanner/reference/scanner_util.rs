//! Position/line-offset index and ASCII case-folding utilities (native Rust reference).

pub fn compute_line_starts(chars: &[char]) -> Vec<usize> {
    let mut starts = vec![0];
    for (pos, &ch) in chars.iter().enumerate() {
        if ch == '\n' {
            starts.push(pos + 1);
        }
    }
    starts
}

pub fn line_col_at(starts: &[usize], pos: usize) -> (usize, usize) {
    let mut line_idx = 0usize;
    while line_idx + 1 < starts.len() && starts[line_idx + 1] <= pos {
        line_idx += 1;
    }
    let line_start = starts[line_idx];
    (line_idx + 1, pos - line_start + 1)
}

pub fn ascii_to_lower(ch: char) -> char {
    if ch.is_ascii_uppercase() {
        ch.to_ascii_lowercase()
    } else {
        ch
    }
}

pub fn fold_ascii_case(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        out.push(ascii_to_lower(ch));
    }
    out
}
