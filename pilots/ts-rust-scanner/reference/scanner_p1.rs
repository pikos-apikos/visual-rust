/// Core lexical scanner pass (native Rust reference baseline).
use super::char_codes::{is_ascii_digit, is_hex_digit, is_single_punctuator, mix_hash};
use super::comment_ranges::{scan_multi_line_comment, scan_single_line_comment};
use super::regexp::{ident_allows_regex, scan_regex_literal};
use super::token_kinds::{
    CommentAttachment, CommentKind, CommentRange, LanguageVariant, ScanFault, ScanFaultKind,
    ScanResult, TokenKind, TokenRecord,
};
use super::unicode_properties::{
    is_ident_part, is_ident_start, is_line_break_char, is_whitespace_char,
};

pub fn scan_tokens(chars: &[char], variant: LanguageVariant, record_all: bool) -> ScanResult {
    let total = chars.len();
    let is_jsx = variant.is_jsx();
    let mut pos = 0usize;
    let mut allow_regex = true;
    let mut seen_code_on_line = false;
    let mut token_count = 0usize;
    let mut comment_count = 0usize;
    let mut fault_count = 0usize;
    let mut checksum = 14_695_981_039_346_656_037u64;
    let mut tokens = Vec::new();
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
            comment_count += 1;
            checksum = mix_hash(checksum, 90, pos, stop);
            if record_all {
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
            }
            pos = stop;
        } else if ch == '/' && pos + 1 < total && chars[pos + 1] == '*' {
            let (stop, closed) = scan_multi_line_comment(chars, pos);
            comment_count += 1;
            checksum = mix_hash(checksum, 91, pos, stop);
            if record_all {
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
            }
            if !closed {
                fault_count += 1;
                checksum = mix_hash(checksum, 99, pos, stop);
                if record_all {
                    faults.push(ScanFault {
                        kind: ScanFaultKind::UnterminatedComment,
                        start: pos,
                        stop,
                    });
                }
            }
            pos = stop;
        } else if ch == '/' && allow_regex {
            let start = pos;
            let (stop, closed) = scan_regex_literal(chars, start);
            seen_code_on_line = true;
            if closed {
                token_count += 1;
                checksum = mix_hash(checksum, 4, start, stop);
                if record_all {
                    tokens.push(TokenRecord {
                        kind: TokenKind::Regex,
                        start,
                        stop,
                        has_error: false,
                        unterminated: false,
                    });
                }
                allow_regex = false;
            } else {
                token_count += 1;
                fault_count += 1;
                checksum = mix_hash(checksum, 99, start, stop);
                if record_all {
                    tokens.push(TokenRecord {
                        kind: TokenKind::Invalid,
                        start,
                        stop,
                        has_error: true,
                        unterminated: true,
                    });
                    faults.push(ScanFault {
                        kind: ScanFaultKind::UnterminatedRegex,
                        start,
                        stop,
                    });
                }
                allow_regex = true;
            }
            pos = stop;
        } else if ch == '"' || ch == '\'' {
            let quote = ch;
            let start = pos;
            seen_code_on_line = true;
            pos += 1;
            let mut closed = false;
            let mut failed = false;
            while pos < total && !closed && !failed {
                let c = chars[pos];
                if c == '\\' && pos + 1 < total {
                    pos += 2;
                } else if c == quote {
                    pos += 1;
                    closed = true;
                } else if is_line_break_char(c) {
                    failed = true;
                } else {
                    pos += 1;
                }
            }
            if closed {
                token_count += 1;
                checksum = mix_hash(checksum, 3, start, pos);
                if record_all {
                    tokens.push(TokenRecord {
                        kind: TokenKind::StringLit,
                        start,
                        stop: pos,
                        has_error: false,
                        unterminated: false,
                    });
                }
                allow_regex = false;
            } else {
                token_count += 1;
                fault_count += 1;
                checksum = mix_hash(checksum, 99, start, pos);
                if record_all {
                    tokens.push(TokenRecord {
                        kind: TokenKind::Invalid,
                        start,
                        stop: pos,
                        has_error: true,
                        unterminated: true,
                    });
                    faults.push(ScanFault {
                        kind: ScanFaultKind::UnterminatedString,
                        start,
                        stop: pos,
                    });
                }
                allow_regex = true;
            }
        } else if ch == '`' {
            let start = pos;
            seen_code_on_line = true;
            pos += 1;
            let mut closed = false;
            while pos < total && !closed {
                let c = chars[pos];
                if c == '\\' && pos + 1 < total {
                    pos += 2;
                } else if c == '`' {
                    pos += 1;
                    closed = true;
                } else {
                    pos += 1;
                }
            }
            if closed {
                token_count += 1;
                checksum = mix_hash(checksum, 5, start, pos);
                if record_all {
                    tokens.push(TokenRecord {
                        kind: TokenKind::Template,
                        start,
                        stop: pos,
                        has_error: false,
                        unterminated: false,
                    });
                }
                allow_regex = false;
            } else {
                token_count += 1;
                fault_count += 1;
                checksum = mix_hash(checksum, 99, start, pos);
                if record_all {
                    tokens.push(TokenRecord {
                        kind: TokenKind::Invalid,
                        start,
                        stop: pos,
                        has_error: true,
                        unterminated: true,
                    });
                    faults.push(ScanFault {
                        kind: ScanFaultKind::UnterminatedTemplate,
                        start,
                        stop: pos,
                    });
                }
                allow_regex = true;
            }
        } else if is_ascii_digit(ch) {
            let start = pos;
            seen_code_on_line = true;
            pos += 1;
            if ch == '0' && pos < total && matches!(chars[pos], 'x' | 'X') {
                pos += 1;
                while pos < total && (is_hex_digit(chars[pos]) || chars[pos] == '_') {
                    pos += 1;
                }
            } else {
                while pos < total && (is_ascii_digit(chars[pos]) || chars[pos] == '_') {
                    pos += 1;
                }
                if pos + 1 < total && chars[pos] == '.' && is_ascii_digit(chars[pos + 1]) {
                    pos += 1;
                    while pos < total && (is_ascii_digit(chars[pos]) || chars[pos] == '_') {
                        pos += 1;
                    }
                }
            }
            token_count += 1;
            checksum = mix_hash(checksum, 2, start, pos);
            if record_all {
                tokens.push(TokenRecord {
                    kind: TokenKind::Numeric,
                    start,
                    stop: pos,
                    has_error: false,
                    unterminated: false,
                });
            }
            allow_regex = false;
        } else if is_ident_start(ch) {
            let start = pos;
            seen_code_on_line = true;
            pos += 1;
            while pos < total && is_ident_part(chars[pos]) {
                pos += 1;
            }
            token_count += 1;
            checksum = mix_hash(checksum, 1, start, pos);
            if record_all {
                tokens.push(TokenRecord {
                    kind: TokenKind::Identifier,
                    start,
                    stop: pos,
                    has_error: false,
                    unterminated: false,
                });
            }
            allow_regex = ident_allows_regex(chars, start, pos);
        } else if is_jsx
            && pos + 1 < total
            && ((ch == '<' && chars[pos + 1] == '/') || (ch == '/' && chars[pos + 1] == '>'))
        {
            let start = pos;
            seen_code_on_line = true;
            pos += 2;
            token_count += 1;
            checksum = mix_hash(checksum, 6, start, pos);
            if record_all {
                tokens.push(TokenRecord {
                    kind: TokenKind::JsxTag,
                    start,
                    stop: pos,
                    has_error: false,
                    unterminated: false,
                });
            }
            allow_regex = true;
        } else if matches!(ch, '=' | '!' | '<' | '>')
            && pos + 1 < total
            && (chars[pos + 1] == '=' || (ch == '=' && chars[pos + 1] == '>'))
        {
            let start = pos;
            seen_code_on_line = true;
            pos += 2;
            token_count += 1;
            checksum = mix_hash(checksum, 8, start, pos);
            if record_all {
                tokens.push(TokenRecord {
                    kind: TokenKind::Punctuator,
                    start,
                    stop: pos,
                    has_error: false,
                    unterminated: false,
                });
            }
            allow_regex = true;
        } else if is_single_punctuator(ch) {
            let start = pos;
            seen_code_on_line = true;
            pos += 1;
            token_count += 1;
            checksum = mix_hash(checksum, 8, start, pos);
            if record_all {
                tokens.push(TokenRecord {
                    kind: TokenKind::Punctuator,
                    start,
                    stop: pos,
                    has_error: false,
                    unterminated: false,
                });
            }
            allow_regex = !matches!(ch, ')' | ']');
        } else {
            let start = pos;
            seen_code_on_line = true;
            pos += 1;
            token_count += 1;
            fault_count += 1;
            checksum = mix_hash(checksum, 99, start, pos);
            if record_all {
                tokens.push(TokenRecord {
                    kind: TokenKind::Invalid,
                    start,
                    stop: pos,
                    has_error: true,
                    unterminated: false,
                });
                faults.push(ScanFault {
                    kind: ScanFaultKind::UnexpectedChar,
                    start,
                    stop: pos,
                });
            }
            allow_regex = true;
        }
    }

    token_count += 1;
    checksum = mix_hash(checksum, 0, total, total);
    if record_all {
        tokens.push(TokenRecord {
            kind: TokenKind::Eof,
            start: total,
            stop: total,
            has_error: false,
            unterminated: false,
        });
    }

    ScanResult {
        tokens,
        comments,
        faults,
        token_count,
        comment_count,
        fault_count,
        checksum,
    }
}
