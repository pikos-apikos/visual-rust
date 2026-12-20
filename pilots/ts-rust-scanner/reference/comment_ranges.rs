/// Leading and trailing comment range extraction (native Rust reference).
use super::token_kinds::{CommentAttachment, CommentKind, CommentRange, ScanFault, ScanFaultKind};
use super::unicode_properties::{is_line_break_char, is_whitespace_char};

pub fn scan_single_line_comment(chars: &[char], start: usize) -> usize {
    let total = chars.len();
    let mut pos = start + 2;
    while pos < total && !is_line_break_char(chars[pos]) {
        pos += 1;
    }
    pos
}

pub fn scan_multi_line_comment(chars: &[char], start: usize) -> (usize, bool) {
    let total = chars.len();
    let mut pos = start + 2;
    let mut closed = false;
    while pos < total && !closed {
        if chars[pos] == '*' && pos + 1 < total && chars[pos + 1] == '/' {
            pos += 2;
            closed = true;
        } else {
            pos += 1;
        }
    }
    (pos, closed)
}

pub fn extract_comments(chars: &[char]) -> (Vec<CommentRange>, Vec<ScanFault>) {
    let total = chars.len();
    let mut pos = 0;
    let mut seen_code_on_line = false;
    let mut comments = Vec::new();
    let mut faults = Vec::new();

    while pos < total {
        let ch = chars[pos];
        if is_line_break_char(ch) {
            seen_code_on_line = false;
            pos += 1;
        } else if is_whitespace_char(ch) {
            pos += 1;
        } else if ch == '/' && pos + 1 < total && chars[pos + 1] == '/' {
            let stop = scan_single_line_comment(chars, pos);
            let attachment = if seen_code_on_line {
                CommentAttachment::Trailing
            } else {
                CommentAttachment::Leading
            };
            comments.push(CommentRange {
                kind: CommentKind::SingleLine,
                attachment,
                start: pos,
                stop,
                unterminated: false,
            });
            pos = stop;
        } else if ch == '/' && pos + 1 < total && chars[pos + 1] == '*' {
            let (stop, closed) = scan_multi_line_comment(chars, pos);
            let attachment = if seen_code_on_line {
                CommentAttachment::Trailing
            } else {
                CommentAttachment::Leading
            };
            comments.push(CommentRange {
                kind: CommentKind::MultiLine,
                attachment,
                start: pos,
                stop,
                unterminated: !closed,
            });
            if !closed {
                faults.push(ScanFault {
                    kind: ScanFaultKind::UnterminatedComment,
                    start: pos,
                    stop,
                });
            }
            pos = stop;
        } else if matches!(ch, '"' | '\'' | '`') {
            seen_code_on_line = true;
            let quote = ch;
            pos += 1;
            let mut closed = false;
            while pos < total && !closed {
                let c = chars[pos];
                if c == '\\' && pos + 1 < total {
                    pos += 2;
                } else if c == quote || (quote != '`' && is_line_break_char(c)) {
                    if c == quote {
                        pos += 1;
                    }
                    closed = true;
                } else {
                    pos += 1;
                }
            }
        } else {
            seen_code_on_line = true;
            pos += 1;
        }
    }

    (comments, faults)
}
