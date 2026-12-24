use vr_spans::{Diagnostic, DiagnosticOrigin, Span};
use vr_syntax::is_rust_raw_keyword;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RsTokenKind {
    Ident(String),
    RawIdent(String),
    ByteLit(String),
    IntLit(String),
    FloatLit(String),
    StringLit(String),
    CharLit(String),
    BoolLit(bool),
    Lifetime(String),
    DocComment { is_inner: bool, text: String },
    OpaqueRust(String),
    LParen,
    RParen,
    LBracket,
    RBracket,
    LBrace,
    RBrace,
    Comma,
    Colon,
    ColonColon,
    Semicolon,
    Dot,
    DotDot,
    DotDotEq,
    Arrow,
    FatArrow,
    Question,
    Bang,
    Hash,
    Eq,
    EqEq,
    NotEq,
    Lt,
    Le,
    Gt,
    Ge,
    Plus,
    PlusEq,
    Minus,
    MinusEq,
    Star,
    StarEq,
    Slash,
    SlashEq,
    Percent,
    PercentEq,
    Amp,
    AmpEq,
    AmpAmp,
    Pipe,
    PipeEq,
    PipePipe,
    Caret,
    CaretEq,
    Shl,
    ShlEq,
    Shr,
    ShrEq,
    Underscore,
    Eof,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RsToken {
    pub kind: RsTokenKind,
    pub span: Span,
}

impl RsToken {
    #[must_use]
    pub const fn new(kind: RsTokenKind, span: Span) -> Self {
        Self { kind, span }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RsLexOutput {
    pub tokens: Vec<RsToken>,
    pub diagnostics: Vec<Diagnostic>,
}

/// Deterministic, zero-panic Rust-subset lexer for `.rs -> .vr` unlowering.
#[derive(Debug)]
pub struct RsLexer<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
    tokens: Vec<RsToken>,
    diagnostics: Vec<Diagnostic>,
}

impl<'a> RsLexer<'a> {
    #[must_use]
    pub fn new(src: &'a str) -> Self {
        Self {
            src,
            bytes: src.as_bytes(),
            pos: 0,
            tokens: Vec::new(),
            diagnostics: Vec::new(),
        }
    }

    #[must_use]
    pub fn tokenize(mut self) -> RsLexOutput {
        while let Some(b) = self.peek_byte() {
            match b {
                b' ' | b'\t' | b'\r' | b'\n' => {
                    self.pos += 1;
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
                b'b' if self.is_byte_literal_start() => {
                    self.lex_byte_literal();
                }
                b'r' if self.peek_byte_at(1) == Some(b'#')
                    && self
                        .src
                        .get(self.pos + 2..)
                        .and_then(|s| s.chars().next())
                        .is_some_and(is_ident_start_char) =>
                {
                    self.lex_raw_ident();
                }
                b'r' if self.is_raw_string_start(0) => {
                    self.lex_raw_string();
                }
                b'"' => {
                    self.lex_string();
                }
                b'\'' => {
                    self.lex_char_or_lifetime();
                }
                b'0'..=b'9' => {
                    self.lex_number();
                }
                _ if self.peek_char().is_some_and(is_ident_start_char) => {
                    self.lex_ident();
                }
                _ => {
                    self.lex_punctuation();
                }
            }
        }

        let eof = Span::point(self.src.len());
        self.tokens.push(RsToken::new(RsTokenKind::Eof, eof));
        RsLexOutput {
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

    fn is_raw_string_start(&self, base_offset: usize) -> bool {
        let mut offset = base_offset + 1;
        while self.peek_byte_at(offset) == Some(b'#') {
            offset += 1;
        }
        self.peek_byte_at(offset) == Some(b'"')
    }

    fn is_byte_literal_start(&self) -> bool {
        matches!(self.peek_byte_at(1), Some(b'\'' | b'"'))
            || (self.peek_byte_at(1) == Some(b'r') && self.is_raw_string_start(1))
    }

    fn lex_byte_literal(&mut self) {
        let start = self.pos;
        self.pos += 1; // 'b'
        match self.peek_byte() {
            Some(b'\'') => {
                self.pos += 1;
                let mut closed = false;
                let mut non_ascii = false;
                let mut unescaped_newline = false;
                while let Some(cur) = self.peek_byte() {
                    if cur == b'\n' || cur == b'\r' {
                        unescaped_newline = true;
                        break;
                    }
                    if cur >= 0x80 {
                        non_ascii = true;
                    }
                    self.pos += 1;
                    if cur == b'\\' {
                        if let Some(esc) = self.peek_byte() {
                            if esc >= 0x80 {
                                non_ascii = true;
                            }
                            self.pos += 1;
                        }
                    } else if cur == b'\'' {
                        closed = true;
                        break;
                    }
                }
                if !closed || non_ascii || unescaped_newline {
                    let msg = if non_ascii {
                        "UnsupportedRust: non-ASCII byte character literal is not supported"
                    } else {
                        "UnsupportedRust: unterminated byte character literal"
                    };
                    self.diagnostics.push(
                        Diagnostic::error(
                            DiagnosticOrigin::Unlower,
                            msg,
                            Span::new(start, self.pos),
                        )
                        .with_code("VR3001"),
                    );
                    return;
                }
            }
            Some(b'"') => {
                self.pos += 1;
                let mut closed = false;
                let mut non_ascii = false;
                while let Some(cur) = self.peek_byte() {
                    if cur >= 0x80 {
                        non_ascii = true;
                    }
                    self.pos += 1;
                    if cur == b'\\' {
                        if let Some(esc) = self.peek_byte() {
                            if esc >= 0x80 {
                                non_ascii = true;
                            }
                            self.pos += 1;
                        }
                    } else if cur == b'"' {
                        closed = true;
                        break;
                    }
                }
                if !closed || non_ascii {
                    let msg = if non_ascii {
                        "UnsupportedRust: non-ASCII byte string literal is not supported"
                    } else {
                        "UnsupportedRust: unterminated byte string literal"
                    };
                    self.diagnostics.push(
                        Diagnostic::error(
                            DiagnosticOrigin::Unlower,
                            msg,
                            Span::new(start, self.pos),
                        )
                        .with_code("VR3001"),
                    );
                    return;
                }
            }
            Some(b'r') => {
                self.pos += 1;
                let mut hashes = 0usize;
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
            }
            _ => {}
        }
        let text = self.src.get(start..self.pos).unwrap_or_default().to_owned();
        self.tokens.push(RsToken::new(
            RsTokenKind::ByteLit(text),
            Span::new(start, self.pos),
        ));
    }

    fn lex_raw_ident(&mut self) {
        let start = self.pos;
        self.pos += 2; // "r#"
        while let Some(ch) = self.peek_char() {
            if is_ident_continue_char(ch) {
                self.pos += ch.len_utf8();
            } else {
                break;
            }
        }
        let text = self.src.get(start..self.pos).unwrap_or_default().to_owned();
        self.tokens.push(RsToken::new(
            RsTokenKind::RawIdent(text),
            Span::new(start, self.pos),
        ));
    }

    fn lex_line_or_doc_comment(&mut self) {
        let start = self.pos;
        let third = self.peek_byte_at(2);
        let fourth = self.peek_byte_at(3);
        let doc_kind = match (third, fourth) {
            (Some(b'/'), Some(b'/')) => None,
            (Some(b'/'), _) => Some(false),
            (Some(b'!'), _) => Some(true),
            _ => None,
        };
        self.pos += 2;
        while let Some(b) = self.peek_byte() {
            if b == b'\n' {
                break;
            }
            self.pos += 1;
        }
        if let Some(is_inner) = doc_kind {
            let text = self
                .src
                .get(start..self.pos)
                .unwrap_or_default()
                .trim_end_matches('\r')
                .to_owned();
            self.tokens.push(RsToken::new(
                RsTokenKind::DocComment { is_inner, text },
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
                            DiagnosticOrigin::Unlower,
                            "unterminated Rust block comment",
                            Span::new(start, self.pos),
                        )
                        .with_code("VR3001"),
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
                self.tokens.push(RsToken::new(
                    RsTokenKind::DocComment {
                        is_inner: is_doc_inner,
                        text,
                    },
                    span,
                ));
            }
        }
    }

    fn lex_opaque_attribute(&mut self) {
        let hash_start = self.pos;
        self.pos += 1;
        self.tokens.push(RsToken::new(
            RsTokenKind::Hash,
            Span::new(hash_start, self.pos),
        ));
        if self.peek_byte() == Some(b'!') {
            let bang_start = self.pos;
            self.pos += 1;
            self.tokens.push(RsToken::new(
                RsTokenKind::Bang,
                Span::new(bang_start, self.pos),
            ));
        }
        self.lex_opaque_delimited(b'[', b']', RsTokenKind::LBracket, RsTokenKind::RBracket);
    }

    fn try_lex_opaque_macro_body(&mut self) -> bool {
        let mut lookahead = self.pos;
        loop {
            match self.bytes.get(lookahead) {
                Some(b' ' | b'\t' | b'\r' | b'\n') => lookahead += 1,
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
                    let mut depth = 1usize;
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
            b'(' => Some((b'(', b')', RsTokenKind::LParen, RsTokenKind::RParen)),
            b'[' => Some((b'[', b']', RsTokenKind::LBracket, RsTokenKind::RBracket)),
            b'{' => Some((b'{', b'}', RsTokenKind::LBrace, RsTokenKind::RBrace)),
            _ => None,
        }) else {
            return false;
        };
        self.pos = lookahead;
        self.lex_opaque_delimited(open, close, open_kind, close_kind);
        true
    }

    fn lex_opaque_delimited(
        &mut self,
        open: u8,
        close: u8,
        open_kind: RsTokenKind,
        close_kind: RsTokenKind,
    ) {
        let open_start = self.pos;
        self.pos += 1;
        self.tokens
            .push(RsToken::new(open_kind, Span::new(open_start, self.pos)));
        let body_start = self.pos;
        let mut depth: usize = 1;

        while let Some(b) = self.peek_byte() {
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
            if b == b'/' && self.peek_byte_at(1) == Some(b'*') {
                self.pos += 2;
                let mut cdepth = 1usize;
                while cdepth > 0 && self.pos < self.bytes.len() {
                    if self.peek_byte() == Some(b'/') && self.peek_byte_at(1) == Some(b'*') {
                        cdepth += 1;
                        self.pos += 2;
                    } else if self.peek_byte() == Some(b'*') && self.peek_byte_at(1) == Some(b'/') {
                        cdepth -= 1;
                        self.pos += 2;
                    } else {
                        self.pos += 1;
                    }
                }
                continue;
            }
            let raw_prefix_len = if b == b'r' && self.is_raw_string_start(0) {
                Some(1usize)
            } else if matches!(b, b'b' | b'c')
                && self.peek_byte_at(1) == Some(b'r')
                && self.is_raw_string_start(1)
            {
                Some(2usize)
            } else {
                None
            };
            if let Some(prefix_len) = raw_prefix_len {
                self.pos += prefix_len;
                let mut hashes = 0usize;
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
            if b == b'b' && self.peek_byte_at(1) == Some(b'\'') {
                if let Some(end_idx) = match_char_lit_end(self.src, self.pos + 1) {
                    self.pos = end_idx;
                } else {
                    self.pos += 2;
                }
                continue;
            }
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
            if b == b'\'' {
                if let Some(end_idx) = match_char_lit_end(self.src, self.pos) {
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
                    self.tokens.push(RsToken::new(
                        RsTokenKind::OpaqueRust(body),
                        Span::new(body_start, body_end),
                    ));
                    let close_start = self.pos;
                    self.pos += 1;
                    self.tokens
                        .push(RsToken::new(close_kind, Span::new(close_start, self.pos)));
                    return;
                }
                self.pos += 1;
                continue;
            }
            self.pos += 1;
        }

        self.diagnostics.push(
            Diagnostic::error(
                DiagnosticOrigin::Unlower,
                "unterminated opaque Rust token tree",
                Span::new(open_start, self.pos),
            )
            .with_code("VR3001"),
        );
    }

    fn lex_raw_string(&mut self) {
        let start = self.pos;
        self.pos += 1; // 'r'
        let mut hashes = 0usize;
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
            self.tokens.push(RsToken::new(
                RsTokenKind::StringLit(text),
                Span::new(start, self.pos),
            ));
        } else {
            self.diagnostics.push(
                Diagnostic::error(
                    DiagnosticOrigin::Unlower,
                    "unterminated Rust raw string literal",
                    Span::new(start, self.pos),
                )
                .with_code("VR3001"),
            );
        }
    }

    fn lex_string(&mut self) {
        let start = self.pos;
        self.pos += 1;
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
                _ => self.pos += 1,
            }
        }
        if closed {
            let text = self.src.get(start..self.pos).unwrap_or_default().to_owned();
            self.tokens.push(RsToken::new(
                RsTokenKind::StringLit(text),
                Span::new(start, self.pos),
            ));
        } else {
            self.diagnostics.push(
                Diagnostic::error(
                    DiagnosticOrigin::Unlower,
                    "unterminated Rust string literal",
                    Span::new(start, self.pos),
                )
                .with_code("VR3001"),
            );
        }
    }

    fn lex_char_or_lifetime(&mut self) {
        let start = self.pos;
        if let Some(end_idx) = match_char_lit_end(self.src, start) {
            self.pos = end_idx;
            let text = self.src.get(start..self.pos).unwrap_or_default().to_owned();
            self.tokens.push(RsToken::new(
                RsTokenKind::CharLit(text),
                Span::new(start, self.pos),
            ));
            return;
        }
        // Otherwise Rust lifetime `'ident`
        self.pos += 1;
        let lt_start = self.pos;
        while let Some(ch) = self.peek_char() {
            if is_ident_continue_char(ch) {
                self.pos += ch.len_utf8();
            } else {
                break;
            }
        }
        if self.pos > lt_start {
            let name = self
                .src
                .get(lt_start..self.pos)
                .unwrap_or_default()
                .to_owned();
            self.tokens.push(RsToken::new(
                RsTokenKind::Lifetime(name),
                Span::new(start, self.pos),
            ));
        } else {
            self.diagnostics.push(
                Diagnostic::error(
                    DiagnosticOrigin::Unlower,
                    "unterminated Rust character literal",
                    Span::new(start, self.pos),
                )
                .with_code("VR3001"),
            );
        }
    }

    fn lex_number(&mut self) {
        let start = self.pos;
        let mut is_float = false;
        let mut is_radix = false;
        if self.peek_byte() == Some(b'0')
            && matches!(
                self.peek_byte_at(1),
                Some(b'x' | b'X' | b'o' | b'O' | b'b' | b'B')
            )
        {
            is_radix = true;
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
        if !is_radix
            && let Some(suffix) = self.src.get(suffix_start..self.pos)
            && matches!(suffix, "f32" | "f64")
        {
            is_float = true;
        }
        let text = self.src.get(start..self.pos).unwrap_or_default().to_owned();
        let kind = if is_float {
            RsTokenKind::FloatLit(text)
        } else {
            RsTokenKind::IntLit(text)
        };
        self.tokens
            .push(RsToken::new(kind, Span::new(start, self.pos)));
    }

    fn lex_ident(&mut self) {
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
        let kind = match text {
            "_" => RsTokenKind::Underscore,
            "true" => RsTokenKind::BoolLit(true),
            "false" => RsTokenKind::BoolLit(false),
            _ => RsTokenKind::Ident(text.to_owned()),
        };
        self.tokens.push(RsToken::new(kind, span));
    }

    fn lex_punctuation(&mut self) {
        let start = self.pos;
        let Some(b) = self.peek_byte() else {
            return;
        };
        let next = self.peek_byte_at(1);
        let third = self.peek_byte_at(2);

        let (kind, len) = match (b, next, third) {
            (b'.', Some(b'.'), Some(b'=')) => (RsTokenKind::DotDotEq, 3),
            (b'.', Some(b'.'), _) => (RsTokenKind::DotDot, 2),
            (b':', Some(b':'), _) => (RsTokenKind::ColonColon, 2),
            (b'-', Some(b'>'), _) => (RsTokenKind::Arrow, 2),
            (b'=', Some(b'>'), _) => (RsTokenKind::FatArrow, 2),
            (b'=', Some(b'='), _) => (RsTokenKind::EqEq, 2),
            (b'!', Some(b'='), _) => (RsTokenKind::NotEq, 2),
            (b'<', Some(b'<'), Some(b'=')) => (RsTokenKind::ShlEq, 3),
            (b'>', Some(b'>'), Some(b'=')) => (RsTokenKind::ShrEq, 3),
            (b'<', Some(b'='), _) => (RsTokenKind::Le, 2),
            (b'<', Some(b'<'), _) => (RsTokenKind::Shl, 2),
            (b'>', Some(b'='), _) => (RsTokenKind::Ge, 2),
            (b'>', Some(b'>'), _) => (RsTokenKind::Shr, 2),
            (b'+', Some(b'='), _) => (RsTokenKind::PlusEq, 2),
            (b'-', Some(b'='), _) => (RsTokenKind::MinusEq, 2),
            (b'*', Some(b'='), _) => (RsTokenKind::StarEq, 2),
            (b'/', Some(b'='), _) => (RsTokenKind::SlashEq, 2),
            (b'%', Some(b'='), _) => (RsTokenKind::PercentEq, 2),
            (b'&', Some(b'='), _) => (RsTokenKind::AmpEq, 2),
            (b'|', Some(b'='), _) => (RsTokenKind::PipeEq, 2),
            (b'^', Some(b'='), _) => (RsTokenKind::CaretEq, 2),
            (b'&', Some(b'&'), _) => (RsTokenKind::AmpAmp, 2),
            (b'|', Some(b'|'), _) => (RsTokenKind::PipePipe, 2),
            (b'(', _, _) => (RsTokenKind::LParen, 1),
            (b')', _, _) => (RsTokenKind::RParen, 1),
            (b'[', _, _) => (RsTokenKind::LBracket, 1),
            (b']', _, _) => (RsTokenKind::RBracket, 1),
            (b'{', _, _) => (RsTokenKind::LBrace, 1),
            (b'}', _, _) => (RsTokenKind::RBrace, 1),
            (b',', _, _) => (RsTokenKind::Comma, 1),
            (b':', _, _) => (RsTokenKind::Colon, 1),
            (b';', _, _) => (RsTokenKind::Semicolon, 1),
            (b'.', _, _) => (RsTokenKind::Dot, 1),
            (b'?', _, _) => (RsTokenKind::Question, 1),
            (b'!', _, _) => {
                let prev_is_macro_ident = self.tokens.last().is_some_and(|t| match &t.kind {
                    RsTokenKind::Ident(name) => !is_rust_raw_keyword(name),
                    _ => false,
                });
                self.pos += 1;
                self.tokens
                    .push(RsToken::new(RsTokenKind::Bang, Span::new(start, self.pos)));
                if prev_is_macro_ident {
                    let _ = self.try_lex_opaque_macro_body();
                }
                return;
            }
            (b'#', _, _) => (RsTokenKind::Hash, 1),
            (b'=', _, _) => (RsTokenKind::Eq, 1),
            (b'<', _, _) => (RsTokenKind::Lt, 1),
            (b'>', _, _) => (RsTokenKind::Gt, 1),
            (b'+', _, _) => (RsTokenKind::Plus, 1),
            (b'-', _, _) => (RsTokenKind::Minus, 1),
            (b'*', _, _) => (RsTokenKind::Star, 1),
            (b'/', _, _) => (RsTokenKind::Slash, 1),
            (b'%', _, _) => (RsTokenKind::Percent, 1),
            (b'&', _, _) => (RsTokenKind::Amp, 1),
            (b'|', _, _) => (RsTokenKind::Pipe, 1),
            (b'^', _, _) => (RsTokenKind::Caret, 1),
            _ => {
                let ch_len = self
                    .src
                    .get(start..)
                    .and_then(|s| s.chars().next())
                    .map_or(1, char::len_utf8);
                self.pos += ch_len;
                self.diagnostics.push(
                    Diagnostic::error(
                        DiagnosticOrigin::Unlower,
                        "UnsupportedRust: unexpected token in Rust source",
                        Span::new(start, self.pos),
                    )
                    .with_code("VR3001"),
                );
                return;
            }
        };
        self.pos += len;
        self.tokens
            .push(RsToken::new(kind, Span::new(start, self.pos)));
    }
}

fn match_char_lit_end(src: &str, start: usize) -> Option<usize> {
    let bytes = src.as_bytes();
    let after_quote = src.get(start + 1..)?;
    let ch = after_quote.chars().next()?;
    if ch == '\\' {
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
    } else if ch != '\n' && ch != '\r' {
        let close_idx = start + 1 + ch.len_utf8();
        if bytes.get(close_idx) == Some(&b'\'') {
            Some(close_idx + 1)
        } else {
            None
        }
    } else {
        None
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
    fn lexes_multibyte_utf8_char_literal() {
        let src = "let c = '\u{03b1}';";
        let out = RsLexer::new(src).tokenize();
        assert!(out.diagnostics.is_empty());
        assert!(
            out.tokens
                .iter()
                .any(|t| t.kind == RsTokenKind::CharLit(String::from("'\u{03b1}'")))
        );
    }

    #[test]
    fn does_not_mislex_keyword_before_bang_as_opaque_macro() {
        let src = "if !yield_(x) { return; } while !done() {} return !flag;";
        let out = RsLexer::new(src).tokenize();
        assert!(out.diagnostics.is_empty());
        assert!(
            !out.tokens
                .iter()
                .any(|t| matches!(t.kind, RsTokenKind::OpaqueRust(_))),
            "keyword before `!` must not lex as opaque macro: {:?}",
            out.tokens
        );
        assert_eq!(out.tokens[0].kind, RsTokenKind::Ident(String::from("if")));
        assert_eq!(out.tokens[1].kind, RsTokenKind::Bang);
        assert_eq!(
            out.tokens[2].kind,
            RsTokenKind::Ident(String::from("yield_"))
        );
    }
}
