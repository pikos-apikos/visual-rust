use vr_spans::{Diagnostic, DiagnosticOrigin, Span};

use crate::token::{Keyword, PathRootKind, Token, TokenKind, is_rust_raw_forbidden};

/// Output of lexing a `.vr` source buffer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LexOutput {
    pub tokens: Vec<Token>,
    pub diagnostics: Vec<Diagnostic>,
}

/// Deterministic, zero-panic lexer for Visual Rust (`.vr`) M0.
#[derive(Debug)]
pub struct Lexer<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
    delim_stack: Vec<u8>,
    tokens: Vec<Token>,
    diagnostics: Vec<Diagnostic>,
}

impl<'a> Lexer<'a> {
    #[must_use]
    pub fn new(src: &'a str) -> Self {
        Self {
            src,
            bytes: src.as_bytes(),
            pos: 0,
            delim_stack: Vec::new(),
            tokens: Vec::new(),
            diagnostics: Vec::new(),
        }
    }

    #[must_use]
    pub fn tokenize(mut self) -> LexOutput {
        while let Some(b) = self.peek_byte() {
            match b {
                b' ' | b'\t' => {
                    self.pos += 1;
                }
                b'\r' => {
                    let start = self.pos;
                    self.pos += 1;
                    if self.peek_byte() == Some(b'\n') {
                        self.pos += 1;
                    }
                    self.tokens
                        .push(Token::new(TokenKind::Newline, Span::new(start, self.pos)));
                }
                b'\n' => {
                    let start = self.pos;
                    self.pos += 1;
                    self.tokens
                        .push(Token::new(TokenKind::Newline, Span::new(start, self.pos)));
                }
                b'/' if self.peek_byte_at(1) == Some(b'/') => {
                    self.lex_line_or_doc_comment();
                }
                b'/' if self.peek_byte_at(1) == Some(b'*') => {
                    self.skip_block_comment();
                }
                b'#' if self.peek_byte_at(1) == Some(b'[')
                    || (self.peek_byte_at(1) == Some(b'!')
                        && self.peek_byte_at(2) == Some(b'[')) =>
                {
                    self.lex_opaque_attribute();
                }
                b'r' if self.is_raw_string_start() => {
                    self.lex_raw_string();
                }
                b'b' if self.peek_byte_at(1) == Some(b'r') && self.is_raw_byte_string_start() => {
                    self.lex_raw_byte_string_error();
                }
                b'b' if self.peek_byte_at(1) == Some(b'\'') => {
                    self.lex_byte_char();
                }
                b'b' if self.peek_byte_at(1) == Some(b'"') => {
                    self.lex_byte_string();
                }
                b'`' => {
                    self.lex_escaped_ident();
                }
                b'"' => {
                    self.lex_string();
                }
                b'\'' => {
                    self.lex_char_or_label();
                }
                b'0'..=b'9' => {
                    self.lex_number();
                }
                _ if self.peek_char().is_some_and(is_ident_start_char) => {
                    self.lex_ident_or_keyword();
                }
                _ => {
                    self.lex_punctuation();
                }
            }
        }

        let eof = Span::point(self.src.len());
        self.tokens.push(Token::new(TokenKind::Eof, eof));

        LexOutput {
            tokens: self.tokens,
            diagnostics: self.diagnostics,
        }
    }

    fn peek_byte(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn peek_byte_at(&self, offset: usize) -> Option<u8> {
        self.bytes.get(self.pos.saturating_add(offset)).copied()
    }

    fn peek_char(&self) -> Option<char> {
        self.src.get(self.pos..)?.chars().next()
    }

    fn is_raw_string_start(&self) -> bool {
        let mut offset = 1;
        while self.peek_byte_at(offset) == Some(b'#') {
            offset += 1;
        }
        self.peek_byte_at(offset) == Some(b'"')
    }

    fn is_raw_byte_string_start(&self) -> bool {
        let mut offset = 2;
        while self.peek_byte_at(offset) == Some(b'#') {
            offset += 1;
        }
        self.peek_byte_at(offset) == Some(b'"')
    }

    fn followed_by_colon_colon_on_line(&self) -> bool {
        let mut idx = self.pos;
        while let Some(&b) = self.bytes.get(idx) {
            if b == b' ' || b == b'\t' {
                idx += 1;
            } else {
                break;
            }
        }
        self.bytes.get(idx) == Some(&b':') && self.bytes.get(idx + 1) == Some(&b':')
    }

    fn lex_raw_byte_string_error(&mut self) {
        let start = self.pos;
        self.pos += 2; // "br"
        let mut hashes = 0usize;
        while self.peek_byte() == Some(b'#') {
            hashes += 1;
            self.pos += 1;
        }
        if self.peek_byte() == Some(b'"') {
            self.pos += 1;
            while let Some(b) = self.peek_byte() {
                self.pos += 1;
                if b == b'"' {
                    let mut matched = 0usize;
                    while matched < hashes && self.peek_byte() == Some(b'#') {
                        matched += 1;
                        self.pos += 1;
                    }
                    if matched == hashes {
                        break;
                    }
                }
            }
        }
        self.diagnostics.push(
            Diagnostic::error(
                DiagnosticOrigin::Lexer,
                "raw byte string literals (`br\"...\"`) are not supported",
                Span::new(start, self.pos),
            )
            .with_code("VR0007"),
        );
    }

    fn lex_byte_char(&mut self) {
        let start = self.pos;
        self.pos += 2; // b'
        let mut closed = false;
        let mut non_ascii = false;
        while let Some(b) = self.peek_byte() {
            match b {
                b'\\' => {
                    self.pos += 1;
                    if let Some(esc) = self.peek_byte() {
                        if !esc.is_ascii() {
                            non_ascii = true;
                        }
                        self.pos += 1;
                    }
                }
                b'\'' => {
                    self.pos += 1;
                    closed = true;
                    break;
                }
                b'\n' | b'\r' => break,
                other => {
                    if !other.is_ascii() {
                        non_ascii = true;
                    }
                    self.pos += 1;
                }
            }
        }
        let span = Span::new(start, self.pos);
        if !closed {
            self.diagnostics.push(
                Diagnostic::error(DiagnosticOrigin::Lexer, "unterminated byte literal", span)
                    .with_code("VR0003"),
            );
            return;
        }
        if non_ascii {
            self.diagnostics.push(
                Diagnostic::error(
                    DiagnosticOrigin::Lexer,
                    "byte literal must contain only ASCII characters",
                    span,
                )
                .with_code("VR0003"),
            );
            return;
        }
        let text = self.src.get(start..self.pos).unwrap_or_default().to_owned();
        self.tokens.push(Token::new(TokenKind::ByteLit(text), span));
    }

    fn lex_byte_string(&mut self) {
        let start = self.pos;
        self.pos += 2; // b"
        let mut closed = false;
        let mut non_ascii = false;
        while let Some(b) = self.peek_byte() {
            match b {
                b'\\' => {
                    self.pos += 1;
                    if let Some(esc) = self.peek_byte() {
                        if !esc.is_ascii() {
                            non_ascii = true;
                        }
                        self.pos += 1;
                    }
                }
                b'"' => {
                    self.pos += 1;
                    closed = true;
                    break;
                }
                other => {
                    if !other.is_ascii() {
                        non_ascii = true;
                    }
                    self.pos += 1;
                }
            }
        }
        let span = Span::new(start, self.pos);
        if !closed {
            self.diagnostics.push(
                Diagnostic::error(
                    DiagnosticOrigin::Lexer,
                    "unterminated byte string literal",
                    span,
                )
                .with_code("VR0002"),
            );
            return;
        }
        if non_ascii {
            self.diagnostics.push(
                Diagnostic::error(
                    DiagnosticOrigin::Lexer,
                    "byte string literal must contain only ASCII characters",
                    span,
                )
                .with_code("VR0002"),
            );
            return;
        }
        let text = self.src.get(start..self.pos).unwrap_or_default().to_owned();
        self.tokens.push(Token::new(TokenKind::ByteLit(text), span));
    }

    fn lex_escaped_ident(&mut self) {
        let start = self.pos;
        self.pos += 1; // opening '`'
        let inner_start = self.pos;
        let mut closed = false;
        while let Some(b) = self.peek_byte() {
            if b == b'`' {
                let inner_end = self.pos;
                self.pos += 1; // closing '`'
                closed = true;
                let span = Span::new(start, self.pos);
                let inner = self.src.get(inner_start..inner_end).unwrap_or_default();
                let valid_chars = {
                    let mut chars = inner.chars();
                    match chars.next() {
                        Some(first) if is_ident_start_char(first) => {
                            chars.all(is_ident_continue_char)
                        }
                        _ => false,
                    }
                };
                if inner.is_empty() || !valid_chars {
                    self.diagnostics.push(
                        Diagnostic::error(
                            DiagnosticOrigin::Lexer,
                            format!("invalid backtick-escaped identifier `{inner}`"),
                            span,
                        )
                        .with_code("VR0008"),
                    );
                } else if is_rust_raw_forbidden(inner) {
                    self.diagnostics.push(
                        Diagnostic::error(
                            DiagnosticOrigin::Lexer,
                            format!("identifier `{inner}` cannot be backtick-escaped"),
                            span,
                        )
                        .with_code("VR0008"),
                    );
                } else {
                    self.tokens
                        .push(Token::new(TokenKind::EscapedIdent(inner.to_owned()), span));
                }
                break;
            }
            if b == b'\n' || b == b'\r' {
                break;
            }
            if let Some(ch) = self.peek_char() {
                self.pos += ch.len_utf8();
            } else {
                self.pos += 1;
            }
        }
        if !closed {
            self.diagnostics.push(
                Diagnostic::error(
                    DiagnosticOrigin::Lexer,
                    "unterminated backtick-escaped identifier",
                    Span::new(start, self.pos),
                )
                .with_code("VR0008"),
            );
        }
    }

    fn lex_opaque_attribute(&mut self) {
        let hash_start = self.pos;
        self.pos += 1;
        self.tokens
            .push(Token::new(TokenKind::Hash, Span::new(hash_start, self.pos)));
        if self.peek_byte() == Some(b'!') {
            let bang_start = self.pos;
            self.pos += 1;
            self.tokens
                .push(Token::new(TokenKind::Bang, Span::new(bang_start, self.pos)));
        }
        self.lex_opaque_delimited(b'[', b']', TokenKind::LBracket, TokenKind::RBracket);
    }

    fn try_lex_opaque_macro_body(&mut self) -> bool {
        let mut lookahead = self.pos;
        loop {
            match self.bytes.get(lookahead) {
                Some(b' ' | b'\t' | b'\r' | b'\n') => {
                    lookahead += 1;
                }
                Some(b'/') if self.bytes.get(lookahead + 1) == Some(&b'/') => {
                    lookahead += 2;
                    while let Some(&c) = self.bytes.get(lookahead) {
                        if c == b'\n' {
                            break;
                        }
                        lookahead += 1;
                    }
                }
                Some(b'/') if self.bytes.get(lookahead + 1) == Some(&b'*') => {
                    lookahead += 2;
                    let mut depth: usize = 1;
                    while depth > 0 && lookahead < self.bytes.len() {
                        if self.bytes.get(lookahead) == Some(&b'/')
                            && self.bytes.get(lookahead + 1) == Some(&b'*')
                        {
                            depth += 1;
                            lookahead += 2;
                        } else if self.bytes.get(lookahead) == Some(&b'*')
                            && self.bytes.get(lookahead + 1) == Some(&b'/')
                        {
                            depth -= 1;
                            lookahead += 2;
                        } else {
                            lookahead += 1;
                        }
                    }
                    if depth > 0 {
                        return false;
                    }
                }
                _ => break,
            }
        }
        let Some(&delim) = self.bytes.get(lookahead) else {
            return false;
        };
        let Some((open, close, open_kind, close_kind)) = (match delim {
            b'(' => Some((b'(', b')', TokenKind::LParen, TokenKind::RParen)),
            b'[' => Some((b'[', b']', TokenKind::LBracket, TokenKind::RBracket)),
            b'{' => Some((b'{', b'}', TokenKind::LBrace, TokenKind::RBrace)),
            _ => None,
        }) else {
            return false;
        };
        self.pos = lookahead;
        self.lex_opaque_delimited(open, close, open_kind, close_kind);
        true
    }

    /// Captures a balanced Rust token tree verbatim inside opaque delimiters
    /// (`#[...]`, `#![...]`, `path!(...)`, `path![...]`, `path!{...}`), without
    /// emitting `.vr` keyword-collision or semicolon diagnostics.
    fn lex_opaque_delimited(
        &mut self,
        open: u8,
        close: u8,
        open_kind: TokenKind,
        close_kind: TokenKind,
    ) {
        let open_start = self.pos;
        self.pos += 1;
        self.tokens
            .push(Token::new(open_kind, Span::new(open_start, self.pos)));

        let body_start = self.pos;
        let mut depth: usize = 1;

        while let Some(b) = self.peek_byte() {
            // Line comment inside opaque Rust block (in Rust, only `\n` terminates `//`)
            if b == b'/' && self.peek_byte_at(1) == Some(b'/') {
                self.pos += 2;
                while let Some(c) = self.peek_byte() {
                    if c == b'\n' {
                        break;
                    }
                    self.pos += 1;
                }
                continue;
            }
            // Nested block comment inside opaque Rust block
            if b == b'/' && self.peek_byte_at(1) == Some(b'*') {
                self.pos += 2;
                let mut comment_depth: usize = 1;
                while comment_depth > 0 && self.pos < self.bytes.len() {
                    if self.peek_byte() == Some(b'/') && self.peek_byte_at(1) == Some(b'*') {
                        comment_depth += 1;
                        self.pos += 2;
                    } else if self.peek_byte() == Some(b'*') && self.peek_byte_at(1) == Some(b'/') {
                        comment_depth -= 1;
                        self.pos += 2;
                    } else {
                        self.pos += 1;
                    }
                }
                continue;
            }
            // Raw string inside opaque Rust block: r#"..."#, br#"..."#, cr#"..."#
            let raw_prefix_len = if b == b'r' && self.is_raw_string_start() {
                Some(1usize)
            } else if matches!(b, b'b' | b'c') && self.peek_byte_at(1) == Some(b'r') {
                let mut offset = 2usize;
                while self.peek_byte_at(offset) == Some(b'#') {
                    offset += 1;
                }
                if self.peek_byte_at(offset) == Some(b'"') {
                    Some(2usize)
                } else {
                    None
                }
            } else {
                None
            };
            if let Some(prefix_len) = raw_prefix_len {
                self.pos += prefix_len;
                let mut hashes: usize = 0;
                while self.peek_byte() == Some(b'#') {
                    hashes += 1;
                    self.pos += 1;
                }
                if self.peek_byte() == Some(b'"') {
                    self.pos += 1;
                }
                while let Some(cur) = self.peek_byte() {
                    self.pos += 1;
                    if cur == b'"' {
                        let mut matched = 0;
                        while matched < hashes && self.peek_byte_at(matched) == Some(b'#') {
                            matched += 1;
                        }
                        if matched == hashes {
                            self.pos += hashes;
                            break;
                        }
                    }
                }
                continue;
            }
            // String literal (including b"..." and c"...") inside opaque Rust block
            if b == b'"' || (matches!(b, b'b' | b'c') && self.peek_byte_at(1) == Some(b'"')) {
                self.pos += if matches!(b, b'b' | b'c') { 2 } else { 1 };
                while let Some(cur) = self.peek_byte() {
                    self.pos += 1;
                    if cur == b'\\' {
                        if self.peek_byte().is_some() {
                            self.pos += 1;
                        }
                    } else if cur == b'"' {
                        break;
                    }
                }
                continue;
            }
            // Byte char literal b'...' inside opaque Rust block
            if b == b'b' && self.peek_byte_at(1) == Some(b'\'') {
                if let Some(end_idx) = match_rust_char_literal_end(self.src, self.pos + 1) {
                    self.pos = end_idx;
                } else {
                    self.pos += 2;
                }
                continue;
            }
            // Raw identifier r#ident inside opaque Rust block
            if b == b'r'
                && self.peek_byte_at(1) == Some(b'#')
                && self
                    .src
                    .get(self.pos + 2..)
                    .and_then(|s| s.chars().next())
                    .is_some_and(is_ident_start_char)
            {
                self.pos += 2;
                while let Some(ch) = self.peek_char() {
                    if is_ident_continue_char(ch) {
                        self.pos += ch.len_utf8();
                    } else {
                        break;
                    }
                }
                continue;
            }
            // Consume whole identifiers so mid-identifier `r`/`b`/`c` cannot trigger string prefixes
            if let Some(ch) = self.peek_char()
                && is_ident_start_char(ch)
            {
                self.pos += ch.len_utf8();
                while let Some(c) = self.peek_char() {
                    if is_ident_continue_char(c) {
                        self.pos += c.len_utf8();
                    } else {
                        break;
                    }
                }
                continue;
            }
            // Consume numeric literals together with any trailing identifier suffix (e.g. 0r, 1_r, 0x1r)
            if b.is_ascii_digit() {
                self.pos += 1;
                while let Some(c) = self.peek_char() {
                    if is_ident_continue_char(c) {
                        self.pos += c.len_utf8();
                    } else {
                        break;
                    }
                }
                continue;
            }
            // Char literal or full Rust lifetime token ('a, 'r, 'br, 'r#ident) inside opaque Rust block
            if b == b'\'' {
                if let Some(end_idx) = match_rust_char_literal_end(self.src, self.pos) {
                    self.pos = end_idx;
                } else {
                    self.pos += 1;
                    if self.peek_byte() == Some(b'r')
                        && self.peek_byte_at(1) == Some(b'#')
                        && self
                            .src
                            .get(self.pos + 2..)
                            .and_then(|s| s.chars().next())
                            .is_some_and(is_ident_start_char)
                    {
                        self.pos += 2;
                    }
                    if let Some(ch) = self.peek_char()
                        && is_ident_start_char(ch)
                    {
                        self.pos += ch.len_utf8();
                        while let Some(c) = self.peek_char() {
                            if is_ident_continue_char(c) {
                                self.pos += c.len_utf8();
                            } else {
                                break;
                            }
                        }
                    }
                }
                continue;
            }

            if b == open {
                depth += 1;
                self.pos += 1;
                continue;
            }
            if b == close {
                depth -= 1;
                if depth == 0 {
                    let body_end = self.pos;
                    let body = self
                        .src
                        .get(body_start..body_end)
                        .unwrap_or_default()
                        .to_owned();
                    self.tokens.push(Token::new(
                        TokenKind::OpaqueRust(body),
                        Span::new(body_start, body_end),
                    ));
                    let close_start = self.pos;
                    self.pos += 1;
                    self.tokens
                        .push(Token::new(close_kind, Span::new(close_start, self.pos)));
                    return;
                }
                self.pos += 1;
                continue;
            }
            self.pos += 1;
        }

        self.diagnostics.push(
            Diagnostic::error(
                DiagnosticOrigin::Lexer,
                "unterminated opaque Rust token tree",
                Span::new(open_start, self.pos),
            )
            .with_code("VR0007"),
        );
    }

    fn lex_line_or_doc_comment(&mut self) {
        let start = self.pos;
        let third = self.peek_byte_at(2);
        let fourth = self.peek_byte_at(3);
        let doc_kind = match (third, fourth) {
            // `////` is a regular comment, not a doc comment (matches Rust).
            (Some(b'/'), Some(b'/')) => None,
            (Some(b'/'), _) => Some(false),
            (Some(b'!'), _) => Some(true),
            _ => None,
        };

        self.pos += 2;
        while let Some(b) = self.peek_byte() {
            if b == b'\n' || b == b'\r' {
                break;
            }
            self.pos += 1;
        }

        if let Some(is_inner) = doc_kind {
            let text = self.src.get(start..self.pos).unwrap_or_default().to_owned();
            self.tokens.push(Token::new(
                TokenKind::DocComment { is_inner, text },
                Span::new(start, self.pos),
            ));
        }
    }

    fn skip_block_comment(&mut self) {
        let start = self.pos;
        let is_doc_outer = self.peek_byte_at(2) == Some(b'*')
            && !matches!(self.peek_byte_at(3), Some(b'*' | b'/'));
        let is_doc_inner = self.peek_byte_at(2) == Some(b'!');
        self.pos += 2;
        let mut depth: usize = 1;
        while depth > 0 {
            match (self.peek_byte(), self.peek_byte_at(1)) {
                (Some(b'/'), Some(b'*')) => {
                    depth += 1;
                    self.pos += 2;
                }
                (Some(b'*'), Some(b'/')) => {
                    depth -= 1;
                    self.pos += 2;
                }
                (Some(_), _) => {
                    self.pos += 1;
                }
                (None, _) => {
                    self.diagnostics.push(
                        Diagnostic::error(
                            DiagnosticOrigin::Lexer,
                            "unterminated block comment",
                            Span::new(start, self.pos),
                        )
                        .with_code("VR0001"),
                    );
                    return;
                }
            }
        }
        if is_doc_outer || is_doc_inner {
            let body = self
                .src
                .get(start + 3..self.pos.saturating_sub(2))
                .unwrap_or_default();
            let prefix = if is_doc_inner { "//!" } else { "///" };
            let span = Span::new(start, self.pos);
            for line in body.lines() {
                let trimmed = line.trim().trim_start_matches('*').trim();
                let text = if trimmed.is_empty() {
                    prefix.to_owned()
                } else {
                    format!("{prefix} {trimmed}")
                };
                self.tokens.push(Token::new(
                    TokenKind::DocComment {
                        is_inner: is_doc_inner,
                        text,
                    },
                    span,
                ));
            }
        }
    }

    fn lex_raw_string(&mut self) {
        let start = self.pos;
        self.pos += 1; // 'r'
        let mut hashes: usize = 0;
        while self.peek_byte() == Some(b'#') {
            hashes += 1;
            self.pos += 1;
        }
        if self.peek_byte() == Some(b'"') {
            self.pos += 1;
        }

        let mut closed = false;
        while let Some(b) = self.peek_byte() {
            self.pos += 1;
            if b == b'"' {
                let mut matched = 0;
                while matched < hashes && self.peek_byte_at(matched) == Some(b'#') {
                    matched += 1;
                }
                if matched == hashes {
                    self.pos += hashes;
                    closed = true;
                    break;
                }
            }
        }

        if closed {
            let text = self.src.get(start..self.pos).unwrap_or_default().to_owned();
            self.tokens.push(Token::new(
                TokenKind::StringLit(text),
                Span::new(start, self.pos),
            ));
        } else {
            self.diagnostics.push(
                Diagnostic::error(
                    DiagnosticOrigin::Lexer,
                    "unterminated raw string literal",
                    Span::new(start, self.pos),
                )
                .with_code("VR0002"),
            );
        }
    }

    fn lex_string(&mut self) {
        let start = self.pos;
        self.pos += 1; // opening '"'
        let mut closed = false;
        while let Some(b) = self.peek_byte() {
            match b {
                b'\\' => {
                    self.pos += 1;
                    if self.peek_byte().is_some() {
                        self.pos += 1;
                    }
                }
                b'"' => {
                    self.pos += 1;
                    closed = true;
                    break;
                }
                _ => {
                    self.pos += 1;
                }
            }
        }

        if closed {
            let text = self.src.get(start..self.pos).unwrap_or_default().to_owned();
            self.tokens.push(Token::new(
                TokenKind::StringLit(text),
                Span::new(start, self.pos),
            ));
        } else {
            self.diagnostics.push(
                Diagnostic::error(
                    DiagnosticOrigin::Lexer,
                    "unterminated string literal",
                    Span::new(start, self.pos),
                )
                .with_code("VR0002"),
            );
        }
    }

    fn lex_char_or_label(&mut self) {
        let start = self.pos;
        // Leading `'` begins Label(ident) iff followed by ident-start + ident-continue
        // and the next byte is NOT `'`.
        if let Some(after_quote) = self.src.get(start + 1..)
            && let Some(first_ch) = after_quote.chars().next()
            && is_ident_start_char(first_ch)
        {
            let mut end = start + 1 + first_ch.len_utf8();
            while let Some(rest) = self.src.get(end..) {
                if let Some(ch) = rest.chars().next()
                    && is_ident_continue_char(ch)
                {
                    end += ch.len_utf8();
                } else {
                    break;
                }
            }
            if self.bytes.get(end) != Some(&b'\'') {
                let name = self.src.get(start + 1..end).unwrap_or_default().to_owned();
                self.pos = end;
                self.tokens
                    .push(Token::new(TokenKind::Label(name), Span::new(start, end)));
                return;
            }
        }
        self.lex_char();
    }

    fn lex_char(&mut self) {
        let start = self.pos;
        self.pos += 1; // opening '\''
        let mut closed = false;
        while let Some(b) = self.peek_byte() {
            match b {
                b'\\' => {
                    self.pos += 1;
                    if self.peek_byte().is_some() {
                        self.pos += 1;
                    }
                }
                b'\'' => {
                    self.pos += 1;
                    closed = true;
                    break;
                }
                b'\n' | b'\r' => break,
                _ => {
                    self.pos += 1;
                }
            }
        }

        if closed {
            let text = self.src.get(start..self.pos).unwrap_or_default().to_owned();
            self.tokens.push(Token::new(
                TokenKind::CharLit(text),
                Span::new(start, self.pos),
            ));
        } else {
            self.diagnostics.push(
                Diagnostic::error(
                    DiagnosticOrigin::Lexer,
                    "unterminated character literal",
                    Span::new(start, self.pos),
                )
                .with_code("VR0003"),
            );
        }
    }

    fn lex_number(&mut self) {
        let start = self.pos;
        let mut is_float = false;
        let mut is_prefixed_radix = false;

        if self.peek_byte() == Some(b'0')
            && matches!(
                self.peek_byte_at(1),
                Some(b'x' | b'X' | b'o' | b'O' | b'b' | b'B')
            )
        {
            is_prefixed_radix = true;
            self.pos += 2;
            while let Some(b) = self.peek_byte() {
                if b.is_ascii_hexdigit() || b == b'_' {
                    self.pos += 1;
                } else {
                    break;
                }
            }
        } else {
            while let Some(b) = self.peek_byte() {
                if b.is_ascii_digit() || b == b'_' {
                    self.pos += 1;
                } else {
                    break;
                }
            }
            if self.peek_byte() == Some(b'.')
                && self.peek_byte_at(1).is_some_and(|n| n.is_ascii_digit())
            {
                is_float = true;
                self.pos += 1;
                while let Some(b) = self.peek_byte() {
                    if b.is_ascii_digit() || b == b'_' {
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
            }
            if matches!(self.peek_byte(), Some(b'e' | b'E')) {
                is_float = true;
                self.pos += 1;
                if matches!(self.peek_byte(), Some(b'+' | b'-')) {
                    self.pos += 1;
                }
                while let Some(b) = self.peek_byte() {
                    if b.is_ascii_digit() || b == b'_' {
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
            }
        }

        let suffix_start = self.pos;
        while let Some(b) = self.peek_byte() {
            if b.is_ascii_alphanumeric() || b == b'_' {
                self.pos += 1;
            } else {
                break;
            }
        }
        if !is_prefixed_radix
            && let Some(suffix) = self.src.get(suffix_start..self.pos)
            && matches!(suffix, "f32" | "f64")
        {
            is_float = true;
        }

        let text = self.src.get(start..self.pos).unwrap_or_default().to_owned();
        let kind = if is_float {
            TokenKind::FloatLit(text)
        } else {
            TokenKind::IntLit(text)
        };
        self.tokens
            .push(Token::new(kind, Span::new(start, self.pos)));
    }

    fn lex_ident_or_keyword(&mut self) {
        let start = self.pos;
        while let Some(ch) = self.peek_char() {
            if is_ident_continue_char(ch) {
                self.pos += ch.len_utf8();
            } else {
                break;
            }
        }
        let span = Span::new(start, self.pos);
        let text = self.src.get(start..self.pos).unwrap_or_default();

        if text == "_" {
            self.tokens.push(Token::new(TokenKind::Underscore, span));
            return;
        }
        if text == "true" {
            self.tokens.push(Token::new(TokenKind::BoolLit(true), span));
            return;
        }
        if text == "false" {
            self.tokens
                .push(Token::new(TokenKind::BoolLit(false), span));
            return;
        }
        if text == "crate" && self.followed_by_colon_colon_on_line() {
            self.tokens
                .push(Token::new(TokenKind::PathRoot(PathRootKind::Crate), span));
            return;
        }
        if text == "super" && self.followed_by_colon_colon_on_line() {
            self.tokens
                .push(Token::new(TokenKind::PathRoot(PathRootKind::Super), span));
            return;
        }
        if text == "static"
            && self
                .tokens
                .last()
                .is_some_and(|t| t.kind == TokenKind::Keyword(Keyword::Lifetime))
        {
            self.tokens
                .push(Token::new(TokenKind::Ident(text.to_owned()), span));
            return;
        }
        if let Some(kw) = Keyword::from_exact(text) {
            self.tokens.push(Token::new(TokenKind::Keyword(kw), span));
            return;
        }
        if let Some(canonical) = Keyword::from_case_insensitive(text) {
            self.diagnostics.push(
                Diagnostic::error(
                    DiagnosticOrigin::Lexer,
                    format!(
                        "identifier `{text}` collides case-insensitively with reserved keyword `{}`",
                        canonical.as_str()
                    ),
                    span,
                )
                .with_code("VR0004"),
            );
            self.tokens
                .push(Token::new(TokenKind::Ident(text.to_owned()), span));
            return;
        }

        self.tokens
            .push(Token::new(TokenKind::Ident(text.to_owned()), span));
    }

    fn lex_punctuation(&mut self) {
        let start = self.pos;
        let Some(b) = self.peek_byte() else {
            return;
        };
        let next = self.peek_byte_at(1);
        let third = self.peek_byte_at(2);

        let (kind, len) = match (b, next, third) {
            (b'.', Some(b'.'), Some(b'=')) => (TokenKind::DotDotEq, 3),
            (b'.', Some(b'.'), _) => (TokenKind::DotDot, 2),
            (b':', Some(b':'), _) => (TokenKind::ColonColon, 2),
            (b'=', Some(b'>'), _) => (TokenKind::FatArrow, 2),
            (b'=', Some(b'='), _) => (TokenKind::EqEq, 2),
            (b'!', Some(b'='), _) => (TokenKind::NotEq, 2),
            (b'<', Some(b'<'), Some(b'=')) => (TokenKind::ShlEq, 3),
            (b'>', Some(b'>'), Some(b'=')) => (TokenKind::ShrEq, 3),
            (b'<', Some(b'='), _) => (TokenKind::Le, 2),
            (b'<', Some(b'<'), _) => (TokenKind::Shl, 2),
            (b'>', Some(b'='), _) => (TokenKind::Ge, 2),
            (b'>', Some(b'>'), _) => (TokenKind::Shr, 2),
            (b'+', Some(b'='), _) => (TokenKind::PlusEq, 2),
            (b'-', Some(b'='), _) => (TokenKind::MinusEq, 2),
            (b'*', Some(b'='), _) => (TokenKind::StarEq, 2),
            (b'/', Some(b'='), _) => (TokenKind::SlashEq, 2),
            (b'%', Some(b'='), _) => (TokenKind::PercentEq, 2),
            (b'&', Some(b'='), _) => (TokenKind::AmpEq, 2),
            (b'|', Some(b'='), _) => (TokenKind::PipeEq, 2),
            (b'^', Some(b'='), _) => (TokenKind::CaretEq, 2),
            (b'&', Some(b'&'), _) => (TokenKind::AmpAmp, 2),
            (b'|', Some(b'|'), _) => (TokenKind::PipePipe, 2),
            (b'(', _, _) => {
                self.delim_stack.push(b'(');
                (TokenKind::LParen, 1)
            }
            (b')', _, _) => {
                if self.delim_stack.last() == Some(&b'(') {
                    self.delim_stack.pop();
                }
                (TokenKind::RParen, 1)
            }
            (b'[', _, _) => {
                self.delim_stack.push(b'[');
                (TokenKind::LBracket, 1)
            }
            (b']', _, _) => {
                if self.delim_stack.last() == Some(&b'[') {
                    self.delim_stack.pop();
                }
                (TokenKind::RBracket, 1)
            }
            (b'{', _, _) => {
                self.delim_stack.push(b'{');
                (TokenKind::LBrace, 1)
            }
            (b'}', _, _) => {
                if self.delim_stack.last() == Some(&b'{') {
                    self.delim_stack.pop();
                }
                (TokenKind::RBrace, 1)
            }
            (b',', _, _) => (TokenKind::Comma, 1),
            (b':', _, _) => (TokenKind::Colon, 1),
            (b'.', _, _) => (TokenKind::Dot, 1),
            (b'?', _, _) => (TokenKind::Question, 1),
            (b'!', _, _) => {
                let prev_is_ident = self.tokens.last().is_some_and(|t| {
                    matches!(t.kind, TokenKind::Ident(_) | TokenKind::EscapedIdent(_))
                });
                self.pos += 1;
                self.tokens
                    .push(Token::new(TokenKind::Bang, Span::new(start, self.pos)));
                if prev_is_ident {
                    let _ = self.try_lex_opaque_macro_body();
                }
                return;
            }
            (b'#', _, _) => (TokenKind::Hash, 1),
            (b'=', _, _) => (TokenKind::Eq, 1),
            (b'<', _, _) => (TokenKind::Lt, 1),
            (b'>', _, _) => (TokenKind::Gt, 1),
            (b'+', _, _) => (TokenKind::Plus, 1),
            (b'-', _, _) => (TokenKind::Minus, 1),
            (b'*', _, _) => (TokenKind::Star, 1),
            (b'/', _, _) => (TokenKind::Slash, 1),
            (b'%', _, _) => (TokenKind::Percent, 1),
            (b'&', _, _) => (TokenKind::Amp, 1),
            (b'|', _, _) => (TokenKind::Pipe, 1),
            (b'^', _, _) => (TokenKind::Caret, 1),
            (b';', _, _) => {
                self.pos += 1;
                let span = Span::new(start, self.pos);
                if self.delim_stack.last() != Some(&b'[') {
                    self.diagnostics.push(
                        Diagnostic::error(
                            DiagnosticOrigin::Lexer,
                            "semicolons are not valid statement terminators in Visual Rust",
                            span,
                        )
                        .with_code("VR0006"),
                    );
                }
                self.tokens.push(Token::new(TokenKind::Semicolon, span));
                return;
            }
            _ => {
                let ch_len = self
                    .src
                    .get(start..)
                    .and_then(|s| s.chars().next())
                    .map_or(1, char::len_utf8);
                self.pos += ch_len;
                self.diagnostics.push(
                    Diagnostic::error(
                        DiagnosticOrigin::Lexer,
                        "unexpected character in source",
                        Span::new(start, self.pos),
                    )
                    .with_code("VR0005"),
                );
                return;
            }
        };

        self.pos += len;
        self.tokens
            .push(Token::new(kind, Span::new(start, self.pos)));
    }
}

pub fn match_rust_char_literal_end(src: &str, start: usize) -> Option<usize> {
    let bytes = src.as_bytes();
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
    } else {
        let ch = src.get(start + 1..)?.chars().next()?;
        if ch == '\'' || ch == '\n' || ch == '\r' {
            return None;
        }
        let close_idx = start + 1 + ch.len_utf8();
        if bytes.get(close_idx) == Some(&b'\'') {
            Some(close_idx + 1)
        } else {
            None
        }
    }
}

fn is_ident_start_char(c: char) -> bool {
    c == '_' || c.is_alphabetic()
}

fn is_ident_continue_char(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lexes_using_borrow_function_cleanly() {
        let src = "\
Public Async Function transfer(amount: u64) Returns Result Of (), Error
    Dim Mutable buffer = Vec::new()
    Using Borrow Mutable out = buffer
        out.push(amount)
    End Using
    Return Ok(())
End Function
";
        let out = Lexer::new(src).tokenize();
        assert!(
            out.diagnostics.is_empty(),
            "unexpected diagnostics: {:?}",
            out.diagnostics
        );
        assert_eq!(
            out.tokens.first().map(|t| &t.kind),
            Some(&TokenKind::Keyword(Keyword::Public))
        );
        assert_eq!(
            out.tokens.get(1).map(|t| &t.kind),
            Some(&TokenKind::Keyword(Keyword::Async))
        );
        assert_eq!(
            out.tokens.get(2).map(|t| &t.kind),
            Some(&TokenKind::Keyword(Keyword::Function))
        );
        assert_eq!(out.tokens.last().map(|t| &t.kind), Some(&TokenKind::Eof));
    }

    #[test]
    fn rejects_case_insensitive_keyword_collision_including_as() {
        let src = "Dim function = 1\nDim USING = 2\nDim as = 3\n";
        let out = Lexer::new(src).tokenize();
        assert_eq!(out.diagnostics.len(), 3);
        assert_eq!(out.diagnostics[0].code.as_deref(), Some("VR0004"));
        assert_eq!(out.diagnostics[1].code.as_deref(), Some("VR0004"));
        assert_eq!(out.diagnostics[2].code.as_deref(), Some("VR0004"));
    }

    #[test]
    fn handles_comments_doc_comments_raw_strings_floats_and_unicode() {
        let src = "\
//! inner doc
/// outer doc
// line comment
/* nested /* block */ comment */
Use std::io As io
Dim \u{03B1} = 1f64
Dim z = 42_f32
Dim raw1 = r\"plain raw\"
Dim raw2 = r#\"with \"quotes\" inside\"#
Dim ch = 'x'
";
        let out = Lexer::new(src).tokenize();
        assert!(
            out.diagnostics.is_empty(),
            "unexpected diagnostics: {:?}",
            out.diagnostics
        );
        assert!(out.tokens.iter().any(|t| matches!(
            &t.kind,
            TokenKind::DocComment { is_inner: true, text } if text == "//! inner doc"
        )));
        assert!(out.tokens.iter().any(|t| matches!(
            &t.kind,
            TokenKind::DocComment { is_inner: false, text } if text == "/// outer doc"
        )));
        assert!(
            out.tokens
                .iter()
                .any(|t| t.kind == TokenKind::Keyword(Keyword::As))
        );
        assert!(
            out.tokens
                .iter()
                .any(|t| t.kind == TokenKind::Ident(String::from("\u{03B1}")))
        );
        assert!(
            out.tokens
                .iter()
                .any(|t| t.kind == TokenKind::FloatLit(String::from("1f64")))
        );
        assert!(
            out.tokens
                .iter()
                .any(|t| t.kind == TokenKind::FloatLit(String::from("42_f32")))
        );
        assert!(
            out.tokens
                .iter()
                .any(|t| t.kind == TokenKind::StringLit(String::from("r\"plain raw\"")))
        );
        assert!(out.tokens.iter().any(|t| {
            t.kind == TokenKind::StringLit(String::from("r#\"with \"quotes\" inside\"#"))
        }));
        assert!(
            out.tokens
                .iter()
                .any(|t| t.kind == TokenKind::CharLit(String::from("'x'")))
        );
    }

    #[test]
    fn captures_opaque_rust_attributes_and_macros_without_false_diagnostics() {
        let src = "\
#![forbid(unsafe_code)]
#[derive(Debug, Clone)]
my_macro! { fn inner<'a>() { let x = '\\''; let y = 1; } }
println!(\"{}\", x)
";
        let out = Lexer::new(src).tokenize();
        assert!(
            out.diagnostics.is_empty(),
            "unexpected diagnostics: {:?}",
            out.diagnostics
        );
        assert!(
            out.tokens
                .iter()
                .any(|t| t.kind == TokenKind::OpaqueRust(String::from("forbid(unsafe_code)")))
        );
        assert!(
            out.tokens
                .iter()
                .any(|t| t.kind == TokenKind::OpaqueRust(String::from("derive(Debug, Clone)")))
        );
        assert!(out.tokens.iter().any(|t| {
            t.kind
                == TokenKind::OpaqueRust(String::from(
                    " fn inner<'a>() { let x = '\\''; let y = 1; } ",
                ))
        }));
        assert!(
            out.tokens
                .iter()
                .any(|t| t.kind == TokenKind::OpaqueRust(String::from("\"{}\", x")))
        );
    }

    #[test]
    fn captures_opaque_macro_body_across_comments_and_newlines() {
        let src = "\
my_macro! /* comment */ { let x = 1; }
my_macro!
{ let y = 2; }
";
        let out = Lexer::new(src).tokenize();
        assert!(
            out.diagnostics.is_empty(),
            "unexpected diagnostics: {:?}",
            out.diagnostics
        );
        assert!(
            out.tokens
                .iter()
                .any(|t| t.kind == TokenKind::OpaqueRust(String::from(" let x = 1; ")))
        );
        assert!(
            out.tokens
                .iter()
                .any(|t| t.kind == TokenKind::OpaqueRust(String::from(" let y = 2; ")))
        );
    }

    #[test]
    fn rejects_unterminated_char_literal_outside_opaque_islands() {
        let src = "Dim c = '0";
        let out = Lexer::new(src).tokenize();
        assert_eq!(out.diagnostics.len(), 1);
        assert_eq!(out.diagnostics[0].code.as_deref(), Some("VR0003"));
    }

    #[test]
    fn lexes_labels_char_literals_and_bitwise_assign_tokens() {
        let src =
            "'scan: Loop\nDim c = 'a'\nDim d = '0'\nx &= 1\nx |= 2\nx ^= 3\nx <<= 4\nx >>= 5\n";
        let out = Lexer::new(src).tokenize();
        assert!(
            out.diagnostics.is_empty(),
            "unexpected diagnostics: {:?}",
            out.diagnostics
        );
        assert!(
            out.tokens
                .iter()
                .any(|t| t.kind == TokenKind::Label(String::from("scan")))
        );
        assert!(
            out.tokens
                .iter()
                .any(|t| t.kind == TokenKind::CharLit(String::from("'a'")))
        );
        assert!(
            out.tokens
                .iter()
                .any(|t| t.kind == TokenKind::CharLit(String::from("'0'")))
        );
        assert!(out.tokens.iter().any(|t| t.kind == TokenKind::AmpEq));
        assert!(out.tokens.iter().any(|t| t.kind == TokenKind::PipeEq));
        assert!(out.tokens.iter().any(|t| t.kind == TokenKind::CaretEq));
        assert!(out.tokens.iter().any(|t| t.kind == TokenKind::ShlEq));
        assert!(out.tokens.iter().any(|t| t.kind == TokenKind::ShrEq));
    }

    #[test]
    fn rejects_standalone_semicolon() {
        let src = "Dim x = 1;\n";
        let out = Lexer::new(src).tokenize();
        assert_eq!(out.diagnostics.len(), 1);
        assert_eq!(out.diagnostics[0].code.as_deref(), Some("VR0006"));
    }
}
