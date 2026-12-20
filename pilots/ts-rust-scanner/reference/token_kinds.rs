/// Core scanner token, comment, fault, and result types (native Rust reference baseline).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LanguageVariant {
    Standard,
    Jsx,
}

impl LanguageVariant {
    pub fn code(&self) -> u32 {
        match self {
            Self::Standard => 0,
            Self::Jsx => 1,
        }
    }

    pub fn is_jsx(&self) -> bool {
        matches!(self, Self::Jsx)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    Eof,
    Identifier,
    Numeric,
    StringLit,
    Regex,
    Template,
    JsxTag,
    JsxText,
    Punctuator,
    Invalid,
}

impl TokenKind {
    pub fn code(&self) -> u32 {
        match self {
            Self::Eof => 0,
            Self::Identifier => 1,
            Self::Numeric => 2,
            Self::StringLit => 3,
            Self::Regex => 4,
            Self::Template => 5,
            Self::JsxTag => 6,
            Self::JsxText => 7,
            Self::Punctuator => 8,
            Self::Invalid => 99,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenRecord {
    pub kind: TokenKind,
    pub start: usize,
    pub stop: usize,
    pub has_error: bool,
    pub unterminated: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanFaultKind {
    UnterminatedComment,
    UnterminatedString,
    UnterminatedTemplate,
    UnterminatedRegex,
    UnexpectedChar,
}

impl ScanFaultKind {
    pub fn code(&self) -> u32 {
        match self {
            Self::UnterminatedComment => 1,
            Self::UnterminatedString => 2,
            Self::UnterminatedTemplate => 3,
            Self::UnterminatedRegex => 4,
            Self::UnexpectedChar => 5,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanFault {
    pub kind: ScanFaultKind,
    pub start: usize,
    pub stop: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommentKind {
    SingleLine,
    MultiLine,
}

impl CommentKind {
    pub fn code(&self) -> u32 {
        match self {
            Self::SingleLine => 90,
            Self::MultiLine => 91,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommentAttachment {
    Leading,
    Trailing,
}

impl CommentAttachment {
    pub fn code(&self) -> u32 {
        match self {
            Self::Leading => 1,
            Self::Trailing => 2,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommentRange {
    pub kind: CommentKind,
    pub attachment: CommentAttachment,
    pub start: usize,
    pub stop: usize,
    pub unterminated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanResult {
    pub tokens: Vec<TokenRecord>,
    pub comments: Vec<CommentRange>,
    pub faults: Vec<ScanFault>,
    pub token_count: usize,
    pub comment_count: usize,
    pub fault_count: usize,
    pub checksum: u64,
}
