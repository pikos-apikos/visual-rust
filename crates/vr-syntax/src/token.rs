use vr_spans::Span;

/// Canonical case-sensitive Visual Rust (`.vr`) M0 keywords.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Keyword {
    Use,
    As,
    Module,
    Public,
    Crate,
    Super,
    Async,
    Function,
    Sub,
    Dim,
    Struct,
    Enum,
    Trait,
    Impl,
    Dyn,
    Type,
    Const,
    Static,
    Returns,
    Of,
    Lifetime,
    Where,
    Implements,
    Outlives,
    If,
    Then,
    Else,
    Match,
    Case,
    While,
    Let,
    In,
    For,
    Loop,
    Block,
    Break,
    Continue,
    Yield,
    Return,
    Mutable,
    Move,
    Borrow,
    Using,
    Spawn,
    Channel,
    End,
    SelfType,
    SelfValue,
}

impl Keyword {
    /// Matches an exact canonical Visual Rust keyword.
    #[must_use]
    pub fn from_exact(ident: &str) -> Option<Self> {
        match ident {
            "Use" => Some(Self::Use),
            "As" => Some(Self::As),
            "Module" => Some(Self::Module),
            "Public" => Some(Self::Public),
            "Crate" => Some(Self::Crate),
            "Super" => Some(Self::Super),
            "Async" => Some(Self::Async),
            "Function" => Some(Self::Function),
            "Sub" => Some(Self::Sub),
            "Dim" => Some(Self::Dim),
            "Struct" => Some(Self::Struct),
            "Enum" => Some(Self::Enum),
            "Trait" => Some(Self::Trait),
            "Impl" => Some(Self::Impl),
            "Dyn" => Some(Self::Dyn),
            "Type" => Some(Self::Type),
            "Const" => Some(Self::Const),
            "Static" => Some(Self::Static),
            "Returns" => Some(Self::Returns),
            "Of" => Some(Self::Of),
            "Lifetime" => Some(Self::Lifetime),
            "Where" => Some(Self::Where),
            "Implements" => Some(Self::Implements),
            "Outlives" => Some(Self::Outlives),
            "If" => Some(Self::If),
            "Then" => Some(Self::Then),
            "Else" => Some(Self::Else),
            "Match" => Some(Self::Match),
            "Case" => Some(Self::Case),
            "While" => Some(Self::While),
            "Let" => Some(Self::Let),
            "In" => Some(Self::In),
            "For" => Some(Self::For),
            "Loop" => Some(Self::Loop),
            "Block" => Some(Self::Block),
            "Break" => Some(Self::Break),
            "Continue" => Some(Self::Continue),
            "Yield" => Some(Self::Yield),
            "Return" => Some(Self::Return),
            "Mutable" => Some(Self::Mutable),
            "Move" => Some(Self::Move),
            "Borrow" => Some(Self::Borrow),
            "Using" => Some(Self::Using),
            "Spawn" => Some(Self::Spawn),
            "Channel" => Some(Self::Channel),
            "End" => Some(Self::End),
            "Self" => Some(Self::SelfType),
            "self" => Some(Self::SelfValue),
            _ => None,
        }
    }

    /// Case-insensitive lookup used to reject identifiers that collide with any keyword.
    #[must_use]
    pub fn from_case_insensitive(ident: &str) -> Option<Self> {
        if let Some(exact) = Self::from_exact(ident) {
            return Some(exact);
        }
        let lower = ident.to_ascii_lowercase();
        match lower.as_str() {
            "use" => Some(Self::Use),
            "as" => Some(Self::As),
            "module" => Some(Self::Module),
            "public" => Some(Self::Public),
            "crate" => Some(Self::Crate),
            "super" => Some(Self::Super),
            "async" => Some(Self::Async),
            "function" => Some(Self::Function),
            "sub" => Some(Self::Sub),
            "dim" => Some(Self::Dim),
            "struct" => Some(Self::Struct),
            "enum" => Some(Self::Enum),
            "trait" => Some(Self::Trait),
            "impl" => Some(Self::Impl),
            "dyn" => Some(Self::Dyn),
            "type" => Some(Self::Type),
            "const" => Some(Self::Const),
            "static" => Some(Self::Static),
            "returns" => Some(Self::Returns),
            "of" => Some(Self::Of),
            "lifetime" => Some(Self::Lifetime),
            "where" => Some(Self::Where),
            "implements" => Some(Self::Implements),
            "outlives" => Some(Self::Outlives),
            "if" => Some(Self::If),
            "then" => Some(Self::Then),
            "else" => Some(Self::Else),
            "match" => Some(Self::Match),
            "case" => Some(Self::Case),
            "while" => Some(Self::While),
            "let" => Some(Self::Let),
            "in" => Some(Self::In),
            "for" => Some(Self::For),
            "loop" => Some(Self::Loop),
            "block" => Some(Self::Block),
            "break" => Some(Self::Break),
            "continue" => Some(Self::Continue),
            "yield" => Some(Self::Yield),
            "return" => Some(Self::Return),
            "mutable" => Some(Self::Mutable),
            "move" => Some(Self::Move),
            "borrow" => Some(Self::Borrow),
            "using" => Some(Self::Using),
            "spawn" => Some(Self::Spawn),
            "channel" => Some(Self::Channel),
            "end" => Some(Self::End),
            "self" => Some(Self::SelfType),
            _ => None,
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Use => "Use",
            Self::As => "As",
            Self::Module => "Module",
            Self::Public => "Public",
            Self::Crate => "Crate",
            Self::Super => "Super",
            Self::Async => "Async",
            Self::Function => "Function",
            Self::Sub => "Sub",
            Self::Dim => "Dim",
            Self::Struct => "Struct",
            Self::Enum => "Enum",
            Self::Trait => "Trait",
            Self::Impl => "Impl",
            Self::Dyn => "Dyn",
            Self::Type => "Type",
            Self::Const => "Const",
            Self::Static => "Static",
            Self::Returns => "Returns",
            Self::Of => "Of",
            Self::Lifetime => "Lifetime",
            Self::Where => "Where",
            Self::Implements => "Implements",
            Self::Outlives => "Outlives",
            Self::If => "If",
            Self::Then => "Then",
            Self::Else => "Else",
            Self::Match => "Match",
            Self::Case => "Case",
            Self::While => "While",
            Self::Let => "Let",
            Self::In => "In",
            Self::For => "For",
            Self::Loop => "Loop",
            Self::Block => "Block",
            Self::Break => "Break",
            Self::Continue => "Continue",
            Self::Yield => "Yield",
            Self::Return => "Return",
            Self::Mutable => "Mutable",
            Self::Move => "Move",
            Self::Borrow => "Borrow",
            Self::Using => "Using",
            Self::Spawn => "Spawn",
            Self::Channel => "Channel",
            Self::End => "End",
            Self::SelfType => "Self",
            Self::SelfValue => "self",
        }
    }
}

/// Qualified Rust module path root (`crate::`, `super::`, `self::`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PathRootKind {
    Crate,
    Super,
    SelfModule,
}

impl PathRootKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Crate => "crate",
            Self::Super => "super",
            Self::SelfModule => "self",
        }
    }
}

/// Returns true if `name` is forbidden as a raw/escaped identifier (`crate`, `super`, `self`, `Self`, `_`).
#[must_use]
pub fn is_rust_raw_forbidden(name: &str) -> bool {
    matches!(name, "crate" | "super" | "self" | "Self" | "_")
}

/// Returns true if `name` is a Rust strict or reserved keyword that requires `r#` when lowered as an identifier.
#[must_use]
pub fn is_rust_raw_keyword(name: &str) -> bool {
    matches!(
        name,
        "as" | "async"
            | "await"
            | "break"
            | "const"
            | "continue"
            | "dyn"
            | "else"
            | "enum"
            | "extern"
            | "false"
            | "fn"
            | "for"
            | "if"
            | "impl"
            | "in"
            | "let"
            | "loop"
            | "match"
            | "mod"
            | "move"
            | "mut"
            | "pub"
            | "ref"
            | "return"
            | "static"
            | "struct"
            | "trait"
            | "true"
            | "type"
            | "unsafe"
            | "use"
            | "where"
            | "while"
            | "abstract"
            | "become"
            | "box"
            | "do"
            | "final"
            | "macro"
            | "override"
            | "priv"
            | "try"
            | "typeof"
            | "unsized"
            | "virtual"
            | "yield"
            | "gen"
    )
}

/// Single-source-of-truth Rust identifier emission:
/// emits `r#<name>` ONLY for raw-able Rust strict/reserved keywords, and plain `<name>`
/// for non-Rust keywords (such as `end`, `dim`, `sub`, `using`).
#[must_use]
pub fn lower_ident(name: &str) -> String {
    if is_rust_raw_keyword(name) {
        format!("r#{name}")
    } else {
        name.to_string()
    }
}

/// Returns true if `name` requires backtick escaping in canonical Visual Rust source.
#[must_use]
pub fn needs_vr_backtick(name: &str) -> bool {
    if name == "self" || name == "Self" {
        return false;
    }
    Keyword::from_case_insensitive(name).is_some()
        || matches!(name, "true" | "false" | "crate" | "super")
        || is_rust_raw_keyword(name)
}

/// Single-source-of-truth canonical Visual Rust identifier emission.
#[must_use]
pub fn canonical_vr_ident(name: &str) -> String {
    if needs_vr_backtick(name) {
        format!("`{name}`")
    } else {
        name.to_string()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenKind {
    Keyword(Keyword),
    PathRoot(PathRootKind),
    Ident(String),
    EscapedIdent(String),
    Label(String),
    IntLit(String),
    FloatLit(String),
    StringLit(String),
    CharLit(String),
    ByteLit(String),
    BoolLit(bool),
    OpaqueRust(String),
    DocComment { is_inner: bool, text: String },
    Newline,
    LParen,
    RParen,
    LBracket,
    RBracket,
    LBrace,
    RBrace,
    Comma,
    Colon,
    ColonColon,
    Dot,
    DotDot,
    DotDotEq,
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
    Semicolon,
    Eof,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

impl Token {
    #[must_use]
    pub const fn new(kind: TokenKind, span: Span) -> Self {
        Self { kind, span }
    }
}
