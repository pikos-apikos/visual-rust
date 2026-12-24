use std::collections::BTreeSet;

use vr_spans::{Diagnostic, DiagnosticOrigin, Span};
use vr_syntax::{
    ArrayLength, AssignOp, AstModule, BinaryOp, BlockExpr, BlockStmt, CaseArm, CaseArmBody,
    ClosureExpr, ClosureKind, ClosureParam, Condition, ConditionTerm, ConstDecl, DimStmt, EnumDecl,
    EnumVariant, Expr, FnTraitKind, ForStmt, FunctionDecl, FunctionSig, GenericParam,
    GenericParams, IfBranch, IfExpr, IfStmt, ImplBound, ImplDecl, ImplItem, Item, LoopStmt,
    MacroDelim, MatchStmt, ModuleDecl, OpaqueAttr, OpaqueMacro, Param, PathRootKind, Pattern,
    SelfKind, StaticDecl, Stmt, StructDecl, StructField, SubDecl, SubSig, TraitDecl, TraitItem,
    TypeAliasDecl, TypeExpr, UnaryOp, UseDecl, UsePath, UseTree, UsingStmt, VariantPayload,
    Visibility, WhereClause, WherePredicate, WhileStmt, is_rust_raw_forbidden,
};

use crate::lowerer::{contains_bare_struct_lit, needs_let_else_init_parens};
use crate::rs_lexer::{RsLexer, RsToken, RsTokenKind};

const MAX_DEPTH: usize = 64;
const MAX_EXPR_CHAIN_DEPTH: usize = 256;

struct ParsedIfParts {
    condition: Condition,
    then_branch: IfBranch,
    else_if_branches: Vec<(Condition, IfBranch)>,
    else_branch: Option<IfBranch>,
    span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BlockTailMode {
    ReturnValue,
    BranchReturnExpr,
    UnitExpr,
    ForbidTail,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReturnMode {
    Sub,
    FunctionUnit,
    FunctionValue,
    InferClosure,
}

fn return_mode_for_type(ret: Option<&TypeExpr>) -> ReturnMode {
    match ret {
        None => ReturnMode::Sub,
        Some(TypeExpr::Unit { .. }) => ReturnMode::FunctionUnit,
        Some(_) => ReturnMode::FunctionValue,
    }
}

pub(crate) fn parse_rust_to_vr_ast(source: &str) -> Result<AstModule, Vec<Diagnostic>> {
    let lexed = RsLexer::new(source).tokenize();
    if !lexed.diagnostics.is_empty() {
        return Err(lexed.diagnostics);
    }
    let mut parser = RsParser::new(source.len(), lexed.tokens);
    let module = parser.parse_module();
    if parser.diagnostics.is_empty() {
        Ok(module)
    } else {
        Err(parser.diagnostics)
    }
}

struct RsParser {
    source_len: usize,
    tokens: Vec<RsToken>,
    pos: usize,
    depth: usize,
    pending_gt: Option<Span>,
    return_mode: ReturnMode,
    diagnostics: Vec<Diagnostic>,
}

impl RsParser {
    fn new(source_len: usize, tokens: Vec<RsToken>) -> Self {
        Self {
            source_len,
            tokens,
            pos: 0,
            depth: 0,
            pending_gt: None,
            return_mode: ReturnMode::Sub,
            diagnostics: Vec::new(),
        }
    }

    fn eof_span(&self) -> Span {
        Span::point(self.source_len)
    }

    fn peek(&self) -> &RsTokenKind {
        if self.pending_gt.is_some() {
            return &RsTokenKind::Gt;
        }
        self.tokens
            .get(self.pos)
            .map_or(&RsTokenKind::Eof, |t| &t.kind)
    }

    fn peek_at(&self, offset: usize) -> &RsTokenKind {
        if self.pending_gt.is_some() {
            if offset == 0 {
                return &RsTokenKind::Gt;
            }
            return self
                .tokens
                .get(self.pos.saturating_add(offset - 1))
                .map_or(&RsTokenKind::Eof, |t| &t.kind);
        }
        self.tokens
            .get(self.pos.saturating_add(offset))
            .map_or(&RsTokenKind::Eof, |t| &t.kind)
    }

    fn peek_span(&self) -> Span {
        if let Some(sp) = self.pending_gt {
            return sp;
        }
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
        matches!(self.peek(), RsTokenKind::Eof)
    }

    fn at_kw(&self, kw: &str) -> bool {
        matches!(self.peek(), RsTokenKind::Ident(s) if s == kw)
    }

    fn at_kw_at(&self, offset: usize, kw: &str) -> bool {
        matches!(self.peek_at(offset), RsTokenKind::Ident(s) if s == kw)
    }

    fn bump(&mut self) -> RsToken {
        if let Some(sp) = self.pending_gt.take() {
            return RsToken::new(RsTokenKind::Gt, sp);
        }
        if let Some(tok) = self.tokens.get(self.pos).cloned() {
            self.pos += 1;
            tok
        } else {
            RsToken::new(RsTokenKind::Eof, self.eof_span())
        }
    }

    fn eat(&mut self, kind: &RsTokenKind) -> Option<Span> {
        if self.peek() == kind {
            Some(self.bump().span)
        } else {
            None
        }
    }

    fn eat_kw(&mut self, kw: &str) -> Option<Span> {
        if self.at_kw(kw) {
            Some(self.bump().span)
        } else {
            None
        }
    }

    fn eat_type_gt(&mut self) -> Option<Span> {
        if let Some(s) = self.pending_gt.take() {
            return Some(s);
        }
        match self.peek() {
            RsTokenKind::Gt => Some(self.bump().span),
            RsTokenKind::Shr => {
                let s = self.bump().span;
                let mid = s.start.saturating_add(1).min(s.end);
                self.pending_gt = Some(Span::new(mid, s.end));
                Some(Span::new(s.start, mid))
            }
            _ => None,
        }
    }

    fn at_type_gt(&self) -> bool {
        self.pending_gt.is_some() || matches!(self.peek(), RsTokenKind::Gt | RsTokenKind::Shr)
    }

    fn enter_depth(&mut self, span: Span) -> bool {
        if self.depth >= MAX_DEPTH {
            self.unsupported("maximum Rust nesting depth exceeded", span);
            return false;
        }
        self.depth += 1;
        true
    }

    fn exit_depth(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }

    fn unsupported(&mut self, msg: impl Into<String>, span: Span) {
        self.diagnostics.push(
            Diagnostic::error(
                DiagnosticOrigin::Unlower,
                format!("UnsupportedRust: {}", msg.into()),
                span,
            )
            .with_code("VR3001"),
        );
    }

    fn expect_tok(&mut self, kind: &RsTokenKind, label: &str) -> Option<Span> {
        if self.peek() == kind {
            Some(self.bump().span)
        } else {
            self.unsupported(format!("expected `{label}`"), self.peek_span());
            None
        }
    }

    fn check_vr_ident(&mut self, name: &str, span: Span) -> bool {
        if matches!(name, "crate" | "super") {
            self.unsupported(
                format!("keyword `{name}` cannot be used as an identifier"),
                span,
            );
            return false;
        }
        true
    }

    fn check_lifetime(&mut self, name: &str, span: Span) -> bool {
        if name == "_" {
            self.unsupported("anonymous lifetime `'_` is not supported", span);
            return false;
        }
        true
    }

    fn expect_ident_raw(&mut self, ctx: &str) -> Option<(String, Span)> {
        match self.peek().clone() {
            RsTokenKind::Ident(s) => {
                let span = self.bump().span;
                Some((s, span))
            }
            RsTokenKind::RawIdent(raw) => {
                let span = self.bump().span;
                let inner = raw.strip_prefix("r#").unwrap_or(&raw).to_string();
                if inner.is_empty() || inner == "_" || is_rust_raw_forbidden(&inner) {
                    self.unsupported(format!("raw identifier `{raw}` is not supported"), span);
                    return None;
                }
                Some((inner, span))
            }
            _ => {
                self.unsupported(format!("expected identifier for {ctx}"), self.peek_span());
                None
            }
        }
    }

    fn at_path_root(&self) -> bool {
        (self.at_kw("crate") || self.at_kw("super") || self.at_kw("self"))
            && *self.peek_at(1) == RsTokenKind::ColonColon
    }

    fn parse_rs_path_roots(&mut self) -> Vec<(PathRootKind, Span)> {
        let mut roots = Vec::new();
        if self.at_kw("crate") && *self.peek_at(1) == RsTokenKind::ColonColon {
            let sp = self.bump().span;
            self.bump();
            roots.push((PathRootKind::Crate, sp));
            return roots;
        }
        if self.at_kw("self") && *self.peek_at(1) == RsTokenKind::ColonColon {
            let sp = self.bump().span;
            self.bump();
            roots.push((PathRootKind::SelfModule, sp));
            return roots;
        }
        while self.at_kw("super") && *self.peek_at(1) == RsTokenKind::ColonColon {
            let sp = self.bump().span;
            self.bump();
            roots.push((PathRootKind::Super, sp));
        }
        roots
    }

    fn expect_ident(&mut self, ctx: &str) -> Option<(String, Span)> {
        let (s, span) = self.expect_ident_raw(ctx)?;
        if !self.check_vr_ident(&s, span) {
            return None;
        }
        Some((s, span))
    }

    fn skip_to_sync_item(&mut self) {
        self.pending_gt = None;
        while !matches!(
            self.peek(),
            RsTokenKind::Eof | RsTokenKind::Semicolon | RsTokenKind::RBrace
        ) {
            self.pos += 1;
        }
        if matches!(self.peek(), RsTokenKind::Semicolon | RsTokenKind::RBrace) {
            self.pos += 1;
        }
    }

    fn parse_module(&mut self) -> AstModule {
        let mut inner_docs = Vec::new();
        let mut inner_attrs = Vec::new();
        let mut items = Vec::new();

        loop {
            if let RsTokenKind::DocComment {
                is_inner: true,
                text,
            } = self.peek().clone()
            {
                self.bump();
                inner_docs.push(text);
                continue;
            }
            if *self.peek() == RsTokenKind::Hash
                && *self.peek_at(1) == RsTokenKind::Bang
                && *self.peek_at(2) == RsTokenKind::LBracket
            {
                if let Some(attr) = self.parse_attr(true) {
                    inner_attrs.push(attr);
                }
                continue;
            }
            break;
        }

        while !self.at_eof() {
            let before = self.pos;
            if let Some(item) = self.parse_item() {
                items.push(item);
            } else {
                self.skip_to_sync_item();
            }
            if self.pos == before && !self.at_eof() {
                self.bump();
            }
        }

        AstModule {
            inner_docs,
            inner_attrs,
            items,
            span: Span::new(0, self.source_len),
        }
    }

    fn parse_outer_docs_and_attrs(&mut self) -> (Vec<(String, Span)>, Vec<OpaqueAttr>) {
        let mut docs = Vec::new();
        let mut attrs = Vec::new();
        loop {
            if let RsTokenKind::DocComment {
                is_inner: false,
                text,
            } = self.peek().clone()
            {
                let span = self.bump().span;
                docs.push((text, span));
                continue;
            }
            if *self.peek() == RsTokenKind::Hash && *self.peek_at(1) == RsTokenKind::LBracket {
                if let Some(attr) = self.parse_attr(false) {
                    attrs.push(attr);
                }
                continue;
            }
            break;
        }
        (docs, attrs)
    }

    fn parse_attr(&mut self, is_inner: bool) -> Option<OpaqueAttr> {
        let start = self.expect_tok(&RsTokenKind::Hash, "#")?;
        if is_inner {
            self.expect_tok(&RsTokenKind::Bang, "!")?;
        }
        self.expect_tok(&RsTokenKind::LBracket, "[")?;
        let raw_tokens = match self.peek().clone() {
            RsTokenKind::OpaqueRust(raw) => {
                self.bump();
                raw
            }
            _ => {
                self.unsupported("expected attribute token tree", self.peek_span());
                return None;
            }
        };
        let end = self.expect_tok(&RsTokenKind::RBracket, "]")?;
        let full_span = start.merge(end);
        if let Some(reason) = vr_syntax::opaque_guard::validate_opaque_attr(&raw_tokens) {
            self.unsupported(reason, full_span);
            return None;
        }
        Some(OpaqueAttr {
            is_inner,
            raw_tokens,
            span: full_span,
        })
    }

    fn parse_visibility(&mut self) -> Visibility {
        let Some(pub_start) = self.eat_kw("pub") else {
            return Visibility::Private;
        };
        if self.eat(&RsTokenKind::LParen).is_some() {
            if self.eat_kw("crate").is_some() && self.eat(&RsTokenKind::RParen).is_some() {
                return Visibility::PublicCrate;
            }
            if self.eat_kw("super").is_some() && self.eat(&RsTokenKind::RParen).is_some() {
                return Visibility::PublicSuper;
            }
            if self.eat_kw("in").is_some() {
                if self.at_kw("crate") && *self.peek_at(1) == RsTokenKind::RParen {
                    self.bump();
                    let _ = self.eat(&RsTokenKind::RParen);
                    return Visibility::PublicCrate;
                }
                if self.at_kw("super") && *self.peek_at(1) == RsTokenKind::RParen {
                    self.bump();
                    let _ = self.eat(&RsTokenKind::RParen);
                    return Visibility::PublicSuper;
                }
                if (self.at_kw("crate") || self.at_kw("super"))
                    && *self.peek_at(1) == RsTokenKind::ColonColon
                {
                    let roots = self.parse_rs_path_roots();
                    let mut segments = Vec::new();
                    let mut ok = true;
                    if let Some((first, first_sp)) = self.expect_ident("visibility path") {
                        segments.push((first, first_sp));
                        while self.eat(&RsTokenKind::ColonColon).is_some() {
                            if let Some((seg, seg_sp)) =
                                self.expect_ident("visibility path segment")
                            {
                                segments.push((seg, seg_sp));
                            } else {
                                ok = false;
                                break;
                            }
                        }
                    } else {
                        ok = false;
                    }
                    if ok && let Some(rp) = self.eat(&RsTokenKind::RParen) {
                        return Visibility::PublicIn {
                            roots,
                            segments,
                            span: pub_start.merge(rp),
                        };
                    }
                }
            }
            self.unsupported(
                "only `pub`, `pub(crate)`, `pub(super)`, and `pub(in crate::.../super::...)` visibility are supported",
                self.peek_span(),
            );
            while !matches!(self.peek(), RsTokenKind::RParen | RsTokenKind::Eof) {
                self.pos += 1;
            }
            let _ = self.eat(&RsTokenKind::RParen);
            return Visibility::Public;
        }
        Visibility::Public
    }

    fn is_macro_start(&self) -> bool {
        let mut idx = self.pos;
        if !matches!(
            self.tokens.get(idx).map(|t| &t.kind),
            Some(RsTokenKind::Ident(_) | RsTokenKind::RawIdent(_))
        ) {
            return false;
        }
        idx += 1;
        while matches!(
            self.tokens.get(idx).map(|t| &t.kind),
            Some(RsTokenKind::ColonColon)
        ) {
            idx += 1;
            if !matches!(
                self.tokens.get(idx).map(|t| &t.kind),
                Some(RsTokenKind::Ident(_) | RsTokenKind::RawIdent(_))
            ) {
                return false;
            }
            idx += 1;
        }
        matches!(
            self.tokens.get(idx).map(|t| &t.kind),
            Some(RsTokenKind::Bang)
        ) && matches!(
            self.tokens.get(idx + 1).map(|t| &t.kind),
            Some(RsTokenKind::LParen | RsTokenKind::LBracket | RsTokenKind::LBrace)
        )
    }

    fn parse_opaque_macro(&mut self) -> Option<OpaqueMacro> {
        let start = self.peek_span();
        let (first, _) = self.expect_ident("macro path")?;
        let mut path = vec![first];
        while self.eat(&RsTokenKind::ColonColon).is_some() {
            let (seg, _) = self.expect_ident("macro path segment")?;
            path.push(seg);
        }
        self.expect_tok(&RsTokenKind::Bang, "!")?;
        let (delim, close_tok, close_lbl) = match self.peek() {
            RsTokenKind::LParen => {
                self.bump();
                (MacroDelim::Paren, RsTokenKind::RParen, ")")
            }
            RsTokenKind::LBracket => {
                self.bump();
                (MacroDelim::Bracket, RsTokenKind::RBracket, "]")
            }
            RsTokenKind::LBrace => {
                self.bump();
                (MacroDelim::Brace, RsTokenKind::RBrace, "}")
            }
            _ => {
                self.unsupported("expected macro delimiter", self.peek_span());
                return None;
            }
        };
        let raw_tokens = match self.peek().clone() {
            RsTokenKind::OpaqueRust(raw) => {
                self.bump();
                raw
            }
            _ => {
                self.unsupported("expected opaque macro body", self.peek_span());
                return None;
            }
        };
        let end = self.expect_tok(&close_tok, close_lbl)?;
        let full_span = start.merge(end);
        if let Some(reason) = vr_syntax::opaque_guard::validate_opaque_macro(&path, &raw_tokens) {
            self.unsupported(reason, full_span);
            return None;
        }
        Some(OpaqueMacro {
            path,
            delim,
            raw_tokens,
            span: full_span,
        })
    }

    fn parse_item(&mut self) -> Option<Item> {
        let (docs_spanned, attrs) = self.parse_outer_docs_and_attrs();
        if self.at_eof() {
            return None;
        }
        let docs: Vec<String> = docs_spanned.into_iter().map(|(t, _)| t).collect();

        if docs.is_empty() && attrs.is_empty() && self.is_macro_start() {
            let mac = self.parse_opaque_macro()?;
            if matches!(mac.delim, MacroDelim::Paren | MacroDelim::Bracket) {
                let _ = self.eat(&RsTokenKind::Semicolon);
            }
            return Some(Item::OpaqueMacro(mac));
        }

        let start = self.peek_span();
        let visibility = self.parse_visibility();

        // Reject unsupported top-level Rust keywords with exact spans.
        for &(kw, desc) in &[
            ("unsafe", "unsafe items are not supported"),
            ("extern", "extern items are not supported"),
        ] {
            if self.at_kw(kw) {
                let sp = self.bump().span;
                self.unsupported(desc, sp);
                return None;
            }
        }

        if self.at_kw("type") {
            return self
                .parse_type_alias(docs, attrs, visibility, start)
                .map(Item::TypeAlias);
        }
        if self.at_kw("use") {
            return self
                .parse_use(docs, attrs, visibility, start)
                .map(Item::Use);
        }
        if self.at_kw("mod") {
            return self
                .parse_module_decl(docs, attrs, visibility, start)
                .map(Item::Module);
        }
        if self.at_kw("const") {
            let const_span = self.peek_span();
            if self.at_kw_at(1, "fn") {
                self.bump();
                return self.parse_fn_or_sub(docs, attrs, visibility, true, false, start);
            }
            if self.at_kw_at(1, "async") || self.at_kw_at(1, "unsafe") || self.at_kw_at(1, "extern")
            {
                self.unsupported(
                    "const async/unsafe/extern functions are not supported",
                    const_span,
                );
                return None;
            }
            return self
                .parse_const(docs, attrs, visibility, start)
                .map(Item::Const);
        }
        if self.at_kw("static") {
            return self
                .parse_static(docs, attrs, visibility, start)
                .map(Item::Static);
        }
        if self.at_kw("async") {
            self.bump();
            if self.at_kw("fn") {
                return self.parse_fn_or_sub(docs, attrs, visibility, false, true, start);
            }
            self.unsupported("expected `fn` after `async`", self.peek_span());
            return None;
        }
        if self.at_kw("fn") {
            return self.parse_fn_or_sub(docs, attrs, visibility, false, false, start);
        }
        if self.at_kw("struct") {
            return self
                .parse_struct(docs, attrs, visibility, start)
                .map(Item::Struct);
        }
        if self.at_kw("enum") {
            return self
                .parse_enum(docs, attrs, visibility, start)
                .map(Item::Enum);
        }
        if self.at_kw("trait") {
            return self
                .parse_trait(docs, attrs, visibility, start)
                .map(Item::Trait);
        }
        if self.at_kw("impl") {
            return self.parse_impl(docs, attrs).map(Item::Impl);
        }

        self.unsupported("unsupported top-level Rust item", self.peek_span());
        None
    }

    fn parse_use(
        &mut self,
        docs: Vec<String>,
        attrs: Vec<OpaqueAttr>,
        visibility: Visibility,
        start: Span,
    ) -> Option<UseDecl> {
        self.eat_kw("use")?;
        let tree = self.parse_use_tree(false, false)?;
        let end = self.expect_tok(&RsTokenKind::Semicolon, ";")?;
        if let Some(asm_span) = vr_syntax::opaque_guard::validate_use_tree_no_asm(&tree) {
            self.unsupported(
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
            span: start.merge(end),
        })
    }

    fn parse_type_alias(
        &mut self,
        docs: Vec<String>,
        attrs: Vec<OpaqueAttr>,
        visibility: Visibility,
        start: Span,
    ) -> Option<TypeAliasDecl> {
        self.eat_kw("type")?;
        let (name, name_span) = self.expect_ident("type alias name")?;
        let (generics, inline_preds) = self.parse_generics_with_bounds()?;
        let explicit_wc = self.parse_where_clause();
        let where_clause = merge_where_clauses(inline_preds, explicit_wc);
        self.expect_tok(&RsTokenKind::Eq, "=")?;
        let ty = self.parse_type()?;
        let end = self.expect_tok(&RsTokenKind::Semicolon, ";")?;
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

    fn parse_module_decl(
        &mut self,
        docs: Vec<String>,
        attrs: Vec<OpaqueAttr>,
        visibility: Visibility,
        start: Span,
    ) -> Option<ModuleDecl> {
        let module_kw_span = self.eat_kw("mod")?;
        let (name, name_span) = self.expect_ident("module name")?;
        if self.eat(&RsTokenKind::LBrace).is_some() {
            if !self.enter_depth(module_kw_span) {
                return None;
            }
            let mut items = Vec::new();
            let mut ok = true;
            while !matches!(self.peek(), RsTokenKind::RBrace | RsTokenKind::Eof) {
                let before = self.pos;
                if let Some(item) = self.parse_item() {
                    items.push(item);
                } else {
                    ok = false;
                    break;
                }
                if self.pos == before {
                    break;
                }
            }
            self.exit_depth();
            if !ok {
                return None;
            }
            let end = self.expect_tok(&RsTokenKind::RBrace, "}")?;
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
        let semi = self.expect_tok(&RsTokenKind::Semicolon, ";")?;
        Some(ModuleDecl {
            docs,
            attrs,
            visibility,
            module_kw_span,
            name,
            name_span,
            items: None,
            span: start.merge(semi),
        })
    }

    fn parse_const(
        &mut self,
        docs: Vec<String>,
        attrs: Vec<OpaqueAttr>,
        visibility: Visibility,
        start: Span,
    ) -> Option<ConstDecl> {
        let const_span = self.eat_kw("const")?;
        if self.at_kw("fn") || self.at_kw("unsafe") || self.at_kw("async") || self.at_kw("extern") {
            self.unsupported("const functions are not supported", const_span);
            return None;
        }
        let (name, name_span) = self.expect_ident("const name")?;
        self.expect_tok(&RsTokenKind::Colon, ":")?;
        let ty = self.parse_type()?;
        self.expect_tok(&RsTokenKind::Eq, "=")?;
        let value = self.parse_expr(true)?;
        let end = self.expect_tok(&RsTokenKind::Semicolon, ";")?;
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
        self.eat_kw("static")?;
        if let Some(mut_span) = self.eat_kw("mut") {
            self.unsupported("mutable statics (`static mut`) are not supported", mut_span);
            return None;
        }
        let (name, name_span) = self.expect_ident("static name")?;
        self.expect_tok(&RsTokenKind::Colon, ":")?;
        let ty = self.parse_type()?;
        self.expect_tok(&RsTokenKind::Eq, "=")?;
        let value = self.parse_expr(true)?;
        let end = self.expect_tok(&RsTokenKind::Semicolon, ";")?;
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

    fn parse_use_tree(&mut self, in_group: bool, in_prefixed_group: bool) -> Option<UseTree> {
        if !self.enter_depth(self.peek_span()) {
            return None;
        }
        let res = self.parse_use_tree_inner(in_group, in_prefixed_group);
        self.exit_depth();
        res
    }

    fn parse_use_tree_inner(&mut self, in_group: bool, in_prefixed_group: bool) -> Option<UseTree> {
        let start = self.peek_span();
        if *self.peek() == RsTokenKind::Star {
            let sp = self.bump().span;
            if !in_group || !in_prefixed_group {
                self.unsupported("top-level or unprefixed bare `use *` is not supported", sp);
                return None;
            }
            return Some(UseTree::Glob {
                prefix: UsePath {
                    roots: Vec::new(),
                    segments: Vec::new(),
                    span: sp,
                },
                span: sp,
            });
        }
        if *self.peek() == RsTokenKind::LBrace {
            let (items, group_span) = self.parse_use_group(in_prefixed_group)?;
            return Some(UseTree::Group {
                prefix: None,
                items,
                span: group_span,
            });
        }
        if self.at_kw("self") && *self.peek_at(1) != RsTokenKind::ColonColon {
            let sp = self.bump().span;
            if !in_group {
                self.unsupported("bare `use self;` is not supported", sp);
                return None;
            }
            let alias = if self.eat_kw("as").is_some() {
                if *self.peek() == RsTokenKind::Underscore {
                    let asp = self.bump().span;
                    self.unsupported("anonymous `use ... as _` alias is not supported", asp);
                    return None;
                }
                let (a, asp) = self.expect_ident("use alias")?;
                Some((a, asp))
            } else {
                None
            };
            let end = alias.as_ref().map_or(sp, |(_, asp)| *asp);
            return Some(UseTree::SelfRef {
                alias,
                span: sp.merge(end),
            });
        }

        if in_group && self.at_path_root() {
            let sp = self.bump().span;
            self.unsupported(
                "path roots (`crate::`, `super::`, `self::`) are not supported inside grouped `use` trees",
                sp,
            );
            return None;
        }

        let roots = self.parse_rs_path_roots();
        let roots_end = self.prev_span();
        if !roots.is_empty() {
            if *self.peek() == RsTokenKind::Star {
                let star_sp = self.bump().span;
                return Some(UseTree::Glob {
                    prefix: UsePath {
                        roots,
                        segments: Vec::new(),
                        span: start.merge(roots_end),
                    },
                    span: start.merge(star_sp),
                });
            }
            if *self.peek() == RsTokenKind::LBrace {
                let (items, group_span) = self.parse_use_group(true)?;
                return Some(UseTree::Group {
                    prefix: Some(UsePath {
                        roots,
                        segments: Vec::new(),
                        span: start.merge(roots_end),
                    }),
                    items,
                    span: start.merge(group_span),
                });
            }
        }

        let (first, mut path_end) = self.expect_ident("use path")?;
        let mut segments = vec![(first, path_end)];
        while self.eat(&RsTokenKind::ColonColon).is_some() {
            if *self.peek() == RsTokenKind::Star {
                let star_sp = self.bump().span;
                let prefix = UsePath {
                    roots,
                    segments,
                    span: start.merge(path_end),
                };
                return Some(UseTree::Glob {
                    prefix,
                    span: start.merge(star_sp),
                });
            }
            if *self.peek() == RsTokenKind::LBrace {
                let (items, group_span) = self.parse_use_group(true)?;
                let prefix = UsePath {
                    roots,
                    segments,
                    span: start.merge(path_end),
                };
                return Some(UseTree::Group {
                    prefix: Some(prefix),
                    items,
                    span: start.merge(group_span),
                });
            }
            let (seg, seg_sp) = self.expect_ident("use segment")?;
            segments.push((seg, seg_sp));
            path_end = seg_sp;
        }

        let path = UsePath {
            roots,
            segments,
            span: start.merge(path_end),
        };
        if self.eat_kw("as").is_some() {
            if *self.peek() == RsTokenKind::Underscore {
                let sp = self.bump().span;
                self.unsupported("anonymous `use ... as _` alias is not supported", sp);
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

    fn parse_use_group(&mut self, in_prefixed_group: bool) -> Option<(Vec<UseTree>, Span)> {
        let lbrace = self.expect_tok(&RsTokenKind::LBrace, "{")?;
        let mut items = Vec::new();
        while !matches!(self.peek(), RsTokenKind::RBrace | RsTokenKind::Eof) {
            let before = self.pos;
            items.push(self.parse_use_tree(true, in_prefixed_group)?);
            if self.eat(&RsTokenKind::Comma).is_none() || self.pos == before {
                break;
            }
        }
        let rbrace = self.expect_tok(&RsTokenKind::RBrace, "}")?;
        if items.is_empty() {
            self.unsupported(
                "empty `use { ... }` group is not supported",
                lbrace.merge(rbrace),
            );
            return None;
        }
        Some((items, lbrace.merge(rbrace)))
    }

    fn parse_generics_with_bounds(
        &mut self,
    ) -> Option<(Option<GenericParams>, Vec<WherePredicate>)> {
        let Some(start) = self.eat(&RsTokenKind::Lt) else {
            return Some((None, Vec::new()));
        };
        let mut params = Vec::new();
        let mut inline_preds = Vec::new();
        while !self.at_type_gt() && !self.at_eof() {
            let before = self.pos;
            if self.at_kw("const") {
                let sp = self.bump().span;
                self.unsupported("const generics are not supported", sp);
                return None;
            }
            match self.peek().clone() {
                RsTokenKind::Lifetime(lt) => {
                    let sp = self.bump().span;
                    if lt == "static" {
                        self.unsupported(
                            "reserved lifetime `'static` cannot be declared as a generic lifetime parameter",
                            sp,
                        );
                        return None;
                    }
                    if !self.check_lifetime(&lt, sp) {
                        return None;
                    }
                    if self.eat(&RsTokenKind::Colon).is_some() {
                        loop {
                            if let RsTokenKind::Lifetime(shorter) = self.peek().clone() {
                                let ssp = self.bump().span;
                                if !self.check_lifetime(&shorter, ssp) {
                                    return None;
                                }
                                inline_preds.push(WherePredicate::LifetimeOutlives {
                                    longer: lt.clone(),
                                    shorter,
                                    span: sp.merge(ssp),
                                });
                            } else {
                                self.unsupported(
                                    "expected lifetime in inline lifetime bound",
                                    self.peek_span(),
                                );
                                return None;
                            }
                            if self.eat(&RsTokenKind::Plus).is_none() {
                                break;
                            }
                        }
                    }
                    params.push(GenericParam::Lifetime { name: lt, span: sp });
                }
                RsTokenKind::Ident(_) | RsTokenKind::RawIdent(_) => {
                    let (name, sp) = self.expect_ident("generic parameter")?;
                    if self.eat(&RsTokenKind::Colon).is_some() {
                        let mut bounds = Vec::new();
                        let mut end = sp;
                        loop {
                            if self.at_kw("for") && *self.peek_at(1) == RsTokenKind::Lt {
                                let fsp = self.bump().span;
                                self.unsupported(
                                    "higher-ranked trait bounds (`for<...>`) are not supported",
                                    fsp,
                                );
                                return None;
                            }
                            if *self.peek() == RsTokenKind::Question {
                                let qsp = self.bump().span;
                                self.unsupported(
                                    "relaxed trait bounds (`?Trait`) are not supported",
                                    qsp,
                                );
                                return None;
                            }
                            if let RsTokenKind::Lifetime(lt) = self.peek().clone() {
                                let lsp = self.bump().span;
                                if !self.check_lifetime(&lt, lsp) {
                                    return None;
                                }
                                inline_preds.push(WherePredicate::TypeOutlives {
                                    target: name.clone(),
                                    lifetime: lt,
                                    span: sp.merge(lsp),
                                });
                            } else {
                                let b = self.parse_type()?;
                                end = self.prev_span();
                                bounds.push(b);
                            }
                            if self.eat(&RsTokenKind::Plus).is_none() {
                                break;
                            }
                        }
                        if !bounds.is_empty() {
                            inline_preds.push(WherePredicate::Implements {
                                target: name.clone(),
                                bounds,
                                span: sp.merge(end),
                            });
                        }
                    }
                    params.push(GenericParam::Type { name, span: sp });
                }
                _ => {
                    self.unsupported("unsupported generic parameter", self.peek_span());
                    return None;
                }
            }
            if self.eat(&RsTokenKind::Comma).is_none() {
                break;
            }
            if self.pos == before {
                break;
            }
        }
        let end = self.eat_type_gt()?;
        Some((
            Some(GenericParams {
                params,
                span: start.merge(end),
            }),
            inline_preds,
        ))
    }

    fn parse_where_clause(&mut self) -> Option<WhereClause> {
        let start = self.eat_kw("where")?;
        let mut predicates = Vec::new();
        let mut end = start;

        while !matches!(
            self.peek(),
            RsTokenKind::LBrace | RsTokenKind::Semicolon | RsTokenKind::Eq | RsTokenKind::Eof
        ) {
            let before = self.pos;
            if self.at_kw("for") && *self.peek_at(1) == RsTokenKind::Lt {
                let sp = self.bump().span;
                self.unsupported(
                    "higher-ranked trait bounds (`for<...>`) are not supported",
                    sp,
                );
                return None;
            }
            if let RsTokenKind::Lifetime(longer) = self.peek().clone() {
                let lspan = self.bump().span;
                if !self.check_lifetime(&longer, lspan) {
                    return None;
                }
                self.expect_tok(&RsTokenKind::Colon, ":")?;
                if let RsTokenKind::Lifetime(shorter) = self.peek().clone() {
                    let sspan = self.bump().span;
                    if !self.check_lifetime(&shorter, sspan) {
                        return None;
                    }
                    end = sspan;
                    predicates.push(WherePredicate::LifetimeOutlives {
                        longer,
                        shorter,
                        span: lspan.merge(sspan),
                    });
                } else {
                    self.unsupported("expected lifetime in where clause", self.peek_span());
                    return None;
                }
            } else if let Some((target, tspan)) = self.expect_ident("where target") {
                self.expect_tok(&RsTokenKind::Colon, ":")?;
                if let RsTokenKind::Lifetime(lt) = self.peek().clone() {
                    let lspan = self.bump().span;
                    if !self.check_lifetime(&lt, lspan) {
                        return None;
                    }
                    end = lspan;
                    predicates.push(WherePredicate::TypeOutlives {
                        target,
                        lifetime: lt,
                        span: tspan.merge(lspan),
                    });
                } else {
                    let mut bounds = Vec::new();
                    let first = self.parse_type()?;
                    end = self.prev_span();
                    bounds.push(first);
                    while self.eat(&RsTokenKind::Plus).is_some() {
                        if let RsTokenKind::Lifetime(lt) = self.peek().clone() {
                            let lspan = self.bump().span;
                            if !self.check_lifetime(&lt, lspan) {
                                return None;
                            }
                            end = lspan;
                            predicates.push(WherePredicate::TypeOutlives {
                                target: target.clone(),
                                lifetime: lt,
                                span: tspan.merge(lspan),
                            });
                        } else {
                            let b = self.parse_type()?;
                            end = self.prev_span();
                            bounds.push(b);
                        }
                    }
                    predicates.push(WherePredicate::Implements {
                        target,
                        bounds,
                        span: tspan.merge(end),
                    });
                }
            } else {
                break;
            }

            if self.eat(&RsTokenKind::Comma).is_none() {
                break;
            }
            if self.pos == before {
                break;
            }
        }

        Some(WhereClause {
            predicates,
            span: start.merge(end),
        })
    }

    fn parse_params(&mut self) -> Option<Vec<Param>> {
        self.expect_tok(&RsTokenKind::LParen, "(")?;
        let mut params = Vec::new();
        while !matches!(self.peek(), RsTokenKind::RParen | RsTokenKind::Eof) {
            let before = self.pos;
            let start = self.peek_span();
            if self.at_kw("self") {
                self.bump();
                params.push(Param::SelfParam {
                    kind: SelfKind::Owned,
                    span: start,
                });
            } else if self.at_kw("mut") && self.at_kw_at(1, "self") {
                self.bump();
                let end = self.bump().span;
                params.push(Param::SelfParam {
                    kind: SelfKind::OwnedMut,
                    span: start.merge(end),
                });
            } else if *self.peek() == RsTokenKind::Amp && self.at_kw_at(1, "self") {
                self.bump();
                let end = self.bump().span;
                params.push(Param::SelfParam {
                    kind: SelfKind::Borrow,
                    span: start.merge(end),
                });
            } else if *self.peek() == RsTokenKind::Amp
                && self.at_kw_at(1, "mut")
                && self.at_kw_at(2, "self")
            {
                self.bump();
                self.bump();
                let end = self.bump().span;
                params.push(Param::SelfParam {
                    kind: SelfKind::BorrowMut,
                    span: start.merge(end),
                });
            } else {
                let pattern = self.parse_pattern()?;
                self.expect_tok(&RsTokenKind::Colon, ":")?;
                let ty = self.parse_param_or_return_type()?;
                let end = self.prev_span();
                params.push(Param::Typed {
                    pattern,
                    ty,
                    span: start.merge(end),
                });
            }
            if self.eat(&RsTokenKind::Comma).is_none() {
                break;
            }
            if self.pos == before {
                break;
            }
        }
        self.expect_tok(&RsTokenKind::RParen, ")")?;
        Some(params)
    }

    fn parse_fn_or_sub(
        &mut self,
        docs: Vec<String>,
        attrs: Vec<OpaqueAttr>,
        visibility: Visibility,
        is_const: bool,
        is_async: bool,
        start: Span,
    ) -> Option<Item> {
        self.eat_kw("fn")?;
        let (name, name_span) = self.expect_ident("function name")?;
        let (generics, inline_preds) = self.parse_generics_with_bounds()?;
        let params = self.parse_params()?;
        let ret = if let Some(arrow_span) = self.eat(&RsTokenKind::Arrow) {
            Some((arrow_span, self.parse_param_or_return_type()?))
        } else {
            None
        };
        let explicit_wc = self.parse_where_clause();
        let where_clause = merge_where_clauses(inline_preds, explicit_wc);
        let ret_mode = return_mode_for_type(ret.as_ref().map(|(_, ty)| ty));
        let tail_mode = if ret.is_some() {
            BlockTailMode::ReturnValue
        } else {
            BlockTailMode::UnitExpr
        };
        let (body, end) = self.parse_body_with_modes(ret_mode, tail_mode)?;

        if let Some((returns_span, return_type)) = ret {
            Some(Item::Function(FunctionDecl {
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
            }))
        } else {
            Some(Item::Sub(SubDecl {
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
            }))
        }
    }

    fn parse_struct(
        &mut self,
        docs: Vec<String>,
        attrs: Vec<OpaqueAttr>,
        visibility: Visibility,
        start: Span,
    ) -> Option<StructDecl> {
        self.eat_kw("struct")?;
        let (name, _) = self.expect_ident("struct name")?;
        let (generics, inline_preds) = self.parse_generics_with_bounds()?;
        let explicit_wc = self.parse_where_clause();
        let where_clause = merge_where_clauses(inline_preds, explicit_wc);
        if matches!(self.peek(), RsTokenKind::LParen | RsTokenKind::Semicolon) {
            self.unsupported("tuple and unit structs are not supported", self.peek_span());
            return None;
        }
        self.expect_tok(&RsTokenKind::LBrace, "{")?;
        let mut fields = Vec::new();
        while !matches!(self.peek(), RsTokenKind::RBrace | RsTokenKind::Eof) {
            let before = self.pos;
            let (f_docs, f_attrs) = self.parse_outer_docs_and_attrs();
            if matches!(self.peek(), RsTokenKind::RBrace | RsTokenKind::Eof) {
                break;
            }
            let f_start = self.peek_span();
            let f_vis = self.parse_visibility();
            let (f_name, _) = self.expect_ident("struct field")?;
            self.expect_tok(&RsTokenKind::Colon, ":")?;
            let ty = self.parse_type()?;
            let f_end = self.prev_span();
            fields.push(StructField {
                docs: f_docs,
                attrs: f_attrs,
                visibility: f_vis,
                name: f_name,
                ty,
                span: f_start.merge(f_end),
            });
            if self.eat(&RsTokenKind::Comma).is_none() {
                break;
            }
            if self.pos == before {
                break;
            }
        }
        let end = self.expect_tok(&RsTokenKind::RBrace, "}")?;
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
        self.eat_kw("enum")?;
        let (name, _) = self.expect_ident("enum name")?;
        let (generics, inline_preds) = self.parse_generics_with_bounds()?;
        let explicit_wc = self.parse_where_clause();
        let where_clause = merge_where_clauses(inline_preds, explicit_wc);
        self.expect_tok(&RsTokenKind::LBrace, "{")?;
        let mut variants = Vec::new();
        while !matches!(self.peek(), RsTokenKind::RBrace | RsTokenKind::Eof) {
            let before = self.pos;
            let (v_docs, v_attrs) = self.parse_outer_docs_and_attrs();
            if matches!(self.peek(), RsTokenKind::RBrace | RsTokenKind::Eof) {
                break;
            }
            let (v_name, v_span) = self.expect_ident("enum variant")?;
            let mut v_end = v_span;
            let payload = if self.eat(&RsTokenKind::LParen).is_some() {
                let mut tys = Vec::new();
                while !matches!(self.peek(), RsTokenKind::RParen | RsTokenKind::Eof) {
                    let inner_before = self.pos;
                    tys.push(self.parse_type()?);
                    if self.eat(&RsTokenKind::Comma).is_none() || self.pos == inner_before {
                        break;
                    }
                }
                v_end = self.expect_tok(&RsTokenKind::RParen, ")")?;
                VariantPayload::Tuple(tys)
            } else if self.eat(&RsTokenKind::LBrace).is_some() {
                let mut sfields = Vec::new();
                while !matches!(self.peek(), RsTokenKind::RBrace | RsTokenKind::Eof) {
                    let inner_before = self.pos;
                    let (fn_name, fn_span) = self.expect_ident("variant field")?;
                    self.expect_tok(&RsTokenKind::Colon, ":")?;
                    let ty = self.parse_type()?;
                    let fe = self.prev_span();
                    sfields.push(StructField {
                        docs: Vec::new(),
                        attrs: Vec::new(),
                        visibility: Visibility::Private,
                        name: fn_name,
                        ty,
                        span: fn_span.merge(fe),
                    });
                    if self.eat(&RsTokenKind::Comma).is_none() || self.pos == inner_before {
                        break;
                    }
                }
                v_end = self.expect_tok(&RsTokenKind::RBrace, "}")?;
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
            if self.eat(&RsTokenKind::Comma).is_none() || self.pos == before {
                break;
            }
        }
        let end = self.expect_tok(&RsTokenKind::RBrace, "}")?;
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

    fn parse_trait(
        &mut self,
        docs: Vec<String>,
        mut attrs: Vec<OpaqueAttr>,
        visibility: Visibility,
        start: Span,
    ) -> Option<TraitDecl> {
        self.eat_kw("trait")?;
        let (name, _) = self.expect_ident("trait name")?;
        let (generics, inline_preds) = self.parse_generics_with_bounds()?;
        let explicit_wc = self.parse_where_clause();
        let where_clause = merge_where_clauses(inline_preds, explicit_wc);
        self.expect_tok(&RsTokenKind::LBrace, "{")?;
        let mut items = Vec::new();

        while !matches!(self.peek(), RsTokenKind::RBrace | RsTokenKind::Eof) {
            let before = self.pos;
            let (item_docs_spanned, item_attrs) = self.parse_outer_docs_and_attrs();
            if matches!(self.peek(), RsTokenKind::RBrace | RsTokenKind::Eof) {
                break;
            }
            if let Some(t_span) = self.eat_kw("type") {
                let (assoc_name, _) = self.expect_ident("associated type")?;
                let semi = self.expect_tok(&RsTokenKind::Semicolon, ";")?;
                items.push(TraitItem::AssocType {
                    docs: item_docs_spanned,
                    attrs: item_attrs,
                    name: assoc_name,
                    span: t_span.merge(semi),
                });
                continue;
            }
            let item_docs: Vec<String> = item_docs_spanned.into_iter().map(|(t, _)| t).collect();
            let item_start = self.peek_span();
            let is_async = self.eat_kw("async").is_some();
            if self.eat_kw("fn").is_some() {
                let (fn_name, name_span) = self.expect_ident("trait method")?;
                let (fn_generics, fn_inline_preds) = self.parse_generics_with_bounds()?;
                let params = self.parse_params()?;
                let ret = if let Some(arrow_span) = self.eat(&RsTokenKind::Arrow) {
                    Some((arrow_span, self.parse_param_or_return_type()?))
                } else {
                    None
                };
                let fn_wc = merge_where_clauses(fn_inline_preds, self.parse_where_clause());
                if let Some(semi) = self.eat(&RsTokenKind::Semicolon) {
                    if let Some((returns_span, return_type)) = ret {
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
                            span: item_start.merge(semi),
                        }));
                    } else {
                        items.push(TraitItem::SubSig(SubSig {
                            docs: item_docs,
                            attrs: item_attrs,
                            is_async,
                            name: fn_name,
                            name_span,
                            generics: fn_generics,
                            params,
                            where_clause: fn_wc,
                            span: item_start.merge(semi),
                        }));
                    }
                } else {
                    let ret_mode = return_mode_for_type(ret.as_ref().map(|(_, ty)| ty));
                    let tail_mode = if ret.is_some() {
                        BlockTailMode::ReturnValue
                    } else {
                        BlockTailMode::UnitExpr
                    };
                    let (body, end) = self.parse_body_with_modes(ret_mode, tail_mode)?;
                    if let Some((returns_span, return_type)) = ret {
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
                            span: item_start.merge(end),
                        }));
                    } else {
                        items.push(TraitItem::Sub(SubDecl {
                            docs: item_docs,
                            attrs: item_attrs,
                            visibility: Visibility::Private,
                            is_const: false,
                            is_async,
                            name: fn_name,
                            name_span,
                            generics: fn_generics,
                            params,
                            where_clause: fn_wc,
                            body,
                            span: item_start.merge(end),
                        }));
                    }
                }
            } else {
                self.unsupported("unsupported trait item", self.peek_span());
                return None;
            }
            if self.pos == before {
                break;
            }
        }
        let end = self.expect_tok(&RsTokenKind::RBrace, "}")?;

        // Strip ONLY the first leading synthetic `#[allow(async_fn_in_trait)]` on async traits.
        let has_async_fn = items.iter().any(|item| match item {
            TraitItem::FunctionSig(f) => f.is_async,
            TraitItem::SubSig(s) => s.is_async,
            TraitItem::Function(f) => f.is_async,
            TraitItem::Sub(s) => s.is_async,
            TraitItem::AssocType { .. } => false,
        });
        if has_async_fn
            && attrs.first().is_some_and(|a| {
                !a.is_inner
                    && a.raw_tokens
                        .chars()
                        .filter(|c| !c.is_whitespace())
                        .collect::<String>()
                        == "allow(async_fn_in_trait)"
            })
        {
            attrs.remove(0);
        }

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
        let start = self.eat_kw("impl")?;
        let (generics, inline_preds) = self.parse_generics_with_bounds()?;
        let first_type = self.parse_type()?;
        let (trait_type, self_type) = if self.eat_kw("for").is_some() {
            let target = self.parse_type()?;
            (Some(first_type), target)
        } else {
            (None, first_type)
        };
        let where_clause = merge_where_clauses(inline_preds, self.parse_where_clause());
        self.expect_tok(&RsTokenKind::LBrace, "{")?;
        let mut items = Vec::new();

        while !matches!(self.peek(), RsTokenKind::RBrace | RsTokenKind::Eof) {
            let before = self.pos;
            let (item_docs_spanned, item_attrs) = self.parse_outer_docs_and_attrs();
            if matches!(self.peek(), RsTokenKind::RBrace | RsTokenKind::Eof) {
                break;
            }
            let item_start = self.peek_span();
            let visibility = self.parse_visibility();
            if let Some(t_span) = self.eat_kw("type") {
                let (assoc_name, _) = self.expect_ident("associated type")?;
                self.expect_tok(&RsTokenKind::Eq, "=")?;
                let ty = self.parse_type()?;
                let semi = self.expect_tok(&RsTokenKind::Semicolon, ";")?;
                items.push(ImplItem::AssocType {
                    docs: item_docs_spanned,
                    attrs: item_attrs,
                    name: assoc_name,
                    ty,
                    span: t_span.merge(semi),
                });
                continue;
            }
            let item_docs: Vec<String> = item_docs_spanned.into_iter().map(|(t, _)| t).collect();
            let is_const = self.eat_kw("const").is_some();
            let is_async = self.eat_kw("async").is_some();
            if is_const && is_async {
                self.unsupported("const async functions are not supported", item_start);
                return None;
            }
            if self.at_kw("fn") {
                match self.parse_fn_or_sub(
                    item_docs, item_attrs, visibility, is_const, is_async, item_start,
                )? {
                    Item::Function(f) => items.push(ImplItem::Function(f)),
                    Item::Sub(s) => items.push(ImplItem::Sub(s)),
                    _ => {}
                }
            } else {
                self.unsupported("unsupported impl item", self.peek_span());
                return None;
            }
            if self.pos == before {
                break;
            }
        }
        let end = self.expect_tok(&RsTokenKind::RBrace, "}")?;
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

    fn parse_body_with_modes(
        &mut self,
        ret_mode: ReturnMode,
        tail_mode: BlockTailMode,
    ) -> Option<(Vec<Stmt>, Span)> {
        let saved = self.return_mode;
        self.return_mode = ret_mode;
        let res = self
            .parse_stmt_block_with_mode(tail_mode)
            .map(|(stmts, span, _)| (stmts, span));
        self.return_mode = saved;
        res
    }

    fn normalize_return(&mut self, value: Option<Expr>, start: Span, end: Span) -> Option<Stmt> {
        let span = start.merge(end);
        match (self.return_mode, value) {
            (ReturnMode::FunctionUnit, None) => Some(Stmt::Return {
                value: Some(Expr::Tuple {
                    elems: Vec::new(),
                    span,
                }),
                span,
            }),
            (ReturnMode::FunctionUnit | ReturnMode::FunctionValue, Some(v)) => Some(Stmt::Return {
                value: Some(v),
                span,
            }),
            (ReturnMode::FunctionValue, None) => {
                self.unsupported(
                    "bare `return;` in a non-unit function is not supported",
                    span,
                );
                None
            }
            (ReturnMode::Sub, None) | (ReturnMode::InferClosure, None) => {
                Some(Stmt::Return { value: None, span })
            }
            (ReturnMode::InferClosure, Some(v)) => Some(Stmt::Return {
                value: Some(v),
                span,
            }),
            (ReturnMode::Sub, Some(_)) => {
                self.unsupported(
                    "unit functions and untyped block closures cannot return a value; add explicit `-> Type`",
                    span,
                );
                None
            }
        }
    }

    fn parse_stmt_block(&mut self) -> Option<(Vec<Stmt>, Span)> {
        self.parse_stmt_block_with_mode(BlockTailMode::ForbidTail)
            .map(|(stmts, span, _)| (stmts, span))
    }

    fn parse_stmt_block_with_mode(
        &mut self,
        tail_mode: BlockTailMode,
    ) -> Option<(Vec<Stmt>, Span, bool)> {
        let start = self.expect_tok(&RsTokenKind::LBrace, "{")?;
        let mut stmts = Vec::new();
        let mut used_tail = false;
        while !matches!(self.peek(), RsTokenKind::RBrace | RsTokenKind::Eof) {
            let before = self.pos;
            if let RsTokenKind::DocComment { is_inner: true, .. } = self.peek() {
                self.bump();
                continue;
            }
            if matches!(
                self.peek(),
                RsTokenKind::DocComment {
                    is_inner: false,
                    ..
                }
            ) {
                let mut k = 0;
                while matches!(
                    self.peek_at(k),
                    RsTokenKind::DocComment {
                        is_inner: false,
                        ..
                    }
                ) {
                    k += 1;
                }
                if matches!(self.peek_at(k), RsTokenKind::RBrace | RsTokenKind::Eof) {
                    for _ in 0..k {
                        self.bump();
                    }
                    break;
                }
            }
            let (stmt, stmt_tail) = self.parse_stmt_with_mode(tail_mode)?;
            if stmt_tail {
                used_tail = true;
            }
            stmts.push(stmt);
            if self.pos == before {
                break;
            }
        }
        let end = self.expect_tok(&RsTokenKind::RBrace, "}")?;
        Some((stmts, start.merge(end), used_tail))
    }

    fn parse_stmt(&mut self) -> Option<Stmt> {
        self.parse_stmt_with_mode(BlockTailMode::ForbidTail)
            .map(|(stmt, _)| stmt)
    }

    fn parse_stmt_with_mode(&mut self, tail_mode: BlockTailMode) -> Option<(Stmt, bool)> {
        if !self.enter_depth(self.peek_span()) {
            return None;
        }
        let res = self.parse_stmt_inner(tail_mode);
        self.exit_depth();
        res
    }

    fn parse_stmt_inner(&mut self, tail_mode: BlockTailMode) -> Option<(Stmt, bool)> {
        let (local_docs, local_attrs) = if matches!(
            self.peek(),
            RsTokenKind::DocComment {
                is_inner: false,
                ..
            } | RsTokenKind::Hash
        ) {
            let (docs_spanned, attrs) = self.parse_outer_docs_and_attrs();
            (
                docs_spanned.into_iter().map(|(t, _)| t).collect::<Vec<_>>(),
                attrs,
            )
        } else {
            (Vec::new(), Vec::new())
        };
        if !local_attrs.is_empty()
            && !(self.at_kw("use") || self.at_kw("const") || self.at_kw("static"))
        {
            self.unsupported(
                "statement-level attributes are only supported on local `use`, `const`, and `static` items",
                self.peek_span(),
            );
            return None;
        }
        // Reject unsupported statement-level keywords immediately with exact spans.
        for &(kw, desc) in &[
            ("unsafe", "unsafe blocks are not supported"),
            ("extern", "extern items are not supported"),
            ("mod", "nested mod declarations are not supported"),
        ] {
            if self.at_kw(kw) {
                let sp = self.bump().span;
                self.unsupported(desc, sp);
                return None;
            }
        }
        if self.at_kw("use") {
            let sp = self.peek_span();
            return self
                .parse_use(local_docs, local_attrs, Visibility::Private, sp)
                .map(|u| (Stmt::Use(u), false));
        }
        if self.at_kw("const") {
            let sp = self.peek_span();
            return self
                .parse_const(local_docs, local_attrs, Visibility::Private, sp)
                .map(|c| (Stmt::Const(c), false));
        }
        if self.at_kw("static") {
            let sp = self.peek_span();
            return self
                .parse_static(local_docs, local_attrs, Visibility::Private, sp)
                .map(|s| (Stmt::Static(s), false));
        }
        if let RsTokenKind::Lifetime(lbl) = self.peek().clone()
            && *self.peek_at(1) == RsTokenKind::Colon
        {
            let lbl_span = self.bump().span;
            self.bump(); // `:`
            let label = Some((lbl, lbl_span));
            if self.at_kw("loop") {
                return self.parse_loop(label).map(|l| (Stmt::Loop(l), false));
            }
            if self.at_kw("while") {
                return self.parse_while(label).map(|w| (Stmt::While(w), false));
            }
            if self.at_kw("for") {
                return self.parse_for(label).map(|f| (Stmt::For(f), false));
            }
            if *self.peek() == RsTokenKind::LBrace {
                let block_expr = self.parse_block_expr(label)?;
                if matches!(
                    tail_mode,
                    BlockTailMode::ReturnValue | BlockTailMode::BranchReturnExpr
                ) && *self.peek() == RsTokenKind::RBrace
                    && block_expr_yields_value(&block_expr)
                {
                    let sp = block_expr.span;
                    return Some((
                        Stmt::Return {
                            value: Some(Expr::Block(block_expr)),
                            span: sp,
                        },
                        true,
                    ));
                }
                if block_expr.yield_expr.is_some() {
                    self.unsupported("expected `;` after expression in block", block_expr.span);
                    return None;
                }
                return Some((
                    Stmt::Block(BlockStmt {
                        label: block_expr.label,
                        body: block_expr.body,
                        span: block_expr.span,
                    }),
                    false,
                ));
            }
            self.unsupported("labeled construct is not supported", lbl_span);
            return None;
        }

        // Lexical borrow block `{ let ident = &[mut] expr; stmts... }` or unlabeled statement/tail block `{ stmts... }`.
        if *self.peek() == RsTokenKind::LBrace {
            let is_using_candidate = self.at_kw_at(1, "let")
                && !self.at_kw_at(2, "mut")
                && matches!(
                    self.peek_at(2),
                    RsTokenKind::Ident(_) | RsTokenKind::RawIdent(_)
                )
                && *self.peek_at(3) == RsTokenKind::Eq
                && matches!(self.peek_at(4), RsTokenKind::Amp | RsTokenKind::AmpAmp);
            if is_using_candidate {
                return self.parse_using_borrow_or_block().map(|stmt| (stmt, false));
            }
            let block_expr = self.parse_block_expr(None)?;
            if matches!(
                tail_mode,
                BlockTailMode::ReturnValue | BlockTailMode::BranchReturnExpr
            ) && *self.peek() == RsTokenKind::RBrace
                && block_expr_yields_value(&block_expr)
            {
                let sp = block_expr.span;
                return Some((
                    Stmt::Return {
                        value: Some(Expr::Block(block_expr)),
                        span: sp,
                    },
                    true,
                ));
            }
            if block_expr.yield_expr.is_some() {
                self.unsupported("expected `;` after expression in block", block_expr.span);
                return None;
            }
            return Some((
                Stmt::Block(BlockStmt {
                    label: None,
                    body: block_expr.body,
                    span: block_expr.span,
                }),
                false,
            ));
        }
        if self.at_kw("let") {
            return self.parse_let().map(|d| (Stmt::Dim(d), false));
        }
        if self.at_kw("return") {
            return self.parse_return().map(|s| (s, false));
        }
        if self.at_kw("break") {
            return self.parse_break().map(|s| (s, false));
        }
        if self.at_kw("continue") {
            return self.parse_continue().map(|s| (s, false));
        }
        if self.at_kw("loop") {
            return self.parse_loop(None).map(|l| (Stmt::Loop(l), false));
        }
        if self.at_kw("if") {
            let allow_tail = tail_mode == BlockTailMode::ReturnValue;
            let saved_pos = self.pos;
            let saved_diags = self.diagnostics.len();
            let (mut if_stmt, mut used_tail) = self.parse_if(allow_tail)?;
            if used_tail && *self.peek() != RsTokenKind::RBrace {
                self.pos = saved_pos;
                self.diagnostics.truncate(saved_diags);
                let (stmt, tail) = self.parse_if(false)?;
                if_stmt = stmt;
                used_tail = tail;
            }
            if used_tail {
                if if_stmt.else_body.is_none() {
                    self.unsupported(
                        "value-position tail `if` expression requires an `else` branch",
                        if_stmt.span,
                    );
                    return None;
                }
                if *self.peek() != RsTokenKind::RBrace {
                    self.unsupported(
                        "value-position `if` expressions are only supported in tail position",
                        if_stmt.span,
                    );
                    return None;
                }
            }
            return Some((Stmt::If(if_stmt), used_tail));
        }
        if self.at_kw("while") {
            return self.parse_while(None).map(|w| (Stmt::While(w), false));
        }
        if self.at_kw("for") {
            return self.parse_for(None).map(|f| (Stmt::For(f), false));
        }
        if self.at_kw("match") {
            let allow_tail = matches!(
                tail_mode,
                BlockTailMode::ReturnValue | BlockTailMode::BranchReturnExpr
            );
            let (mut m, used_compound_tail) = self.parse_match(allow_tail, false)?;
            let has_semi = self.eat(&RsTokenKind::Semicolon).is_some();
            if !has_semi && *self.peek() == RsTokenKind::RBrace && allow_tail {
                let mut normalized_any_tail = used_compound_tail;
                for arm in &mut m.arms {
                    let arm_span = arm.span;
                    if matches!(arm.body, CaseArmBody::Expr(_)) {
                        normalized_any_tail = true;
                        let prev = std::mem::replace(
                            &mut arm.body,
                            CaseArmBody::Block {
                                stmts: Vec::new(),
                                yield_expr: None,
                            },
                        );
                        if let CaseArmBody::Expr(expr) = prev {
                            arm.body = CaseArmBody::Block {
                                stmts: vec![Stmt::Return {
                                    value: Some(expr),
                                    span: arm_span,
                                }],
                                yield_expr: None,
                            };
                        }
                    }
                }
                return Some((Stmt::Match(m), normalized_any_tail));
            }
            if used_compound_tail {
                self.unsupported(
                    "compound block match arms with tail expressions are only supported in tail-position `match`",
                    m.span,
                );
                return None;
            }
            return Some((Stmt::Match(m), false));
        }

        let start = self.peek_span();
        let expr = self.parse_expr(true)?;
        if let Some(op) = peek_rs_assign_op(self.peek()) {
            self.bump();
            let value = self.parse_expr(true)?;
            let semi = self.expect_tok(&RsTokenKind::Semicolon, ";")?;
            return Some((
                Stmt::Assign {
                    target: expr,
                    op,
                    value,
                    span: start.merge(semi),
                },
                false,
            ));
        }

        if let Some(semi) = self.eat(&RsTokenKind::Semicolon) {
            if matches!(expr, Expr::OpaqueMacro(ref mac) if mac.delim == MacroDelim::Brace) {
                Some((
                    Stmt::Dim(DimStmt {
                        is_mutable: false,
                        pattern: Pattern::Wildcard { span: start },
                        ty: None,
                        value: Some(expr),
                        else_body: None,
                        span: start.merge(semi),
                    }),
                    false,
                ))
            } else {
                Some((
                    Stmt::Expr {
                        expr,
                        span: start.merge(semi),
                    },
                    false,
                ))
            }
        } else if matches!(expr, Expr::OpaqueMacro(ref mac) if mac.delim == MacroDelim::Brace)
            && (tail_mode == BlockTailMode::ForbidTail || *self.peek() != RsTokenKind::RBrace)
        {
            let expr_end = self.prev_span();
            Some((
                Stmt::Expr {
                    expr,
                    span: start.merge(expr_end),
                },
                false,
            ))
        } else if *self.peek() == RsTokenKind::RBrace {
            let expr_end = self.prev_span();
            match tail_mode {
                BlockTailMode::ReturnValue | BlockTailMode::BranchReturnExpr => Some((
                    Stmt::Return {
                        value: Some(expr),
                        span: start.merge(expr_end),
                    },
                    true,
                )),
                BlockTailMode::UnitExpr => Some((
                    Stmt::Expr {
                        expr,
                        span: start.merge(expr_end),
                    },
                    false,
                )),
                BlockTailMode::ForbidTail => {
                    self.unsupported(
                        "implicit tail expressions without `;` or `return` are not supported",
                        start.merge(expr_end),
                    );
                    None
                }
            }
        } else {
            self.unsupported(
                "implicit tail expressions without `;` or `return` are not supported",
                start.merge(self.prev_span()),
            );
            None
        }
    }

    fn parse_using_borrow_or_block(&mut self) -> Option<Stmt> {
        let block_start = self.expect_tok(&RsTokenKind::LBrace, "{")?;
        let let_start = self.eat_kw("let")?;
        let (binding, binding_span) = self.expect_ident("Using Borrow binding")?;
        self.expect_tok(&RsTokenKind::Eq, "=")?;
        let rhs = self.parse_expr(true)?;
        let semi = self.expect_tok(&RsTokenKind::Semicolon, ";")?;

        let mut body = Vec::new();
        while !matches!(self.peek(), RsTokenKind::RBrace | RsTokenKind::Eof) {
            let before = self.pos;
            body.push(self.parse_stmt()?);
            if self.pos == before {
                break;
            }
        }
        let block_end = self.expect_tok(&RsTokenKind::RBrace, "}")?;
        let full_span = block_start.merge(block_end);

        if let Expr::Borrow {
            is_mutable, inner, ..
        } = rhs
        {
            return Some(Stmt::Using(UsingStmt {
                is_mutable,
                binding,
                binding_span,
                target: *inner,
                body,
                span: full_span,
            }));
        }

        let mut stmts = Vec::with_capacity(body.len() + 1);
        stmts.push(Stmt::Dim(DimStmt {
            is_mutable: false,
            pattern: Pattern::Ident {
                is_mutable: false,
                name: binding,
                span: binding_span,
            },
            ty: None,
            value: Some(rhs),
            else_body: None,
            span: let_start.merge(semi),
        }));
        stmts.extend(body);
        Some(Stmt::Block(BlockStmt {
            label: None,
            body: stmts,
            span: full_span,
        }))
    }

    fn parse_let(&mut self) -> Option<DimStmt> {
        let start = self.eat_kw("let")?;
        let is_mutable = self.eat_kw("mut").is_some();
        let pattern = self.parse_pattern()?;
        let ty = if self.eat(&RsTokenKind::Colon).is_some() {
            Some(self.parse_type()?)
        } else {
            None
        };
        if self.eat(&RsTokenKind::Eq).is_none() {
            if !matches!(
                pattern,
                Pattern::Ident {
                    is_mutable: false,
                    ..
                }
            ) {
                self.unsupported(
                    "uninitialized `let` binding requires a single identifier",
                    start,
                );
                return None;
            }
            let semi = self.expect_tok(&RsTokenKind::Semicolon, ";")?;
            return Some(DimStmt {
                is_mutable,
                pattern,
                ty,
                value: None,
                else_body: None,
                span: start.merge(semi),
            });
        }
        let value = self.parse_expr(true)?;
        let else_body = if self.eat_kw("else").is_some() {
            let (body, _) = self.parse_stmt_block()?;
            Some(body)
        } else {
            None
        };
        let value = if else_body.is_some() {
            unwrap_synthetic_let_else_paren(value)
        } else {
            value
        };
        let semi = self.expect_tok(&RsTokenKind::Semicolon, ";")?;
        Some(DimStmt {
            is_mutable,
            pattern,
            ty,
            value: Some(value),
            else_body,
            span: start.merge(semi),
        })
    }

    fn parse_break(&mut self) -> Option<Stmt> {
        let start = self.eat_kw("break")?;
        let label = if let RsTokenKind::Lifetime(lbl) = self.peek().clone() {
            let sp = self.bump().span;
            Some((lbl, sp))
        } else {
            None
        };
        let value = if matches!(
            self.peek(),
            RsTokenKind::Semicolon | RsTokenKind::RBrace | RsTokenKind::Comma
        ) {
            None
        } else {
            Some(self.parse_expr(true)?)
        };
        let end = if let Some(semi) = self.eat(&RsTokenKind::Semicolon) {
            semi
        } else if matches!(self.peek(), RsTokenKind::RBrace | RsTokenKind::Comma) {
            self.prev_span()
        } else {
            self.expect_tok(&RsTokenKind::Semicolon, ";")?
        };
        Some(Stmt::Break {
            label,
            value,
            span: start.merge(end),
        })
    }

    fn parse_continue(&mut self) -> Option<Stmt> {
        let start = self.eat_kw("continue")?;
        let label = if let RsTokenKind::Lifetime(lbl) = self.peek().clone() {
            let sp = self.bump().span;
            Some((lbl, sp))
        } else {
            None
        };
        let end = if let Some(semi) = self.eat(&RsTokenKind::Semicolon) {
            semi
        } else if matches!(self.peek(), RsTokenKind::RBrace | RsTokenKind::Comma) {
            self.prev_span()
        } else {
            self.expect_tok(&RsTokenKind::Semicolon, ";")?
        };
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
                self.unsupported("maximum Rust nesting depth exceeded", self.peek_span());
                return None;
            }
            if let Some(let_span) = self.eat_kw("let") {
                has_let = true;
                let pattern = self.parse_pattern()?;
                self.expect_tok(&RsTokenKind::Eq, "=")?;
                let expr = unwrap_synthetic_chain_term_paren(self.parse_binary(3, false)?);
                let end = self.prev_span();
                terms.push(ConditionTerm::Let {
                    pattern,
                    expr,
                    span: let_span.merge(end),
                });
            } else {
                let expr = unwrap_synthetic_chain_term_paren(self.parse_binary(3, false)?);
                terms.push(ConditionTerm::Expr(expr));
            }
            if self.eat(&RsTokenKind::AmpAmp).is_some() {
                continue;
            }
            break;
        }

        if has_let {
            if *self.peek() == RsTokenKind::PipePipe {
                self.unsupported(
                    "`||` cannot be combined with `let` chains without parentheses",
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
        while self.eat(&RsTokenKind::PipePipe).is_some() {
            or_len += 1;
            if or_len > MAX_EXPR_CHAIN_DEPTH {
                self.unsupported("maximum Rust nesting depth exceeded", self.peek_span());
                return None;
            }
            let rhs = unwrap_synthetic_header_paren(self.parse_binary(2, false)?);
            let span = start.merge(self.prev_span());
            expr = Expr::Binary {
                left: Box::new(expr),
                op: BinaryOp::Or,
                right: Box::new(rhs),
                span,
            };
        }
        Some(Condition::Expr(unwrap_synthetic_header_paren(expr)))
    }

    fn parse_return(&mut self) -> Option<Stmt> {
        let start = self.eat_kw("return")?;
        let value = if matches!(self.peek(), RsTokenKind::Semicolon | RsTokenKind::RBrace) {
            None
        } else {
            Some(self.parse_expr(true)?)
        };
        let end = if let Some(semi) = self.eat(&RsTokenKind::Semicolon) {
            semi
        } else if *self.peek() == RsTokenKind::RBrace {
            self.prev_span()
        } else {
            self.expect_tok(&RsTokenKind::Semicolon, ";")?
        };
        self.normalize_return(value, start, end)
    }

    fn parse_if(&mut self, allow_tail: bool) -> Option<(IfStmt, bool)> {
        let start = self.eat_kw("if")?;
        let branch_mode = if allow_tail {
            BlockTailMode::BranchReturnExpr
        } else {
            BlockTailMode::ForbidTail
        };
        let condition = self.parse_condition()?;
        let (then_body, mut end, mut used_tail) = self.parse_stmt_block_with_mode(branch_mode)?;
        let mut else_if_branches = Vec::new();
        let mut else_body = None;

        while self.eat_kw("else").is_some() {
            if self.eat_kw("if").is_some() {
                let cond = self.parse_condition()?;
                let (body, e, branch_tail) = self.parse_stmt_block_with_mode(branch_mode)?;
                used_tail |= branch_tail;
                end = e;
                else_if_branches.push((cond, body));
            } else {
                let (body, e, branch_tail) = self.parse_stmt_block_with_mode(branch_mode)?;
                used_tail |= branch_tail;
                end = e;
                else_body = Some(body);
                break;
            }
        }

        Some((
            IfStmt {
                condition,
                then_body,
                else_if_branches,
                else_body,
                span: start.merge(end),
            },
            used_tail,
        ))
    }

    fn parse_loop(&mut self, label: Option<(String, Span)>) -> Option<LoopStmt> {
        let kw_start = self.eat_kw("loop")?;
        let start = label.as_ref().map_or(kw_start, |(_, sp)| *sp);
        let (body, end) = self.parse_stmt_block()?;
        Some(LoopStmt {
            label,
            body,
            span: start.merge(end),
        })
    }

    fn parse_while(&mut self, label: Option<(String, Span)>) -> Option<WhileStmt> {
        let kw_start = self.eat_kw("while")?;
        let start = label.as_ref().map_or(kw_start, |(_, sp)| *sp);
        let condition = self.parse_condition()?;
        let (body, end) = self.parse_stmt_block()?;
        Some(WhileStmt {
            label,
            condition,
            body,
            span: start.merge(end),
        })
    }

    fn parse_for(&mut self, label: Option<(String, Span)>) -> Option<ForStmt> {
        let kw_start = self.eat_kw("for")?;
        let start = label.as_ref().map_or(kw_start, |(_, sp)| *sp);
        let pattern = self.parse_pattern()?;
        if self.eat_kw("in").is_none() {
            self.unsupported("expected `in` in `for` loop", self.peek_span());
            return None;
        }
        let iter = unwrap_synthetic_header_paren(self.parse_expr(false)?);
        let (body, end) = self.parse_stmt_block()?;
        Some(ForStmt {
            label,
            pattern,
            iter,
            body,
            span: start.merge(end),
        })
    }

    fn parse_match(
        &mut self,
        allow_tail_arms: bool,
        allow_yield: bool,
    ) -> Option<(MatchStmt, bool)> {
        let start = self.eat_kw("match")?;
        let scrutinee = unwrap_synthetic_header_paren(self.parse_expr(false)?);
        self.expect_tok(&RsTokenKind::LBrace, "{")?;
        let mut arms = Vec::new();
        let mut used_compound_tail = false;
        while !matches!(self.peek(), RsTokenKind::RBrace | RsTokenKind::Eof) {
            let before = self.pos;
            let arm_start = self.peek_span();
            let pattern = self.parse_pattern()?;
            let guard = if self.eat_kw("if").is_some() {
                Some(self.parse_expr(false)?)
            } else {
                None
            };
            self.expect_tok(&RsTokenKind::FatArrow, "=>")?;
            let (body, arm_end) = if self.at_kw("return") {
                let rstart = self.bump().span;
                let value = if matches!(self.peek(), RsTokenKind::Comma | RsTokenKind::RBrace) {
                    None
                } else {
                    Some(self.parse_expr(true)?)
                };
                let rend = self.prev_span();
                let ret_stmt = self.normalize_return(value, rstart, rend)?;
                (
                    CaseArmBody::Block {
                        stmts: vec![ret_stmt],
                        yield_expr: None,
                    },
                    rend,
                )
            } else if self.at_kw("break") {
                let b = self.parse_break()?;
                let end = self.prev_span();
                (
                    CaseArmBody::Block {
                        stmts: vec![b],
                        yield_expr: None,
                    },
                    end,
                )
            } else if self.at_kw("continue") {
                let c = self.parse_continue()?;
                let end = self.prev_span();
                (
                    CaseArmBody::Block {
                        stmts: vec![c],
                        yield_expr: None,
                    },
                    end,
                )
            } else if *self.peek() == RsTokenKind::LBrace {
                let (b, e, ctail) = self.parse_match_block_arm(allow_tail_arms, allow_yield)?;
                used_compound_tail |= ctail;
                (b, e)
            } else {
                let expr = self.parse_expr(true)?;
                let end = self.prev_span();
                (CaseArmBody::Expr(expr), end)
            };
            let _ = self.eat(&RsTokenKind::Comma);
            arms.push(CaseArm {
                pattern,
                guard,
                body,
                span: arm_start.merge(arm_end),
            });
            if self.pos == before {
                break;
            }
        }
        let end = self.expect_tok(&RsTokenKind::RBrace, "}")?;
        Some((
            MatchStmt {
                scrutinee,
                arms,
                span: start.merge(end),
            },
            used_compound_tail,
        ))
    }

    fn parse_match_block_arm(
        &mut self,
        allow_compound_tail: bool,
        allow_yield: bool,
    ) -> Option<(CaseArmBody, Span, bool)> {
        let (mut stmts, yield_expr, block_span) = self.parse_yield_block(false)?;
        if let Some(expr) = yield_expr {
            if stmts.is_empty() {
                return Some((CaseArmBody::Expr(*expr), block_span, false));
            }
            if allow_compound_tail {
                stmts.push(Stmt::Return {
                    value: Some(*expr),
                    span: block_span,
                });
                return Some((
                    CaseArmBody::Block {
                        stmts,
                        yield_expr: None,
                    },
                    block_span,
                    true,
                ));
            }
            if allow_yield {
                return Some((
                    CaseArmBody::Block {
                        stmts,
                        yield_expr: Some(expr),
                    },
                    block_span,
                    false,
                ));
            }
            self.unsupported(
                "compound block match arms with tail expressions are not supported in statement-position `match`",
                block_span,
            );
            return None;
        }
        Some((
            CaseArmBody::Block {
                stmts,
                yield_expr: None,
            },
            block_span,
            false,
        ))
    }

    // -------------------------------------------------------------------------
    // Types
    // -------------------------------------------------------------------------

    fn parse_rs_array_length(&mut self) -> Option<ArrayLength> {
        let start = self.peek_span();
        let expr = self.parse_expr(true)?;
        if *self.peek() != RsTokenKind::RBracket {
            self.unsupported(
                "expected `]` after array length expression",
                self.peek_span(),
            );
            return None;
        }
        let end = self.prev_span();
        let full_span = start.merge(end);
        match expr {
            Expr::Literal { raw, span }
                if !raw.contains('.')
                    && !raw.contains('\'')
                    && !raw.contains('"')
                    && raw != "true"
                    && raw != "false" =>
            {
                Some(ArrayLength::IntegerLit { raw, span })
            }
            Expr::Ident { .. } | Expr::Path { .. } => Some(ArrayLength::Path {
                expr: Box::new(expr),
                span: full_span,
            }),
            other => Some(ArrayLength::Expr {
                expr: Box::new(other),
                span: full_span,
            }),
        }
    }

    fn parse_type(&mut self) -> Option<TypeExpr> {
        self.parse_type_with_generics(true)
    }

    fn parse_param_or_return_type(&mut self) -> Option<TypeExpr> {
        if !self.enter_depth(self.peek_span()) {
            return None;
        }
        let res = self.parse_type_inner(true, true);
        self.exit_depth();
        res
    }

    fn parse_cast_type(&mut self) -> Option<TypeExpr> {
        self.parse_type_with_generics(false)
    }

    fn parse_type_with_generics(&mut self, allow_lt_generics: bool) -> Option<TypeExpr> {
        if !self.enter_depth(self.peek_span()) {
            return None;
        }
        let res = self.parse_type_inner(allow_lt_generics, false);
        self.exit_depth();
        res
    }

    fn parse_trait_object_or_impl_type(&mut self, start: Span, is_dyn: bool) -> Option<TypeExpr> {
        let kind_label = if is_dyn { "`dyn`" } else { "`impl`" };
        let mut bounds = Vec::new();
        let mut seen_lifetimes = BTreeSet::new();

        loop {
            let bound_start = self.peek_span();
            if *self.peek() == RsTokenKind::Plus {
                self.unsupported(
                    format!("leading `+` in {kind_label} trait bounds is not supported"),
                    bound_start,
                );
                return None;
            }
            if self.at_kw("for") && *self.peek_at(1) == RsTokenKind::Lt {
                self.unsupported(
                    format!(
                        "higher-ranked trait bounds (`for<...>`) are not supported in {kind_label} trait types"
                    ),
                    bound_start,
                );
                return None;
            }
            if *self.peek() == RsTokenKind::Question {
                self.unsupported(
                    format!(
                        "relaxed trait bounds (`?Trait`) are not supported in {kind_label} trait types"
                    ),
                    bound_start,
                );
                return None;
            }
            if self.at_kw("dyn") || self.at_kw("impl") {
                self.unsupported(
                    format!("nested `dyn`/`impl` is not supported in {kind_label} trait types"),
                    bound_start,
                );
                return None;
            }
            if let RsTokenKind::Lifetime(lt) = self.peek().clone() {
                let lspan = self.bump().span;
                if lt == "_" {
                    self.unsupported(
                        format!(
                            "anonymous lifetime `'_` is not supported in {kind_label} trait bounds"
                        ),
                        lspan,
                    );
                    return None;
                }
                if !seen_lifetimes.insert(lt.clone()) {
                    self.unsupported(
                        format!("duplicate lifetime bound `'{lt}` in {kind_label} trait type"),
                        lspan,
                    );
                    return None;
                }
                bounds.push(ImplBound::Lifetime {
                    name: lt,
                    span: lspan,
                });
            } else if let RsTokenKind::Ident(name) = self.peek().clone()
                && FnTraitKind::from_ident(&name).is_some()
                && *self.peek_at(1) == RsTokenKind::LParen
            {
                let kind = FnTraitKind::from_ident(&name)?;
                self.bump();
                self.bump(); // (
                let mut args = Vec::new();
                while !matches!(self.peek(), RsTokenKind::RParen | RsTokenKind::Eof) {
                    let before = self.pos;
                    args.push(self.parse_type()?);
                    if self.eat(&RsTokenKind::Comma).is_none() || self.pos == before {
                        break;
                    }
                }
                let rp = self.expect_tok(&RsTokenKind::RParen, ")")?;
                let mut end = rp;
                let return_type = if self.eat(&RsTokenKind::Arrow).is_some() {
                    let rt = self.parse_type()?;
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
            } else {
                let ty = self.parse_type_inner(true, false)?;
                if !matches!(ty, TypeExpr::Path { .. }) {
                    self.unsupported(
                        format!("expected trait path bound in {kind_label} trait type"),
                        bound_start,
                    );
                    return None;
                }
                if *self.peek() == RsTokenKind::LParen {
                    self.unsupported(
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

            if self.eat(&RsTokenKind::Plus).is_some() {
                if matches!(
                    self.peek(),
                    RsTokenKind::RParen
                        | RsTokenKind::Comma
                        | RsTokenKind::LBrace
                        | RsTokenKind::Semicolon
                        | RsTokenKind::Eq
                        | RsTokenKind::RBracket
                        | RsTokenKind::Eof
                ) || self.at_type_gt()
                    || self.at_kw("where")
                {
                    self.unsupported(
                        format!("trailing `+` in {kind_label} trait bounds is not supported"),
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
            self.unsupported(
                format!("{kind_label} trait type requires at least one trait bound"),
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
        allow_lt_generics: bool,
        allow_impl_trait: bool,
    ) -> Option<TypeExpr> {
        let start = self.peek_span();
        if *self.peek() == RsTokenKind::Bang {
            let sp = self.bump().span;
            return Some(TypeExpr::Never { span: sp });
        }
        if self.at_kw("dyn") {
            let sp = self.bump().span;
            return self.parse_trait_object_or_impl_type(sp, true);
        }
        if self.at_kw("impl") {
            let sp = self.bump().span;
            if !allow_impl_trait {
                self.unsupported(
                    "existential `impl Trait` types are only supported in top-level function/sub parameter or return position",
                    sp,
                );
                return None;
            }
            return self.parse_trait_object_or_impl_type(sp, false);
        }
        if *self.peek() == RsTokenKind::Star {
            let sp = self.bump().span;
            self.unsupported("raw pointers (`*const`/`*mut`) are not supported", sp);
            return None;
        }
        if let RsTokenKind::Lifetime(lt) = self.peek().clone() {
            let sp = self.bump().span;
            return Some(TypeExpr::Lifetime { name: lt, span: sp });
        }
        if self.eat(&RsTokenKind::AmpAmp).is_some() {
            let lifetime = if let RsTokenKind::Lifetime(lt) = self.peek().clone() {
                self.bump();
                Some(lt)
            } else {
                None
            };
            let is_mutable = self.eat_kw("mut").is_some();
            let inner = self.parse_type_with_generics(allow_lt_generics)?;
            let end = self.prev_span();
            let inner_borrow = TypeExpr::Borrow {
                lifetime,
                is_mutable,
                inner: Box::new(inner),
                span: start.merge(end),
            };
            return Some(TypeExpr::Borrow {
                lifetime: None,
                is_mutable: false,
                inner: Box::new(inner_borrow),
                span: start.merge(end),
            });
        }
        if self.eat(&RsTokenKind::Amp).is_some() {
            let lifetime = if let RsTokenKind::Lifetime(lt) = self.peek().clone() {
                self.bump();
                Some(lt)
            } else {
                None
            };
            let is_mutable = self.eat_kw("mut").is_some();
            let inner = self.parse_type_with_generics(allow_lt_generics)?;
            let end = self.prev_span();
            return Some(TypeExpr::Borrow {
                lifetime,
                is_mutable,
                inner: Box::new(inner),
                span: start.merge(end),
            });
        }
        if self.eat(&RsTokenKind::LParen).is_some() {
            if let Some(rp) = self.eat(&RsTokenKind::RParen) {
                return Some(TypeExpr::Unit {
                    span: start.merge(rp),
                });
            }
            let first = self.parse_type()?;
            if self.eat(&RsTokenKind::Comma).is_some() {
                let mut elems = vec![first];
                while !matches!(self.peek(), RsTokenKind::RParen | RsTokenKind::Eof) {
                    let before = self.pos;
                    elems.push(self.parse_type()?);
                    if self.eat(&RsTokenKind::Comma).is_none() || self.pos == before {
                        break;
                    }
                }
                let rp = self.expect_tok(&RsTokenKind::RParen, ")")?;
                return Some(TypeExpr::Tuple {
                    elems,
                    span: start.merge(rp),
                });
            }
            let _ = self.expect_tok(&RsTokenKind::RParen, ")")?;
            return Some(first);
        }
        if self.eat(&RsTokenKind::LBracket).is_some() {
            let elem = self.parse_type()?;
            if self.eat(&RsTokenKind::Semicolon).is_some() {
                let len = self.parse_rs_array_length()?;
                let rb = self.expect_tok(&RsTokenKind::RBracket, "]")?;
                return Some(TypeExpr::Array {
                    elem: Box::new(elem),
                    len,
                    span: start.merge(rb),
                });
            }
            let rb = self.expect_tok(&RsTokenKind::RBracket, "]")?;
            return Some(TypeExpr::Slice {
                elem: Box::new(elem),
                span: start.merge(rb),
            });
        }

        let roots = self.parse_rs_path_roots();
        let (first, mut end) = self.expect_ident("type")?;
        let mut segments = vec![first];
        while self.eat(&RsTokenKind::ColonColon).is_some() {
            let (seg, s) = self.expect_ident("type path segment")?;
            segments.push(seg);
            end = s;
        }
        let mut args = Vec::new();
        if allow_lt_generics && self.eat(&RsTokenKind::Lt).is_some() {
            while !self.at_type_gt() && !self.at_eof() {
                let before = self.pos;
                if matches!(
                    self.peek(),
                    RsTokenKind::Ident(_) | RsTokenKind::RawIdent(_)
                ) && *self.peek_at(1) == RsTokenKind::Eq
                {
                    let arg_start = self.peek_span();
                    let (assoc_name, _) = self.expect_ident("associated type name")?;
                    self.bump(); // `=`
                    let ty = self.parse_type()?;
                    let arg_end = self.prev_span();
                    args.push(TypeExpr::AssocBinding {
                        name: assoc_name,
                        ty: Box::new(ty),
                        span: arg_start.merge(arg_end),
                    });
                } else {
                    args.push(self.parse_type()?);
                }
                if self.eat(&RsTokenKind::Comma).is_none() || self.pos == before {
                    break;
                }
            }
            end = self.eat_type_gt()?;
        }
        Some(TypeExpr::Path {
            roots,
            segments,
            args,
            span: start.merge(end),
        })
    }

    // -------------------------------------------------------------------------
    // Patterns
    // -------------------------------------------------------------------------

    fn parse_pattern(&mut self) -> Option<Pattern> {
        self.parse_pattern_with_or(true)
    }

    fn parse_pattern_with_or(&mut self, allow_or: bool) -> Option<Pattern> {
        if !self.enter_depth(self.peek_span()) {
            return None;
        }
        let res = self.parse_pattern_inner(allow_or);
        self.exit_depth();
        res
    }

    fn parse_pattern_inner(&mut self, allow_or: bool) -> Option<Pattern> {
        let start = self.peek_span();
        if allow_or {
            let _ = self.eat(&RsTokenKind::Pipe);
        }
        let first = self.parse_pattern_range_or_atom()?;
        if !allow_or || *self.peek() != RsTokenKind::Pipe {
            return Some(first);
        }
        let mut pats = vec![first];
        while self.eat(&RsTokenKind::Pipe).is_some() {
            pats.push(self.parse_pattern_range_or_atom()?);
        }
        let end = self.prev_span();
        Some(Pattern::Or {
            pats,
            span: start.merge(end),
        })
    }

    fn parse_rs_pattern_literal(&mut self) -> Option<(String, Span)> {
        let start = self.peek_span();
        match self.peek().clone() {
            RsTokenKind::ByteLit(raw) => {
                let sp = self.bump().span;
                if raw.starts_with("br") {
                    self.unsupported(
                        "raw byte string literals (`br\"...\"`) are not supported",
                        sp,
                    );
                    return None;
                }
                Some((raw, sp))
            }
            RsTokenKind::IntLit(raw)
            | RsTokenKind::FloatLit(raw)
            | RsTokenKind::StringLit(raw)
            | RsTokenKind::CharLit(raw) => {
                self.bump();
                Some((raw, start))
            }
            RsTokenKind::BoolLit(b) => {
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
        if self.at_kw("ref") {
            let sp = self.bump().span;
            self.unsupported("`ref` / `ref mut` patterns are not supported", sp);
            return None;
        }
        if self.eat(&RsTokenKind::AmpAmp).is_some() {
            let is_mutable = self.eat_kw("mut").is_some();
            let inner = self.parse_pattern_with_or(false)?;
            let end = self.prev_span();
            let inner_ref = Pattern::Ref {
                is_mutable,
                inner: Box::new(inner),
                span: start.merge(end),
            };
            return Some(Pattern::Ref {
                is_mutable: false,
                inner: Box::new(inner_ref),
                span: start.merge(end),
            });
        }
        if self.eat(&RsTokenKind::Amp).is_some() {
            let is_mutable = self.eat_kw("mut").is_some();
            let inner = self.parse_pattern_with_or(false)?;
            let end = self.prev_span();
            return Some(Pattern::Ref {
                is_mutable,
                inner: Box::new(inner),
                span: start.merge(end),
            });
        }
        if self.at_path_root() {
            let roots = self.parse_rs_path_roots();
            let (first, first_span) = self.expect_ident("pattern path")?;
            let mut segs = vec![(first, first_span)];
            let mut end = first_span;
            while self.eat(&RsTokenKind::ColonColon).is_some() {
                let (seg, s) = self.expect_ident("pattern path segment")?;
                segs.push((seg, s));
                end = s;
            }
            if self.eat(&RsTokenKind::LParen).is_some() {
                let mut elems = Vec::new();
                while !matches!(self.peek(), RsTokenKind::RParen | RsTokenKind::Eof) {
                    let before = self.pos;
                    if let Some(dd_span) = self.eat(&RsTokenKind::DotDot) {
                        elems.push(Pattern::Rest { span: dd_span });
                    } else {
                        elems.push(self.parse_pattern()?);
                    }
                    if self.eat(&RsTokenKind::Comma).is_none() || self.pos == before {
                        break;
                    }
                }
                let rp = self.expect_tok(&RsTokenKind::RParen, ")")?;
                let path = segs.into_iter().map(|(s, _)| s).collect();
                return Some(Pattern::TupleVariant {
                    roots,
                    path,
                    elems,
                    span: start.merge(rp),
                });
            }
            return Some(Pattern::Path {
                roots,
                segments: segs,
                span: start.merge(end),
            });
        }
        match self.peek().clone() {
            RsTokenKind::Underscore => {
                self.bump();
                Some(Pattern::Wildcard { span: start })
            }
            RsTokenKind::ByteLit(_)
            | RsTokenKind::IntLit(_)
            | RsTokenKind::FloatLit(_)
            | RsTokenKind::StringLit(_)
            | RsTokenKind::CharLit(_)
            | RsTokenKind::BoolLit(_) => {
                let (raw, lit_span) = self.parse_rs_pattern_literal()?;
                if matches!(self.peek(), RsTokenKind::DotDotEq | RsTokenKind::DotDot) {
                    let inclusive = *self.peek() == RsTokenKind::DotDotEq;
                    self.bump();
                    let Some((end_raw, end_span)) = self.parse_rs_pattern_literal() else {
                        self.unsupported(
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
            RsTokenKind::LParen => {
                self.bump();
                let mut elems = Vec::new();
                while !matches!(self.peek(), RsTokenKind::RParen | RsTokenKind::Eof) {
                    let before = self.pos;
                    if let Some(dd_span) = self.eat(&RsTokenKind::DotDot) {
                        elems.push(Pattern::Rest { span: dd_span });
                    } else {
                        elems.push(self.parse_pattern()?);
                    }
                    if self.eat(&RsTokenKind::Comma).is_none() || self.pos == before {
                        break;
                    }
                }
                let rp = self.expect_tok(&RsTokenKind::RParen, ")")?;
                Some(Pattern::Tuple {
                    elems,
                    span: start.merge(rp),
                })
            }
            RsTokenKind::Ident(ref s) if s == "mut" => {
                self.bump();
                let (name, nspan) = self.expect_ident("mutable pattern")?;
                Some(Pattern::Ident {
                    is_mutable: true,
                    name,
                    span: start.merge(nspan),
                })
            }
            RsTokenKind::Ident(_) | RsTokenKind::RawIdent(_) => {
                let (first, first_span) = self.expect_ident("pattern")?;
                let mut segs = vec![(first.clone(), first_span)];
                let mut end = first_span;
                while self.eat(&RsTokenKind::ColonColon).is_some() {
                    let (seg, s) = self.expect_ident("pattern path segment")?;
                    segs.push((seg, s));
                    end = s;
                }
                if self.eat(&RsTokenKind::LParen).is_some() {
                    let mut elems = Vec::new();
                    while !matches!(self.peek(), RsTokenKind::RParen | RsTokenKind::Eof) {
                        let before = self.pos;
                        if let Some(dd_span) = self.eat(&RsTokenKind::DotDot) {
                            elems.push(Pattern::Rest { span: dd_span });
                        } else {
                            elems.push(self.parse_pattern()?);
                        }
                        if self.eat(&RsTokenKind::Comma).is_none() || self.pos == before {
                            break;
                        }
                    }
                    let rp = self.expect_tok(&RsTokenKind::RParen, ")")?;
                    let path = segs.into_iter().map(|(s, _)| s).collect();
                    return Some(Pattern::TupleVariant {
                        roots: Vec::new(),
                        path,
                        elems,
                        span: first_span.merge(rp),
                    });
                }
                let is_variant_like =
                    segs.len() > 1 || first.chars().next().is_some_and(char::is_uppercase);
                if is_variant_like {
                    Some(Pattern::Path {
                        roots: Vec::new(),
                        segments: segs,
                        span: first_span.merge(end),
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
                self.unsupported("unsupported pattern", start);
                None
            }
        }
    }

    // -------------------------------------------------------------------------
    // Expressions
    // -------------------------------------------------------------------------

    fn parse_expr(&mut self, allow_struct_lit: bool) -> Option<Expr> {
        if !self.enter_depth(self.peek_span()) {
            return None;
        }
        let res = self.parse_expr_inner(allow_struct_lit);
        self.exit_depth();
        res
    }

    fn parse_expr_inner(&mut self, allow_struct_lit: bool) -> Option<Expr> {
        // Reject value-position unsupported Rust constructs.
        for &(kw, desc) in &[
            ("unsafe", "unsafe blocks are not supported"),
            ("async", "async blocks/closures are not supported"),
            ("loop", "`loop` expressions are not supported"),
            (
                "while",
                "value-position `while` expressions are not supported",
            ),
            ("for", "value-position `for` expressions are not supported"),
        ] {
            if self.at_kw(kw) {
                let sp = self.bump().span;
                self.unsupported(desc, sp);
                return None;
            }
        }
        if matches!(self.peek(), RsTokenKind::Lifetime(_))
            && *self.peek_at(1) == RsTokenKind::Colon
            && *self.peek_at(2) != RsTokenKind::LBrace
        {
            let sp = self.bump().span;
            self.unsupported("value-position labeled loops are not supported", sp);
            return None;
        }

        // Closures: `[move] || ...` or `[move] |params| ...`
        if self.at_kw("move")
            && matches!(self.peek_at(1), RsTokenKind::Pipe | RsTokenKind::PipePipe)
        {
            let start = self.bump().span;
            return self.parse_closure(true, start).map(Expr::Closure);
        }
        if matches!(self.peek(), RsTokenKind::Pipe | RsTokenKind::PipePipe) {
            let start = self.peek_span();
            return self.parse_closure(false, start).map(Expr::Closure);
        }

        self.parse_range(allow_struct_lit)
    }

    fn parse_yield_block(
        &mut self,
        allow_tail_match: bool,
    ) -> Option<(Vec<Stmt>, Option<Box<Expr>>, Span)> {
        if !self.enter_depth(self.peek_span()) {
            return None;
        }
        let res = self.parse_yield_block_inner(allow_tail_match);
        self.exit_depth();
        res
    }

    fn parse_yield_block_inner(
        &mut self,
        allow_tail_match: bool,
    ) -> Option<(Vec<Stmt>, Option<Box<Expr>>, Span)> {
        let start = self.expect_tok(&RsTokenKind::LBrace, "{")?;
        let mut stmts = Vec::new();
        let mut yield_expr = None;
        while !matches!(self.peek(), RsTokenKind::RBrace | RsTokenKind::Eof) {
            let before = self.pos;
            if let RsTokenKind::DocComment { is_inner: true, .. } = self.peek() {
                self.bump();
                continue;
            }
            if matches!(
                self.peek(),
                RsTokenKind::DocComment {
                    is_inner: false,
                    ..
                }
            ) {
                let mut k = 0;
                while matches!(
                    self.peek_at(k),
                    RsTokenKind::DocComment {
                        is_inner: false,
                        ..
                    }
                ) {
                    k += 1;
                }
                if !(matches!(self.peek_at(k), RsTokenKind::Hash)
                    || self.at_kw_at(k, "use")
                    || self.at_kw_at(k, "const")
                    || self.at_kw_at(k, "static"))
                {
                    for _ in 0..k {
                        self.bump();
                    }
                    continue;
                }
            }
            if self.at_kw("if") {
                let ParsedIfParts {
                    condition,
                    then_branch,
                    else_if_branches,
                    else_branch,
                    span: full_span,
                } = self.parse_if_maybe_expr()?;
                let any_yield = then_branch.yield_expr.is_some()
                    || else_if_branches.iter().any(|(_, b)| b.yield_expr.is_some())
                    || else_branch.as_ref().is_some_and(|b| b.yield_expr.is_some());
                if *self.peek() == RsTokenKind::RBrace
                    && any_yield
                    && let Some(eb) = else_branch
                {
                    yield_expr = Some(Box::new(Expr::If(Box::new(IfExpr {
                        condition,
                        then_branch,
                        else_if_branches,
                        else_branch: eb,
                        span: full_span,
                    }))));
                    break;
                }
                if any_yield {
                    self.unsupported(
                        "value-position `if` expression requires an `else` branch and tail position",
                        full_span,
                    );
                    return None;
                }
                stmts.push(Stmt::If(IfStmt {
                    condition,
                    then_body: then_branch.stmts,
                    else_if_branches: else_if_branches
                        .into_iter()
                        .map(|(c, b)| (c, b.stmts))
                        .collect(),
                    else_body: else_branch.map(|b| b.stmts),
                    span: full_span,
                }));
                if self.pos == before {
                    break;
                }
                continue;
            }
            if allow_tail_match && self.at_kw("match") {
                let (stmt, _) = self.parse_stmt_with_mode(BlockTailMode::ReturnValue)?;
                stmts.push(stmt);
                if self.pos == before {
                    break;
                }
                continue;
            }
            if self.at_kw("match") {
                let (m, _) = self.parse_match(false, true)?;
                let has_semi = self.eat(&RsTokenKind::Semicolon).is_some();
                if !has_semi && *self.peek() == RsTokenKind::RBrace && match_has_any_yield(&m) {
                    yield_expr = Some(Box::new(Expr::Match(Box::new(m))));
                    break;
                }
                if m.arms.iter().any(|a| {
                    matches!(
                        a.body,
                        CaseArmBody::Block {
                            yield_expr: Some(_),
                            ..
                        }
                    )
                }) {
                    self.unsupported(
                        "compound block match arms with tail expressions are not supported in statement-position `match`",
                        m.span,
                    );
                    return None;
                }
                stmts.push(Stmt::Match(m));
                if self.pos == before {
                    break;
                }
                continue;
            }
            if *self.peek() == RsTokenKind::LBrace
                || (matches!(self.peek(), RsTokenKind::Lifetime(_))
                    && *self.peek_at(1) == RsTokenKind::Colon
                    && *self.peek_at(2) == RsTokenKind::LBrace)
            {
                if *self.peek() == RsTokenKind::LBrace
                    && self.at_kw_at(1, "let")
                    && !self.at_kw_at(2, "mut")
                    && matches!(
                        self.peek_at(2),
                        RsTokenKind::Ident(_) | RsTokenKind::RawIdent(_)
                    )
                    && *self.peek_at(3) == RsTokenKind::Eq
                    && matches!(self.peek_at(4), RsTokenKind::Amp | RsTokenKind::AmpAmp)
                {
                    stmts.push(self.parse_using_borrow_or_block()?);
                    if self.pos == before {
                        break;
                    }
                    continue;
                }
                let label = if let RsTokenKind::Lifetime(lbl) = self.peek().clone()
                    && *self.peek_at(1) == RsTokenKind::Colon
                {
                    let sp = self.bump().span;
                    self.bump(); // `:`
                    Some((lbl, sp))
                } else {
                    None
                };
                let block_expr = self.parse_block_expr(label)?;
                if *self.peek() == RsTokenKind::RBrace && block_expr_yields_value(&block_expr) {
                    yield_expr = Some(Box::new(Expr::Block(block_expr)));
                    break;
                }
                if block_expr.yield_expr.is_some() {
                    self.unsupported("expected `;` after expression in block", block_expr.span);
                    return None;
                }
                stmts.push(Stmt::Block(BlockStmt {
                    label: block_expr.label,
                    body: block_expr.body,
                    span: block_expr.span,
                }));
                if self.pos == before {
                    break;
                }
                continue;
            }
            let is_stmt_head = matches!(
                self.peek(),
                RsTokenKind::DocComment {
                    is_inner: false,
                    ..
                } | RsTokenKind::Hash
            ) || self.at_kw("let")
                || self.at_kw("use")
                || self.at_kw("const")
                || self.at_kw("static")
                || self.at_kw("return")
                || self.at_kw("break")
                || self.at_kw("continue")
                || self.at_kw("while")
                || self.at_kw("for")
                || self.at_kw("loop")
                || (matches!(self.peek(), RsTokenKind::Lifetime(_))
                    && *self.peek_at(1) == RsTokenKind::Colon);
            if is_stmt_head {
                stmts.push(self.parse_stmt()?);
                if self.pos == before {
                    break;
                }
                continue;
            }
            let expr_start = self.peek_span();
            let expr = self.parse_expr(true)?;
            if let Some(op) = peek_rs_assign_op(self.peek()) {
                self.bump();
                let value = self.parse_expr(true)?;
                let semi = self.expect_tok(&RsTokenKind::Semicolon, ";")?;
                stmts.push(Stmt::Assign {
                    target: expr,
                    op,
                    value,
                    span: expr_start.merge(semi),
                });
            } else if let Some(semi) = self.eat(&RsTokenKind::Semicolon) {
                stmts.push(Stmt::Expr {
                    expr,
                    span: expr_start.merge(semi),
                });
            } else if *self.peek() == RsTokenKind::RBrace {
                yield_expr = Some(Box::new(expr));
                break;
            } else if matches!(expr, Expr::OpaqueMacro(ref mac) if mac.delim == MacroDelim::Brace) {
                let end = self.prev_span();
                stmts.push(Stmt::Expr {
                    expr,
                    span: expr_start.merge(end),
                });
            } else {
                self.unsupported("expected `;` or `}` after expression", expr_start);
                return None;
            }
            if self.pos == before {
                break;
            }
        }
        let end = self.expect_tok(&RsTokenKind::RBrace, "}")?;
        Some((stmts, yield_expr, start.merge(end)))
    }

    #[inline(never)]
    fn parse_if_maybe_expr(&mut self) -> Option<ParsedIfParts> {
        if !self.enter_depth(self.peek_span()) {
            return None;
        }
        let res = self.parse_if_maybe_expr_inner();
        self.exit_depth();
        res
    }

    #[inline(never)]
    fn parse_if_maybe_expr_inner(&mut self) -> Option<ParsedIfParts> {
        let start = self.eat_kw("if")?;
        let condition = self.parse_condition()?;
        let (then_stmts, then_yield, then_span) = self.parse_yield_block(false)?;
        let then_branch = IfBranch {
            stmts: then_stmts,
            yield_expr: then_yield,
            span: then_span,
        };
        let mut else_if_branches = Vec::new();
        let mut else_branch = None;
        let mut end = then_span;

        while self.eat_kw("else").is_some() {
            if self.eat_kw("if").is_some() {
                let cond = self.parse_condition()?;
                let (b_stmts, b_yield, b_span) = self.parse_yield_block(false)?;
                end = b_span;
                else_if_branches.push((
                    cond,
                    IfBranch {
                        stmts: b_stmts,
                        yield_expr: b_yield,
                        span: b_span,
                    },
                ));
            } else {
                let (e_stmts, e_yield, e_span) = self.parse_yield_block(false)?;
                end = e_span;
                else_branch = Some(IfBranch {
                    stmts: e_stmts,
                    yield_expr: e_yield,
                    span: e_span,
                });
                break;
            }
        }
        Some(ParsedIfParts {
            condition,
            then_branch,
            else_if_branches,
            else_branch,
            span: start.merge(end),
        })
    }

    #[inline(never)]
    fn parse_if_expr(&mut self) -> Option<Box<IfExpr>> {
        let ParsedIfParts {
            condition,
            then_branch,
            else_if_branches,
            else_branch,
            span: full_span,
        } = self.parse_if_maybe_expr()?;
        let Some(else_branch) = else_branch else {
            self.unsupported(
                "value-position `if` expression requires an `else` branch",
                full_span,
            );
            return None;
        };
        Some(Box::new(IfExpr {
            condition,
            then_branch,
            else_if_branches,
            else_branch,
            span: full_span,
        }))
    }

    #[inline(never)]
    fn parse_match_expr(&mut self) -> Option<Box<MatchStmt>> {
        self.parse_match(false, true).map(|(m, _)| Box::new(m))
    }

    #[inline(never)]
    fn parse_block_expr(&mut self, label: Option<(String, Span)>) -> Option<Box<BlockExpr>> {
        let (body, yield_expr, block_span) = self.parse_yield_block(false)?;
        let start = label.as_ref().map_or(block_span, |(_, sp)| *sp);
        Some(Box::new(BlockExpr {
            label,
            body,
            yield_expr,
            span: start.merge(block_span),
        }))
    }

    fn parse_rs_turbofish_args(&mut self) -> Option<Vec<TypeExpr>> {
        self.expect_tok(&RsTokenKind::Lt, "<")?;
        let mut args = Vec::new();
        while !self.at_type_gt() && !matches!(self.peek(), RsTokenKind::Eof) {
            let before = self.pos;
            args.push(self.parse_type()?);
            if self.eat(&RsTokenKind::Comma).is_none() || self.pos == before {
                break;
            }
        }
        if self.eat_type_gt().is_none() {
            self.unsupported(
                "expected `>` to close turbofish type arguments",
                self.peek_span(),
            );
            return None;
        }
        Some(args)
    }

    fn parse_closure(&mut self, is_move: bool, start: Span) -> Option<ClosureExpr> {
        let mut params = Vec::new();
        if self.eat(&RsTokenKind::PipePipe).is_none() {
            self.expect_tok(&RsTokenKind::Pipe, "|")?;
            while !matches!(self.peek(), RsTokenKind::Pipe | RsTokenKind::Eof) {
                let before = self.pos;
                let param_start = self.peek_span();
                let pattern = self.parse_pattern_with_or(false)?;
                let mut end = self.prev_span();
                let ty = if self.eat(&RsTokenKind::Colon).is_some() {
                    let t = self.parse_type()?;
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
                if self.eat(&RsTokenKind::Comma).is_none() || self.pos == before {
                    break;
                }
            }
            self.expect_tok(&RsTokenKind::Pipe, "|")?;
        }

        if self.eat(&RsTokenKind::Arrow).is_some() {
            let return_type = self.parse_type()?;
            let ret_mode = return_mode_for_type(Some(&return_type));
            let saved = self.return_mode;
            self.return_mode = ret_mode;
            let res = self.parse_yield_block(true);
            self.return_mode = saved;
            let (body, yield_expr, end) = res?;
            return Some(ClosureExpr {
                is_move,
                params,
                kind: ClosureKind::BlockFunction {
                    return_type: Some(Box::new(return_type)),
                    body,
                    yield_expr,
                },
                span: start.merge(end),
            });
        }
        if *self.peek() == RsTokenKind::LBrace {
            let saved = self.return_mode;
            self.return_mode = ReturnMode::InferClosure;
            let res = self.parse_yield_block(false);
            self.return_mode = saved;
            let (body, yield_expr, end) = res?;
            let has_val_ret = stmts_have_value_return(&body);
            let has_bare_ret = stmts_have_bare_return(&body)
                || yield_expr
                    .as_deref()
                    .is_some_and(|e| expr_has_return(e, false));
            if yield_expr.is_some() || has_val_ret {
                if has_bare_ret {
                    self.unsupported(
                        "cannot mix bare `return;` and value return in block closure",
                        start.merge(end),
                    );
                    return None;
                }
                return Some(ClosureExpr {
                    is_move,
                    params,
                    kind: ClosureKind::BlockFunction {
                        return_type: None,
                        body,
                        yield_expr,
                    },
                    span: start.merge(end),
                });
            }
            return Some(ClosureExpr {
                is_move,
                params,
                kind: ClosureKind::Sub(body),
                span: start.merge(end),
            });
        }
        let body = self.parse_expr(true)?;
        let end = self.prev_span();
        Some(ClosureExpr {
            is_move,
            params,
            kind: ClosureKind::ExprFunction(Box::new(body)),
            span: start.merge(end),
        })
    }

    fn parse_range(&mut self, allow_struct_lit: bool) -> Option<Expr> {
        if matches!(self.peek(), RsTokenKind::DotDot | RsTokenKind::DotDotEq) {
            let inclusive = *self.peek() == RsTokenKind::DotDotEq;
            let start = self.bump().span;
            let end_expr = if self.starts_expr() {
                Some(Box::new(self.parse_binary(1, allow_struct_lit)?))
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
        let start = self.peek_span();
        let left = self.parse_binary(1, allow_struct_lit)?;
        if matches!(self.peek(), RsTokenKind::DotDot | RsTokenKind::DotDotEq) {
            let inclusive = *self.peek() == RsTokenKind::DotDotEq;
            self.bump();
            let end_expr = if self.starts_expr() {
                Some(Box::new(self.parse_binary(1, allow_struct_lit)?))
            } else {
                None
            };
            let end = self.prev_span();
            return Some(Expr::Range {
                start: Some(Box::new(left)),
                end: end_expr,
                inclusive,
                span: start.merge(end),
            });
        }
        Some(left)
    }

    fn starts_expr(&self) -> bool {
        matches!(
            self.peek(),
            RsTokenKind::Ident(_)
                | RsTokenKind::RawIdent(_)
                | RsTokenKind::ByteLit(_)
                | RsTokenKind::IntLit(_)
                | RsTokenKind::FloatLit(_)
                | RsTokenKind::StringLit(_)
                | RsTokenKind::CharLit(_)
                | RsTokenKind::BoolLit(_)
                | RsTokenKind::LParen
                | RsTokenKind::LBracket
                | RsTokenKind::Minus
                | RsTokenKind::Bang
                | RsTokenKind::Star
                | RsTokenKind::Amp
                | RsTokenKind::Pipe
                | RsTokenKind::PipePipe
        )
    }

    fn parse_binary(&mut self, min_prec: u8, allow_struct_lit: bool) -> Option<Expr> {
        let start = self.peek_span();
        let mut lhs = self.parse_cast(allow_struct_lit)?;
        let mut chain_len = 0usize;
        while let Some((op, prec)) = peek_rs_binary_op(self.peek()) {
            if prec < min_prec {
                break;
            }
            chain_len += 1;
            if chain_len > MAX_EXPR_CHAIN_DEPTH {
                self.unsupported("maximum Rust nesting depth exceeded", self.peek_span());
                return None;
            }
            self.bump();
            let rhs = self.parse_binary(prec + 1, allow_struct_lit)?;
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

    fn parse_cast(&mut self, allow_struct_lit: bool) -> Option<Expr> {
        let start = self.peek_span();
        let mut expr = self.parse_unary(allow_struct_lit)?;
        let mut chain_len = 0usize;
        while let Some(as_span) = self.eat_kw("as") {
            chain_len += 1;
            if chain_len > MAX_EXPR_CHAIN_DEPTH {
                self.unsupported("maximum Rust nesting depth exceeded", as_span);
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

    fn parse_unary(&mut self, allow_struct_lit: bool) -> Option<Expr> {
        let start = self.peek_span();
        if self.eat(&RsTokenKind::AmpAmp).is_some() {
            if !self.enter_depth(start) {
                return None;
            }
            let is_mutable = self.eat_kw("mut").is_some();
            let inner = self.parse_unary(allow_struct_lit);
            self.exit_depth();
            let inner = inner?;
            let end = self.prev_span();
            let inner_borrow = Expr::Borrow {
                is_mutable,
                inner: Box::new(inner),
                span: start.merge(end),
            };
            return Some(Expr::Borrow {
                is_mutable: false,
                inner: Box::new(inner_borrow),
                span: start.merge(end),
            });
        }
        if self.eat(&RsTokenKind::Amp).is_some() {
            if !self.enter_depth(start) {
                return None;
            }
            let is_mutable = self.eat_kw("mut").is_some();
            let inner = self.parse_unary(allow_struct_lit);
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
            RsTokenKind::Minus => Some(UnaryOp::Neg),
            RsTokenKind::Bang => Some(UnaryOp::Not),
            RsTokenKind::Star => Some(UnaryOp::Deref),
            _ => None,
        };
        if let Some(op) = op {
            if !self.enter_depth(start) {
                return None;
            }
            self.bump();
            let inner = self.parse_unary(allow_struct_lit);
            self.exit_depth();
            let inner = inner?;
            let end = self.prev_span();
            return Some(Expr::Unary {
                op,
                inner: Box::new(inner),
                span: start.merge(end),
            });
        }
        self.parse_postfix(allow_struct_lit)
    }

    fn parse_postfix(&mut self, allow_struct_lit: bool) -> Option<Expr> {
        let start = self.peek_span();
        let mut expr = self.parse_primary(allow_struct_lit)?;
        let mut chain_len = 0usize;
        loop {
            if matches!(
                self.peek(),
                RsTokenKind::Dot
                    | RsTokenKind::Question
                    | RsTokenKind::LParen
                    | RsTokenKind::LBracket
            ) {
                chain_len += 1;
                if chain_len > MAX_EXPR_CHAIN_DEPTH {
                    self.unsupported("maximum Rust nesting depth exceeded", self.peek_span());
                    return None;
                }
            }
            match self.peek() {
                RsTokenKind::Dot => {
                    let dot_span = self.bump().span;
                    match self.peek().clone() {
                        RsTokenKind::Ident(name) => {
                            let name_span = self.bump().span;
                            if name == "await" {
                                expr = Expr::Await {
                                    inner: Box::new(expr),
                                    await_span: dot_span.merge(name_span),
                                    span: start.merge(name_span),
                                };
                            } else {
                                if !self.check_vr_ident(&name, name_span) {
                                    return None;
                                }
                                let turbofish = if *self.peek() == RsTokenKind::ColonColon
                                    && *self.peek_at(1) == RsTokenKind::Lt
                                {
                                    self.bump(); // `::`
                                    self.parse_rs_turbofish_args()?
                                } else {
                                    Vec::new()
                                };
                                if !turbofish.is_empty() || *self.peek() == RsTokenKind::LParen {
                                    self.expect_tok(&RsTokenKind::LParen, "(")?;
                                    let args = self.parse_arg_list()?;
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
                        }
                        RsTokenKind::RawIdent(_) => {
                            let (name, name_span) = self.expect_ident("field or method")?;
                            let turbofish = if *self.peek() == RsTokenKind::ColonColon
                                && *self.peek_at(1) == RsTokenKind::Lt
                            {
                                self.bump(); // `::`
                                self.parse_rs_turbofish_args()?
                            } else {
                                Vec::new()
                            };
                            if !turbofish.is_empty() || *self.peek() == RsTokenKind::LParen {
                                self.expect_tok(&RsTokenKind::LParen, "(")?;
                                let args = self.parse_arg_list()?;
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
                        RsTokenKind::IntLit(idx) => {
                            let idx_span = self.bump().span;
                            expr = Expr::Field {
                                base: Box::new(expr),
                                field: idx,
                                field_span: idx_span,
                                span: start.merge(idx_span),
                            };
                        }
                        _ => {
                            self.unsupported(
                                "expected field or method after `.`",
                                self.peek_span(),
                            );
                            return None;
                        }
                    }
                }
                RsTokenKind::Question => {
                    let qmark_span = self.bump().span;
                    expr = Expr::Try {
                        inner: Box::new(expr),
                        qmark_span,
                        span: start.merge(qmark_span),
                    };
                }
                RsTokenKind::LParen => {
                    self.bump();
                    let args = self.parse_arg_list()?;
                    let end = self.prev_span();
                    let call_span = start.merge(end);
                    // Recognize Visual Rust concurrency shims cleanly.
                    if let Some(shim) = recognize_concurrency_shim(&expr, &args, call_span) {
                        expr = shim;
                    } else {
                        expr = Expr::Call {
                            callee: Box::new(expr),
                            args,
                            span: call_span,
                        };
                    }
                }
                RsTokenKind::LBracket => {
                    self.bump();
                    let index = self.parse_expr(true)?;
                    let rb = self.expect_tok(&RsTokenKind::RBracket, "]")?;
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

    fn parse_arg_list(&mut self) -> Option<Vec<Expr>> {
        let mut args = Vec::new();
        while !matches!(self.peek(), RsTokenKind::RParen | RsTokenKind::Eof) {
            let before = self.pos;
            args.push(self.parse_expr(true)?);
            if self.eat(&RsTokenKind::Comma).is_none() || self.pos == before {
                break;
            }
        }
        self.expect_tok(&RsTokenKind::RParen, ")")?;
        Some(args)
    }

    fn parse_primary(&mut self, allow_struct_lit: bool) -> Option<Expr> {
        if self.at_kw("if") {
            return self.parse_if_expr().map(Expr::If);
        }
        if self.at_kw("match") {
            return self.parse_match_expr().map(Expr::Match);
        }
        if *self.peek() == RsTokenKind::LBrace {
            return self.parse_block_expr(None).map(Expr::Block);
        }
        if let RsTokenKind::Lifetime(lbl) = self.peek().clone()
            && *self.peek_at(1) == RsTokenKind::Colon
            && *self.peek_at(2) == RsTokenKind::LBrace
        {
            let lbl_span = self.bump().span;
            self.bump(); // `:`
            return self
                .parse_block_expr(Some((lbl, lbl_span)))
                .map(Expr::Block);
        }
        if self.is_macro_start() {
            return self.parse_opaque_macro().map(Expr::OpaqueMacro);
        }
        let start = self.peek_span();
        if self.at_path_root() {
            let roots = self.parse_rs_path_roots();
            let (first, first_span) = self.expect_ident("path segment")?;
            let mut segments = vec![(first, first_span)];
            let mut turbofish = Vec::new();
            let mut end = first_span;
            while self.eat(&RsTokenKind::ColonColon).is_some() {
                if *self.peek() == RsTokenKind::Lt {
                    let args = self.parse_rs_turbofish_args()?;
                    turbofish.push((segments.len() - 1, args));
                    end = self.prev_span();
                } else {
                    let (seg, s) = self.expect_ident("path segment")?;
                    segments.push((seg, s));
                    end = s;
                }
            }
            if allow_struct_lit && turbofish.is_empty() && *self.peek() == RsTokenKind::LBrace {
                self.bump();
                let mut fields = Vec::new();
                let mut rest = None;
                while !matches!(self.peek(), RsTokenKind::RBrace | RsTokenKind::Eof) {
                    let before = self.pos;
                    if self.eat(&RsTokenKind::DotDot).is_some() {
                        rest = Some(Box::new(self.parse_expr(true)?));
                        let _ = self.eat(&RsTokenKind::Comma);
                        break;
                    }
                    let (fname, fspan) = self.expect_ident("struct field")?;
                    if self.eat(&RsTokenKind::Colon).is_some() {
                        let val = self.parse_expr(true)?;
                        let fend = self.prev_span();
                        fields.push((fname, Some(val), fspan.merge(fend)));
                    } else {
                        fields.push((fname, None, fspan));
                    }
                    if self.eat(&RsTokenKind::Comma).is_some() {
                        continue;
                    }
                    if *self.peek() == RsTokenKind::DotDot {
                        continue;
                    }
                    if self.pos == before {
                        break;
                    }
                    break;
                }
                let rb = self.expect_tok(&RsTokenKind::RBrace, "}")?;
                return Some(Expr::StructLit {
                    roots,
                    path: segments,
                    fields,
                    rest,
                    span: start.merge(rb),
                });
            }
            return Some(Expr::Path {
                roots,
                segments,
                turbofish,
                span: start.merge(end),
            });
        }
        match self.peek().clone() {
            RsTokenKind::ByteLit(raw) => {
                let sp = self.bump().span;
                if raw.starts_with("br") {
                    self.unsupported(
                        "raw byte string literals (`br\"...\"`) are not supported",
                        sp,
                    );
                    return None;
                }
                Some(Expr::Literal { raw, span: sp })
            }
            RsTokenKind::IntLit(raw)
            | RsTokenKind::FloatLit(raw)
            | RsTokenKind::StringLit(raw)
            | RsTokenKind::CharLit(raw) => {
                self.bump();
                Some(Expr::Literal { raw, span: start })
            }
            RsTokenKind::BoolLit(b) => {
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
            RsTokenKind::LParen => {
                self.bump();
                if let Some(rp) = self.eat(&RsTokenKind::RParen) {
                    return Some(Expr::Tuple {
                        elems: Vec::new(),
                        span: start.merge(rp),
                    });
                }
                let first = self.parse_expr(true)?;
                if self.eat(&RsTokenKind::Comma).is_some() {
                    let mut elems = vec![first];
                    while !matches!(self.peek(), RsTokenKind::RParen | RsTokenKind::Eof) {
                        let before = self.pos;
                        elems.push(self.parse_expr(true)?);
                        if self.eat(&RsTokenKind::Comma).is_none() || self.pos == before {
                            break;
                        }
                    }
                    let rp = self.expect_tok(&RsTokenKind::RParen, ")")?;
                    return Some(Expr::Tuple {
                        elems,
                        span: start.merge(rp),
                    });
                }
                let rp = self.expect_tok(&RsTokenKind::RParen, ")")?;
                Some(Expr::Paren {
                    inner: Box::new(first),
                    span: start.merge(rp),
                })
            }
            RsTokenKind::LBracket => {
                self.bump();
                if let Some(rb) = self.eat(&RsTokenKind::RBracket) {
                    return Some(Expr::ArrayLit {
                        elems: Vec::new(),
                        span: start.merge(rb),
                    });
                }
                let first = self.parse_expr(true)?;
                if self.eat(&RsTokenKind::Semicolon).is_some() {
                    let len = self.parse_rs_array_length()?;
                    let rb = self.expect_tok(&RsTokenKind::RBracket, "]")?;
                    return Some(Expr::ArrayRepeat {
                        value: Box::new(first),
                        len,
                        span: start.merge(rb),
                    });
                }
                let mut elems = vec![first];
                while self.eat(&RsTokenKind::Comma).is_some() {
                    if matches!(self.peek(), RsTokenKind::RBracket | RsTokenKind::Eof) {
                        break;
                    }
                    let before = self.pos;
                    elems.push(self.parse_expr(true)?);
                    if self.pos == before {
                        break;
                    }
                }
                let rb = self.expect_tok(&RsTokenKind::RBracket, "]")?;
                Some(Expr::ArrayLit {
                    elems,
                    span: start.merge(rb),
                })
            }
            RsTokenKind::Ident(_) | RsTokenKind::RawIdent(_) => {
                let (first, first_span) = self.expect_ident_raw("identifier")?;
                let mut segments = vec![(first.clone(), first_span)];
                let mut turbofish = Vec::new();
                let mut end = first_span;
                while self.eat(&RsTokenKind::ColonColon).is_some() {
                    if *self.peek() == RsTokenKind::Lt {
                        let args = self.parse_rs_turbofish_args()?;
                        turbofish.push((segments.len() - 1, args));
                        end = self.prev_span();
                    } else {
                        let (seg, s) = self.expect_ident_raw("path segment")?;
                        segments.push((seg, s));
                        end = s;
                    }
                }
                let is_concurrency_shim_path = turbofish.is_empty() && {
                    let names: Vec<&str> = segments.iter().map(|(s, _)| s.as_str()).collect();
                    matches!(
                        names.as_slice(),
                        ["std", "sync", "mpsc", "channel"]
                            | ["std", "sync", "mpsc", "sync_channel"]
                            | ["std", "thread", "spawn"]
                    )
                };
                if !is_concurrency_shim_path {
                    for (seg, sp) in &segments {
                        if !self.check_vr_ident(seg, *sp) {
                            return None;
                        }
                    }
                }
                if allow_struct_lit && turbofish.is_empty() && *self.peek() == RsTokenKind::LBrace {
                    self.bump();
                    let mut fields = Vec::new();
                    let mut rest = None;
                    while !matches!(self.peek(), RsTokenKind::RBrace | RsTokenKind::Eof) {
                        let before = self.pos;
                        if self.eat(&RsTokenKind::DotDot).is_some() {
                            rest = Some(Box::new(self.parse_expr(true)?));
                            let _ = self.eat(&RsTokenKind::Comma);
                            break;
                        }
                        let (fname, fspan) = self.expect_ident("struct field")?;
                        if self.eat(&RsTokenKind::Colon).is_some() {
                            let val = self.parse_expr(true)?;
                            let fend = self.prev_span();
                            fields.push((fname, Some(val), fspan.merge(fend)));
                        } else {
                            fields.push((fname, None, fspan));
                        }
                        if self.eat(&RsTokenKind::Comma).is_some() {
                            continue;
                        }
                        if *self.peek() == RsTokenKind::DotDot {
                            continue;
                        }
                        if self.pos == before {
                            break;
                        }
                        break;
                    }
                    let rb = self.expect_tok(&RsTokenKind::RBrace, "}")?;
                    return Some(Expr::StructLit {
                        roots: Vec::new(),
                        path: segments,
                        fields,
                        rest,
                        span: start.merge(rb),
                    });
                }
                if segments.len() == 1 && turbofish.is_empty() {
                    Some(Expr::Ident {
                        name: first,
                        span: first_span,
                    })
                } else {
                    Some(Expr::Path {
                        roots: Vec::new(),
                        segments,
                        turbofish,
                        span: start.merge(end),
                    })
                }
            }
            _ => {
                self.unsupported("unsupported Rust expression", start);
                None
            }
        }
    }
}

fn merge_where_clauses(
    mut inline_preds: Vec<WherePredicate>,
    explicit_wc: Option<WhereClause>,
) -> Option<WhereClause> {
    if inline_preds.is_empty() {
        return explicit_wc;
    }
    match explicit_wc {
        Some(mut wc) => {
            let start = inline_preds.first().map_or(wc.span, where_predicate_span);
            let end = wc.span;
            inline_preds.extend(wc.predicates);
            wc.predicates = inline_preds;
            wc.span = start.merge(end);
            Some(wc)
        }
        None => {
            let start = inline_preds.first().map(where_predicate_span)?;
            let end = inline_preds.last().map(where_predicate_span)?;
            Some(WhereClause {
                predicates: inline_preds,
                span: start.merge(end),
            })
        }
    }
}

fn where_predicate_span(p: &WherePredicate) -> Span {
    match p {
        WherePredicate::Implements { span, .. }
        | WherePredicate::LifetimeOutlives { span, .. }
        | WherePredicate::TypeOutlives { span, .. } => *span,
    }
}

fn unwrap_synthetic_header_paren(expr: Expr) -> Expr {
    match expr {
        Expr::Paren { inner, .. } if contains_bare_struct_lit(&inner) => *inner,
        other => other,
    }
}

fn unwrap_synthetic_chain_term_paren(expr: Expr) -> Expr {
    match expr {
        Expr::Paren { inner, .. }
            if contains_bare_struct_lit(&inner)
                && !matches!(
                    inner.as_ref(),
                    Expr::Binary {
                        op: BinaryOp::Or | BinaryOp::And,
                        ..
                    } | Expr::Range { .. }
                ) =>
        {
            *inner
        }
        other => other,
    }
}

fn unwrap_synthetic_let_else_paren(expr: Expr) -> Expr {
    match expr {
        Expr::Paren { inner, .. } if needs_let_else_init_parens(&inner) => *inner,
        other => other,
    }
}

fn match_has_any_yield(m: &MatchStmt) -> bool {
    m.arms.iter().any(|a| match &a.body {
        CaseArmBody::Expr(_) => true,
        CaseArmBody::Block { yield_expr, .. } => yield_expr.is_some(),
    })
}

fn block_expr_yields_value(b: &BlockExpr) -> bool {
    b.yield_expr.is_some()
        || b.label
            .as_ref()
            .is_some_and(|(lbl, _)| stmts_have_value_break_for_label(&b.body, lbl))
}

fn stmts_have_value_break_for_label(stmts: &[Stmt], target: &str) -> bool {
    stmts.iter().any(|stmt| match stmt {
        Stmt::Break {
            label: Some((lbl, _)),
            value: Some(_),
            ..
        } => lbl == target,
        Stmt::If(i) => {
            stmts_have_value_break_for_label(&i.then_body, target)
                || i.else_if_branches
                    .iter()
                    .any(|(_, b)| stmts_have_value_break_for_label(b, target))
                || i.else_body
                    .as_deref()
                    .is_some_and(|b| stmts_have_value_break_for_label(b, target))
        }
        Stmt::While(w) => stmts_have_value_break_for_label(&w.body, target),
        Stmt::For(f) => stmts_have_value_break_for_label(&f.body, target),
        Stmt::Loop(l) => stmts_have_value_break_for_label(&l.body, target),
        Stmt::Block(b) => {
            if b.label.as_ref().is_some_and(|(lbl, _)| lbl == target) {
                false
            } else {
                stmts_have_value_break_for_label(&b.body, target)
            }
        }
        Stmt::Using(u) => stmts_have_value_break_for_label(&u.body, target),
        Stmt::Dim(d) => d
            .else_body
            .as_deref()
            .is_some_and(|b| stmts_have_value_break_for_label(b, target)),
        Stmt::Match(m) => m.arms.iter().any(|a| match &a.body {
            CaseArmBody::Block { stmts, .. } => stmts_have_value_break_for_label(stmts, target),
            CaseArmBody::Expr(_) => false,
        }),
        _ => false,
    })
}

const fn peek_rs_assign_op(kind: &RsTokenKind) -> Option<AssignOp> {
    match kind {
        RsTokenKind::Eq => Some(AssignOp::Assign),
        RsTokenKind::PlusEq => Some(AssignOp::AddAssign),
        RsTokenKind::MinusEq => Some(AssignOp::SubAssign),
        RsTokenKind::StarEq => Some(AssignOp::MulAssign),
        RsTokenKind::SlashEq => Some(AssignOp::DivAssign),
        RsTokenKind::PercentEq => Some(AssignOp::RemAssign),
        RsTokenKind::AmpEq => Some(AssignOp::BitAndAssign),
        RsTokenKind::PipeEq => Some(AssignOp::BitOrAssign),
        RsTokenKind::CaretEq => Some(AssignOp::BitXorAssign),
        RsTokenKind::ShlEq => Some(AssignOp::ShlAssign),
        RsTokenKind::ShrEq => Some(AssignOp::ShrAssign),
        _ => None,
    }
}

fn recognize_concurrency_shim(callee: &Expr, args: &[Expr], span: Span) -> Option<Expr> {
    let Expr::Path {
        roots, segments, ..
    } = callee
    else {
        return None;
    };
    if !roots.is_empty() {
        return None;
    }
    let names: Vec<&str> = segments.iter().map(|(s, _)| s.as_str()).collect();
    match names.as_slice() {
        ["std", "sync", "mpsc", "channel"] if args.is_empty() => Some(Expr::Channel {
            capacity: None,
            span,
        }),
        ["std", "sync", "mpsc", "sync_channel"] if args.len() == 1 => Some(Expr::Channel {
            capacity: Some(Box::new(args[0].clone())),
            span,
        }),
        ["std", "thread", "spawn"] if args.len() == 1 => Some(Expr::Spawn {
            inner: Box::new(args[0].clone()),
            span,
        }),
        _ => None,
    }
}

fn cond_has_return(cond: &Condition, check_value: bool) -> bool {
    match cond {
        Condition::Expr(e) => expr_has_return(e, check_value),
        Condition::Chain { terms, .. } => terms.iter().any(|t| match t {
            ConditionTerm::Let { expr, .. } | ConditionTerm::Expr(expr) => {
                expr_has_return(expr, check_value)
            }
        }),
    }
}

fn if_branch_has_return(branch: &IfBranch, check_value: bool) -> bool {
    stmts_have_return(&branch.stmts, check_value)
        || branch
            .yield_expr
            .as_deref()
            .is_some_and(|e| expr_has_return(e, check_value))
}

fn expr_has_return(expr: &Expr, check_value: bool) -> bool {
    match expr {
        Expr::Closure(_) => false,
        Expr::If(i) => {
            cond_has_return(&i.condition, check_value)
                || if_branch_has_return(&i.then_branch, check_value)
                || i.else_if_branches.iter().any(|(c, b)| {
                    cond_has_return(c, check_value) || if_branch_has_return(b, check_value)
                })
                || if_branch_has_return(&i.else_branch, check_value)
        }
        Expr::Match(m) => {
            expr_has_return(&m.scrutinee, check_value)
                || m.arms.iter().any(|a| {
                    a.guard
                        .as_ref()
                        .is_some_and(|g| expr_has_return(g, check_value))
                        || match &a.body {
                            CaseArmBody::Block { stmts, yield_expr } => {
                                stmts_have_return(stmts, check_value)
                                    || yield_expr
                                        .as_deref()
                                        .is_some_and(|e| expr_has_return(e, check_value))
                            }
                            CaseArmBody::Expr(e) => expr_has_return(e, check_value),
                        }
                })
        }
        Expr::Block(b) => {
            stmts_have_return(&b.body, check_value)
                || b.yield_expr
                    .as_deref()
                    .is_some_and(|e| expr_has_return(e, check_value))
        }
        Expr::Binary { left, right, .. } => {
            expr_has_return(left, check_value) || expr_has_return(right, check_value)
        }
        Expr::Cast { expr, .. } => expr_has_return(expr, check_value),
        Expr::Unary { inner, .. }
        | Expr::Paren { inner, .. }
        | Expr::Borrow { inner, .. }
        | Expr::Move { inner, .. }
        | Expr::Spawn { inner, .. }
        | Expr::Await { inner, .. }
        | Expr::Try { inner, .. } => expr_has_return(inner, check_value),
        Expr::Field { base, .. } => expr_has_return(base, check_value),
        Expr::Index {
            receiver, index, ..
        } => expr_has_return(receiver, check_value) || expr_has_return(index, check_value),
        Expr::Call { callee, args, .. } => {
            expr_has_return(callee, check_value)
                || args.iter().any(|a| expr_has_return(a, check_value))
        }
        Expr::MethodCall { receiver, args, .. } => {
            expr_has_return(receiver, check_value)
                || args.iter().any(|a| expr_has_return(a, check_value))
        }
        Expr::Tuple { elems, .. } | Expr::ArrayLit { elems, .. } => {
            elems.iter().any(|e| expr_has_return(e, check_value))
        }
        Expr::ArrayRepeat { value, .. } => expr_has_return(value, check_value),
        Expr::StructLit { fields, rest, .. } => {
            fields.iter().any(|(_, val, _)| {
                val.as_ref()
                    .is_some_and(|v| expr_has_return(v, check_value))
            }) || rest
                .as_deref()
                .is_some_and(|r| expr_has_return(r, check_value))
        }
        Expr::Range { start, end, .. } => {
            start
                .as_deref()
                .is_some_and(|s| expr_has_return(s, check_value))
                || end
                    .as_deref()
                    .is_some_and(|e| expr_has_return(e, check_value))
        }
        Expr::Channel { capacity, .. } => capacity
            .as_deref()
            .is_some_and(|c| expr_has_return(c, check_value)),
        Expr::Ident { .. } | Expr::Path { .. } | Expr::Literal { .. } | Expr::OpaqueMacro(_) => {
            false
        }
    }
}

fn stmts_have_return(stmts: &[Stmt], check_value: bool) -> bool {
    stmts.iter().any(|stmt| match stmt {
        Stmt::Return { value, .. } => {
            if check_value {
                value.is_some()
            } else {
                value.is_none()
            }
        }
        Stmt::Dim(d) => {
            d.value
                .as_ref()
                .is_some_and(|v| expr_has_return(v, check_value))
                || d.else_body
                    .as_deref()
                    .is_some_and(|b| stmts_have_return(b, check_value))
        }
        Stmt::Assign { target, value, .. } => {
            expr_has_return(target, check_value) || expr_has_return(value, check_value)
        }
        Stmt::Expr { expr, .. } => expr_has_return(expr, check_value),
        Stmt::Break { value, .. } => value
            .as_ref()
            .is_some_and(|v| expr_has_return(v, check_value)),
        Stmt::Use(_) | Stmt::Const(_) | Stmt::Static(_) => false,
        Stmt::Continue { .. } => false,
        Stmt::If(i) => {
            cond_has_return(&i.condition, check_value)
                || stmts_have_return(&i.then_body, check_value)
                || i.else_if_branches.iter().any(|(c, b)| {
                    cond_has_return(c, check_value) || stmts_have_return(b, check_value)
                })
                || i.else_body
                    .as_deref()
                    .is_some_and(|b| stmts_have_return(b, check_value))
        }
        Stmt::While(w) => {
            cond_has_return(&w.condition, check_value) || stmts_have_return(&w.body, check_value)
        }
        Stmt::For(f) => {
            expr_has_return(&f.iter, check_value) || stmts_have_return(&f.body, check_value)
        }
        Stmt::Loop(l) => stmts_have_return(&l.body, check_value),
        Stmt::Block(b) => stmts_have_return(&b.body, check_value),
        Stmt::Using(u) => {
            expr_has_return(&u.target, check_value) || stmts_have_return(&u.body, check_value)
        }
        Stmt::Match(m) => {
            expr_has_return(&m.scrutinee, check_value)
                || m.arms.iter().any(|a| {
                    a.guard
                        .as_ref()
                        .is_some_and(|g| expr_has_return(g, check_value))
                        || match &a.body {
                            CaseArmBody::Block { stmts, yield_expr } => {
                                stmts_have_return(stmts, check_value)
                                    || yield_expr
                                        .as_deref()
                                        .is_some_and(|e| expr_has_return(e, check_value))
                            }
                            CaseArmBody::Expr(e) => expr_has_return(e, check_value),
                        }
                })
        }
    })
}

fn stmts_have_value_return(stmts: &[Stmt]) -> bool {
    stmts_have_return(stmts, true)
}

fn stmts_have_bare_return(stmts: &[Stmt]) -> bool {
    stmts_have_return(stmts, false)
}

const fn peek_rs_binary_op(kind: &RsTokenKind) -> Option<(BinaryOp, u8)> {
    match kind {
        RsTokenKind::PipePipe => Some((BinaryOp::Or, 1)),
        RsTokenKind::AmpAmp => Some((BinaryOp::And, 2)),
        RsTokenKind::EqEq => Some((BinaryOp::Eq, 3)),
        RsTokenKind::NotEq => Some((BinaryOp::NotEq, 3)),
        RsTokenKind::Lt => Some((BinaryOp::Lt, 3)),
        RsTokenKind::Le => Some((BinaryOp::Le, 3)),
        RsTokenKind::Gt => Some((BinaryOp::Gt, 3)),
        RsTokenKind::Ge => Some((BinaryOp::Ge, 3)),
        RsTokenKind::Pipe => Some((BinaryOp::BitOr, 4)),
        RsTokenKind::Caret => Some((BinaryOp::BitXor, 5)),
        RsTokenKind::Amp => Some((BinaryOp::BitAnd, 6)),
        RsTokenKind::Shl => Some((BinaryOp::Shl, 7)),
        RsTokenKind::Shr => Some((BinaryOp::Shr, 7)),
        RsTokenKind::Plus => Some((BinaryOp::Add, 8)),
        RsTokenKind::Minus => Some((BinaryOp::Sub, 8)),
        RsTokenKind::Star => Some((BinaryOp::Mul, 9)),
        RsTokenKind::Slash => Some((BinaryOp::Div, 9)),
        RsTokenKind::Percent => Some((BinaryOp::Rem, 9)),
        _ => None,
    }
}
