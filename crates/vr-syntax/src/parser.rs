use std::collections::BTreeSet;

use vr_spans::{Diagnostic, DiagnosticOrigin, LineIndex, Span};

use crate::ast::{
    ArrayLength, AssignOp, AstModule, BinaryOp, BlockExpr, BlockStmt, CaseArm, CaseArmBody,
    ClosureExpr, ClosureKind, ClosureParam, Condition, ConditionTerm, ConstDecl, DimStmt, EnumDecl,
    EnumVariant, Expr, FnTraitKind, ForStmt, FunctionDecl, FunctionSig, GenericParam,
    GenericParams, IfBranch, IfExpr, IfStmt, ImplBound, ImplDecl, ImplItem, Item, LoopStmt,
    MacroDelim, MatchStmt, ModuleDecl, OpaqueAttr, OpaqueMacro, Param, Pattern, SelfKind,
    StaticDecl, Stmt, StructDecl, StructField, SubDecl, SubSig, TraitDecl, TraitItem,
    TypeAliasDecl, TypeExpr, UnaryOp, UseDecl, UsePath, UseTree, UsingStmt, VariantPayload,
    Visibility, WhereClause, WherePredicate, WhileStmt,
};
use crate::lexer::Lexer;
use crate::opaque_guard::{validate_opaque_attr, validate_opaque_macro, validate_use_tree_no_asm};
use crate::token::{Keyword, PathRootKind, Token, TokenKind};

const MAX_RECURSION_DEPTH: usize = 64;
const MAX_EXPR_CHAIN_DEPTH: usize = 256;

/// Output of lexing and parsing a `.vr` source buffer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseOutput {
    pub module: AstModule,
    pub diagnostics: Vec<Diagnostic>,
}

/// Lexes and parses a `.vr` source string into an `AstModule`.
///
/// If lexing produces any diagnostics, parsing is skipped and the lexer
/// diagnostics are returned immediately.
#[must_use]
pub fn parse(source: &str) -> ParseOutput {
    let lexed = Lexer::new(source).tokenize();
    if !lexed.diagnostics.is_empty() {
        return ParseOutput {
            module: AstModule {
                inner_docs: Vec::new(),
                inner_attrs: Vec::new(),
                items: Vec::new(),
                span: Span::new(0, source.len()),
            },
            diagnostics: lexed.diagnostics,
        };
    }
    Parser::new(source, lexed.tokens).parse_module()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BlockKind {
    Module,
    Function,
    Sub,
    Struct,
    Enum,
    Trait,
    Impl,
    Dim,
    If,
    Loop,
    Block,
    While,
    For,
    Match,
    Using,
}

impl BlockKind {
    const fn keyword(self) -> Keyword {
        match self {
            Self::Module => Keyword::Module,
            Self::Function => Keyword::Function,
            Self::Sub => Keyword::Sub,
            Self::Struct => Keyword::Struct,
            Self::Enum => Keyword::Enum,
            Self::Trait => Keyword::Trait,
            Self::Impl => Keyword::Impl,
            Self::Dim => Keyword::Dim,
            Self::If => Keyword::If,
            Self::Loop => Keyword::Loop,
            Self::Block => Keyword::Block,
            Self::While => Keyword::While,
            Self::For => Keyword::For,
            Self::Match => Keyword::Match,
            Self::Using => Keyword::Using,
        }
    }

    const fn as_str(self) -> &'static str {
        self.keyword().as_str()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FnBodyKind {
    Function,
    Sub,
}

/// Deterministic, zero-panic recursive-descent parser for Visual Rust (`.vr`).
#[derive(Debug)]
pub struct Parser<'a> {
    source: &'a str,
    line_index: LineIndex,
    tokens: Vec<Token>,
    pos: usize,
    depth: usize,
    openers: Vec<(BlockKind, Span)>,
    fn_stack: Vec<FnBodyKind>,
    diagnostics: Vec<Diagnostic>,
}

impl<'a> Parser<'a> {
    #[must_use]
    pub fn new(source: &'a str, tokens: Vec<Token>) -> Self {
        Self {
            source,
            line_index: LineIndex::new(source),
            tokens,
            pos: 0,
            depth: 0,
            openers: Vec::new(),
            fn_stack: Vec::new(),
            diagnostics: Vec::new(),
        }
    }

    #[must_use]
    pub fn parse_module(mut self) -> ParseOutput {
        let mut inner_docs = Vec::new();
        let mut inner_attrs = Vec::new();
        let mut items = Vec::new();

        self.skip_newlines();
        loop {
            if let TokenKind::DocComment {
                is_inner: true,
                text,
            } = self.peek().clone()
            {
                self.bump();
                inner_docs.push(text);
                self.skip_newlines();
                continue;
            }
            if self.is_inner_attr_start() {
                if let Some(attr) = self.parse_attr(true) {
                    inner_attrs.push(attr);
                }
                self.skip_newlines();
                continue;
            }
            break;
        }

        while !self.at_eof() {
            self.skip_newlines();
            if self.at_eof() {
                break;
            }
            let before = self.pos;
            if let Some(item) = self.parse_item() {
                items.push(item);
            } else {
                self.sync_line();
            }
            if self.pos == before && !self.at_eof() {
                self.bump();
            }
        }

        ParseOutput {
            module: AstModule {
                inner_docs,
                inner_attrs,
                items,
                span: Span::new(0, self.source.len()),
            },
            diagnostics: self.diagnostics,
        }
    }

    // -------------------------------------------------------------------------
    // Token cursor & helpers
    // -------------------------------------------------------------------------

    fn eof_span(&self) -> Span {
        Span::point(self.source.len())
    }

    fn peek(&self) -> &TokenKind {
        self.tokens
            .get(self.pos)
            .map_or(&TokenKind::Eof, |t| &t.kind)
    }

    fn peek_at(&self, offset: usize) -> &TokenKind {
        self.tokens
            .get(self.pos.saturating_add(offset))
            .map_or(&TokenKind::Eof, |t| &t.kind)
    }

    fn peek_span(&self) -> Span {
        self.tokens
            .get(self.pos)
            .map_or_else(|| self.eof_span(), |t| t.span)
    }

    fn prev_span(&self) -> Span {
        self.pos
            .checked_sub(1)
            .and_then(|idx| self.tokens.get(idx))
            .map_or_else(|| self.eof_span(), |t| t.span)
    }

    fn at_eof(&self) -> bool {
        matches!(self.peek(), TokenKind::Eof)
    }

    fn at_kw(&self, kw: Keyword) -> bool {
        *self.peek() == TokenKind::Keyword(kw)
    }

    fn at_newline_or_eof(&self) -> bool {
        matches!(self.peek(), TokenKind::Newline | TokenKind::Eof)
    }

    fn bump(&mut self) -> Token {
        if let Some(tok) = self.tokens.get(self.pos).cloned() {
            self.pos += 1;
            tok
        } else {
            Token::new(TokenKind::Eof, self.eof_span())
        }
    }

    fn eat_kw(&mut self, kw: Keyword) -> Option<Span> {
        if self.at_kw(kw) {
            Some(self.bump().span)
        } else {
            None
        }
    }

    fn eat(&mut self, kind: &TokenKind) -> Option<Span> {
        if self.peek() == kind {
            Some(self.bump().span)
        } else {
            None
        }
    }

    fn skip_newlines(&mut self) {
        while matches!(self.peek(), TokenKind::Newline) {
            self.pos += 1;
        }
    }

    fn peek_past_newlines(&self) -> &TokenKind {
        let mut idx = self.pos;
        while matches!(
            self.tokens.get(idx).map(|t| &t.kind),
            Some(TokenKind::Newline)
        ) {
            idx += 1;
        }
        self.tokens.get(idx).map_or(&TokenKind::Eof, |t| &t.kind)
    }

    fn enter_depth(&mut self, span: Span) -> bool {
        if self.depth >= MAX_RECURSION_DEPTH {
            self.error("VR1001", "maximum parser recursion depth exceeded", span);
            return false;
        }
        self.depth += 1;
        true
    }

    fn exit_depth(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }

    fn error(&mut self, code: &str, message: impl Into<String>, span: Span) {
        self.diagnostics
            .push(Diagnostic::error(DiagnosticOrigin::Parser, message, span).with_code(code));
    }

    fn sync_line(&mut self) {
        while !matches!(
            self.peek(),
            TokenKind::Newline
                | TokenKind::Eof
                | TokenKind::Keyword(Keyword::End | Keyword::Case | Keyword::Else)
        ) {
            self.pos += 1;
        }
        self.skip_newlines();
    }

    fn expect_ident(&mut self, context: &str) -> Option<(String, Span)> {
        match self.peek().clone() {
            TokenKind::Ident(name) | TokenKind::EscapedIdent(name) => {
                let span = self.bump().span;
                Some((name, span))
            }
            _ => {
                let span = self.peek_span();
                self.error("VR1003", format!("expected identifier for {context}"), span);
                None
            }
        }
    }

    fn expect_plain_ident(&mut self, context: &str) -> Option<(String, Span)> {
        match self.peek().clone() {
            TokenKind::Ident(name) => {
                let span = self.bump().span;
                Some((name, span))
            }
            _ => {
                let span = self.peek_span();
                self.error("VR1003", format!("expected identifier for {context}"), span);
                None
            }
        }
    }

    /// Parses leading qualified path roots (`crate::`, `super::` possibly repeated, or `self::`).
    /// Does not consume bare `self` if not followed by `::`.
    fn parse_path_roots(&mut self) -> Result<Vec<(PathRootKind, Span)>, ()> {
        let mut roots = Vec::new();
        loop {
            match self.peek() {
                TokenKind::PathRoot(root) => {
                    let root = *root;
                    let root_span = self.bump().span;
                    if !roots.is_empty() && root != PathRootKind::Super {
                        self.error(
                            "VR1004",
                            format!(
                                "path root `{}::` is only allowed at the start of a path",
                                root.as_str()
                            ),
                            root_span,
                        );
                        return Err(());
                    }
                    if roots.iter().any(|(r, _)| *r != PathRootKind::Super) {
                        self.error(
                            "VR1004",
                            "only `super::` may be repeated as a qualified path root",
                            root_span,
                        );
                        return Err(());
                    }
                    if self.eat(&TokenKind::ColonColon).is_none() {
                        self.error(
                            "VR1004",
                            format!("expected `::` after `{}` path root", root.as_str()),
                            self.peek_span(),
                        );
                        return Err(());
                    }
                    roots.push((root, root_span));
                }
                TokenKind::Keyword(Keyword::SelfValue)
                    if roots.is_empty()
                        && matches!(
                            self.tokens.get(self.pos + 1).map(|t| &t.kind),
                            Some(TokenKind::ColonColon)
                        ) =>
                {
                    let self_span = self.bump().span; // `self`
                    self.bump(); // `::`
                    roots.push((PathRootKind::SelfModule, self_span));
                }
                _ => break,
            }
        }
        Ok(roots)
    }

    fn expect_token(&mut self, expected: &TokenKind, label: &str) -> Option<Span> {
        if self.peek() == expected {
            Some(self.bump().span)
        } else {
            let span = self.peek_span();
            self.error("VR1004", format!("expected `{label}`"), span);
            None
        }
    }

    fn expect_kw(&mut self, kw: Keyword) -> Option<Span> {
        if self.at_kw(kw) {
            Some(self.bump().span)
        } else {
            let span = self.peek_span();
            self.error(
                "VR1004",
                format!("expected keyword `{}`", kw.as_str()),
                span,
            );
            None
        }
    }

    fn expect_newline_or_eof(&mut self) {
        if self.at_newline_or_eof() {
            self.skip_newlines();
        } else {
            let span = self.peek_span();
            self.error("VR1004", "expected newline after statement", span);
            self.sync_line();
        }
    }

    fn push_opener(&mut self, kind: BlockKind, span: Span) {
        self.openers.push((kind, span));
    }

    fn expect_end(&mut self, expected: BlockKind) -> Span {
        let opener = self.openers.pop();
        let opener_span = opener.map_or_else(|| self.peek_span(), |(_, s)| s);

        if self.at_eof() {
            let lc = self.line_index.line_col(self.source, opener_span.start);
            self.error(
                "VR1006",
                format!(
                    "unexpected end of file; unclosed `{}` opened at {}:{}",
                    expected.as_str(),
                    lc.line,
                    lc.col
                ),
                self.eof_span(),
            );
            return self.eof_span();
        }

        if self.at_kw(Keyword::End) {
            let end_start = self.peek_span();
            if let TokenKind::Keyword(found_kw) = *self.peek_at(1) {
                if found_kw == expected.keyword() {
                    self.bump(); // End
                    let kw_span = self.bump().span;
                    return end_start.merge(kw_span);
                }
                let lc = self.line_index.line_col(self.source, opener_span.start);
                let found_span =
                    end_start.merge(self.tokens.get(self.pos + 1).map_or(end_start, |t| t.span));
                let diag = Diagnostic::error(
                    DiagnosticOrigin::Parser,
                    format!(
                        "mismatched block terminator: expected `End {}`, found `End {}`",
                        expected.as_str(),
                        found_kw.as_str()
                    ),
                    found_span,
                )
                .with_code("VR1005")
                .with_note(format!(
                    "`{}` opened at line {}, column {}",
                    expected.as_str(),
                    lc.line,
                    lc.col
                ));
                self.diagnostics.push(diag);

                // If `found_kw` matches an enclosing outer opener, leave `End <found>`
                // unconsumed so the outer construct can close cleanly without cascading.
                let matches_outer = self
                    .openers
                    .iter()
                    .any(|(outer_kind, _)| outer_kind.keyword() == found_kw);
                if !matches_outer {
                    self.bump();
                    self.bump();
                }
                return found_span;
            }
            let end_span = self.bump().span;
            self.error(
                "VR1005",
                format!("expected `End {}`", expected.as_str()),
                end_span,
            );
            return end_span;
        }

        let span = self.peek_span();
        let lc = self.line_index.line_col(self.source, opener_span.start);
        self.diagnostics.push(
            Diagnostic::error(
                DiagnosticOrigin::Parser,
                format!("expected `End {}`", expected.as_str()),
                span,
            )
            .with_code("VR1005")
            .with_note(format!(
                "`{}` opened at line {}, column {}",
                expected.as_str(),
                lc.line,
                lc.col
            )),
        );
        span
    }

    // -------------------------------------------------------------------------
    // Attributes & Visibility
    // -------------------------------------------------------------------------

    fn is_inner_attr_start(&self) -> bool {
        *self.peek() == TokenKind::Hash
            && *self.peek_at(1) == TokenKind::Bang
            && *self.peek_at(2) == TokenKind::LBracket
    }

    fn is_outer_attr_start(&self) -> bool {
        *self.peek() == TokenKind::Hash && *self.peek_at(1) == TokenKind::LBracket
    }

    fn parse_outer_docs_with_spans_and_attrs(&mut self) -> (Vec<(String, Span)>, Vec<OpaqueAttr>) {
        let mut docs = Vec::new();
        let mut attrs = Vec::new();
        loop {
            if let TokenKind::DocComment {
                is_inner: false,
                text,
            } = self.peek().clone()
            {
                let span = self.bump().span;
                docs.push((text, span));
                self.skip_newlines();
                continue;
            }
            if self.is_outer_attr_start() {
                if let Some(attr) = self.parse_attr(false) {
                    attrs.push(attr);
                }
                self.skip_newlines();
                continue;
            }
            break;
        }
        (docs, attrs)
    }

    fn parse_outer_docs_and_attrs(&mut self) -> (Vec<String>, Vec<OpaqueAttr>) {
        let (docs, attrs) = self.parse_outer_docs_with_spans_and_attrs();
        (docs.into_iter().map(|(t, _)| t).collect(), attrs)
    }

    fn parse_attr(&mut self, is_inner: bool) -> Option<OpaqueAttr> {
        let start = self.expect_token(&TokenKind::Hash, "#")?;
        if is_inner {
            self.expect_token(&TokenKind::Bang, "!")?;
        }
        self.expect_token(&TokenKind::LBracket, "[")?;
        let raw_tokens = match self.peek().clone() {
            TokenKind::OpaqueRust(raw) => {
                self.bump();
                raw
            }
            _ => {
                self.error(
                    "VR1004",
                    "expected opaque attribute token tree",
                    self.peek_span(),
                );
                return None;
            }
        };
        let end = self.expect_token(&TokenKind::RBracket, "]")?;
        let full_span = start.merge(end);
        if let Some(reason) = validate_opaque_attr(&raw_tokens) {
            self.error("VR1004", reason, full_span);
            return None;
        }
        Some(OpaqueAttr {
            is_inner,
            raw_tokens,
            span: full_span,
        })
    }

    fn parse_visibility(&mut self) -> Visibility {
        let pub_span = match self.eat_kw(Keyword::Public) {
            Some(sp) => sp,
            None => return Visibility::Private,
        };
        if self.eat(&TokenKind::LParen).is_some() {
            if self.eat_kw(Keyword::Crate).is_some() {
                let _ = self.expect_token(&TokenKind::RParen, ")");
                return Visibility::PublicCrate;
            }
            if self.eat_kw(Keyword::Super).is_some() {
                let _ = self.expect_token(&TokenKind::RParen, ")");
                return Visibility::PublicSuper;
            }
            if self.eat_kw(Keyword::In).is_some() {
                let Ok(roots) = self.parse_path_roots() else {
                    let _ = self.eat(&TokenKind::RParen);
                    return Visibility::Public;
                };
                if roots.is_empty() {
                    self.error(
                        "VR1004",
                        "`Public(In ...)` requires a `crate::` or `super::` qualified module path",
                        self.peek_span(),
                    );
                    while !matches!(
                        self.peek(),
                        TokenKind::RParen | TokenKind::Newline | TokenKind::Eof
                    ) {
                        self.bump();
                    }
                    let _ = self.eat(&TokenKind::RParen);
                    return Visibility::Public;
                }
                if roots.iter().any(|(r, _)| *r == PathRootKind::SelfModule) {
                    self.error(
                        "VR1004",
                        "`Public(In self::...)` is not supported",
                        self.peek_span(),
                    );
                    while !matches!(
                        self.peek(),
                        TokenKind::RParen | TokenKind::Newline | TokenKind::Eof
                    ) {
                        self.bump();
                    }
                    let _ = self.eat(&TokenKind::RParen);
                    return Visibility::Public;
                }
                let Some((first, first_span)) = self.expect_ident("visibility module path") else {
                    let _ = self.eat(&TokenKind::RParen);
                    return Visibility::Public;
                };
                let mut segments = vec![(first, first_span)];
                while self.eat(&TokenKind::ColonColon).is_some() {
                    let Some((seg, seg_span)) = self.expect_ident("visibility module path segment")
                    else {
                        break;
                    };
                    segments.push((seg, seg_span));
                }
                let rp = self
                    .expect_token(&TokenKind::RParen, ")")
                    .unwrap_or(self.prev_span());
                return Visibility::PublicIn {
                    roots,
                    segments,
                    span: pub_span.merge(rp),
                };
            }
            self.error(
                "VR1004",
                "expected `Crate`, `Super`, or `In <path>` inside `Public(...)`",
                self.peek_span(),
            );
            while !matches!(
                self.peek(),
                TokenKind::RParen | TokenKind::Newline | TokenKind::Eof
            ) {
                self.bump();
            }
            let _ = self.eat(&TokenKind::RParen);
            return Visibility::Public;
        }
        Visibility::Public
    }

    // -------------------------------------------------------------------------
    // Items
    // -------------------------------------------------------------------------

    fn parse_item(&mut self) -> Option<Item> {
        let (docs, attrs) = self.parse_outer_docs_and_attrs();
        if self.at_eof() {
            return None;
        }

        // Check for top-level opaque macro invocation (ident!(...) / path::macro!(...))
        if docs.is_empty() && attrs.is_empty() && self.is_macro_call_start() {
            let mac = self.parse_opaque_macro()?;
            self.skip_newlines();
            return Some(Item::OpaqueMacro(mac));
        }

        let vis_start = self.peek_span();
        let visibility = self.parse_visibility();

        match self.peek() {
            TokenKind::Keyword(Keyword::Use) => self
                .parse_use(docs, attrs, visibility, vis_start)
                .map(Item::Use),
            TokenKind::Keyword(Keyword::Module) => {
                let start = if visibility == Visibility::Private {
                    self.peek_span()
                } else {
                    vis_start
                };
                self.parse_module_decl(docs, attrs, visibility, start)
                    .map(Item::Module)
            }
            TokenKind::Keyword(Keyword::Type) => {
                let start = if visibility == Visibility::Private {
                    self.peek_span()
                } else {
                    vis_start
                };
                self.parse_type_alias(docs, attrs, visibility, start)
                    .map(Item::TypeAlias)
            }
            TokenKind::Keyword(Keyword::Async) => {
                let async_span = self.bump().span;
                let start = if visibility == Visibility::Private {
                    async_span
                } else {
                    vis_start
                };
                match self.peek() {
                    TokenKind::Keyword(Keyword::Function) => self
                        .parse_function(docs, attrs, visibility, false, true, start)
                        .map(Item::Function),
                    TokenKind::Keyword(Keyword::Sub) => self
                        .parse_sub(docs, attrs, visibility, false, true, start)
                        .map(Item::Sub),
                    _ => {
                        self.error(
                            "VR1004",
                            "expected `Function` or `Sub` after `Async`",
                            self.peek_span(),
                        );
                        None
                    }
                }
            }
            TokenKind::Keyword(Keyword::Const) => {
                let start = if visibility == Visibility::Private {
                    self.peek_span()
                } else {
                    vis_start
                };
                match self.peek_at(1) {
                    TokenKind::Keyword(Keyword::Function) => {
                        self.bump(); // `Const`
                        self.parse_function(docs, attrs, visibility, true, false, start)
                            .map(Item::Function)
                    }
                    TokenKind::Keyword(Keyword::Sub) => {
                        self.bump(); // `Const`
                        self.parse_sub(docs, attrs, visibility, true, false, start)
                            .map(Item::Sub)
                    }
                    TokenKind::Keyword(Keyword::Async) => {
                        self.error(
                            "VR1004",
                            "`Const Async` functions are not supported",
                            start.merge(self.peek_span()),
                        );
                        None
                    }
                    _ => self
                        .parse_const(docs, attrs, visibility, start)
                        .map(Item::Const),
                }
            }
            TokenKind::Keyword(Keyword::Static) => {
                let start = if visibility == Visibility::Private {
                    self.peek_span()
                } else {
                    vis_start
                };
                self.parse_static(docs, attrs, visibility, start)
                    .map(Item::Static)
            }
            TokenKind::Keyword(Keyword::Function) => {
                let start = if visibility == Visibility::Private {
                    self.peek_span()
                } else {
                    vis_start
                };
                self.parse_function(docs, attrs, visibility, false, false, start)
                    .map(Item::Function)
            }
            TokenKind::Keyword(Keyword::Sub) => {
                let start = if visibility == Visibility::Private {
                    self.peek_span()
                } else {
                    vis_start
                };
                self.parse_sub(docs, attrs, visibility, false, false, start)
                    .map(Item::Sub)
            }
            TokenKind::Keyword(Keyword::Struct) => {
                let start = if visibility == Visibility::Private {
                    self.peek_span()
                } else {
                    vis_start
                };
                self.parse_struct(docs, attrs, visibility, start)
                    .map(Item::Struct)
            }
            TokenKind::Keyword(Keyword::Enum) => {
                let start = if visibility == Visibility::Private {
                    self.peek_span()
                } else {
                    vis_start
                };
                self.parse_enum(docs, attrs, visibility, start)
                    .map(Item::Enum)
            }
            TokenKind::Keyword(Keyword::Trait) => {
                let start = if visibility == Visibility::Private {
                    self.peek_span()
                } else {
                    vis_start
                };
                self.parse_trait(docs, attrs, visibility, start)
                    .map(Item::Trait)
            }
            TokenKind::Keyword(Keyword::Impl) => {
                if visibility != Visibility::Private {
                    self.error(
                        "VR1004",
                        "`Impl` blocks cannot have visibility modifiers",
                        vis_start,
                    );
                }
                self.parse_impl(docs, attrs).map(Item::Impl)
            }
            _ => {
                self.error(
                    "VR1004",
                    "expected top-level item (`Use`, `Const`, `Static`, `Function`, `Sub`, `Struct`, `Enum`, `Trait`, `Impl`)",
                    self.peek_span(),
                );
                None
            }
        }
    }

    fn parse_type_alias(
        &mut self,
        docs: Vec<String>,
        attrs: Vec<OpaqueAttr>,
        visibility: Visibility,
        start: Span,
    ) -> Option<TypeAliasDecl> {
        self.expect_kw(Keyword::Type)?;
        let (name, name_span) = self.expect_ident("type alias name")?;
        let generics = self.parse_generic_params();
        let where_clause = self.parse_optional_where_clause_inner(true);
        self.expect_token(&TokenKind::Eq, "=")?;
        self.skip_newlines();
        let ty = self.parse_type()?;
        let end = self.prev_span();
        self.expect_newline_or_eof();
        self.skip_newlines();
        Some(TypeAliasDecl {
            docs,
            attrs,
            visibility,
            name,
            name_span,
            generics,
            where_clause,
            ty,
            span: start.merge(end),
        })
    }

    fn parse_const(
        &mut self,
        docs: Vec<String>,
        attrs: Vec<OpaqueAttr>,
        visibility: Visibility,
        start: Span,
    ) -> Option<ConstDecl> {
        let const_span = self.expect_kw(Keyword::Const)?;
        if self.at_kw(Keyword::Function) || self.at_kw(Keyword::Sub) {
            self.error(
                "VR1004",
                "`Const Function` / `Const Sub` declarations are not supported",
                const_span,
            );
            self.sync_line();
            return None;
        }
        let (name, name_span) = self.expect_ident("const name")?;
        self.expect_token(&TokenKind::Colon, ":")?;
        let ty = self.parse_type_before_eq()?;
        self.expect_token(&TokenKind::Eq, "=")?;
        self.skip_newlines();
        let value = self.parse_expr()?;
        let end = self.prev_span();
        self.expect_newline_or_eof();
        Some(ConstDecl {
            docs,
            attrs,
            visibility,
            name,
            name_span,
            ty,
            value,
            span: start.merge(end),
        })
    }

    fn parse_static(
        &mut self,
        docs: Vec<String>,
        attrs: Vec<OpaqueAttr>,
        visibility: Visibility,
        start: Span,
    ) -> Option<StaticDecl> {
        self.expect_kw(Keyword::Static)?;
        if let Some(mut_span) = self.eat_kw(Keyword::Mutable) {
            self.error(
                "VR1004",
                "mutable statics (`Static Mutable`) are not supported",
                mut_span,
            );
            self.sync_line();
            return None;
        }
        let (name, name_span) = self.expect_ident("static name")?;
        self.expect_token(&TokenKind::Colon, ":")?;
        let ty = self.parse_type_before_eq()?;
        self.expect_token(&TokenKind::Eq, "=")?;
        self.skip_newlines();
        let value = self.parse_expr()?;
        let end = self.prev_span();
        self.expect_newline_or_eof();
        Some(StaticDecl {
            docs,
            attrs,
            visibility,
            name,
            name_span,
            ty,
            value,
            span: start.merge(end),
        })
    }

    fn parse_use(
        &mut self,
        docs: Vec<String>,
        attrs: Vec<OpaqueAttr>,
        visibility: Visibility,
        start: Span,
    ) -> Option<UseDecl> {
        let use_span = self.expect_kw(Keyword::Use)?;
        let decl_start = if visibility == Visibility::Private {
            use_span
        } else {
            start
        };
        let tree = self.parse_use_tree(true, false)?;
        let end = self.prev_span();
        self.expect_newline_or_eof();
        if let Some(asm_span) = validate_use_tree_no_asm(&tree) {
            self.error(
                "VR1004",
                "importing inline assembly macros (`asm`/`global_asm`/`naked_asm`) is not supported",
                asm_span,
            );
            return None;
        }
        Some(UseDecl {
            docs,
            attrs,
            visibility,
            tree,
            span: decl_start.merge(end),
        })
    }

    fn parse_use_tree(&mut self, is_top_level: bool, in_prefixed_group: bool) -> Option<UseTree> {
        let start = self.peek_span();
        if !self.enter_depth(start) {
            return None;
        }
        let res = self.parse_use_tree_inner(is_top_level, in_prefixed_group, start);
        self.exit_depth();
        res
    }

    fn parse_use_tree_inner(
        &mut self,
        is_top_level: bool,
        in_prefixed_group: bool,
        start: Span,
    ) -> Option<UseTree> {
        if *self.peek() == TokenKind::Star {
            let star_span = self.bump().span;
            if is_top_level || !in_prefixed_group {
                self.error(
                    "VR1004",
                    "top-level or bare `*` glob import requires a module prefix",
                    star_span,
                );
                return None;
            }
            return Some(UseTree::Glob {
                prefix: UsePath {
                    roots: Vec::new(),
                    segments: Vec::new(),
                    span: star_span,
                },
                span: star_span,
            });
        }

        // Bare group without prefix: `Use {a, b}` or nested `{...}`
        if *self.peek() == TokenKind::LBrace {
            let items = self.parse_use_group_items(in_prefixed_group)?;
            let end = self.prev_span();
            return Some(UseTree::Group {
                prefix: None,
                items,
                span: start.merge(end),
            });
        }

        // `self` inside a group: `Use foo::{self, bar}` or `self As alias`
        if !is_top_level
            && self.at_kw(Keyword::SelfValue)
            && !matches!(
                self.tokens.get(self.pos + 1).map(|t| &t.kind),
                Some(TokenKind::ColonColon)
            )
        {
            let self_span = self.bump().span;
            let alias = if self.eat_kw(Keyword::As).is_some() {
                if *self.peek() == TokenKind::Underscore {
                    let sp = self.bump().span;
                    self.error("VR1004", "unnamed `_` use alias is not supported", sp);
                    return None;
                }
                let (a, a_span) = self.expect_ident("use alias")?;
                Some((a, a_span))
            } else {
                None
            };
            let end = alias.as_ref().map_or(self_span, |(_, sp)| *sp);
            return Some(UseTree::SelfRef {
                alias,
                span: self_span.merge(end),
            });
        }

        let roots = if is_top_level {
            self.parse_path_roots().ok()?
        } else {
            if matches!(self.peek(), TokenKind::PathRoot(_)) {
                let sp = self.bump().span;
                self.error(
                    "VR1004",
                    "path roots (`crate::`, `super::`, `self::`) are only allowed at the top level of a `Use` path",
                    sp,
                );
                return None;
            }
            Vec::new()
        };

        // After `crate::` / `super::` / `self::`, allow `{...}` or `*` directly
        if !roots.is_empty() && *self.peek() == TokenKind::LBrace {
            let prefix = UsePath {
                roots,
                segments: Vec::new(),
                span: start.merge(self.prev_span()),
            };
            let items = self.parse_use_group_items(true)?;
            let end = self.prev_span();
            return Some(UseTree::Group {
                prefix: Some(prefix),
                items,
                span: start.merge(end),
            });
        }
        if !roots.is_empty() && *self.peek() == TokenKind::Star {
            let star_span = self.bump().span;
            let prefix = UsePath {
                roots,
                segments: Vec::new(),
                span: start.merge(star_span),
            };
            return Some(UseTree::Glob {
                prefix,
                span: start.merge(star_span),
            });
        }

        let (first, mut end) = self.expect_ident("use path")?;
        let mut segments = vec![(first, end)];

        while self.eat(&TokenKind::ColonColon).is_some() {
            if *self.peek() == TokenKind::LBrace {
                let prefix = UsePath {
                    roots,
                    segments,
                    span: start.merge(end),
                };
                let items = self.parse_use_group_items(true)?;
                let gend = self.prev_span();
                return Some(UseTree::Group {
                    prefix: Some(prefix),
                    items,
                    span: start.merge(gend),
                });
            }
            if *self.peek() == TokenKind::Star {
                let star_span = self.bump().span;
                let prefix = UsePath {
                    roots,
                    segments,
                    span: start.merge(end),
                };
                return Some(UseTree::Glob {
                    prefix,
                    span: start.merge(star_span),
                });
            }
            let (seg, seg_span) = self.expect_ident("use path segment")?;
            segments.push((seg, seg_span));
            end = seg_span;
        }

        let path = UsePath {
            roots,
            segments,
            span: start.merge(end),
        };

        if self.eat_kw(Keyword::As).is_some() {
            if *self.peek() == TokenKind::Underscore {
                let sp = self.bump().span;
                self.error("VR1004", "unnamed `_` use alias is not supported", sp);
                return None;
            }
            let (alias, alias_span) = self.expect_ident("use alias")?;
            return Some(UseTree::Alias {
                path,
                alias,
                alias_span,
                span: start.merge(alias_span),
            });
        }

        Some(UseTree::Path(path))
    }

    fn parse_use_group_items(&mut self, in_prefixed_group: bool) -> Option<Vec<UseTree>> {
        let lb = self.expect_token(&TokenKind::LBrace, "{")?;
        self.skip_newlines();
        let mut items = Vec::new();
        while !matches!(self.peek(), TokenKind::RBrace | TokenKind::Eof) {
            let before = self.pos;
            if let Some(item) = self.parse_use_tree(false, in_prefixed_group) {
                items.push(item);
            } else {
                break;
            }
            self.skip_newlines();
            if self.eat(&TokenKind::Comma).is_some() {
                self.skip_newlines();
            } else {
                break;
            }
            if self.pos == before && !self.at_eof() {
                self.bump();
            }
        }
        let rb = self.expect_token(&TokenKind::RBrace, "}")?;
        if items.is_empty() {
            self.error(
                "VR1004",
                "empty `Use` import group `{}` is not allowed",
                lb.merge(rb),
            );
            return None;
        }
        Some(items)
    }

    fn parse_module_decl(
        &mut self,
        docs: Vec<String>,
        attrs: Vec<OpaqueAttr>,
        visibility: Visibility,
        start: Span,
    ) -> Option<ModuleDecl> {
        let module_kw_span = self.expect_kw(Keyword::Module)?;
        let (name, name_span) = self.expect_ident("module name")?;
        if self.eat_kw(Keyword::Block).is_some() {
            if !self.enter_depth(module_kw_span) {
                return None;
            }
            self.expect_newline_or_eof();
            self.push_opener(BlockKind::Module, module_kw_span);
            let mut items = Vec::new();
            while !self.at_eof() && !self.at_kw(Keyword::End) {
                self.skip_newlines();
                if self.at_eof() || self.at_kw(Keyword::End) {
                    break;
                }
                let before = self.pos;
                if let Some(item) = self.parse_item() {
                    items.push(item);
                } else {
                    self.sync_line();
                }
                if self.pos == before && !self.at_eof() {
                    self.bump();
                }
            }
            let end = self.expect_end(BlockKind::Module);
            self.skip_newlines();
            self.exit_depth();
            return Some(ModuleDecl {
                docs,
                attrs,
                visibility,
                module_kw_span,
                name,
                name_span,
                items: Some(items),
                span: start.merge(end),
            });
        }
        if *self.peek() == TokenKind::LBrace {
            let brace_span = self.peek_span();
            self.error(
                "VR1004",
                "inline module blocks use `Module name Block ... End Module`, not `{ ... }`",
                brace_span,
            );
            let mut depth = 0usize;
            while !self.at_eof() {
                match self.peek() {
                    TokenKind::LBrace => {
                        depth += 1;
                        self.bump();
                    }
                    TokenKind::RBrace => {
                        self.bump();
                        depth = depth.saturating_sub(1);
                        if depth == 0 {
                            break;
                        }
                    }
                    _ => {
                        self.bump();
                    }
                }
            }
            self.skip_newlines();
            return None;
        }
        self.expect_newline_or_eof();
        Some(ModuleDecl {
            docs,
            attrs,
            visibility,
            module_kw_span,
            name,
            name_span,
            items: None,
            span: start.merge(name_span),
        })
    }

    fn parse_generic_params(&mut self) -> Option<GenericParams> {
        if *self.peek() == TokenKind::Lt {
            let span = self.peek_span();
            self.error(
                "VR1002",
                "generic parameters in Visual Rust use `Of ...`, not `<...>`",
                span,
            );
            return None;
        }
        let start = self.eat_kw(Keyword::Of)?;
        self.skip_newlines();
        let mut params = Vec::new();
        let mut seen_type = false;
        let mut end = start;

        loop {
            if let Some(lt_kw) = self.eat_kw(Keyword::Lifetime) {
                if seen_type {
                    self.error(
                        "VR1007",
                        "lifetime parameters must precede type parameters in `Of` list",
                        lt_kw,
                    );
                }
                if let Some((name, nspan)) = self.expect_plain_ident("lifetime parameter") {
                    if name == "static" {
                        self.error(
                            "VR1004",
                            "reserved lifetime `static` cannot be declared as a generic lifetime parameter",
                            nspan,
                        );
                    }
                    end = nspan;
                    params.push(GenericParam::Lifetime {
                        name,
                        span: lt_kw.merge(nspan),
                    });
                }
            } else if let Some((name, nspan)) = self.expect_ident("generic type parameter") {
                seen_type = true;
                end = nspan;
                params.push(GenericParam::Type { name, span: nspan });
            } else {
                break;
            }

            if self.eat(&TokenKind::Comma).is_some() {
                self.skip_newlines();
                continue;
            }
            break;
        }

        Some(GenericParams {
            params,
            span: start.merge(end),
        })
    }

    fn parse_optional_where_clause(&mut self) -> Option<WhereClause> {
        self.parse_optional_where_clause_inner(false)
    }

    fn parse_optional_where_clause_inner(&mut self, eq_terminates: bool) -> Option<WhereClause> {
        if *self.peek_past_newlines() != TokenKind::Keyword(Keyword::Where) {
            return None;
        }
        self.skip_newlines();
        let start = self.expect_kw(Keyword::Where)?;
        self.skip_newlines();
        let mut predicates = Vec::new();
        let mut end = start;

        loop {
            if let Some(lt_kw) = self.eat_kw(Keyword::Lifetime) {
                let (longer, _) = self.expect_plain_ident("lifetime name")?;
                self.expect_kw(Keyword::Outlives)?;
                self.expect_kw(Keyword::Lifetime)?;
                let (shorter, sspan) = self.expect_plain_ident("lifetime name")?;
                end = sspan;
                predicates.push(WherePredicate::LifetimeOutlives {
                    longer,
                    shorter,
                    span: lt_kw.merge(sspan),
                });
            } else if let Some((target, tspan)) = self.expect_ident("where target") {
                if self.eat_kw(Keyword::Implements).is_some() {
                    let mut bounds = Vec::new();
                    if let Some(first_bound) = self.parse_trait_bound_type(eq_terminates) {
                        end = self.prev_span();
                        bounds.push(first_bound);
                        while self.eat(&TokenKind::Plus).is_some() {
                            self.skip_newlines();
                            if let Some(b) = self.parse_trait_bound_type(eq_terminates) {
                                end = self.prev_span();
                                bounds.push(b);
                            } else {
                                break;
                            }
                        }
                    }
                    predicates.push(WherePredicate::Implements {
                        target,
                        bounds,
                        span: tspan.merge(end),
                    });
                } else if self.eat_kw(Keyword::Outlives).is_some() {
                    self.expect_kw(Keyword::Lifetime)?;
                    let (lifetime, lspan) = self.expect_plain_ident("lifetime name")?;
                    end = lspan;
                    predicates.push(WherePredicate::TypeOutlives {
                        target,
                        lifetime,
                        span: tspan.merge(lspan),
                    });
                } else {
                    self.error(
                        "VR1004",
                        "expected `Implements` or `Outlives` in `Where` clause",
                        self.peek_span(),
                    );
                    break;
                }
            } else {
                break;
            }

            if self.eat(&TokenKind::Comma).is_some() {
                self.skip_newlines();
                continue;
            }
            break;
        }

        Some(WhereClause {
            predicates,
            span: start.merge(end),
        })
    }

    fn parse_param_list(&mut self) -> Vec<Param> {
        let mut params = Vec::new();
        if self.expect_token(&TokenKind::LParen, "(").is_none() {
            return params;
        }
        self.skip_newlines();
        while !matches!(self.peek(), TokenKind::RParen | TokenKind::Eof) {
            if let Some(param) = self.parse_param() {
                params.push(param);
            } else {
                while !matches!(
                    self.peek(),
                    TokenKind::Comma | TokenKind::RParen | TokenKind::Eof
                ) {
                    self.pos += 1;
                }
            }
            self.skip_newlines();
            if self.eat(&TokenKind::Comma).is_some() {
                self.skip_newlines();
            } else {
                break;
            }
        }
        let _ = self.expect_token(&TokenKind::RParen, ")");
        params
    }

    fn parse_param(&mut self) -> Option<Param> {
        let start = self.peek_span();
        if self.eat_kw(Keyword::SelfValue).is_some() {
            return Some(Param::SelfParam {
                kind: SelfKind::Owned,
                span: start,
            });
        }
        if self.at_kw(Keyword::Mutable)
            && *self.peek_at(1) == TokenKind::Keyword(Keyword::SelfValue)
        {
            self.bump();
            let end = self.bump().span;
            return Some(Param::SelfParam {
                kind: SelfKind::OwnedMut,
                span: start.merge(end),
            });
        }
        if self.at_kw(Keyword::Borrow) {
            if *self.peek_at(1) == TokenKind::Keyword(Keyword::SelfValue) {
                self.bump();
                let end = self.bump().span;
                return Some(Param::SelfParam {
                    kind: SelfKind::Borrow,
                    span: start.merge(end),
                });
            }
            if *self.peek_at(1) == TokenKind::Keyword(Keyword::Mutable)
                && *self.peek_at(2) == TokenKind::Keyword(Keyword::SelfValue)
            {
                self.bump();
                self.bump();
                let end = self.bump().span;
                return Some(Param::SelfParam {
                    kind: SelfKind::BorrowMut,
                    span: start.merge(end),
                });
            }
        }

        let pattern = self.parse_pattern()?;
        self.expect_token(&TokenKind::Colon, ":")?;
        self.skip_newlines();
        let ty = self.parse_param_or_return_type()?;
        let end = self.prev_span();
        Some(Param::Typed {
            pattern,
            ty,
            span: start.merge(end),
        })
    }

    fn parse_function(
        &mut self,
        docs: Vec<String>,
        attrs: Vec<OpaqueAttr>,
        visibility: Visibility,
        is_const: bool,
        is_async: bool,
        start: Span,
    ) -> Option<FunctionDecl> {
        let fn_kw = self.expect_kw(Keyword::Function)?;
        let (name, name_span) = self.expect_ident("function name")?;
        let generics = self.parse_generic_params();
        let params = self.parse_param_list();
        let returns_span = self.expect_kw(Keyword::Returns)?;
        let return_type = self.parse_param_or_return_type()?;
        let where_clause = self.parse_optional_where_clause();
        self.expect_newline_or_eof();

        self.push_opener(BlockKind::Function, fn_kw);
        self.fn_stack.push(FnBodyKind::Function);
        let body = self.parse_block_stmts(&[BlockKind::Function]);
        self.fn_stack.pop();
        let end = self.expect_end(BlockKind::Function);
        self.skip_newlines();

        Some(FunctionDecl {
            docs,
            attrs,
            visibility,
            is_const,
            is_async,
            name,
            name_span,
            generics,
            params,
            returns_span,
            return_type,
            where_clause,
            body,
            span: start.merge(end),
        })
    }

    fn parse_sub(
        &mut self,
        docs: Vec<String>,
        attrs: Vec<OpaqueAttr>,
        visibility: Visibility,
        is_const: bool,
        is_async: bool,
        start: Span,
    ) -> Option<SubDecl> {
        let sub_kw = self.expect_kw(Keyword::Sub)?;
        let (name, name_span) = self.expect_ident("subroutine name")?;
        let generics = self.parse_generic_params();
        let params = self.parse_param_list();
        if self.at_kw(Keyword::Returns) {
            self.error(
                "VR1009",
                "`Sub` returns unit and cannot declare `Returns`; use `Function` instead",
                self.peek_span(),
            );
            self.bump();
            let _ = self.parse_type();
        }
        let where_clause = self.parse_optional_where_clause();
        self.expect_newline_or_eof();

        self.push_opener(BlockKind::Sub, sub_kw);
        self.fn_stack.push(FnBodyKind::Sub);
        let body = self.parse_block_stmts(&[BlockKind::Sub]);
        self.fn_stack.pop();
        let end = self.expect_end(BlockKind::Sub);
        self.skip_newlines();

        Some(SubDecl {
            docs,
            attrs,
            visibility,
            is_const,
            is_async,
            name,
            name_span,
            generics,
            params,
            where_clause,
            body,
            span: start.merge(end),
        })
    }

    fn parse_struct(
        &mut self,
        docs: Vec<String>,
        attrs: Vec<OpaqueAttr>,
        visibility: Visibility,
        start: Span,
    ) -> Option<StructDecl> {
        let kw_span = self.expect_kw(Keyword::Struct)?;
        let (name, _) = self.expect_ident("struct name")?;
        let generics = self.parse_generic_params();
        let where_clause = self.parse_optional_where_clause();
        self.expect_newline_or_eof();

        self.push_opener(BlockKind::Struct, kw_span);
        let mut fields = Vec::new();
        while !self.at_eof() && !self.at_kw(Keyword::End) {
            self.skip_newlines();
            if self.at_eof() || self.at_kw(Keyword::End) {
                break;
            }
            let before = self.pos;
            let (f_docs, f_attrs) = self.parse_outer_docs_with_spans_and_attrs();
            let f_start = self.peek_span();
            let f_vis = self.parse_visibility();
            if let Some((f_name, f_name_span)) = self.expect_ident("struct field") {
                if self.expect_token(&TokenKind::Colon, ":").is_some()
                    && let Some(ty) = self.parse_type()
                {
                    let f_end = self.prev_span();
                    let span = if f_vis == Visibility::Private {
                        f_name_span.merge(f_end)
                    } else {
                        f_start.merge(f_end)
                    };
                    fields.push(StructField {
                        docs: f_docs,
                        attrs: f_attrs,
                        visibility: f_vis,
                        name: f_name,
                        ty,
                        span,
                    });
                }
            }
            self.expect_newline_or_eof();
            if self.pos == before && !self.at_eof() {
                self.bump();
            }
        }
        let end = self.expect_end(BlockKind::Struct);
        self.skip_newlines();

        Some(StructDecl {
            docs,
            attrs,
            visibility,
            name,
            generics,
            where_clause,
            fields,
            span: start.merge(end),
        })
    }

    fn parse_enum(
        &mut self,
        docs: Vec<String>,
        attrs: Vec<OpaqueAttr>,
        visibility: Visibility,
        start: Span,
    ) -> Option<EnumDecl> {
        let kw_span = self.expect_kw(Keyword::Enum)?;
        let (name, _) = self.expect_ident("enum name")?;
        let generics = self.parse_generic_params();
        let where_clause = self.parse_optional_where_clause();
        self.expect_newline_or_eof();

        self.push_opener(BlockKind::Enum, kw_span);
        let mut variants = Vec::new();
        while !self.at_eof() && !self.at_kw(Keyword::End) {
            self.skip_newlines();
            if self.at_eof() || self.at_kw(Keyword::End) {
                break;
            }
            let before = self.pos;
            let (v_docs, v_attrs) = self.parse_outer_docs_with_spans_and_attrs();
            if let Some((v_name, v_span)) = self.expect_ident("enum variant") {
                let mut v_end = v_span;
                let payload = if self.eat(&TokenKind::LParen).is_some() {
                    self.skip_newlines();
                    let mut tys = Vec::new();
                    while !matches!(self.peek(), TokenKind::RParen | TokenKind::Eof) {
                        if let Some(ty) = self.parse_type_arg() {
                            tys.push(ty);
                        } else {
                            break;
                        }
                        self.skip_newlines();
                        if self.eat(&TokenKind::Comma).is_some() {
                            self.skip_newlines();
                        } else {
                            break;
                        }
                    }
                    if let Some(rp) = self.expect_token(&TokenKind::RParen, ")") {
                        v_end = rp;
                    }
                    VariantPayload::Tuple(tys)
                } else if self.eat(&TokenKind::LBrace).is_some() {
                    self.skip_newlines();
                    let mut sfields = Vec::new();
                    while !matches!(self.peek(), TokenKind::RBrace | TokenKind::Eof) {
                        if let Some((fn_name, fn_span)) = self.expect_ident("variant field") {
                            if self.expect_token(&TokenKind::Colon, ":").is_some()
                                && let Some(ty) = self.parse_type()
                            {
                                let fe = self.prev_span();
                                sfields.push(StructField {
                                    docs: Vec::new(),
                                    attrs: Vec::new(),
                                    visibility: Visibility::Private,
                                    name: fn_name,
                                    ty,
                                    span: fn_span.merge(fe),
                                });
                            }
                        } else {
                            break;
                        }
                        self.skip_newlines();
                        if self.eat(&TokenKind::Comma).is_some() {
                            self.skip_newlines();
                        } else {
                            break;
                        }
                    }
                    if let Some(rb) = self.expect_token(&TokenKind::RBrace, "}") {
                        v_end = rb;
                    }
                    VariantPayload::Struct(sfields)
                } else {
                    VariantPayload::Unit
                };
                variants.push(EnumVariant {
                    docs: v_docs,
                    attrs: v_attrs,
                    name: v_name,
                    payload,
                    span: v_span.merge(v_end),
                });
            }
            self.expect_newline_or_eof();
            if self.pos == before && !self.at_eof() {
                self.bump();
            }
        }
        let end = self.expect_end(BlockKind::Enum);
        self.skip_newlines();

        Some(EnumDecl {
            docs,
            attrs,
            visibility,
            name,
            generics,
            where_clause,
            variants,
            span: start.merge(end),
        })
    }

    fn is_trait_item_boundary(&self) -> bool {
        match self.peek() {
            TokenKind::Eof
            | TokenKind::Hash
            | TokenKind::DocComment { .. }
            | TokenKind::Keyword(
                Keyword::Type | Keyword::Async | Keyword::Function | Keyword::Sub | Keyword::Public,
            ) => true,
            TokenKind::Keyword(Keyword::End) => {
                *self.peek_at(1) == TokenKind::Keyword(Keyword::Trait)
            }
            _ => false,
        }
    }

    fn parse_trait(
        &mut self,
        docs: Vec<String>,
        attrs: Vec<OpaqueAttr>,
        visibility: Visibility,
        start: Span,
    ) -> Option<TraitDecl> {
        let kw_span = self.expect_kw(Keyword::Trait)?;
        let (name, _) = self.expect_ident("trait name")?;
        let generics = self.parse_generic_params();
        let where_clause = self.parse_optional_where_clause();
        self.expect_newline_or_eof();

        self.push_opener(BlockKind::Trait, kw_span);
        let mut items = Vec::new();

        while !self.at_eof() && !self.at_kw(Keyword::End) {
            self.skip_newlines();
            if self.at_eof() || self.at_kw(Keyword::End) {
                break;
            }
            let before = self.pos;
            let (item_docs_spanned, item_attrs) = self.parse_outer_docs_with_spans_and_attrs();
            if let Some(type_span) = self.eat_kw(Keyword::Type) {
                if let Some((assoc_name, assoc_span)) = self.expect_ident("associated type") {
                    items.push(TraitItem::AssocType {
                        docs: item_docs_spanned,
                        attrs: item_attrs,
                        name: assoc_name,
                        span: type_span.merge(assoc_span),
                    });
                }
                self.expect_newline_or_eof();
                continue;
            }
            let item_docs: Vec<String> = item_docs_spanned.into_iter().map(|(t, _)| t).collect();

            let is_async = self.eat_kw(Keyword::Async).is_some();
            if self.at_kw(Keyword::Function) {
                let fn_kw = self.bump().span;
                if let Some((fn_name, name_span)) = self.expect_ident("trait function") {
                    let fn_generics = self.parse_generic_params();
                    let params = self.parse_param_list();
                    if let Some(returns_span) = self.expect_kw(Keyword::Returns)
                        && let Some(return_type) = self.parse_param_or_return_type()
                    {
                        let fn_wc = self.parse_optional_where_clause();
                        let header_end = self.prev_span();
                        self.expect_newline_or_eof();

                        if self.is_trait_item_boundary() {
                            items.push(TraitItem::FunctionSig(FunctionSig {
                                docs: item_docs,
                                attrs: item_attrs,
                                is_async,
                                name: fn_name,
                                name_span,
                                generics: fn_generics,
                                params,
                                returns_span,
                                return_type,
                                where_clause: fn_wc,
                                span: fn_kw.merge(header_end),
                            }));
                        } else {
                            self.push_opener(BlockKind::Function, fn_kw);
                            self.fn_stack.push(FnBodyKind::Function);
                            let body = self.parse_block_stmts(&[BlockKind::Function]);
                            self.fn_stack.pop();
                            let end = self.expect_end(BlockKind::Function);
                            self.skip_newlines();
                            items.push(TraitItem::Function(FunctionDecl {
                                docs: item_docs,
                                attrs: item_attrs,
                                visibility: Visibility::Private,
                                is_const: false,
                                is_async,
                                name: fn_name,
                                name_span,
                                generics: fn_generics,
                                params,
                                returns_span,
                                return_type,
                                where_clause: fn_wc,
                                body,
                                span: fn_kw.merge(end),
                            }));
                        }
                    } else {
                        self.sync_line();
                    }
                } else {
                    self.sync_line();
                }
            } else if self.at_kw(Keyword::Sub) {
                let sub_kw = self.bump().span;
                if let Some((sub_name, name_span)) = self.expect_ident("trait sub") {
                    let sub_generics = self.parse_generic_params();
                    let params = self.parse_param_list();
                    let sub_wc = self.parse_optional_where_clause();
                    let header_end = self.prev_span();
                    self.expect_newline_or_eof();

                    if self.is_trait_item_boundary() {
                        items.push(TraitItem::SubSig(SubSig {
                            docs: item_docs,
                            attrs: item_attrs,
                            is_async,
                            name: sub_name,
                            name_span,
                            generics: sub_generics,
                            params,
                            where_clause: sub_wc,
                            span: sub_kw.merge(header_end),
                        }));
                    } else {
                        self.push_opener(BlockKind::Sub, sub_kw);
                        self.fn_stack.push(FnBodyKind::Sub);
                        let body = self.parse_block_stmts(&[BlockKind::Sub]);
                        self.fn_stack.pop();
                        let end = self.expect_end(BlockKind::Sub);
                        self.skip_newlines();
                        items.push(TraitItem::Sub(SubDecl {
                            docs: item_docs,
                            attrs: item_attrs,
                            visibility: Visibility::Private,
                            is_const: false,
                            is_async,
                            name: sub_name,
                            name_span,
                            generics: sub_generics,
                            params,
                            where_clause: sub_wc,
                            body,
                            span: sub_kw.merge(end),
                        }));
                    }
                } else {
                    self.sync_line();
                }
            } else {
                self.error(
                    "VR1004",
                    "expected `Type`, `Function`, `Sub`, or `End Trait` inside `Trait`",
                    self.peek_span(),
                );
                self.sync_line();
            }
            if self.pos == before && !self.at_eof() {
                self.bump();
            }
        }

        let end = self.expect_end(BlockKind::Trait);
        self.skip_newlines();

        Some(TraitDecl {
            docs,
            attrs,
            visibility,
            name,
            generics,
            where_clause,
            items,
            span: start.merge(end),
        })
    }

    fn parse_impl(&mut self, docs: Vec<String>, attrs: Vec<OpaqueAttr>) -> Option<ImplDecl> {
        let start = self.expect_kw(Keyword::Impl)?;
        let generics = self.parse_generic_params();
        let first_type = self.parse_type()?;
        let (trait_type, self_type) = if self.eat_kw(Keyword::For).is_some() {
            let target = self.parse_type()?;
            (Some(first_type), target)
        } else {
            (None, first_type)
        };
        let where_clause = self.parse_optional_where_clause();
        self.expect_newline_or_eof();

        self.push_opener(BlockKind::Impl, start);
        let mut items = Vec::new();
        while !self.at_eof() && !self.at_kw(Keyword::End) {
            self.skip_newlines();
            if self.at_eof() || self.at_kw(Keyword::End) {
                break;
            }
            let before = self.pos;
            let (item_docs_spanned, item_attrs) = self.parse_outer_docs_with_spans_and_attrs();
            let item_start = self.peek_span();
            let visibility = self.parse_visibility();

            if let Some(type_span) = self.eat_kw(Keyword::Type) {
                if let Some((assoc_name, _)) = self.expect_ident("associated type") {
                    if self.expect_token(&TokenKind::Eq, "=").is_some()
                        && let Some(ty) = self.parse_type()
                    {
                        let end = self.prev_span();
                        items.push(ImplItem::AssocType {
                            docs: item_docs_spanned,
                            attrs: item_attrs,
                            name: assoc_name,
                            ty,
                            span: type_span.merge(end),
                        });
                    }
                }
                self.expect_newline_or_eof();
                continue;
            }
            let item_docs: Vec<String> = item_docs_spanned.into_iter().map(|(t, _)| t).collect();

            let is_const = self.eat_kw(Keyword::Const).is_some();
            let is_async = self.eat_kw(Keyword::Async).is_some();
            if is_const && is_async {
                self.error(
                    "VR1004",
                    "`Const Async` methods are not supported",
                    item_start.merge(self.prev_span()),
                );
                self.sync_line();
                continue;
            }
            if self.at_kw(Keyword::Function) {
                if let Some(f) = self.parse_function(
                    item_docs, item_attrs, visibility, is_const, is_async, item_start,
                ) {
                    items.push(ImplItem::Function(f));
                }
            } else if self.at_kw(Keyword::Sub) {
                if let Some(s) = self.parse_sub(
                    item_docs, item_attrs, visibility, is_const, is_async, item_start,
                ) {
                    items.push(ImplItem::Sub(s));
                }
            } else {
                self.error(
                    "VR1004",
                    "expected `Type`, `Function`, `Sub`, or `End Impl` inside `Impl`",
                    self.peek_span(),
                );
                self.sync_line();
            }
            if self.pos == before && !self.at_eof() {
                self.bump();
            }
        }

        let end = self.expect_end(BlockKind::Impl);
        self.skip_newlines();

        Some(ImplDecl {
            docs,
            attrs,
            generics,
            trait_type,
            self_type,
            where_clause,
            items,
            span: start.merge(end),
        })
    }

    // -------------------------------------------------------------------------
    // Statements
    // -------------------------------------------------------------------------

    fn parse_block_stmts(&mut self, _stop_blocks: &[BlockKind]) -> Vec<Stmt> {
        let mut stmts = Vec::new();
        while !self.at_eof() {
            while matches!(
                self.peek(),
                TokenKind::Newline | TokenKind::DocComment { is_inner: true, .. }
            ) {
                self.pos += 1;
            }
            if self.at_eof()
                || matches!(
                    self.peek(),
                    TokenKind::Keyword(Keyword::End | Keyword::Else | Keyword::Case)
                )
            {
                break;
            }
            let before = self.pos;
            if let Some(stmt) = self.parse_stmt() {
                stmts.push(stmt);
            } else if matches!(
                self.peek(),
                TokenKind::Keyword(Keyword::End | Keyword::Else | Keyword::Case)
            ) {
                break;
            } else {
                self.sync_line();
            }
            if self.pos == before && !self.at_eof() {
                self.bump();
            }
        }
        stmts
    }

    fn parse_block_with_optional_yield(
        &mut self,
        _stop_blocks: &[BlockKind],
    ) -> (Vec<Stmt>, Option<Box<Expr>>) {
        let mut stmts = Vec::new();
        let mut yield_expr = None;
        while !self.at_eof() {
            while matches!(
                self.peek(),
                TokenKind::Newline | TokenKind::DocComment { is_inner: true, .. }
            ) {
                self.pos += 1;
            }
            if matches!(
                self.peek(),
                TokenKind::DocComment {
                    is_inner: false,
                    ..
                }
            ) {
                let mut k = 0;
                while matches!(
                    self.peek_at(k),
                    TokenKind::Newline | TokenKind::DocComment { .. }
                ) {
                    k += 1;
                }
                if matches!(self.peek_at(k), TokenKind::Keyword(Keyword::Yield)) {
                    self.pos += k;
                }
            }
            if self.at_eof()
                || matches!(
                    self.peek(),
                    TokenKind::Keyword(Keyword::End | Keyword::Else | Keyword::Case)
                )
            {
                break;
            }
            if self.at_kw(Keyword::Yield) {
                let ystart = self.bump().span;
                if let Some(expr) = self.parse_expr() {
                    self.expect_newline_or_eof();
                    yield_expr = Some(Box::new(expr));
                } else {
                    self.sync_line();
                }
                while matches!(
                    self.peek(),
                    TokenKind::Newline | TokenKind::DocComment { .. }
                ) {
                    self.pos += 1;
                }
                if !self.at_eof()
                    && !matches!(
                        self.peek(),
                        TokenKind::Keyword(Keyword::End | Keyword::Else | Keyword::Case)
                    )
                {
                    self.error(
                        "VR1004",
                        "`Yield` must be the final statement in a block",
                        ystart,
                    );
                }
                break;
            }
            let before = self.pos;
            if let Some(stmt) = self.parse_stmt() {
                stmts.push(stmt);
            } else if matches!(
                self.peek(),
                TokenKind::Keyword(Keyword::End | Keyword::Else | Keyword::Case)
            ) {
                break;
            } else {
                self.sync_line();
            }
            if self.pos == before && !self.at_eof() {
                self.bump();
            }
        }
        (stmts, yield_expr)
    }

    fn parse_stmt(&mut self) -> Option<Stmt> {
        if !self.enter_depth(self.peek_span()) {
            return None;
        }
        let result = self.parse_stmt_inner();
        self.exit_depth();
        result
    }

    fn parse_stmt_inner(&mut self) -> Option<Stmt> {
        let (local_docs, local_attrs) = if matches!(
            self.peek(),
            TokenKind::DocComment {
                is_inner: false,
                ..
            } | TokenKind::Hash
        ) {
            self.parse_outer_docs_and_attrs()
        } else {
            (Vec::new(), Vec::new())
        };
        if self.at_eof()
            || matches!(
                self.peek(),
                TokenKind::Keyword(Keyword::End | Keyword::Else | Keyword::Case)
            )
        {
            if !local_attrs.is_empty() {
                self.error(
                    "VR1004",
                    "statement-level attributes are only supported on local `Use`, `Const`, and `Static` declarations",
                    self.peek_span(),
                );
            }
            return None;
        }
        if !local_attrs.is_empty()
            && !matches!(
                self.peek(),
                TokenKind::Keyword(Keyword::Use | Keyword::Const | Keyword::Static)
            )
        {
            self.error(
                "VR1004",
                "statement-level attributes are only supported on local `Use`, `Const`, and `Static` declarations",
                self.peek_span(),
            );
            return None;
        }
        match self.peek().clone() {
            TokenKind::Label(label_name) if *self.peek_at(1) == TokenKind::Colon => {
                let label_span = self.bump().span;
                self.bump(); // `:`
                if !self.validate_label_name(&label_name, label_span) {
                    return None;
                }
                let label = Some((label_name, label_span));
                match self.peek() {
                    TokenKind::Keyword(Keyword::Loop) => self.parse_loop(label).map(Stmt::Loop),
                    TokenKind::Keyword(Keyword::While) => self.parse_while(label).map(Stmt::While),
                    TokenKind::Keyword(Keyword::For) => self.parse_for(label).map(Stmt::For),
                    TokenKind::Keyword(Keyword::Block) => {
                        self.parse_block_stmt(label).map(Stmt::Block)
                    }
                    _ => {
                        self.error(
                            "VR1004",
                            "label can only precede `Loop`, `While`, `For`, or `Block`",
                            self.peek_span(),
                        );
                        None
                    }
                }
            }
            TokenKind::Keyword(Keyword::Use) => self
                .parse_use(
                    local_docs,
                    local_attrs,
                    Visibility::Private,
                    self.peek_span(),
                )
                .map(Stmt::Use),
            TokenKind::Keyword(Keyword::Const) => self
                .parse_const(
                    local_docs,
                    local_attrs,
                    Visibility::Private,
                    self.peek_span(),
                )
                .map(Stmt::Const),
            TokenKind::Keyword(Keyword::Static) => self
                .parse_static(
                    local_docs,
                    local_attrs,
                    Visibility::Private,
                    self.peek_span(),
                )
                .map(Stmt::Static),
            TokenKind::Keyword(Keyword::Dim) => self.parse_dim().map(Stmt::Dim),
            TokenKind::Keyword(Keyword::Using) => self.parse_using().map(Stmt::Using),
            TokenKind::Keyword(Keyword::Return) => self.parse_return(),
            TokenKind::Keyword(Keyword::Break) => self.parse_break(),
            TokenKind::Keyword(Keyword::Continue) => self.parse_continue(),
            TokenKind::Keyword(Keyword::Yield) => {
                let sp = self.bump().span;
                self.error(
                    "VR1004",
                    "`Yield` is only valid as the final statement of a value-position `If`, `Match` arm, `Block`, or block-bodied `Function` closure",
                    sp,
                );
                None
            }
            TokenKind::Keyword(Keyword::If) => self.parse_if().map(Stmt::If),
            TokenKind::Keyword(Keyword::Loop) => self.parse_loop(None).map(Stmt::Loop),
            TokenKind::Keyword(Keyword::Block) => self.parse_block_stmt(None).map(Stmt::Block),
            TokenKind::Keyword(Keyword::While) => self.parse_while(None).map(Stmt::While),
            TokenKind::Keyword(Keyword::For) => self.parse_for(None).map(Stmt::For),
            TokenKind::Keyword(Keyword::Match) => self.parse_match().map(Stmt::Match),
            _ => self.parse_expr_or_assign_stmt(),
        }
    }

    fn parse_dim(&mut self) -> Option<DimStmt> {
        let start = self.expect_kw(Keyword::Dim)?;
        let is_mutable = self.eat_kw(Keyword::Mutable).is_some();
        let pattern = self.parse_pattern()?;
        let ty = if self.eat(&TokenKind::Colon).is_some() {
            self.skip_newlines();
            Some(self.parse_type_before_eq()?)
        } else {
            None
        };
        if self.eat(&TokenKind::Eq).is_none() {
            if !matches!(
                pattern,
                Pattern::Ident {
                    is_mutable: false,
                    ..
                }
            ) {
                self.error(
                    "VR1004",
                    "uninitialized `Dim` binding requires a single identifier",
                    start.merge(self.prev_span()),
                );
                return None;
            }
            let end = self.prev_span();
            self.expect_newline_or_eof();
            return Some(DimStmt {
                is_mutable,
                pattern,
                ty,
                value: None,
                else_body: None,
                span: start.merge(end),
            });
        }
        self.skip_newlines();
        let value = self.parse_expr()?;
        if self.eat_kw(Keyword::Else).is_some() {
            self.expect_newline_or_eof();
            self.push_opener(BlockKind::Dim, start);
            let else_stmts = self.parse_block_stmts(&[BlockKind::Dim]);
            let end = self.expect_end(BlockKind::Dim);
            self.skip_newlines();
            return Some(DimStmt {
                is_mutable,
                pattern,
                ty,
                value: Some(value),
                else_body: Some(else_stmts),
                span: start.merge(end),
            });
        }
        let end = self.prev_span();
        self.expect_newline_or_eof();
        Some(DimStmt {
            is_mutable,
            pattern,
            ty,
            value: Some(value),
            else_body: None,
            span: start.merge(end),
        })
    }

    fn parse_using(&mut self) -> Option<UsingStmt> {
        let start = self.expect_kw(Keyword::Using)?;
        self.expect_kw(Keyword::Borrow)?;
        let is_mutable = self.eat_kw(Keyword::Mutable).is_some();
        let (binding, binding_span) = self.expect_ident("Using Borrow binding")?;
        self.expect_token(&TokenKind::Eq, "=")?;
        self.skip_newlines();
        let target = self.parse_expr()?;
        self.expect_newline_or_eof();

        self.push_opener(BlockKind::Using, start);
        let body = self.parse_block_stmts(&[BlockKind::Using]);
        let end = self.expect_end(BlockKind::Using);
        self.skip_newlines();

        Some(UsingStmt {
            is_mutable,
            binding,
            binding_span,
            target,
            body,
            span: start.merge(end),
        })
    }

    fn parse_return(&mut self) -> Option<Stmt> {
        let start = self.expect_kw(Keyword::Return)?;
        let value = if self.at_newline_or_eof() {
            if self.fn_stack.last() == Some(&FnBodyKind::Function) {
                self.error(
                    "VR1008",
                    "`Function` requires an explicit `Return <expr>`; use `Sub` for unit return",
                    start,
                );
            }
            None
        } else {
            let expr = self.parse_expr()?;
            if self.fn_stack.last() == Some(&FnBodyKind::Sub) {
                self.error(
                    "VR1009",
                    "`Sub` cannot return a value; use bare `Return` or declare a `Function`",
                    start.merge(self.prev_span()),
                );
            }
            Some(expr)
        };
        let end = self.prev_span();
        self.expect_newline_or_eof();
        Some(Stmt::Return {
            value,
            span: start.merge(end),
        })
    }

    fn validate_label_name(&mut self, name: &str, span: Span) -> bool {
        if matches!(name, "_" | "static") {
            self.error(
                "VR1004",
                format!(
                    "`'{name}` is a reserved lifetime name and cannot be used as a loop or block label"
                ),
                span,
            );
            false
        } else {
            true
        }
    }

    fn parse_break(&mut self) -> Option<Stmt> {
        let start = self.expect_kw(Keyword::Break)?;
        let label = if let TokenKind::Label(name) = self.peek().clone() {
            let sp = self.bump().span;
            if !self.validate_label_name(&name, sp) {
                return None;
            }
            Some((name, sp))
        } else {
            None
        };
        let value = if self.at_newline_or_eof() {
            None
        } else {
            Some(self.parse_expr()?)
        };
        let end = self.prev_span();
        self.expect_newline_or_eof();
        Some(Stmt::Break {
            label,
            value,
            span: start.merge(end),
        })
    }

    fn parse_continue(&mut self) -> Option<Stmt> {
        let start = self.expect_kw(Keyword::Continue)?;
        let label = if let TokenKind::Label(name) = self.peek().clone() {
            let sp = self.bump().span;
            if !self.validate_label_name(&name, sp) {
                return None;
            }
            Some((name, sp))
        } else {
            None
        };
        if !self.at_newline_or_eof() {
            self.error(
                "VR1004",
                "`Continue` cannot take a value expression",
                self.peek_span(),
            );
            return None;
        }
        let end = self.prev_span();
        self.expect_newline_or_eof();
        Some(Stmt::Continue {
            label,
            span: start.merge(end),
        })
    }

    fn parse_condition(&mut self) -> Option<Condition> {
        if !self.enter_depth(self.peek_span()) {
            return None;
        }
        let res = self.parse_condition_inner();
        self.exit_depth();
        res
    }

    fn parse_condition_inner(&mut self) -> Option<Condition> {
        let start = self.peek_span();
        let mut terms = Vec::new();
        let mut has_let = false;
        let mut chain_len = 0usize;

        loop {
            chain_len += 1;
            if chain_len > MAX_EXPR_CHAIN_DEPTH {
                self.error(
                    "VR1001",
                    "maximum parser recursion depth exceeded",
                    self.peek_span(),
                );
                return None;
            }
            if let Some(let_span) = self.eat_kw(Keyword::Let) {
                has_let = true;
                let pattern = self.parse_pattern()?;
                self.expect_token(&TokenKind::Eq, "=")?;
                self.skip_newlines();
                let expr = self.parse_binary(3)?;
                let end = self.prev_span();
                terms.push(ConditionTerm::Let {
                    pattern,
                    expr,
                    span: let_span.merge(end),
                });
            } else {
                let expr = self.parse_binary(3)?;
                terms.push(ConditionTerm::Expr(expr));
            }
            if self.eat(&TokenKind::AmpAmp).is_some() {
                self.skip_newlines();
                continue;
            }
            break;
        }

        if has_let {
            if *self.peek() == TokenKind::PipePipe {
                self.error(
                    "VR1004",
                    "`||` cannot be combined with `Let` chains without parentheses",
                    self.peek_span(),
                );
                return None;
            }
            let end = self.prev_span();
            return Some(Condition::Chain {
                terms,
                span: start.merge(end),
            });
        }

        let mut iter = terms.into_iter();
        let mut expr = match iter.next()? {
            ConditionTerm::Expr(e) => e,
            ConditionTerm::Let { .. } => return None,
        };
        for term in iter {
            let ConditionTerm::Expr(rhs) = term else {
                return None;
            };
            let span = start.merge(self.prev_span());
            expr = Expr::Binary {
                left: Box::new(expr),
                op: BinaryOp::And,
                right: Box::new(rhs),
                span,
            };
        }
        let mut or_len = 0usize;
        while self.eat(&TokenKind::PipePipe).is_some() {
            or_len += 1;
            if or_len > MAX_EXPR_CHAIN_DEPTH {
                self.error(
                    "VR1001",
                    "maximum parser recursion depth exceeded",
                    self.peek_span(),
                );
                return None;
            }
            self.skip_newlines();
            let rhs = self.parse_binary(2)?;
            let span = start.merge(self.prev_span());
            expr = Expr::Binary {
                left: Box::new(expr),
                op: BinaryOp::Or,
                right: Box::new(rhs),
                span,
            };
        }
        Some(Condition::Expr(expr))
    }

    fn parse_if(&mut self) -> Option<IfStmt> {
        let start = self.expect_kw(Keyword::If)?;
        let condition = self.parse_condition()?;
        self.expect_kw(Keyword::Then)?;
        self.expect_newline_or_eof();

        self.push_opener(BlockKind::If, start);
        let then_body = self.parse_block_stmts(&[BlockKind::If]);
        let mut else_if_branches = Vec::new();
        let mut else_body = None;

        while self.eat_kw(Keyword::Else).is_some() {
            if self.eat_kw(Keyword::If).is_some() {
                let Some(cond) = self.parse_condition() else {
                    self.sync_line();
                    break;
                };
                if self.expect_kw(Keyword::Then).is_none() {
                    self.sync_line();
                    break;
                }
                self.expect_newline_or_eof();
                let body = self.parse_block_stmts(&[BlockKind::If]);
                else_if_branches.push((cond, body));
            } else {
                self.expect_newline_or_eof();
                else_body = Some(self.parse_block_stmts(&[BlockKind::If]));
                break;
            }
        }

        let end = self.expect_end(BlockKind::If);
        self.skip_newlines();

        Some(IfStmt {
            condition,
            then_body,
            else_if_branches,
            else_body,
            span: start.merge(end),
        })
    }

    fn parse_loop(&mut self, label: Option<(String, Span)>) -> Option<LoopStmt> {
        let kw_start = self.expect_kw(Keyword::Loop)?;
        let start = label.as_ref().map_or(kw_start, |(_, sp)| *sp);
        self.expect_newline_or_eof();

        self.push_opener(BlockKind::Loop, kw_start);
        let body = self.parse_block_stmts(&[BlockKind::Loop]);
        let end = self.expect_end(BlockKind::Loop);
        self.skip_newlines();

        Some(LoopStmt {
            label,
            body,
            span: start.merge(end),
        })
    }

    fn parse_block_stmt(&mut self, label: Option<(String, Span)>) -> Option<BlockStmt> {
        let kw_start = self.expect_kw(Keyword::Block)?;
        let start = label.as_ref().map_or(kw_start, |(_, sp)| *sp);
        self.expect_newline_or_eof();

        self.push_opener(BlockKind::Block, kw_start);
        let body = self.parse_block_stmts(&[BlockKind::Block]);
        let end = self.expect_end(BlockKind::Block);
        self.skip_newlines();

        Some(BlockStmt {
            label,
            body,
            span: start.merge(end),
        })
    }

    fn parse_while(&mut self, label: Option<(String, Span)>) -> Option<WhileStmt> {
        let kw_start = self.expect_kw(Keyword::While)?;
        let start = label.as_ref().map_or(kw_start, |(_, sp)| *sp);
        let condition = self.parse_condition()?;
        self.expect_newline_or_eof();

        self.push_opener(BlockKind::While, kw_start);
        let body = self.parse_block_stmts(&[BlockKind::While]);
        let end = self.expect_end(BlockKind::While);
        self.skip_newlines();

        Some(WhileStmt {
            label,
            condition,
            body,
            span: start.merge(end),
        })
    }

    fn parse_for(&mut self, label: Option<(String, Span)>) -> Option<ForStmt> {
        let kw_start = self.expect_kw(Keyword::For)?;
        let start = label.as_ref().map_or(kw_start, |(_, sp)| *sp);
        let pattern = self.parse_pattern()?;
        self.expect_kw(Keyword::In)?;
        self.skip_newlines();
        let iter = self.parse_expr()?;
        self.expect_newline_or_eof();

        self.push_opener(BlockKind::For, kw_start);
        let body = self.parse_block_stmts(&[BlockKind::For]);
        let end = self.expect_end(BlockKind::For);
        self.skip_newlines();

        Some(ForStmt {
            label,
            pattern,
            iter,
            body,
            span: start.merge(end),
        })
    }

    fn parse_match(&mut self) -> Option<MatchStmt> {
        self.parse_match_inner(true, false)
    }

    #[inline(never)]
    fn parse_match_expr(&mut self) -> Option<Box<MatchStmt>> {
        self.parse_match_inner(false, true).map(Box::new)
    }

    fn parse_match_inner(
        &mut self,
        consume_trailing_newlines: bool,
        allow_yield: bool,
    ) -> Option<MatchStmt> {
        let start = self.expect_kw(Keyword::Match)?;
        let scrutinee = self.parse_expr()?;
        self.expect_newline_or_eof();

        self.push_opener(BlockKind::Match, start);
        let mut arms = Vec::new();
        while !self.at_eof() && !self.at_kw(Keyword::End) {
            self.skip_newlines();
            if self.at_eof() || self.at_kw(Keyword::End) {
                break;
            }
            let before = self.pos;
            let Some(case_start) = self.eat_kw(Keyword::Case) else {
                self.error(
                    "VR1004",
                    "expected `Case` or `End Match` inside `Match`",
                    self.peek_span(),
                );
                self.sync_line();
                if self.pos == before && !self.at_eof() {
                    self.bump();
                }
                continue;
            };
            let Some(pattern) = self.parse_pattern() else {
                self.sync_line();
                if self.pos == before && !self.at_eof() {
                    self.bump();
                }
                continue;
            };
            let guard = if self.eat_kw(Keyword::If).is_some() {
                self.parse_expr()
            } else {
                None
            };
            let (body, arm_end) = if self.eat(&TokenKind::FatArrow).is_some() {
                self.skip_newlines();
                if self.at_kw(Keyword::Return) {
                    self.error(
                        "VR1004",
                        "expression-bodied `Case` arm cannot contain `Return`; use a block-bodied `Case` arm",
                        self.peek_span(),
                    );
                    self.sync_line();
                    if self.pos == before && !self.at_eof() {
                        self.bump();
                    }
                    continue;
                }
                let Some(expr) = self.parse_expr() else {
                    self.sync_line();
                    if self.pos == before && !self.at_eof() {
                        self.bump();
                    }
                    continue;
                };
                let end = self.prev_span();
                self.expect_newline_or_eof();
                (CaseArmBody::Expr(expr), end)
            } else {
                self.expect_newline_or_eof();
                let (stmts, yield_expr) = if allow_yield {
                    self.parse_block_with_optional_yield(&[BlockKind::Match])
                } else {
                    (self.parse_block_stmts(&[BlockKind::Match]), None)
                };
                let end = self.prev_span();
                (CaseArmBody::Block { stmts, yield_expr }, end)
            };
            arms.push(CaseArm {
                pattern,
                guard,
                body,
                span: case_start.merge(arm_end),
            });
            if self.pos == before && !self.at_eof() {
                self.bump();
            }
        }

        let end = self.expect_end(BlockKind::Match);
        if consume_trailing_newlines {
            self.skip_newlines();
        }

        Some(MatchStmt {
            scrutinee,
            arms,
            span: start.merge(end),
        })
    }

    fn parse_expr_or_assign_stmt(&mut self) -> Option<Stmt> {
        let start = self.peek_span();
        let expr = self.parse_expr()?;
        let assign_op = match self.peek() {
            TokenKind::Eq => Some(AssignOp::Assign),
            TokenKind::PlusEq => Some(AssignOp::AddAssign),
            TokenKind::MinusEq => Some(AssignOp::SubAssign),
            TokenKind::StarEq => Some(AssignOp::MulAssign),
            TokenKind::SlashEq => Some(AssignOp::DivAssign),
            TokenKind::PercentEq => Some(AssignOp::RemAssign),
            TokenKind::AmpEq => Some(AssignOp::BitAndAssign),
            TokenKind::PipeEq => Some(AssignOp::BitOrAssign),
            TokenKind::CaretEq => Some(AssignOp::BitXorAssign),
            TokenKind::ShlEq => Some(AssignOp::ShlAssign),
            TokenKind::ShrEq => Some(AssignOp::ShrAssign),
            _ => None,
        };
        if let Some(op) = assign_op {
            self.bump();
            self.skip_newlines();
            let value = self.parse_expr()?;
            let end = self.prev_span();
            self.expect_newline_or_eof();
            Some(Stmt::Assign {
                target: expr,
                op,
                value,
                span: start.merge(end),
            })
        } else {
            let end = self.prev_span();
            self.expect_newline_or_eof();
            Some(Stmt::Expr {
                expr,
                span: start.merge(end),
            })
        }
    }

    // -------------------------------------------------------------------------
    // Types (Two-level `Of` grammar with comma lookahead)
    // -------------------------------------------------------------------------

    fn parse_type(&mut self) -> Option<TypeExpr> {
        if !self.enter_depth(self.peek_span()) {
            return None;
        }
        let res = self.parse_type_inner(true, false, false, false, false);
        self.exit_depth();
        res
    }

    fn parse_type_before_eq(&mut self) -> Option<TypeExpr> {
        if !self.enter_depth(self.peek_span()) {
            return None;
        }
        let res = self.parse_type_inner(true, false, false, false, true);
        self.exit_depth();
        res
    }

    fn parse_trait_bound_type(&mut self, eq_terminates: bool) -> Option<TypeExpr> {
        if !self.enter_depth(self.peek_span()) {
            return None;
        }
        let res = self.parse_type_inner(true, false, false, true, eq_terminates);
        self.exit_depth();
        res
    }

    fn parse_param_or_return_type(&mut self) -> Option<TypeExpr> {
        if !self.enter_depth(self.peek_span()) {
            return None;
        }
        let res = self.parse_type_inner(true, false, true, false, false);
        self.exit_depth();
        res
    }

    fn parse_type_arg(&mut self) -> Option<TypeExpr> {
        self.parse_type_arg_with_flags(false, false)
    }

    fn parse_type_arg_with_flags(
        &mut self,
        allow_assoc_binding: bool,
        eq_terminates: bool,
    ) -> Option<TypeExpr> {
        if !self.enter_depth(self.peek_span()) {
            return None;
        }
        let start = self.peek_span();
        if allow_assoc_binding
            && !eq_terminates
            && matches!(
                self.peek(),
                TokenKind::Ident(_) | TokenKind::EscapedIdent(_)
            )
            && *self.peek_at(1) == TokenKind::Eq
        {
            let (name, _) = self.expect_ident("associated type binding")?;
            self.bump(); // `=`
            self.skip_newlines();
            let ty = self.parse_type_inner(false, false, false, false, false);
            self.exit_depth();
            let ty = ty?;
            let end = self.prev_span();
            return Some(TypeExpr::AssocBinding {
                name,
                ty: Box::new(ty),
                span: start.merge(end),
            });
        }
        let res = self.parse_type_inner(false, false, false, false, eq_terminates);
        self.exit_depth();
        res
    }

    fn parse_cast_type(&mut self) -> Option<TypeExpr> {
        if !self.enter_depth(self.peek_span()) {
            return None;
        }
        let res = self.parse_type_inner(false, true, false, false, false);
        self.exit_depth();
        res
    }

    fn parse_array_length(&mut self) -> Option<ArrayLength> {
        let start = self.peek_span();
        let expr = self.parse_expr()?;
        let end = self.prev_span();
        let full_span = start.merge(end);
        self.skip_newlines();
        if let Expr::Literal { raw, span } = &expr
            && raw.as_bytes().first().is_some_and(u8::is_ascii_digit)
        {
            return Some(ArrayLength::IntegerLit {
                raw: raw.clone(),
                span: *span,
            });
        }
        Some(ArrayLength::Expr {
            expr: Box::new(expr),
            span: full_span,
        })
    }

    fn parse_trait_object_or_impl_bounds(
        &mut self,
        start: Span,
        is_dyn: bool,
        allow_multi_of: bool,
        eq_terminates: bool,
    ) -> Option<TypeExpr> {
        let label = if is_dyn { "Dyn" } else { "Impl" };
        let mut bounds = Vec::new();
        let mut seen_lifetimes = BTreeSet::new();

        loop {
            let bound_start = self.peek_span();
            match self.peek() {
                TokenKind::Plus => {
                    self.error(
                        "VR1004",
                        format!("unexpected leading `+` in `{label}` trait bounds"),
                        bound_start,
                    );
                    return None;
                }
                TokenKind::Keyword(Keyword::For) => {
                    self.error(
                        "VR1004",
                        format!(
                            "higher-ranked trait bounds (`For ...`) are not supported in `{label}` trait types"
                        ),
                        bound_start,
                    );
                    return None;
                }
                TokenKind::Question => {
                    self.error(
                        "VR1004",
                        format!("relaxed trait bounds (`?Trait`) are not supported in `{label}` trait types"),
                        bound_start,
                    );
                    return None;
                }
                TokenKind::Keyword(Keyword::Dyn) => {
                    self.error(
                        "VR1004",
                        format!("nested `Dyn` is not supported in `{label}` trait types"),
                        bound_start,
                    );
                    return None;
                }
                TokenKind::Keyword(Keyword::Lifetime) => {
                    self.bump();
                    if let Some(us_span) = self.eat(&TokenKind::Underscore) {
                        self.error(
                            "VR1004",
                            format!(
                                "anonymous `Lifetime _` is not supported in `{label}` trait bounds"
                            ),
                            bound_start.merge(us_span),
                        );
                        return None;
                    }
                    let (name, nspan) = self.expect_plain_ident("lifetime bound")?;
                    let bspan = bound_start.merge(nspan);
                    if !seen_lifetimes.insert(name.clone()) {
                        self.error(
                            "VR1004",
                            format!(
                                "duplicate lifetime bound `Lifetime {name}` in `{label}` trait type"
                            ),
                            bspan,
                        );
                        return None;
                    }
                    bounds.push(ImplBound::Lifetime { name, span: bspan });
                }
                TokenKind::Ident(name)
                    if FnTraitKind::from_ident(name).is_some()
                        && *self.peek_at(1) == TokenKind::LParen =>
                {
                    let kind = FnTraitKind::from_ident(name)?;
                    self.bump();
                    self.bump(); // (
                    self.skip_newlines();
                    let mut args = Vec::new();
                    while !matches!(self.peek(), TokenKind::RParen | TokenKind::Eof) {
                        let arg = self.parse_type_arg()?;
                        args.push(arg);
                        self.skip_newlines();
                        if self.eat(&TokenKind::Comma).is_some() {
                            self.skip_newlines();
                        } else {
                            break;
                        }
                    }
                    let rp = self.expect_token(&TokenKind::RParen, ")")?;
                    let mut end = rp;
                    let return_type = if self.eat_kw(Keyword::Returns).is_some() {
                        if !self.enter_depth(self.peek_span()) {
                            return None;
                        }
                        let rt = self.parse_type_inner(
                            allow_multi_of,
                            false,
                            false,
                            false,
                            eq_terminates,
                        );
                        self.exit_depth();
                        let rt = rt?;
                        end = self.prev_span();
                        Some(Box::new(rt))
                    } else {
                        None
                    };
                    bounds.push(ImplBound::FnTrait {
                        kind,
                        args,
                        return_type,
                        span: bound_start.merge(end),
                    });
                }
                _ => {
                    if !self.enter_depth(bound_start) {
                        return None;
                    }
                    let ty =
                        self.parse_type_inner(allow_multi_of, false, false, true, eq_terminates);
                    self.exit_depth();
                    let ty = ty?;
                    if !matches!(ty, TypeExpr::Path { .. }) {
                        self.error(
                            "VR1004",
                            format!("expected trait path bound in `{label}` trait type"),
                            bound_start,
                        );
                        return None;
                    }
                    if *self.peek() == TokenKind::LParen {
                        self.error(
                            "VR1004",
                            "parenthesized trait bounds are only supported for unqualified `Fn`, `FnMut`, and `FnOnce`",
                            self.peek_span(),
                        );
                        return None;
                    }
                    let end = self.prev_span();
                    bounds.push(ImplBound::TraitPath {
                        ty,
                        span: bound_start.merge(end),
                    });
                }
            }

            if self.eat(&TokenKind::Plus).is_some() {
                self.skip_newlines();
                if matches!(
                    self.peek(),
                    TokenKind::RParen
                        | TokenKind::Comma
                        | TokenKind::Newline
                        | TokenKind::Eof
                        | TokenKind::Keyword(Keyword::Where)
                ) {
                    self.error(
                        "VR1004",
                        format!("trailing `+` in `{label}` trait bounds is not allowed"),
                        self.prev_span(),
                    );
                    return None;
                }
                continue;
            }
            break;
        }

        if !bounds
            .iter()
            .any(|b| !matches!(b, ImplBound::Lifetime { .. }))
        {
            self.error(
                "VR1004",
                format!("`{label}` trait type requires at least one trait bound"),
                start.merge(self.prev_span()),
            );
            return None;
        }

        let end = self.prev_span();
        if is_dyn {
            Some(TypeExpr::DynTrait {
                bounds,
                span: start.merge(end),
            })
        } else {
            Some(TypeExpr::ImplTrait {
                bounds,
                span: start.merge(end),
            })
        }
    }

    fn parse_type_inner(
        &mut self,
        allow_multi_of: bool,
        allow_lt_termination: bool,
        allow_impl_trait: bool,
        allow_assoc_binding: bool,
        eq_terminates: bool,
    ) -> Option<TypeExpr> {
        let start = self.peek_span();

        // Never type: `!`
        if let Some(bang_span) = self.eat(&TokenKind::Bang) {
            return Some(TypeExpr::Never { span: bang_span });
        }

        // Trait object: `Dyn Trait [+ ...]` (allowed in any type position)
        if self.eat_kw(Keyword::Dyn).is_some() {
            return self.parse_trait_object_or_impl_bounds(
                start,
                true,
                allow_multi_of,
                eq_terminates,
            );
        }

        // Argument/return-position `Impl Trait` type
        if self.eat_kw(Keyword::Impl).is_some() {
            if !allow_impl_trait {
                self.error(
                    "VR1004",
                    "`Impl` trait types are only allowed in top-level function/sub parameter or Function return position",
                    start,
                );
                return None;
            }
            return self.parse_trait_object_or_impl_bounds(
                start,
                false,
                allow_multi_of,
                eq_terminates,
            );
        }

        if matches!(self.peek(), TokenKind::Label(_)) {
            self.error(
                "VR1004",
                "lifetimes in Visual Rust use `Lifetime <name>`, not `'<name>`",
                start,
            );
            return None;
        }

        // Lifetime argument: `Lifetime a` or anonymous `Lifetime _`
        if self.eat_kw(Keyword::Lifetime).is_some() {
            let (name, nspan) = if let Some(us_span) = self.eat(&TokenKind::Underscore) {
                (String::from("_"), us_span)
            } else {
                self.expect_plain_ident("lifetime name")?
            };
            return Some(TypeExpr::Lifetime {
                name,
                span: start.merge(nspan),
            });
        }

        // Borrow type: `Borrow [Lifetime a|_] [Mutable] Type`
        if self.eat_kw(Keyword::Borrow).is_some() {
            if matches!(self.peek(), TokenKind::Label(_)) {
                self.error(
                    "VR1004",
                    "lifetimes in Visual Rust use `Lifetime <name>`, not `'<name>`",
                    self.peek_span(),
                );
                return None;
            }
            let lifetime = if self.eat_kw(Keyword::Lifetime).is_some() {
                if self.eat(&TokenKind::Underscore).is_some() {
                    Some(String::from("_"))
                } else {
                    let (lt, _) = self.expect_plain_ident("lifetime name")?;
                    Some(lt)
                }
            } else {
                None
            };
            let is_mutable = self.eat_kw(Keyword::Mutable).is_some();
            let inner = if allow_multi_of {
                if eq_terminates {
                    self.parse_type_before_eq()?
                } else {
                    self.parse_type()?
                }
            } else if allow_lt_termination {
                self.parse_cast_type()?
            } else {
                self.parse_type_arg_with_flags(false, eq_terminates)?
            };
            let end = self.prev_span();
            return Some(TypeExpr::Borrow {
                lifetime,
                is_mutable,
                inner: Box::new(inner),
                span: start.merge(end),
            });
        }

        // Unit, grouped type, or tuple: `()`, `(T)`, `(T,)`, `(T, U)`
        // When `allow_multi_of` is false (inside an `Of` argument or tuple element),
        // parentheses enable grouping a multi-arg `Of` type (e.g. `Option Of (Result Of i32, String)`
        // or `((Result Of i32, String), bool)`). Otherwise tuple elements parse with single-arg `Of`
        // so `(Vec Of i32, String)` parses as `(Vec<i32>, String)`.
        if self.eat(&TokenKind::LParen).is_some() {
            self.skip_newlines();
            if let Some(rp) = self.eat(&TokenKind::RParen) {
                return Some(TypeExpr::Unit {
                    span: start.merge(rp),
                });
            }
            let first = if allow_assoc_binding {
                self.parse_trait_bound_type(false)?
            } else if allow_multi_of || *self.peek() == TokenKind::LParen {
                self.parse_type_arg()?
            } else {
                self.parse_type()?
            };
            self.skip_newlines();
            if self.eat(&TokenKind::Comma).is_some() {
                self.skip_newlines();
                let mut elems = vec![first];
                while !matches!(self.peek(), TokenKind::RParen | TokenKind::Eof) {
                    if let Some(elem) = self.parse_type_arg() {
                        elems.push(elem);
                    } else {
                        break;
                    }
                    self.skip_newlines();
                    if self.eat(&TokenKind::Comma).is_some() {
                        self.skip_newlines();
                    } else {
                        break;
                    }
                }
                let rp = self.expect_token(&TokenKind::RParen, ")")?;
                return Some(TypeExpr::Tuple {
                    elems,
                    span: start.merge(rp),
                });
            }
            let _ = self.expect_token(&TokenKind::RParen, ")");
            return Some(first);
        }

        // Slice type `[T]` or fixed-size array type `[T; N]`
        if self.eat(&TokenKind::LBracket).is_some() {
            self.skip_newlines();
            let elem = self.parse_type()?;
            self.skip_newlines();
            if self.eat(&TokenKind::Semicolon).is_some() {
                self.skip_newlines();
                let len = self.parse_array_length()?;
                self.skip_newlines();
                let rb = self.expect_token(&TokenKind::RBracket, "]")?;
                return Some(TypeExpr::Array {
                    elem: Box::new(elem),
                    len,
                    span: start.merge(rb),
                });
            }
            let rb = self.expect_token(&TokenKind::RBracket, "]")?;
            return Some(TypeExpr::Slice {
                elem: Box::new(elem),
                span: start.merge(rb),
            });
        }

        // TypePath (`crate::`/`super::`/`self::`)* (`Self` | `Ident` | `EscapedIdent`) { (`::` | `.`) Ident } [ `Of` ... ]
        let roots = self.parse_path_roots().ok()?;
        let mut segments = Vec::new();
        let mut end = match self.peek().clone() {
            TokenKind::Keyword(Keyword::SelfType) if roots.is_empty() => {
                segments.push(String::from("Self"));
                self.bump().span
            }
            TokenKind::Ident(name) | TokenKind::EscapedIdent(name) => {
                segments.push(name);
                self.bump().span
            }
            _ => {
                self.error("VR1004", "expected type", start);
                return None;
            }
        };

        while matches!(self.peek(), TokenKind::ColonColon | TokenKind::Dot) {
            self.bump();
            let (seg, seg_span) = self.expect_ident("type path segment")?;
            segments.push(seg);
            end = seg_span;
        }

        // Reject Rust angle-bracket generics in type position with a clear diagnostic,
        // except in cast-type position where `<` starts a comparison operator (e.g. `x As i32 < y`).
        if !allow_lt_termination && *self.peek() == TokenKind::Lt {
            let lt_span = self.peek_span();
            self.error(
                "VR1002",
                "generic type arguments in Visual Rust use `Of ...`, not `<...>`",
                lt_span,
            );
            return None;
        }

        let mut args = Vec::new();
        if self.eat_kw(Keyword::Of).is_some() {
            self.skip_newlines();
            let first_arg = if allow_lt_termination {
                self.parse_cast_type()?
            } else {
                self.parse_type_arg_with_flags(allow_assoc_binding, eq_terminates)?
            };
            end = self.prev_span();
            args.push(first_arg);

            if allow_multi_of {
                while *self.peek() == TokenKind::Comma && !self.comma_stops_of_list() {
                    self.bump(); // ','
                    self.skip_newlines();
                    let next_arg =
                        self.parse_type_arg_with_flags(allow_assoc_binding, eq_terminates)?;
                    end = self.prev_span();
                    args.push(next_arg);
                }
            }
        }

        Some(TypeExpr::Path {
            roots,
            segments,
            args,
            span: start.merge(end),
        })
    }

    /// Lookahead after `,` (at `self.pos`) to decide whether the comma separates
    /// items of an outer construct (params, struct/variant fields, `Where` clauses)
    /// rather than continuing an `Of` generic argument list.
    fn comma_stops_of_list(&self) -> bool {
        let mut idx = self.pos + 1;
        while matches!(
            self.tokens.get(idx).map(|t| &t.kind),
            Some(TokenKind::Newline)
        ) {
            idx += 1;
        }
        let t0 = self.tokens.get(idx).map(|t| &t.kind);
        let t1 = self.tokens.get(idx + 1).map(|t| &t.kind);
        let t2 = self.tokens.get(idx + 2).map(|t| &t.kind);

        match (t0, t1, t2) {
            // Trailing comma before closing delimiter or header terminator
            (
                Some(
                    TokenKind::RParen
                    | TokenKind::RBracket
                    | TokenKind::RBrace
                    | TokenKind::Eof
                    | TokenKind::Eq
                    | TokenKind::Keyword(
                        Keyword::Where | Keyword::Returns | Keyword::Then | Keyword::For,
                    ),
                )
                | None,
                _,
                _,
            ) => true,
            // Next parameter is a self receiver
            (Some(TokenKind::Keyword(Keyword::SelfValue)), _, _)
            | (
                Some(TokenKind::Keyword(Keyword::Mutable)),
                Some(TokenKind::Keyword(Keyword::SelfValue)),
                _,
            )
            | (
                Some(TokenKind::Keyword(Keyword::Borrow)),
                Some(TokenKind::Keyword(Keyword::SelfValue)),
                _,
            )
            | (
                Some(TokenKind::Keyword(Keyword::Borrow)),
                Some(TokenKind::Keyword(Keyword::Mutable)),
                Some(TokenKind::Keyword(Keyword::SelfValue)),
            ) => true,
            // Next parameter or field: `Ident :`, `_ :`, `Mutable ident :`, `Borrow ... :`, `(...) :`
            _ if self.starts_param_pattern_colon(idx) => true,
            // Next Where predicate: `Ident Implements`, `Ident Outlives`, `Lifetime Ident Outlives`
            (
                Some(TokenKind::Ident(_) | TokenKind::EscapedIdent(_)),
                Some(TokenKind::Keyword(Keyword::Implements | Keyword::Outlives)),
                _,
            )
            | (
                Some(TokenKind::Keyword(Keyword::Lifetime)),
                Some(TokenKind::Ident(_)),
                Some(TokenKind::Keyword(Keyword::Outlives)),
            ) => true,
            _ => false,
        }
    }

    fn starts_param_pattern_colon(&self, start_idx: usize) -> bool {
        let mut idx = start_idx;
        while matches!(
            self.tokens.get(idx).map(|t| &t.kind),
            Some(TokenKind::Keyword(Keyword::Borrow | Keyword::Mutable))
        ) {
            idx += 1;
        }
        match self.tokens.get(idx).map(|t| &t.kind) {
            Some(TokenKind::Underscore | TokenKind::Ident(_) | TokenKind::EscapedIdent(_)) => {
                idx += 1;
                while matches!(
                    self.tokens.get(idx).map(|t| &t.kind),
                    Some(TokenKind::ColonColon)
                ) {
                    idx += 1;
                    if matches!(
                        self.tokens.get(idx).map(|t| &t.kind),
                        Some(TokenKind::Ident(_) | TokenKind::EscapedIdent(_))
                    ) {
                        idx += 1;
                    } else {
                        return false;
                    }
                }
                if matches!(
                    self.tokens.get(idx).map(|t| &t.kind),
                    Some(TokenKind::LParen)
                ) {
                    idx = self.skip_balanced_parens(idx);
                }
            }
            Some(TokenKind::LParen) => {
                idx = self.skip_balanced_parens(idx);
            }
            _ => return false,
        }
        while matches!(
            self.tokens.get(idx).map(|t| &t.kind),
            Some(TokenKind::Newline)
        ) {
            idx += 1;
        }
        matches!(
            self.tokens.get(idx).map(|t| &t.kind),
            Some(TokenKind::Colon)
        )
    }

    fn skip_balanced_parens(&self, lparen_idx: usize) -> usize {
        let mut idx = lparen_idx + 1;
        let mut depth: usize = 1;
        while idx < self.tokens.len() && depth > 0 {
            match self.tokens[idx].kind {
                TokenKind::LParen => depth += 1,
                TokenKind::RParen => depth -= 1,
                TokenKind::Eof => break,
                _ => {}
            }
            idx += 1;
        }
        idx
    }

    // -------------------------------------------------------------------------
    // Patterns
    // -------------------------------------------------------------------------

    fn parse_pattern(&mut self) -> Option<Pattern> {
        if !self.enter_depth(self.peek_span()) {
            return None;
        }
        let res = self.parse_pattern_inner();
        self.exit_depth();
        res
    }

    fn parse_pattern_inner(&mut self) -> Option<Pattern> {
        let start = self.peek_span();
        let first = self.parse_pattern_range_or_atom()?;
        if *self.peek() != TokenKind::Pipe {
            return Some(first);
        }
        let mut pats = vec![first];
        while self.eat(&TokenKind::Pipe).is_some() {
            self.skip_newlines();
            pats.push(self.parse_pattern_range_or_atom()?);
        }
        let end = self.prev_span();
        Some(Pattern::Or {
            pats,
            span: start.merge(end),
        })
    }

    fn parse_pattern_literal(&mut self) -> Option<(String, Span)> {
        let start = self.peek_span();
        match self.peek().clone() {
            TokenKind::IntLit(raw)
            | TokenKind::FloatLit(raw)
            | TokenKind::StringLit(raw)
            | TokenKind::CharLit(raw)
            | TokenKind::ByteLit(raw) => {
                self.bump();
                Some((raw, start))
            }
            TokenKind::BoolLit(b) => {
                self.bump();
                Some((
                    if b {
                        String::from("true")
                    } else {
                        String::from("false")
                    },
                    start,
                ))
            }
            _ => None,
        }
    }

    fn parse_pattern_range_or_atom(&mut self) -> Option<Pattern> {
        let start = self.peek_span();
        match self.peek().clone() {
            TokenKind::Underscore => {
                self.bump();
                Some(Pattern::Wildcard { span: start })
            }
            TokenKind::IntLit(_)
            | TokenKind::FloatLit(_)
            | TokenKind::StringLit(_)
            | TokenKind::CharLit(_)
            | TokenKind::ByteLit(_)
            | TokenKind::BoolLit(_) => {
                let (raw, lit_span) = self.parse_pattern_literal()?;
                if matches!(self.peek(), TokenKind::DotDotEq | TokenKind::DotDot) {
                    let inclusive = *self.peek() == TokenKind::DotDotEq;
                    self.bump();
                    let Some((end_raw, end_span)) = self.parse_pattern_literal() else {
                        self.error(
                            "VR1004",
                            "expected literal for range pattern end",
                            self.peek_span(),
                        );
                        return None;
                    };
                    return Some(Pattern::Range {
                        start: raw,
                        end: end_raw,
                        inclusive,
                        span: lit_span.merge(end_span),
                    });
                }
                Some(Pattern::Literal {
                    raw,
                    span: lit_span,
                })
            }
            TokenKind::LParen => {
                self.bump();
                self.skip_newlines();
                let mut elems = Vec::new();
                while !matches!(self.peek(), TokenKind::RParen | TokenKind::Eof) {
                    if let Some(dd_span) = self.eat(&TokenKind::DotDot) {
                        elems.push(Pattern::Rest { span: dd_span });
                    } else if let Some(p) = self.parse_pattern() {
                        elems.push(p);
                    } else {
                        break;
                    }
                    self.skip_newlines();
                    if self.eat(&TokenKind::Comma).is_some() {
                        self.skip_newlines();
                    } else {
                        break;
                    }
                }
                let rp = self.expect_token(&TokenKind::RParen, ")")?;
                Some(Pattern::Tuple {
                    elems,
                    span: start.merge(rp),
                })
            }
            TokenKind::Keyword(Keyword::Borrow) => {
                if !self.enter_depth(start) {
                    return None;
                }
                self.bump();
                let is_mutable = self.eat_kw(Keyword::Mutable).is_some();
                let inner = self.parse_pattern_range_or_atom();
                self.exit_depth();
                let inner = inner?;
                let end = self.prev_span();
                Some(Pattern::Ref {
                    is_mutable,
                    inner: Box::new(inner),
                    span: start.merge(end),
                })
            }
            TokenKind::Keyword(Keyword::Mutable) => {
                self.bump();
                let (name, nspan) = self.expect_ident("mutable pattern binding")?;
                Some(Pattern::Ident {
                    is_mutable: true,
                    name,
                    span: start.merge(nspan),
                })
            }
            TokenKind::PathRoot(_)
            | TokenKind::Keyword(Keyword::SelfValue)
            | TokenKind::Ident(_)
            | TokenKind::EscapedIdent(_) => {
                let roots = self.parse_path_roots().ok()?;
                let (first, first_span) = self.expect_ident("pattern")?;
                let mut segs = vec![(first.clone(), first_span)];
                let mut end = first_span;
                while self.eat(&TokenKind::ColonColon).is_some() {
                    let (seg, seg_span) = self.expect_ident("pattern path segment")?;
                    segs.push((seg, seg_span));
                    end = seg_span;
                }
                if self.eat(&TokenKind::LParen).is_some() {
                    self.skip_newlines();
                    let mut elems = Vec::new();
                    while !matches!(self.peek(), TokenKind::RParen | TokenKind::Eof) {
                        if let Some(dd_span) = self.eat(&TokenKind::DotDot) {
                            elems.push(Pattern::Rest { span: dd_span });
                        } else if let Some(p) = self.parse_pattern() {
                            elems.push(p);
                        } else {
                            break;
                        }
                        self.skip_newlines();
                        if self.eat(&TokenKind::Comma).is_some() {
                            self.skip_newlines();
                        } else {
                            break;
                        }
                    }
                    let rp = self.expect_token(&TokenKind::RParen, ")")?;
                    let path = segs.into_iter().map(|(s, _)| s).collect();
                    return Some(Pattern::TupleVariant {
                        roots,
                        path,
                        elems,
                        span: start.merge(rp),
                    });
                }
                let is_variant_like = !roots.is_empty()
                    || segs.len() > 1
                    || first.chars().next().is_some_and(char::is_uppercase);
                if is_variant_like {
                    Some(Pattern::Path {
                        roots,
                        segments: segs,
                        span: start.merge(end),
                    })
                } else {
                    Some(Pattern::Ident {
                        is_mutable: false,
                        name: first,
                        span: first_span,
                    })
                }
            }
            _ => {
                self.error("VR1004", "expected pattern", start);
                None
            }
        }
    }

    // -------------------------------------------------------------------------
    // Expressions
    // -------------------------------------------------------------------------

    fn parse_expr(&mut self) -> Option<Expr> {
        if !self.enter_depth(self.peek_span()) {
            return None;
        }
        let res = self.parse_expr_inner();
        self.exit_depth();
        res
    }

    fn parse_expr_inner(&mut self) -> Option<Expr> {
        match self.peek() {
            TokenKind::Keyword(Keyword::Async) => {
                let span = self.peek_span();
                self.error(
                    "VR1010",
                    "async closures are not supported in Milestone 1",
                    span,
                );
                self.bump();
                None
            }
            TokenKind::Keyword(Keyword::Move) => self.parse_move_expr(),
            TokenKind::Keyword(Keyword::Function | Keyword::Sub) => self
                .parse_closure(false, self.peek_span())
                .map(Expr::Closure),
            TokenKind::Keyword(Keyword::Spawn) => {
                let start = self.bump().span;
                let inner = self.parse_expr()?;
                let end = self.prev_span();
                Some(Expr::Spawn {
                    inner: Box::new(inner),
                    span: start.merge(end),
                })
            }
            TokenKind::Keyword(Keyword::Channel) => {
                let start = self.bump().span;
                self.expect_token(&TokenKind::LParen, "(")?;
                self.skip_newlines();
                let capacity = if *self.peek() == TokenKind::RParen {
                    None
                } else {
                    Some(Box::new(self.parse_expr()?))
                };
                self.skip_newlines();
                let rp = self.expect_token(&TokenKind::RParen, ")")?;
                Some(Expr::Channel {
                    capacity,
                    span: start.merge(rp),
                })
            }
            _ => self.parse_range(),
        }
    }

    fn parse_move_expr(&mut self) -> Option<Expr> {
        let start = self.expect_kw(Keyword::Move)?;
        if self.at_kw(Keyword::Async) {
            self.error(
                "VR1010",
                "async closures are not supported in Milestone 1",
                self.peek_span(),
            );
            return None;
        }
        if matches!(
            self.peek(),
            TokenKind::Keyword(Keyword::Function | Keyword::Sub)
        ) {
            return self.parse_closure(true, start).map(Expr::Closure);
        }
        let inner = self.parse_expr()?;
        let end = self.prev_span();
        Some(Expr::Move {
            inner: Box::new(inner),
            span: start.merge(end),
        })
    }

    fn parse_closure(&mut self, is_move: bool, start: Span) -> Option<ClosureExpr> {
        let is_sub = if self.eat_kw(Keyword::Sub).is_some() {
            true
        } else {
            self.expect_kw(Keyword::Function)?;
            false
        };

        self.expect_token(&TokenKind::LParen, "(")?;
        self.skip_newlines();
        let mut params = Vec::new();
        while !matches!(self.peek(), TokenKind::RParen | TokenKind::Eof) {
            let param_start = self.peek_span();
            if let Some(pattern) = self.parse_pattern() {
                let mut end = self.prev_span();
                let ty = if self.eat(&TokenKind::Colon).is_some() {
                    self.skip_newlines();
                    let t = self.parse_type_arg()?;
                    end = self.prev_span();
                    Some(t)
                } else {
                    None
                };
                params.push(ClosureParam {
                    pattern,
                    ty,
                    span: param_start.merge(end),
                });
            } else {
                break;
            }
            self.skip_newlines();
            if self.eat(&TokenKind::Comma).is_some() {
                self.skip_newlines();
            } else {
                break;
            }
        }
        let _ = self.expect_token(&TokenKind::RParen, ")");

        if is_sub {
            if self.at_kw(Keyword::Returns) {
                self.error(
                    "VR1009",
                    "`Sub` closures cannot declare `Returns`; use `Function` instead",
                    self.peek_span(),
                );
                return None;
            }
            if *self.peek() == TokenKind::FatArrow {
                self.error(
                    "VR1011",
                    "`Sub` closures use a block body ending with `End Sub`, not `=> expr`",
                    self.peek_span(),
                );
                return None;
            }
            self.expect_newline_or_eof();
            self.push_opener(BlockKind::Sub, start);
            self.fn_stack.push(FnBodyKind::Sub);
            let body = self.parse_block_stmts(&[BlockKind::Sub]);
            self.fn_stack.pop();
            let end = self.expect_end(BlockKind::Sub);
            return Some(ClosureExpr {
                is_move,
                params,
                kind: ClosureKind::Sub(body),
                span: start.merge(end),
            });
        }

        if self.eat(&TokenKind::FatArrow).is_some() {
            self.skip_newlines();
            let body = self.parse_expr()?;
            let end = self.prev_span();
            return Some(ClosureExpr {
                is_move,
                params,
                kind: ClosureKind::ExprFunction(Box::new(body)),
                span: start.merge(end),
            });
        }

        let return_type = if self.eat_kw(Keyword::Returns).is_some() {
            Some(Box::new(self.parse_type()?))
        } else {
            None
        };
        self.expect_newline_or_eof();
        self.push_opener(BlockKind::Function, start);
        self.fn_stack.push(FnBodyKind::Function);
        let (body, yield_expr) = self.parse_block_with_optional_yield(&[BlockKind::Function]);
        self.fn_stack.pop();
        let end = self.expect_end(BlockKind::Function);

        Some(ClosureExpr {
            is_move,
            params,
            kind: ClosureKind::BlockFunction {
                return_type,
                body,
                yield_expr,
            },
            span: start.merge(end),
        })
    }

    #[inline(never)]
    fn parse_if_expr(&mut self) -> Option<Box<IfExpr>> {
        if !self.enter_depth(self.peek_span()) {
            return None;
        }
        let res = self.parse_if_expr_inner();
        self.exit_depth();
        res
    }

    #[inline(never)]
    fn parse_if_expr_inner(&mut self) -> Option<Box<IfExpr>> {
        let start = self.expect_kw(Keyword::If)?;
        let condition = self.parse_condition()?;
        self.expect_kw(Keyword::Then)?;
        self.push_opener(BlockKind::If, start);
        let Some(then_branch) = self.parse_if_branch() else {
            self.openers.pop();
            return None;
        };
        let mut else_if_branches = Vec::new();
        let mut else_branch = None;

        while self.eat_kw(Keyword::Else).is_some() {
            if self.eat_kw(Keyword::If).is_some() {
                let Some(cond) = self.parse_condition() else {
                    self.sync_line();
                    break;
                };
                if self.expect_kw(Keyword::Then).is_none() {
                    self.sync_line();
                    break;
                }
                let Some(branch) = self.parse_if_branch() else {
                    self.sync_line();
                    break;
                };
                else_if_branches.push((cond, branch));
            } else {
                else_branch = self.parse_if_branch();
                break;
            }
        }

        let end = self.expect_end(BlockKind::If);
        let Some(else_branch) = else_branch else {
            self.error(
                "VR1004",
                "value-position `If` expression requires an `Else` branch",
                start.merge(end),
            );
            return None;
        };
        Some(Box::new(IfExpr {
            condition,
            then_branch,
            else_if_branches,
            else_branch,
            span: start.merge(end),
        }))
    }

    fn parse_if_branch(&mut self) -> Option<IfBranch> {
        let start = self.peek_span();
        if self.at_newline_or_eof() {
            self.expect_newline_or_eof();
            let (stmts, yield_expr) = self.parse_block_with_optional_yield(&[BlockKind::If]);
            let end = self.prev_span();
            Some(IfBranch {
                stmts,
                yield_expr,
                span: start.merge(end),
            })
        } else {
            if self.at_kw(Keyword::Yield) {
                self.error(
                    "VR1004",
                    "inline `If` branch must not use `Yield`",
                    self.peek_span(),
                );
                return None;
            }
            let expr = self.parse_expr()?;
            let end = self.prev_span();
            self.skip_newlines();
            Some(IfBranch {
                stmts: Vec::new(),
                yield_expr: Some(Box::new(expr)),
                span: start.merge(end),
            })
        }
    }

    #[inline(never)]
    fn parse_block_expr(&mut self, label: Option<(String, Span)>) -> Option<Box<BlockExpr>> {
        let kw_start = self.expect_kw(Keyword::Block)?;
        let start = label.as_ref().map_or(kw_start, |(_, sp)| *sp);
        self.expect_newline_or_eof();

        self.push_opener(BlockKind::Block, kw_start);
        let (body, yield_expr) = self.parse_block_with_optional_yield(&[BlockKind::Block]);
        let end = self.expect_end(BlockKind::Block);

        Some(Box::new(BlockExpr {
            label,
            body,
            yield_expr,
            span: start.merge(end),
        }))
    }

    fn parse_turbofish_args(&mut self) -> Option<Vec<TypeExpr>> {
        let lt_span = self.expect_token(&TokenKind::Lt, "<")?;
        self.skip_newlines();
        let mut args = Vec::new();
        while !matches!(self.peek(), TokenKind::Gt | TokenKind::Eof) {
            let before = self.pos;
            let ty = self.parse_type_arg()?;
            args.push(ty);
            self.skip_newlines();
            if self.eat(&TokenKind::Comma).is_some() {
                self.skip_newlines();
            } else {
                break;
            }
            if self.pos == before {
                break;
            }
        }
        let gt_span = self.expect_token(&TokenKind::Gt, ">")?;
        if args.is_empty() {
            self.error(
                "VR1004",
                "turbofish `::<...>` requires at least one type argument",
                lt_span.merge(gt_span),
            );
            return None;
        }
        Some(args)
    }

    fn parse_range(&mut self) -> Option<Expr> {
        // Prefix range `..end` or `..=end` or `..`
        if matches!(self.peek(), TokenKind::DotDot | TokenKind::DotDotEq) {
            let inclusive = *self.peek() == TokenKind::DotDotEq;
            let start = self.bump().span;
            let end_expr = if self.starts_expr() {
                Some(Box::new(self.parse_binary(1)?))
            } else {
                None
            };
            let end = self.prev_span();
            return Some(Expr::Range {
                start: None,
                end: end_expr,
                inclusive,
                span: start.merge(end),
            });
        }

        let start_span = self.peek_span();
        let left = self.parse_binary(1)?;
        if matches!(self.peek(), TokenKind::DotDot | TokenKind::DotDotEq) {
            let inclusive = *self.peek() == TokenKind::DotDotEq;
            self.bump();
            let end_expr = if self.starts_expr() {
                Some(Box::new(self.parse_binary(1)?))
            } else {
                None
            };
            let end = self.prev_span();
            return Some(Expr::Range {
                start: Some(Box::new(left)),
                end: end_expr,
                inclusive,
                span: start_span.merge(end),
            });
        }
        Some(left)
    }

    fn starts_expr(&self) -> bool {
        matches!(
            self.peek(),
            TokenKind::Ident(_)
                | TokenKind::EscapedIdent(_)
                | TokenKind::PathRoot(_)
                | TokenKind::IntLit(_)
                | TokenKind::FloatLit(_)
                | TokenKind::StringLit(_)
                | TokenKind::CharLit(_)
                | TokenKind::ByteLit(_)
                | TokenKind::BoolLit(_)
                | TokenKind::LParen
                | TokenKind::LBracket
                | TokenKind::Minus
                | TokenKind::Bang
                | TokenKind::Star
                | TokenKind::Keyword(
                    Keyword::SelfValue
                        | Keyword::SelfType
                        | Keyword::Borrow
                        | Keyword::Move
                        | Keyword::Function
                        | Keyword::Sub
                        | Keyword::If
                        | Keyword::Match
                        | Keyword::Block
                        | Keyword::Spawn
                        | Keyword::Channel
                )
        ) || (matches!(self.peek(), TokenKind::Label(_)) && *self.peek_at(1) == TokenKind::Colon)
    }

    fn parse_binary(&mut self, min_prec: u8) -> Option<Expr> {
        let start = self.peek_span();
        let mut lhs = self.parse_cast()?;
        let mut chain_len = 0usize;

        while let Some((op, prec)) = peek_binary_op(self.peek()) {
            if prec < min_prec {
                break;
            }
            chain_len += 1;
            if chain_len > MAX_EXPR_CHAIN_DEPTH {
                self.error(
                    "VR1001",
                    "maximum parser recursion depth exceeded",
                    self.peek_span(),
                );
                return None;
            }
            self.bump();
            self.skip_newlines();
            let rhs = self.parse_binary(prec + 1)?;
            let end = self.prev_span();
            lhs = Expr::Binary {
                left: Box::new(lhs),
                op,
                right: Box::new(rhs),
                span: start.merge(end),
            };
        }

        Some(lhs)
    }

    fn parse_cast(&mut self) -> Option<Expr> {
        let start = self.peek_span();
        let mut expr = self.parse_unary()?;
        let mut chain_len = 0usize;
        while let Some(as_span) = self.eat_kw(Keyword::As) {
            chain_len += 1;
            if chain_len > MAX_EXPR_CHAIN_DEPTH {
                self.error("VR1001", "maximum parser recursion depth exceeded", as_span);
                return None;
            }
            let ty = self.parse_cast_type()?;
            let end = self.prev_span();
            expr = Expr::Cast {
                expr: Box::new(expr),
                ty,
                as_span,
                span: start.merge(end),
            };
        }
        Some(expr)
    }

    fn parse_unary(&mut self) -> Option<Expr> {
        let start = self.peek_span();
        if self.eat_kw(Keyword::Borrow).is_some() {
            if !self.enter_depth(start) {
                return None;
            }
            let is_mutable = self.eat_kw(Keyword::Mutable).is_some();
            let inner = self.parse_unary();
            self.exit_depth();
            let inner = inner?;
            let end = self.prev_span();
            return Some(Expr::Borrow {
                is_mutable,
                inner: Box::new(inner),
                span: start.merge(end),
            });
        }
        let op = match self.peek() {
            TokenKind::Minus => Some(UnaryOp::Neg),
            TokenKind::Bang => Some(UnaryOp::Not),
            TokenKind::Star => Some(UnaryOp::Deref),
            _ => None,
        };
        if let Some(op) = op {
            if !self.enter_depth(start) {
                return None;
            }
            self.bump();
            let inner = self.parse_unary();
            self.exit_depth();
            let inner = inner?;
            let end = self.prev_span();
            return Some(Expr::Unary {
                op,
                inner: Box::new(inner),
                span: start.merge(end),
            });
        }
        self.parse_postfix()
    }

    fn parse_postfix(&mut self) -> Option<Expr> {
        let start = self.peek_span();
        let mut expr = self.parse_primary()?;
        let mut chain_len = 0usize;

        loop {
            // Chained method calls across newlines: `.iter()\n    .filter(...)`
            if matches!(self.peek(), TokenKind::Newline)
                && *self.peek_past_newlines() == TokenKind::Dot
            {
                self.skip_newlines();
            }

            if matches!(
                self.peek(),
                TokenKind::Dot | TokenKind::Question | TokenKind::LParen | TokenKind::LBracket
            ) {
                chain_len += 1;
                if chain_len > MAX_EXPR_CHAIN_DEPTH {
                    self.error(
                        "VR1001",
                        "maximum parser recursion depth exceeded",
                        self.peek_span(),
                    );
                    return None;
                }
            }

            match self.peek() {
                TokenKind::Dot => {
                    let dot_span = self.bump().span;
                    self.skip_newlines();
                    match self.peek().clone() {
                        TokenKind::Ident(name) if name == "await" => {
                            let name_span = self.bump().span;
                            expr = Expr::Await {
                                inner: Box::new(expr),
                                await_span: dot_span.merge(name_span),
                                span: start.merge(name_span),
                            };
                        }
                        TokenKind::Ident(name) | TokenKind::EscapedIdent(name) => {
                            let name_span = self.bump().span;
                            let turbofish = if *self.peek() == TokenKind::ColonColon
                                && *self.peek_at(1) == TokenKind::Lt
                            {
                                self.bump(); // `::`
                                self.parse_turbofish_args()?
                            } else {
                                Vec::new()
                            };
                            if !turbofish.is_empty() || *self.peek() == TokenKind::LParen {
                                self.expect_token(&TokenKind::LParen, "(")?;
                                let args = self.parse_arg_list_after_lparen();
                                let end = self.prev_span();
                                expr = Expr::MethodCall {
                                    receiver: Box::new(expr),
                                    method: name,
                                    method_span: name_span,
                                    turbofish,
                                    args,
                                    span: start.merge(end),
                                };
                            } else {
                                expr = Expr::Field {
                                    base: Box::new(expr),
                                    field: name,
                                    field_span: name_span,
                                    span: start.merge(name_span),
                                };
                            }
                        }
                        TokenKind::IntLit(idx) => {
                            let idx_span = self.bump().span;
                            expr = Expr::Field {
                                base: Box::new(expr),
                                field: idx,
                                field_span: idx_span,
                                span: start.merge(idx_span),
                            };
                        }
                        _ => {
                            self.error(
                                "VR1004",
                                "expected field name, method name, or `await` after `.`",
                                self.peek_span(),
                            );
                            break;
                        }
                    }
                }
                TokenKind::Question => {
                    let q_span = self.bump().span;
                    expr = Expr::Try {
                        inner: Box::new(expr),
                        qmark_span: q_span,
                        span: start.merge(q_span),
                    };
                }
                TokenKind::LParen => {
                    self.bump();
                    let args = self.parse_arg_list_after_lparen();
                    let end = self.prev_span();
                    expr = Expr::Call {
                        callee: Box::new(expr),
                        args,
                        span: start.merge(end),
                    };
                }
                TokenKind::LBracket => {
                    self.bump();
                    self.skip_newlines();
                    let index = self.parse_expr()?;
                    self.skip_newlines();
                    let rb = self.expect_token(&TokenKind::RBracket, "]")?;
                    expr = Expr::Index {
                        receiver: Box::new(expr),
                        index: Box::new(index),
                        span: start.merge(rb),
                    };
                }
                _ => break,
            }
        }

        Some(expr)
    }

    fn parse_arg_list_after_lparen(&mut self) -> Vec<Expr> {
        let mut args = Vec::new();
        self.skip_newlines();
        while !matches!(self.peek(), TokenKind::RParen | TokenKind::Eof) {
            if let Some(arg) = self.parse_expr() {
                args.push(arg);
            } else {
                break;
            }
            self.skip_newlines();
            if self.eat(&TokenKind::Comma).is_some() {
                self.skip_newlines();
            } else {
                break;
            }
        }
        let _ = self.expect_token(&TokenKind::RParen, ")");
        args
    }

    fn is_macro_call_start(&self) -> bool {
        let mut idx = self.pos;
        if !matches!(
            self.tokens.get(idx).map(|t| &t.kind),
            Some(TokenKind::Ident(_) | TokenKind::EscapedIdent(_))
        ) {
            return false;
        }
        idx += 1;
        while matches!(
            self.tokens.get(idx).map(|t| &t.kind),
            Some(TokenKind::ColonColon)
        ) {
            idx += 1;
            if !matches!(
                self.tokens.get(idx).map(|t| &t.kind),
                Some(TokenKind::Ident(_) | TokenKind::EscapedIdent(_))
            ) {
                return false;
            }
            idx += 1;
        }
        matches!(self.tokens.get(idx).map(|t| &t.kind), Some(TokenKind::Bang))
            && matches!(
                self.tokens.get(idx + 1).map(|t| &t.kind),
                Some(TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace)
            )
    }

    fn parse_opaque_macro(&mut self) -> Option<OpaqueMacro> {
        let start = self.peek_span();
        let (first, _) = self.expect_ident("macro path")?;
        let mut path = vec![first];
        while self.eat(&TokenKind::ColonColon).is_some() {
            let (seg, _) = self.expect_ident("macro path segment")?;
            path.push(seg);
        }
        self.expect_token(&TokenKind::Bang, "!")?;
        let (delim, close_tok, close_label) = match self.peek() {
            TokenKind::LParen => {
                self.bump();
                (MacroDelim::Paren, TokenKind::RParen, ")")
            }
            TokenKind::LBracket => {
                self.bump();
                (MacroDelim::Bracket, TokenKind::RBracket, "]")
            }
            TokenKind::LBrace => {
                self.bump();
                (MacroDelim::Brace, TokenKind::RBrace, "}")
            }
            _ => {
                self.error(
                    "VR1004",
                    "expected `(`, `[`, or `{` after macro `!`",
                    self.peek_span(),
                );
                return None;
            }
        };
        let raw_tokens = match self.peek().clone() {
            TokenKind::OpaqueRust(raw) => {
                self.bump();
                raw
            }
            _ => {
                self.error(
                    "VR1004",
                    "expected opaque macro token tree",
                    self.peek_span(),
                );
                return None;
            }
        };
        let end = self.expect_token(&close_tok, close_label)?;
        let full_span = start.merge(end);
        if let Some(reason) = validate_opaque_macro(&path, &raw_tokens) {
            self.error("VR1004", reason, full_span);
            return None;
        }
        Some(OpaqueMacro {
            path,
            delim,
            raw_tokens,
            span: full_span,
        })
    }

    fn parse_primary(&mut self) -> Option<Expr> {
        if self.is_macro_call_start() {
            return self.parse_opaque_macro().map(Expr::OpaqueMacro);
        }

        let start = self.peek_span();
        match self.peek().clone() {
            TokenKind::Keyword(Keyword::If) => self.parse_if_expr().map(Expr::If),
            TokenKind::Keyword(Keyword::Match) => self.parse_match_expr().map(Expr::Match),
            TokenKind::Keyword(Keyword::Block) => self.parse_block_expr(None).map(Expr::Block),
            TokenKind::Label(lbl) if *self.peek_at(1) == TokenKind::Colon => {
                let lbl_span = self.bump().span;
                self.bump(); // `:`
                if !self.validate_label_name(&lbl, lbl_span) {
                    return None;
                }
                self.parse_block_expr(Some((lbl, lbl_span)))
                    .map(Expr::Block)
            }
            TokenKind::IntLit(raw)
            | TokenKind::FloatLit(raw)
            | TokenKind::StringLit(raw)
            | TokenKind::CharLit(raw)
            | TokenKind::ByteLit(raw) => {
                self.bump();
                Some(Expr::Literal { raw, span: start })
            }
            TokenKind::BoolLit(b) => {
                self.bump();
                Some(Expr::Literal {
                    raw: if b {
                        String::from("true")
                    } else {
                        String::from("false")
                    },
                    span: start,
                })
            }
            TokenKind::LParen => {
                self.bump();
                self.skip_newlines();
                if let Some(rp) = self.eat(&TokenKind::RParen) {
                    return Some(Expr::Tuple {
                        elems: Vec::new(),
                        span: start.merge(rp),
                    });
                }
                let first = self.parse_expr()?;
                self.skip_newlines();
                if self.eat(&TokenKind::Comma).is_some() {
                    self.skip_newlines();
                    let mut elems = vec![first];
                    while !matches!(self.peek(), TokenKind::RParen | TokenKind::Eof) {
                        if let Some(e) = self.parse_expr() {
                            elems.push(e);
                        } else {
                            break;
                        }
                        self.skip_newlines();
                        if self.eat(&TokenKind::Comma).is_some() {
                            self.skip_newlines();
                        } else {
                            break;
                        }
                    }
                    let rp = self.expect_token(&TokenKind::RParen, ")")?;
                    return Some(Expr::Tuple {
                        elems,
                        span: start.merge(rp),
                    });
                }
                let rp = self.expect_token(&TokenKind::RParen, ")")?;
                Some(Expr::Paren {
                    inner: Box::new(first),
                    span: start.merge(rp),
                })
            }
            TokenKind::LBracket => {
                self.bump();
                self.skip_newlines();
                if let Some(rb) = self.eat(&TokenKind::RBracket) {
                    return Some(Expr::ArrayLit {
                        elems: Vec::new(),
                        span: start.merge(rb),
                    });
                }
                let first = self.parse_expr()?;
                self.skip_newlines();
                if self.eat(&TokenKind::Semicolon).is_some() {
                    self.skip_newlines();
                    let len = self.parse_array_length()?;
                    self.skip_newlines();
                    let rb = self.expect_token(&TokenKind::RBracket, "]")?;
                    return Some(Expr::ArrayRepeat {
                        value: Box::new(first),
                        len,
                        span: start.merge(rb),
                    });
                }
                let mut elems = vec![first];
                while self.eat(&TokenKind::Comma).is_some() {
                    self.skip_newlines();
                    if matches!(self.peek(), TokenKind::RBracket | TokenKind::Eof) {
                        break;
                    }
                    if let Some(e) = self.parse_expr() {
                        elems.push(e);
                    } else {
                        break;
                    }
                    self.skip_newlines();
                }
                let rb = self.expect_token(&TokenKind::RBracket, "]")?;
                Some(Expr::ArrayLit {
                    elems,
                    span: start.merge(rb),
                })
            }
            TokenKind::Keyword(Keyword::SelfValue)
                if !matches!(
                    self.tokens.get(self.pos + 1).map(|t| &t.kind),
                    Some(TokenKind::ColonColon)
                ) =>
            {
                self.bump();
                Some(Expr::Ident {
                    name: String::from("self"),
                    span: start,
                })
            }
            TokenKind::PathRoot(_)
            | TokenKind::Keyword(Keyword::SelfValue)
            | TokenKind::Keyword(Keyword::SelfType)
            | TokenKind::Ident(_)
            | TokenKind::EscapedIdent(_) => {
                let roots = self.parse_path_roots().ok()?;
                let (first_name, first_span) = match self.peek().clone() {
                    TokenKind::Keyword(Keyword::SelfType) if roots.is_empty() => {
                        let sp = self.bump().span;
                        (String::from("Self"), sp)
                    }
                    _ => self.expect_ident("expression path")?,
                };
                let mut segments = vec![(first_name.clone(), first_span)];
                let mut turbofish = Vec::new();
                let mut end = first_span;
                while self.eat(&TokenKind::ColonColon).is_some() {
                    if *self.peek() == TokenKind::Lt {
                        let args = self.parse_turbofish_args()?;
                        turbofish.push((segments.len() - 1, args));
                        end = self.prev_span();
                    } else {
                        let (seg, seg_span) = self.expect_ident("path segment")?;
                        segments.push((seg, seg_span));
                        end = seg_span;
                    }
                }

                // Struct literal on the same line: `Path { field: val, shorthand, ..rest }`
                if turbofish.is_empty() && *self.peek() == TokenKind::LBrace {
                    self.bump();
                    self.skip_newlines();
                    let mut fields = Vec::new();
                    let mut rest = None;
                    while !matches!(self.peek(), TokenKind::RBrace | TokenKind::Eof) {
                        if self.eat(&TokenKind::DotDot).is_some() {
                            self.skip_newlines();
                            let r = self.parse_expr()?;
                            rest = Some(Box::new(r));
                            self.skip_newlines();
                            let _ = self.eat(&TokenKind::Comma);
                            self.skip_newlines();
                            break;
                        }
                        let (fname, fspan) = self.expect_ident("struct literal field")?;
                        if self.eat(&TokenKind::Colon).is_some() {
                            self.skip_newlines();
                            let val = self.parse_expr()?;
                            let fend = self.prev_span();
                            fields.push((fname, Some(val), fspan.merge(fend)));
                        } else {
                            fields.push((fname, None, fspan));
                        }
                        self.skip_newlines();
                        if self.eat(&TokenKind::Comma).is_some() {
                            self.skip_newlines();
                        } else if *self.peek() == TokenKind::DotDot {
                            continue;
                        } else {
                            break;
                        }
                    }
                    let rb = self.expect_token(&TokenKind::RBrace, "}")?;
                    return Some(Expr::StructLit {
                        roots,
                        path: segments,
                        fields,
                        rest,
                        span: start.merge(rb),
                    });
                }

                if roots.is_empty() && segments.len() == 1 && turbofish.is_empty() {
                    Some(Expr::Ident {
                        name: first_name,
                        span: first_span,
                    })
                } else {
                    Some(Expr::Path {
                        roots,
                        segments,
                        turbofish,
                        span: start.merge(end),
                    })
                }
            }
            _ => {
                self.error("VR1004", "expected expression", start);
                None
            }
        }
    }
}

const fn peek_binary_op(kind: &TokenKind) -> Option<(BinaryOp, u8)> {
    match kind {
        TokenKind::PipePipe => Some((BinaryOp::Or, 1)),
        TokenKind::AmpAmp => Some((BinaryOp::And, 2)),
        TokenKind::EqEq => Some((BinaryOp::Eq, 3)),
        TokenKind::NotEq => Some((BinaryOp::NotEq, 3)),
        TokenKind::Lt => Some((BinaryOp::Lt, 3)),
        TokenKind::Le => Some((BinaryOp::Le, 3)),
        TokenKind::Gt => Some((BinaryOp::Gt, 3)),
        TokenKind::Ge => Some((BinaryOp::Ge, 3)),
        TokenKind::Pipe => Some((BinaryOp::BitOr, 4)),
        TokenKind::Caret => Some((BinaryOp::BitXor, 5)),
        TokenKind::Amp => Some((BinaryOp::BitAnd, 6)),
        TokenKind::Shl => Some((BinaryOp::Shl, 7)),
        TokenKind::Shr => Some((BinaryOp::Shr, 7)),
        TokenKind::Plus => Some((BinaryOp::Add, 8)),
        TokenKind::Minus => Some((BinaryOp::Sub, 8)),
        TokenKind::Star => Some((BinaryOp::Mul, 9)),
        TokenKind::Slash => Some((BinaryOp::Div, 9)),
        TokenKind::Percent => Some((BinaryOp::Rem, 9)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_five_readme_showcases_cleanly() {
        let src = "\
Public Async Function collect_receipts(
    amounts: Borrow [u64]
) Returns Result Of Vec Of String, TransferError
    Dim Mutable buffer: Vec Of String = Vec::new()

    For amount In amounts
        Dim receipt = authorize_transfer(*amount).await?
        Using Borrow Mutable out = buffer
            out.push(receipt)
        End Using
    End For

    Return Ok(buffer)
End Function

Public Function largest Of Lifetime a, T(
    first: Borrow Lifetime a T,
    second: Borrow Lifetime a T
) Returns Borrow Lifetime a T
    Where T Implements PartialOrd, T Outlives Lifetime a
    If first >= second Then
        Return first
    Else
        Return second
    End If
End Function

Public Function sum_positive_squares(values: Borrow [i64]) Returns i64
    Dim total: i64 = values
        .iter()
        .filter(Function(x) => *x > 0)
        .map(Function(x) => x * x)
        .sum()
    Return total
End Function

Public Sub log_all(values: Borrow [i64])
    values.iter().for_each(Sub(x)
        println!(\"{}\", x)
    End Sub)
End Sub

Public Trait Container
    Type Item
    Function pop(Borrow Mutable self) Returns Option Of Self.Item
End Trait

Public Struct List Of T
    items: Vec Of T
End Struct

Impl Of T Container For List Of T
    Type Item = T

    Function pop(Borrow Mutable self) Returns Option Of Self.Item
        Match self.items.pop()
            Case Some(value)
                Return Some(value)
            Case None
                Return None
        End Match
    End Function
End Impl

Public Sub run_worker(jobs: Vec Of String)
    Dim (tx, rx) = Channel()

    Dim handle = Spawn Move Function() Returns usize
        Dim Mutable count: usize = 0
        While Let Ok(job) = rx.recv()
            println!(\"processing: {}\", job)
            count += 1
        End While
        Return count
    End Function

    For job In jobs
        Dim _ = tx.send(job)
    End For
    drop(tx)
    Dim _ = handle.join()
End Sub
";
        let out = parse(src);
        assert!(
            out.diagnostics.is_empty(),
            "unexpected parser diagnostics: {:?}",
            out.diagnostics
        );
        assert_eq!(out.module.items.len(), 8);
    }

    #[test]
    fn parses_struct_lit_index_range_and_doc_comments() {
        let src = "\
/// Outer doc comment
#[derive(Debug)]
Public Struct Point
    Public x: i32
    Public y: i32
End Struct

Public Function demo(items: Borrow [i32]) Returns Point
    Dim p = Point { x: items[0], y: 1 }
    For i In 0..=3
        Dim _ = i
    End For
    Return p
End Function
";
        let out = parse(src);
        assert!(
            out.diagnostics.is_empty(),
            "unexpected diagnostics: {:?}",
            out.diagnostics
        );
        assert_eq!(out.module.items.len(), 2);
    }

    #[test]
    fn rejects_angle_bracket_generics_in_type_position() {
        let src = "\
Public Struct Bad
    items: Vec<i32>
End Struct
";
        let out = parse(src);
        assert!(
            out.diagnostics
                .iter()
                .any(|d| d.code.as_deref() == Some("VR1002"))
        );
    }

    #[test]
    fn reports_mismatched_end_and_recovers_outer_construct() {
        let src = "\
Public Sub outer()
    If true Then
        Dim x = 1
    End While
End Sub
";
        let out = parse(src);
        assert!(
            out.diagnostics
                .iter()
                .any(|d| d.code.as_deref() == Some("VR1005")
                    && d.message.contains("End If")
                    && d.message.contains("End While"))
        );
    }

    #[test]
    fn rejects_bare_return_in_function_and_value_return_in_sub() {
        let src = "\
Function f() Returns i32
    Return
End Function

Sub s()
    Return 1
End Sub
";
        let out = parse(src);
        assert!(
            out.diagnostics
                .iter()
                .any(|d| d.code.as_deref() == Some("VR1008"))
        );
        assert!(
            out.diagnostics
                .iter()
                .any(|d| d.code.as_deref() == Some("VR1009"))
        );
    }

    #[test]
    fn enforces_recursion_depth_limit_without_panicking() {
        let depth = 200;
        let mut src = String::from("Function deep() Returns i32\n    Return ");
        for _ in 0..depth {
            src.push('(');
        }
        src.push('1');
        for _ in 0..depth {
            src.push(')');
        }
        src.push_str("\nEnd Function\n");

        let out = parse(&src);
        assert!(
            out.diagnostics
                .iter()
                .any(|d| d.code.as_deref() == Some("VR1001"))
        );
    }

    #[test]
    fn enforces_unary_recursion_depth_limit_without_panicking() {
        let mut src = String::from("Function deep() Returns i32\n    Return ");
        for _ in 0..200 {
            src.push('-');
        }
        src.push_str("1\nEnd Function\n");
        let out = parse(&src);
        assert!(
            out.diagnostics
                .iter()
                .any(|d| d.code.as_deref() == Some("VR1001"))
        );
    }

    #[test]
    fn adversarial_else_and_case_tokens_terminate_cleanly_in_all_blocks() {
        let inputs = [
            "Struct S\n    Else\n    Case\nEnd Struct\n",
            "Enum E\n    Else\n    Case\nEnd Enum\n",
            "Trait T\n    Else\n    Case\nEnd Trait\n",
            "Impl S\n    Else\n    Case\nEnd Impl\n",
            "Sub f()\n    Match x\n        Else\n    End Match\nEnd Sub\n",
        ];
        for src in inputs {
            let out = parse(src);
            assert!(
                !out.diagnostics.is_empty(),
                "expected diagnostics for malformed input: {src}"
            );
        }
    }

    #[test]
    fn malformed_else_if_balances_opener_stack() {
        let src = "\
Public Sub outer()
    If true Then
        Dim x = 1
    Else If
        Dim y = 2
    End If
End Sub
";
        let out = parse(src);
        assert!(!out.diagnostics.is_empty());
        // Outer Sub must still close cleanly (no unclosed Sub at EOF).
        assert!(
            !out.diagnostics
                .iter()
                .any(|d| d.code.as_deref() == Some("VR1006") && d.message.contains("Sub"))
        );
    }

    #[test]
    fn disambiguates_tuple_nested_and_closure_of_types() {
        let src = "\
Public Function f1() Returns (Vec Of i32, String)
    Return (Vec::new(), String::new())
End Function

Public Function f2() Returns ((Result Of i32, String), bool)
    Return (Ok(1), true)
End Function

Public Function f3() Returns Option Of (Result Of i32, String)
    Return None
End Function

Public Function f4() Returns Result Of (HashMap Of String, i32), String
    Return Err(String::new())
End Function

Public Sub f5()
    Dim c = Function(x: Vec Of i32, y) => y
End Sub
";
        let out = parse(src);
        assert!(
            out.diagnostics.is_empty(),
            "unexpected diagnostics: {:?}",
            out.diagnostics
        );
        assert_eq!(out.module.items.len(), 5);

        // Verify f1 return type is 2-tuple (Vec<i32>, String)
        if let Item::Function(f1) = &out.module.items[0] {
            assert!(matches!(&f1.return_type, TypeExpr::Tuple { elems, .. } if elems.len() == 2));
        }
        // Verify f2 return type is 2-tuple (Result<i32, String>, bool)
        if let Item::Function(f2) = &out.module.items[1] {
            assert!(matches!(
                &f2.return_type,
                TypeExpr::Tuple { elems, .. }
                    if elems.len() == 2
                        && matches!(&elems[0], TypeExpr::Path { args, .. } if args.len() == 2)
            ));
        }
        // Verify f3 return type is Option<Result<i32, String>>
        if let Item::Function(f3) = &out.module.items[2] {
            assert!(matches!(
                &f3.return_type,
                TypeExpr::Path { args, .. }
                    if args.len() == 1
                        && matches!(&args[0], TypeExpr::Path { args: inner, .. } if inner.len() == 2)
            ));
        }
        // Verify f4 return type is Result<HashMap<String, i32>, String>
        if let Item::Function(f4) = &out.module.items[3] {
            assert!(matches!(
                &f4.return_type,
                TypeExpr::Path { args, .. }
                    if args.len() == 2
                        && matches!(&args[0], TypeExpr::Path { args: inner, .. } if inner.len() == 2)
            ));
        }
        // Verify f5 closure has 2 params: typed x and untyped y
        if let Item::Sub(f5) = &out.module.items[4]
            && let Some(Stmt::Dim(d)) = f5.body.first()
            && let Some(Expr::Closure(c)) = &d.value
        {
            assert_eq!(c.params.len(), 2);
            assert!(c.params[0].ty.is_some());
            assert!(c.params[1].ty.is_none());
        }
    }

    #[test]
    fn preserves_inner_and_outer_doc_comments_on_ast() {
        let src = "\
//! Module doc
/// Function doc
Public Function id(x: i32) Returns i32
    Return x
End Function
";
        let out = parse(src);
        assert!(out.diagnostics.is_empty());
        assert_eq!(out.module.inner_docs, vec![String::from("//! Module doc")]);
        if let Some(Item::Function(f)) = out.module.items.first() {
            assert_eq!(f.docs, vec![String::from("/// Function doc")]);
        }
    }

    #[test]
    fn rejects_backtick_escaped_identifier_as_lifetime_name() {
        let src = "\
Function f Of Lifetime `match`() Returns i32
    Return 1
End Function
";
        let out = parse(src);
        assert!(
            !out.diagnostics.is_empty(),
            "expected parser diagnostic for escaped lifetime name"
        );

        let where_src = "\
Function g Of Lifetime a, T(x: Borrow Lifetime a T) Returns i32 Where T Outlives Lifetime `match`
    Return 1
End Function
";
        let where_out = parse(where_src);
        assert!(
            !where_out.diagnostics.is_empty(),
            "expected parser diagnostic for escaped lifetime in Where clause"
        );
    }

    #[test]
    fn parses_wave2_const_static_arrays_anon_lifetime_and_expr_match_arms() {
        let src = "\
Public Const LIMIT: usize = 4
Static TABLE: [u8; LIMIT] = [1, 2, 3, 4]
Static ZEROS: [u8; 8] = [0; 8]

Function peek(x: Borrow Lifetime _ i32, s: Scanner Of Lifetime _) Returns Borrow Lifetime _ i32
    Match *x
        Case 0 => println!(\"zero\")
        Case n If n > 0 => println!(\"{}\", n)
        Case _
            Return x
    End Match
    Return x
End Function
";
        let out = parse(src);
        assert!(
            out.diagnostics.is_empty(),
            "unexpected diagnostics: {:?}",
            out.diagnostics
        );
        assert_eq!(out.module.items.len(), 4);

        // Fail-closed Wave 2 syntax checks:
        for bad in [
            "Static Mutable BAD: i32 = 1\n",
            "Const Async Function bad() Returns i32\n    Return 1\nEnd Function\n",
            "Function bad Of Lifetime _(x: Borrow Lifetime _ i32) Returns i32\n    Return *x\nEnd Function\n",
            "Sub bad(x: i32)\n    Match x\n        Case _ => Return\n    End Match\nEnd Sub\n",
        ] {
            let res = parse(bad);
            assert!(
                !res.diagnostics.is_empty(),
                "expected parser diagnostic for:\n{bad}"
            );
        }
    }

    #[test]
    fn parses_wave3_module_closure_patterns_and_impl_trait_with_fail_closed_checks() {
        let src = "\
Public Module helper
Public(Crate) Module `module`

Public Function run_cb(
    f: Impl FnOnce(Borrow str) Returns i32 + Send + Lifetime static,
    s: Borrow Lifetime static str
) Returns Impl Fn(i32) Returns i32
    Dim pairs = [(1, 2), (3, 4)]
    Dim _ = pairs.iter().map(Function(Borrow (a, _)) => *a + 1)
    Dim _ = pairs.iter().for_each(Sub((a, b))
        Dim _ = a + b
    End Sub)
    Dim _ = Function(x: Option Of i32, Borrow y: Borrow i32) => x.unwrap_or(0) + y
    Dim _ = Function(x: Option Of i32, Borrow y) => x.unwrap_or(0) + y
    Dim _ = Function(x: Option Of i32, (a, b): (i32, i32)) => x.unwrap_or(0) + a + b
    Dim _ = Function(x: Option Of i32, (a, b)) => x.unwrap_or(0) + a + b
    Dim _ = Function(x: Option Of i32, Reverse(y)) => x.unwrap_or(0) + y
    Dim _ = Function(x: Option Of i32, Y) => x.unwrap_or(0) + Y
    Dim _ = Function(x: (Result Of i32, String)) => x.unwrap_or(0)
    Dim _ = Function(x: ((Option Of i32), String)) => x.0.unwrap_or(0)
    Dim _ = Function(x: ((Vec Of i32), bool)) => x.0.len()
    Dim _ = f(s)
    Return Function(x) => x + 1
End Function

Public Function run_fn_multi(
    f: Impl Fn(Vec Of i32, String) Returns i32,
    g: Impl Fn((Result Of i32, String), bool) Returns i32
) Returns i32
    Return f(Vec::new(), String::new()) + g(Ok(1), true)
End Function
";
        let out = parse(src);
        assert!(
            out.diagnostics.is_empty(),
            "unexpected diagnostics: {:?}",
            out.diagnostics
        );
        assert_eq!(out.module.items.len(), 4);

        for bad in [
            "Module inline_mod { }\n",
            "Function bad Of Lifetime static(x: Borrow Lifetime static str) Returns i32\n    Return 0\nEnd Function\n",
            "Struct Bad\n    f: Impl Send\nEnd Struct\n",
            "Function bad() Returns i32\n    Dim x: Impl Send = 1\n    Return 0\nEnd Function\n",
            "Function bad(x: Option Of Impl Send) Returns i32\n    Return 0\nEnd Function\n",
            "Function bad(x: Impl Lifetime static) Returns i32\n    Return 0\nEnd Function\n",
            "Function bad(x: Impl Send + Lifetime static + Lifetime static) Returns i32\n    Return 0\nEnd Function\n",
            "Function bad(x: Impl Send + Lifetime _) Returns i32\n    Return 0\nEnd Function\n",
            "Function bad(x: Impl Send +) Returns i32\n    Return 0\nEnd Function\n",
            "Function bad(x: Impl + Send) Returns i32\n    Return 0\nEnd Function\n",
            "Function bad(x: Impl ?Sized) Returns i32\n    Return 0\nEnd Function\n",
            "Function bad(x: Impl std::ops::FnOnce(i32)) Returns i32\n    Return 0\nEnd Function\n",
        ] {
            let res = parse(bad);
            assert!(
                !res.diagnostics.is_empty(),
                "expected parser diagnostic for:\n{bad}"
            );
        }
    }

    #[test]
    fn parses_wave4a_features_and_rejects_invalid_forms() {
        let src = "\
Function demo((a, b): (u32, u32), Mutable acc: u32, opt: Option Of u32) Returns u32
    acc |= a & b ^ (a << 1) >> 1
    acc &= 0xFF
    acc ^= 0x0F
    acc <<= 1
    acc >>= 1
    Dim Some(v) = opt Else
        Return 0
    End Dim
    'outer: Loop
        If v > 0 && Let Some(x) = opt && x > 0 Then
            Break 'outer
        End If
        Continue 'outer
    End Loop
    'blk: Block
        Break 'blk
    End Block
    Dim picked = If v > 0 Then 1 Else 2 End If
    Dim block_picked = If v > 0 Then
        Dim t = v + 1
        Yield t
    Else
        Yield picked
    End If
    Dim f = Function(x)
        Dim y = x + 1
        Yield y
    End Function
    Return f(block_picked)
End Function
";
        let out = parse(src);
        assert!(
            out.diagnostics.is_empty(),
            "unexpected diagnostics: {:?}",
            out.diagnostics
        );

        for bad in [
            // Continue with value expression
            "Sub bad()\n    Loop\n        Continue 1\n    End Loop\nEnd Sub\n",
            // Lifetime with tick in type position
            "Function bad(x: Borrow 'a str) Returns i32\n    Return 0\nEnd Function\n",
            // Value-position If without Else
            "Function bad(c: bool) Returns i32\n    Dim x = If c Then 1 End If\n    Return x\nEnd Function\n",
            // Inline If branch using Yield
            "Function bad(c: bool) Returns i32\n    Dim x = If c Then Yield 1 Else 2 End If\n    Return x\nEnd Function\n",
            // Yield not final statement
            "Function bad(c: bool) Returns i32\n    Dim x = If c Then\n        Yield 1\n        Dim y = 2\n    Else\n        Yield 0\n    End If\n    Return x\nEnd Function\n",
            // Yield inside Sub closure
            "Sub bad()\n    Dim f = Sub()\n        Yield 1\n    End Sub\nEnd Sub\n",
            // Yield inside let-else
            "Sub bad(opt: Option Of i32)\n    Dim Some(x) = opt Else\n        Yield 1\n    End Dim\nEnd Sub\n",
            // || combined with Let chain
            "Sub bad(opt: Option Of i32, flag: bool)\n    If Let Some(x) = opt || flag Then\n        Return\n    End If\nEnd Sub\n",
            // Reserved label names '_ and 'static
            "Sub bad()\n    '_: Loop\n        Break '_\n    End Loop\nEnd Sub\n",
            "Sub bad()\n    'static: Loop\n        Break 'static\n    End Loop\nEnd Sub\n",
        ] {
            let res = parse(bad);
            assert!(
                !res.diagnostics.is_empty(),
                "expected parser diagnostic for:\n{bad}"
            );
        }

        // Generalized parameter patterns after Of type args (R1 #1)
        let param_src = "\
Function after_of(opt: Option Of u32, Mutable acc: u32, _: i32, Borrow r: Borrow i32, (p, q): (i32, i32)) Returns u32
    Return acc + opt.unwrap_or(0) + (*r + p + q) As u32
End Function
";
        let param_out = parse(param_src);
        assert!(
            param_out.diagnostics.is_empty(),
            "unexpected diagnostics on generalized params after Of: {:?}",
            param_out.diagnostics
        );

        // Malformed value-position If must not leak opener stack into following function (R1 #6)
        let recovery_src = "\
Function broken(c: bool) Returns i32
    Dim x = If c Then Yield 1 Else 2 End If
    Return x
End Function

Function ok() Returns i32
    Return 1
End Function
";
        let rec_out = parse(recovery_src);
        assert!(!rec_out.diagnostics.is_empty());
        assert!(
            rec_out.module.items.len() >= 2,
            "parser should recover cleanly to parse following Function"
        );
    }

    #[test]
    fn parses_wave4b_features_and_rejects_invalid_forms() {
        let src = "\
Const K: i32 = Block
    Dim x: i32 = 1
    Yield x + 2
End Block

Function demo(s: Borrow str, opt: Option Of i32) Returns i32
    Dim deferred: i32
    deferred = s.parse::<i32>().unwrap_or(0)
    Dim Mutable items = Vec::<Option Of i32>::new()
    items.push(opt)
    Dim m = Match opt
        Case Some(v)
            Dim t = v + 1
            Yield t
        Case None => Match deferred
            Case 0 => 1
            Case other => other
        End Match
    End Match
    Dim b = 'lbl: Block
        If m > 5 Then
            Break 'lbl m
        End If
        Yield m + K
    End Block
    Dim _ = Foo { a: 1, ..bar }
    Dim _ = Foo { ..bar }
    thread_local! { static X: i32 = 1; }
    Return b
End Function
";
        let out = parse(src);
        assert!(
            out.diagnostics.is_empty(),
            "unexpected diagnostics: {:?}",
            out.diagnostics
        );

        for bad in [
            // Non-identifier uninitialized Dim
            "Sub bad()\n    Dim (a, b): (i32, i32)\nEnd Sub\n",
            // Angle brackets remain banned in type declarations
            "Function bad(x: Vec<i32>) Returns i32\n    Return 0\nEnd Function\n",
            // Angle brackets inside turbofish type arg remain banned
            "Sub bad()\n    Dim _ = Vec::<Vec<i32>>::new()\nEnd Sub\n",
            // Reserved label on Block expr
            "Function bad() Returns i32\n    Return '_: Block\n        Yield 1\n    End Block\nEnd Function\n",
            // Empty turbofish `::<>` (R1 Note)
            "Sub bad()\n    Dim _ = Vec::<>::new()\nEnd Sub\n",
            // Statement-position Match rejects Yield (R1 #4)
            "Sub bad(x: i32)\n    Match x\n        Case 0\n            Dim y = 1\n            Yield y\n        Case _\n            Dim _ = 0\n    End Match\nEnd Sub\n",
        ] {
            let res = parse(bad);
            assert!(
                !res.diagnostics.is_empty(),
                "expected parser diagnostic for:\n{bad}"
            );
        }
    }

    #[test]
    fn parses_wave4c_features_and_rejects_invalid_forms() {
        let src = "\
Const BITS: usize = 3
Public Type Callback = Box Of Dyn FnMut(Borrow Lifetime static str, i32) Returns i32
Public Type Bounded Of T Where T Implements Clone = Vec Of T

Public Const Function shift_len() Returns usize
    Return 1 << BITS
End Function

Public Const Sub noop()
End Sub

Function diverge() Returns !
    panic!(\"never\")
End Function

Function iter_sum Of T(items: Impl IntoIterator Of Item = T, cb: Option Of Borrow Mutable Dyn FnMut(i32)) Returns [u8; 1 << BITS] Where T Implements Clone
    Use std::vec::Vec As V
    Const STEP: usize = 1
    Static TAG: Borrow Lifetime static str = \"ok\"
    Dim _ = (V::new(), STEP, TAG, items, cb)
    Dim (first, ..) = (1, 2, 3)
    Dim _ = first
    Return [0; 1 << BITS]
End Function

Public Module inline_mod Block
    Public Function ping() Returns i32
        Return 1
    End Function
End Module
";
        let out = parse(src);
        assert!(
            out.diagnostics.is_empty(),
            "unexpected diagnostics: {:?}",
            out.diagnostics
        );

        for bad in [
            // Const Async Function rejected
            "Const Async Function bad() Returns i32\n    Return 1\nEnd Function\n",
            // Angle brackets in inline generic bounds remain banned in .vr
            "Function bad<T: Clone>(x: T) Returns T\n    Return x\nEnd Function\n",
            // Bare Dyn without trait bound rejected
            "Type Bad = Dyn Lifetime static\n",
        ] {
            let res = parse(bad);
            assert!(
                !res.diagnostics.is_empty(),
                "expected parser diagnostic for:\n{bad}"
            );
        }

        // Deeply nested inline modules must hit recursion depth limit cleanly (R1 #1)
        let mut deep_mods = String::new();
        for i in 0..80 {
            deep_mods.push_str(&format!("Module m{i} Block\n"));
        }
        for _ in 0..80 {
            deep_mods.push_str("End Module\n");
        }
        let deep_res = parse(&deep_mods);
        assert!(
            deep_res
                .diagnostics
                .iter()
                .any(|d| d.code.as_deref() == Some("VR1001")),
            "expected recursion depth diagnostic for deeply nested modules, got: {:?}",
            deep_res.diagnostics
        );

        // TupleVariant rest patterns (R1 #4 / R2 #1)
        let rest_src = "\
Sub check_rest(e: E, p: crate::Pair, o: Option Of i32)
    Match e
        Case E::V(a, ..)
            Dim _ = a
    End Match
    Match p
        Case crate::Pair::Two(a, ..)
            Dim _ = a
    End Match
    If Let Some(..) = o Then
        Dim _ = 1
    End If
End Sub
";
        let rest_out = parse(rest_src);
        assert!(
            rest_out.diagnostics.is_empty(),
            "unexpected diagnostics on TupleVariant rest patterns: {:?}",
            rest_out.diagnostics
        );
    }

    #[test]
    fn security_hardening_vr_c1_h2_h3_m1_regressions() {
        // VR-C1: multi-byte UTF-8 char literal inside opaque macro must not allow delimiter breakout
        let injection = "Const _A: Borrow Lifetime static str = stringify!('\u{03b1}','('); pub unsafe fn injected() {} const _B: &'static str = stringify!('\u{03b2}',')')\n";
        let inj_out = parse(injection);
        assert!(
            !inj_out.diagnostics.is_empty(),
            "VR-C1 breakout attack must fail closed with diagnostics"
        );

        // VR-H2: deeply nested Dyn Fn() Returns, If, and 10k binary/postfix/cast chains must not stack-overflow
        let mut dyn_nest = String::from("Type Deep = ");
        for _ in 0..5000 {
            dyn_nest.push_str("Dyn Fn() Returns ");
        }
        dyn_nest.push_str("i32\n");
        let dyn_out = parse(&dyn_nest);
        assert!(
            dyn_out
                .diagnostics
                .iter()
                .any(|d| d.code.as_deref() == Some("VR1001")),
            "expected VR1001 on 5000x Dyn Fn() Returns"
        );

        let mut if_nest = String::from("Function deep() Returns i32\n    Return ");
        for _ in 0..5000 {
            if_nest.push_str("If ");
        }
        if_nest.push_str("true Then 1 Else 2 End If\nEnd Function\n");
        let if_out = parse(&if_nest);
        assert!(
            if_out
                .diagnostics
                .iter()
                .any(|d| d.code.as_deref() == Some("VR1001")),
            "expected VR1001 on 5000x nested If"
        );

        let mut add_chain = String::from("Function chain() Returns i32\n    Return 1");
        for _ in 0..10_000 {
            add_chain.push_str(" + 1");
        }
        add_chain.push_str("\nEnd Function\n");
        assert!(
            parse(&add_chain)
                .diagnostics
                .iter()
                .any(|d| d.code.as_deref() == Some("VR1001")),
            "expected VR1001 on 10k binary chain"
        );

        let mut try_chain = String::from("Function chain(x: i32) Returns i32\n    Return x");
        for _ in 0..10_000 {
            try_chain.push('?');
        }
        try_chain.push_str("\nEnd Function\n");
        assert!(
            parse(&try_chain)
                .diagnostics
                .iter()
                .any(|d| d.code.as_deref() == Some("VR1001")),
            "expected VR1001 on 10k postfix chain"
        );

        let mut cast_chain = String::from("Function chain(x: i32) Returns i32\n    Return x");
        for _ in 0..10_000 {
            cast_chain.push_str(" As i32");
        }
        cast_chain.push_str("\nEnd Function\n");
        assert!(
            parse(&cast_chain)
                .diagnostics
                .iter()
                .any(|d| d.code.as_deref() == Some("VR1001")),
            "expected VR1001 on 10k cast chain"
        );

        // VR-H3: asm!, unsafe/*const inside opaque macro, use ...::asm alias, and #[no_mangle]
        for forbidden in [
            "Sub s()\n    core::arch::asm!(\"nop\")\nEnd Sub\n",
            "Sub s()\n    Dim _ = vec![unsafe { *(0x1 as *const u8) }]\nEnd Sub\n",
            "Use core::arch::asm As a\n",
            "#[no_mangle]\nPublic Sub s()\nEnd Sub\n",
        ] {
            let res = parse(forbidden);
            assert!(
                !res.diagnostics.is_empty(),
                "VR-H3 expected fail-closed diagnostic for:\n{forbidden}"
            );
        }

        // VR-M1: 64 invalid `'static: Loop` labels must not leak depth counter into following valid stmt
        let mut leak_src = String::from("Sub leak_test()\n");
        for _ in 0..64 {
            leak_src.push_str("    'static: Loop\n    End Loop\n");
        }
        leak_src.push_str("    Dim ok = 1\nEnd Sub\n");
        let leak_out = parse(&leak_src);
        assert!(
            !leak_out
                .diagnostics
                .iter()
                .any(|d| d.code.as_deref() == Some("VR1001")),
            "VR-M1 depth counter leaked into VR1001: {:?}",
            leak_out.diagnostics
        );
    }

    #[test]
    fn security_hardening_cstr_raw_ident_asm_alias_mid_r_and_local_use_docs() {
        // 1. Edition 2024 C-string (cr#"..."# / c"...") must not desync opaque_guard or lexer
        for payload in [
            "Sub s()\n    Dim _ = vec![{ let _ = cr#\"\\\"#; unsafe { *(0x1 as *const u8) }; let _ = cr#\"\\\"#; 0u8 }]\nEnd Sub\n",
            "#[custom(cr#\"\\\"# no_mangle unsafe extern cr#\"\\\"#)]\nSub s()\nEnd Sub\n",
            "Sub s()\n    Dim _ = vec![{ let _ = c\"\\\"\"; unsafe { *(0x1 as *const u8) }; 0u8 }]\nEnd Sub\n",
        ] {
            let res = parse(payload);
            assert!(
                !res.diagnostics.is_empty(),
                "expected fail-closed diagnostic for C-string payload:\n{payload}"
            );
        }

        // 2. r# raw-identifier bypass in attributes and asm macros
        for payload in [
            "#[r#no_mangle]\nPublic Sub s()\nEnd Sub\n",
            "#[r#export_name = \"evil\"]\nPublic Sub s()\nEnd Sub\n",
            "Sub s()\n    core::arch::`asm`!(\"nop\")\nEnd Sub\n",
            "Sub s()\n    Dim _ = vec![core::arch::r#asm!(\"nop\")]\nEnd Sub\n",
        ] {
            let res = parse(payload);
            assert!(
                !res.diagnostics.is_empty(),
                "expected fail-closed diagnostic for raw-ident bypass:\n{payload}"
            );
        }

        // 3. Inline-asm aliasing inside opaque macro body
        let alias_in_macro =
            "Sub s()\n    println!(\"{}\", { use core::arch::asm as a; let _ = 1; 1 })\nEnd Sub\n";
        let alias_res = parse(alias_in_macro);
        assert!(
            !alias_res.diagnostics.is_empty(),
            "expected fail-closed diagnostic for inline-asm alias inside opaque macro"
        );

        // 4. Mid-identifier 'r' in lex_opaque_delimited must not trigger raw-string scan:
        // `bar"\""` is a valid normal string containing an escaped quote, while `bar"\"` is unterminated.
        let mid_r_valid = "Sub s()\n    Dim _ = stringify!(bar\"\\\"\")\nEnd Sub\n";
        let mid_r_valid_res = parse(mid_r_valid);
        assert!(
            mid_r_valid_res.diagnostics.is_empty(),
            "unexpected diagnostics on valid mid-ident 'r' string in opaque macro: {:?}",
            mid_r_valid_res.diagnostics
        );
        let mid_r_unterminated = "Sub s()\n    Dim _ = stringify!(bar\"\\\")\nEnd Sub\n";
        let mid_r_unterm_res = parse(mid_r_unterminated);
        assert!(
            !mid_r_unterm_res.diagnostics.is_empty(),
            "expected unterminated opaque macro diagnostic for bar\"\\\""
        );

        // 5. Function-local Use preserves outer docs and #[cfg(...)] attributes
        let local_use = concat!(
            "Sub s()\n",
            "    /// local use doc\n",
            "    #[cfg(all())]\n",
            "    Use std::string::String As Str\n",
            "    Dim _ = Str::new()\n",
            "End Sub\n",
        );
        let local_res = parse(local_use);
        assert!(
            local_res.diagnostics.is_empty(),
            "unexpected diagnostics on local Use with doc+attr: {:?}",
            local_res.diagnostics
        );
        assert!(matches!(local_res.module.items.first(), Some(Item::Sub(_))));
        if let Some(Item::Sub(f)) = local_res.module.items.first() {
            assert!(matches!(f.body.first(), Some(Stmt::Use(_))));
            if let Some(Stmt::Use(u)) = f.body.first() {
                assert_eq!(u.docs, vec!["/// local use doc".to_string()]);
                assert_eq!(u.attrs.len(), 1);
            }
        }
    }

    #[test]
    fn security_hardening_bare_cr_lifetime_num_suffix_unconditional_asm_ffi_and_yield_docs() {
        // 1. Bare CR in `//` line comments must NOT terminate the comment
        let bare_cr_vr = "Sub s()\n    Dim _ = vec![{\n        //\r \"\n        unsafe { *(0x1 as *const u8) };\n        //\r \"\n    }]\nEnd Sub\n";
        assert!(
            !parse(bare_cr_vr).diagnostics.is_empty(),
            "expected bare-CR line comment bypass to fail closed"
        );

        // 2. Lifetime token ('r / 'br / 'cr) before `"` must not trigger raw-string scan
        for payload in [
            "Sub s()\n    run!('r\"\\\"\" ; unsafe { *(0x1 as *const u8) } ; r#\"\"\"#)\nEnd Sub\n",
            "#[custom('r\"\\\"\" no_mangle unsafe extern r#\"\"\"#)]\nSub s()\nEnd Sub\n",
        ] {
            assert!(
                !parse(payload).diagnostics.is_empty(),
                "expected lifetime-before-quote bypass to fail closed:\n{payload}"
            );
        }

        // 3. Numeric literal suffix (0r / 1_r / 0x1r) before `"` must not trigger raw-string scan
        let num_suffix_vr =
            "Sub s()\n    run!(0r\"\\\"\" ; unsafe { *(0x1 as *const u8) } ; r#\"\"\"#)\nEnd Sub\n";
        assert!(
            !parse(num_suffix_vr).diagnostics.is_empty(),
            "expected numeric-suffix-before-quote bypass to fail closed"
        );

        // 4. Unconditional rejection of asm/global_asm/naked_asm and FFI attrs in opaque macro bodies
        for payload in [
            "Sub s()\n    println!(\"{}\", m!(global_asm))\nEnd Sub\n",
            "Sub s()\n    Dim _ = vec![#[no_mangle] 1]\nEnd Sub\n",
        ] {
            assert!(
                !parse(payload).diagnostics.is_empty(),
                "expected unconditional asm/FFI rejection in opaque macro:\n{payload}"
            );
        }

        // 5. Inner doc comments in statement blocks and outer doc comments before Yield
        let yield_docs_vr = concat!(
            "Function f() Returns i32\n",
            "    //! inner block doc\n",
            "    Return Block\n",
            "        /// doc before yield\n",
            "        Yield 1\n",
            "    End Block\n",
            "End Function\n",
        );
        let res = parse(yield_docs_vr);
        assert!(
            res.diagnostics.is_empty(),
            "unexpected diagnostics on inner/yield docs: {:?}",
            res.diagnostics
        );
    }
}
