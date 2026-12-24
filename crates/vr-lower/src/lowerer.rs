use vr_spans::{
    Diagnostic, DiagnosticOrigin, SPAN_MAP_SCHEMA_VERSION, SegmentKind, Span, SpanMap,
    SpanMapHeader, SpanSegment, digest_bytes,
};
use vr_syntax::{
    ArrayLength, AssignOp, AstModule, BinaryOp, BlockExpr, BlockStmt, CaseArm, CaseArmBody,
    ClosureExpr, ClosureKind, Condition, ConditionTerm, ConstDecl, DimStmt, EnumDecl, Expr,
    ForStmt, FunctionDecl, FunctionSig, GenericParam, GenericParams, IfBranch, IfExpr, IfStmt,
    ImplBound, ImplDecl, ImplItem, Item, LoopStmt, MacroDelim, MatchStmt, ModuleDecl, OpaqueAttr,
    OpaqueMacro, Param, PathRootKind, Pattern, SelfKind, StaticDecl, Stmt, StructDecl, SubDecl,
    SubSig, TraitDecl, TraitItem, TypeAliasDecl, TypeExpr, UnaryOp, UseDecl, UsePath, UseTree,
    UsingStmt, VariantPayload, Visibility, WhereClause, WherePredicate, WhileStmt, lower_ident,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LowerOutput {
    pub rs_source: String,
    pub span_map: SpanMap,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LowerError {
    pub diagnostics: Vec<Diagnostic>,
}

/// Deterministic `.vr` AST -> `.rs` + `SpanMap` lowerer.
#[derive(Debug, Default)]
pub struct Lowerer;

impl Lowerer {
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// Lowers a parsed `AstModule` into idiomatic Rust source and a validated `SpanMap`.
    ///
    /// # Errors
    /// Returns `LowerError` if lowering encounters an invalid construct or span-map violation.
    pub fn lower_module(
        &self,
        vr_source: &str,
        module: &AstModule,
    ) -> Result<LowerOutput, LowerError> {
        let mut emitter = RsEmitter::new(vr_source);
        emitter.emit_module(module);
        emitter.finish(vr_source)
    }
}

struct RsEmitter<'a> {
    source: &'a str,
    out: String,
    segments: Vec<SpanSegment>,
    diagnostics: Vec<Diagnostic>,
    source_len: usize,
    indent: usize,
}

impl<'a> RsEmitter<'a> {
    fn new(source: &'a str) -> Self {
        Self {
            source,
            out: String::new(),
            segments: Vec::new(),
            diagnostics: Vec::new(),
            source_len: source.len(),
            indent: 0,
        }
    }

    fn push_seg(&mut self, text: &str, orig: Span, kind: SegmentKind) {
        if text.is_empty() {
            return;
        }
        let gen_start = self.out.len();
        self.out.push_str(text);
        let gen_end = self.out.len();
        let clamped = orig.clamp_to(self.source_len);
        self.segments.push(SpanSegment {
            gen_start,
            gen_end,
            orig_start: clamped.start,
            orig_end: clamped.end,
            kind,
            anchor_start: clamped.start,
        });
    }

    fn push_synth(&mut self, text: &str, anchor: usize) {
        if text.is_empty() {
            return;
        }
        let gen_start = self.out.len();
        self.out.push_str(text);
        let gen_end = self.out.len();
        let clamped_anchor = anchor.min(self.source_len);
        self.segments.push(SpanSegment {
            gen_start,
            gen_end,
            orig_start: clamped_anchor,
            orig_end: clamped_anchor,
            kind: SegmentKind::Synthetic,
            anchor_start: clamped_anchor,
        });
    }

    fn push_indent(&mut self, anchor: usize) {
        if self.indent > 0 {
            let spaces = "    ".repeat(self.indent);
            self.push_synth(&spaces, anchor);
        }
    }

    fn finish(self, vr_source: &str) -> Result<LowerOutput, LowerError> {
        if !self.diagnostics.is_empty() {
            return Err(LowerError {
                diagnostics: self.diagnostics,
            });
        }
        let header = SpanMapHeader {
            schema_version: SPAN_MAP_SCHEMA_VERSION,
            source_digest: digest_bytes(vr_source.as_bytes()),
            lowered_digest: digest_bytes(self.out.as_bytes()),
            source_len: vr_source.len(),
            rs_len: self.out.len(),
        };
        let span_map = SpanMap::new(header, self.segments).map_err(|err| LowerError {
            diagnostics: vec![
                Diagnostic::error(
                    DiagnosticOrigin::Lower,
                    format!("internal span map validation failed: {err:?}"),
                    Span::point(0),
                )
                .with_code("VR2001"),
            ],
        })?;
        Ok(LowerOutput {
            rs_source: self.out,
            span_map,
        })
    }

    fn emit_spanned_docs(&mut self, docs: &[(String, Span)]) {
        for (doc, span) in docs {
            self.push_indent(span.start);
            self.push_seg(doc, *span, SegmentKind::Copied);
            self.push_synth("\n", span.end);
        }
    }

    fn emit_docs(&mut self, docs: &[String], anchor: usize) {
        for doc in docs {
            self.push_indent(anchor);
            self.push_synth(doc, anchor);
            self.push_synth("\n", anchor);
        }
    }

    fn emit_module(&mut self, module: &AstModule) {
        self.emit_docs(&module.inner_docs, module.span.start);
        for attr in &module.inner_attrs {
            self.emit_attr(attr);
            self.push_synth("\n", attr.span.end);
        }
        for (idx, item) in module.items.iter().enumerate() {
            if idx > 0 {
                self.push_synth("\n", item_span(item).start);
            }
            self.emit_item(item);
        }
    }

    fn emit_attr(&mut self, attr: &OpaqueAttr) {
        if let Some(reason) = vr_syntax::opaque_guard::validate_opaque_attr(&attr.raw_tokens) {
            self.diagnostics.push(
                Diagnostic::error(DiagnosticOrigin::Lower, reason, attr.span).with_code("VR2003"),
            );
            return;
        }
        self.push_indent(attr.span.start);
        let prefix = if attr.is_inner { "#![" } else { "#[" };
        let rendered = format!("{prefix}{}]", attr.raw_tokens);
        self.push_seg(&rendered, attr.span, SegmentKind::Opaque);
    }

    fn emit_macro(&mut self, mac: &OpaqueMacro) {
        if let Some(reason) =
            vr_syntax::opaque_guard::validate_opaque_macro(&mac.path, &mac.raw_tokens)
        {
            self.diagnostics.push(
                Diagnostic::error(DiagnosticOrigin::Lower, reason, mac.span).with_code("VR2003"),
            );
            return;
        }
        let path = mac
            .path
            .iter()
            .map(|seg| lower_ident(seg))
            .collect::<Vec<_>>()
            .join("::");
        let (open, close) = match mac.delim {
            MacroDelim::Paren => ("(", ")"),
            MacroDelim::Bracket => ("[", "]"),
            MacroDelim::Brace => ("{", "}"),
        };
        let rendered = format!("{path}!{open}{}{close}", mac.raw_tokens);
        self.push_seg(&rendered, mac.span, SegmentKind::Opaque);
    }

    fn emit_ident(&mut self, name: &str, orig_span: Span) {
        let lowered = lower_ident(name);
        let kind = if self.source.get(orig_span.start..orig_span.end) == Some(lowered.as_str()) {
            SegmentKind::Copied
        } else {
            SegmentKind::Rewritten
        };
        self.push_seg(&lowered, orig_span, kind);
    }

    fn emit_path_roots(&mut self, roots: &[(PathRootKind, Span)]) {
        for (root, root_span) in roots {
            let text = root.as_str();
            let kind = if self.source.get(root_span.start..root_span.end) == Some(text) {
                SegmentKind::Copied
            } else {
                SegmentKind::Rewritten
            };
            self.push_seg(text, *root_span, kind);
            self.push_synth("::", root_span.end);
        }
    }

    fn emit_visibility(&mut self, vis: &Visibility, span: Span) {
        match vis {
            Visibility::Private => {}
            Visibility::Public => self.push_seg("pub ", span, SegmentKind::Rewritten),
            Visibility::PublicCrate => {
                self.push_seg("pub(crate) ", span, SegmentKind::Rewritten);
            }
            Visibility::PublicSuper => {
                self.push_seg("pub(super) ", span, SegmentKind::Rewritten);
            }
            Visibility::PublicIn {
                roots,
                segments,
                span: vspan,
            } => {
                self.push_seg("pub(in ", *vspan, SegmentKind::Rewritten);
                self.emit_path_roots(roots);
                for (i, (seg, seg_span)) in segments.iter().enumerate() {
                    if i > 0 {
                        self.push_synth("::", seg_span.start);
                    }
                    self.emit_ident(seg, *seg_span);
                }
                self.push_seg(") ", *vspan, SegmentKind::Rewritten);
            }
        }
    }

    fn emit_item(&mut self, item: &Item) {
        match item {
            Item::Use(u) => self.emit_use(u),
            Item::Module(m) => self.emit_module_decl(m),
            Item::TypeAlias(t) => self.emit_type_alias(t),
            Item::Const(c) => self.emit_const(c),
            Item::Static(s) => self.emit_static(s),
            Item::Function(f) => self.emit_function(f),
            Item::Sub(s) => self.emit_sub(s),
            Item::Struct(st) => self.emit_struct(st),
            Item::Enum(en) => self.emit_enum(en),
            Item::Trait(tr) => self.emit_trait(tr),
            Item::Impl(im) => self.emit_impl(im),
            Item::OpaqueMacro(m) => {
                self.push_indent(m.span.start);
                self.emit_macro(m);
                match m.delim {
                    MacroDelim::Paren | MacroDelim::Bracket => {
                        self.push_synth(";\n", m.span.end);
                    }
                    MacroDelim::Brace => {
                        self.push_synth("\n", m.span.end);
                    }
                }
            }
        }
    }

    fn emit_use(&mut self, u: &UseDecl) {
        self.emit_docs(&u.docs, u.span.start);
        for attr in &u.attrs {
            self.emit_attr(attr);
            self.push_synth("\n", attr.span.end);
        }
        self.push_indent(u.span.start);
        self.emit_visibility(&u.visibility, u.span);
        self.push_seg("use ", u.span, SegmentKind::Rewritten);
        self.emit_use_tree(&u.tree);
        self.push_synth(";\n", u.span.end);
    }

    fn emit_module_decl(&mut self, m: &ModuleDecl) {
        self.emit_docs(&m.docs, m.span.start);
        for attr in &m.attrs {
            self.emit_attr(attr);
            self.push_synth("\n", attr.span.end);
        }
        self.push_indent(m.span.start);
        self.emit_visibility(&m.visibility, m.span);
        self.push_seg("mod ", m.module_kw_span, SegmentKind::Rewritten);
        self.emit_ident(&m.name, m.name_span);
        if let Some(items) = &m.items {
            self.push_synth(" {\n", m.name_span.end);
            self.indent += 1;
            for (idx, item) in items.iter().enumerate() {
                if idx > 0 {
                    self.push_synth("\n", item_span(item).start);
                }
                self.emit_item(item);
            }
            self.indent = self.indent.saturating_sub(1);
            self.push_indent(m.span.end);
            self.push_synth("}\n", m.span.end);
        } else {
            self.push_synth(";\n", m.span.end);
        }
    }

    fn emit_type_alias(&mut self, t: &TypeAliasDecl) {
        self.emit_docs(&t.docs, t.span.start);
        for attr in &t.attrs {
            self.emit_attr(attr);
            self.push_synth("\n", attr.span.end);
        }
        self.push_indent(t.span.start);
        self.emit_visibility(&t.visibility, t.span);
        self.push_seg("type ", t.span, SegmentKind::Rewritten);
        self.emit_ident(&t.name, t.name_span);
        if let Some(generics) = &t.generics {
            self.emit_generics(generics);
        }
        if let Some(wc) = &t.where_clause {
            self.emit_where(wc);
        }
        self.push_synth(" = ", t.span.start);
        self.emit_type(&t.ty);
        self.push_synth(";\n", t.span.end);
    }

    fn emit_const(&mut self, c: &ConstDecl) {
        self.emit_docs(&c.docs, c.span.start);
        for attr in &c.attrs {
            self.emit_attr(attr);
            self.push_synth("\n", attr.span.end);
        }
        self.push_indent(c.span.start);
        self.emit_visibility(&c.visibility, c.span);
        self.push_seg("const ", c.span, SegmentKind::Rewritten);
        self.emit_ident(&c.name, c.name_span);
        self.push_synth(": ", c.name_span.end);
        self.emit_type(&c.ty);
        self.push_synth(" = ", c.span.start);
        self.emit_expr(&c.value);
        self.push_synth(";\n", c.span.end);
    }

    fn emit_static(&mut self, s: &StaticDecl) {
        self.emit_docs(&s.docs, s.span.start);
        for attr in &s.attrs {
            self.emit_attr(attr);
            self.push_synth("\n", attr.span.end);
        }
        self.push_indent(s.span.start);
        self.emit_visibility(&s.visibility, s.span);
        self.push_seg("static ", s.span, SegmentKind::Rewritten);
        self.emit_ident(&s.name, s.name_span);
        self.push_synth(": ", s.name_span.end);
        self.emit_type(&s.ty);
        self.push_synth(" = ", s.span.start);
        self.emit_expr(&s.value);
        self.push_synth(";\n", s.span.end);
    }

    fn emit_array_length(&mut self, len: &ArrayLength) {
        match len {
            ArrayLength::IntegerLit { raw, span } => {
                self.push_seg(raw, *span, SegmentKind::Copied);
            }
            ArrayLength::Path { expr, .. } | ArrayLength::Expr { expr, .. } => self.emit_expr(expr),
        }
    }

    fn emit_use_path(&mut self, p: &UsePath) {
        self.emit_path_roots(&p.roots);
        for (i, (seg, seg_span)) in p.segments.iter().enumerate() {
            if i > 0 {
                self.push_synth("::", seg_span.start);
            }
            self.emit_ident(seg, *seg_span);
        }
    }

    fn emit_use_tree(&mut self, tree: &UseTree) {
        match tree {
            UseTree::Path(p) => self.emit_use_path(p),
            UseTree::Alias {
                path,
                alias,
                alias_span,
                span,
            } => {
                self.emit_use_path(path);
                self.push_seg(" as ", *span, SegmentKind::Rewritten);
                self.emit_ident(alias, *alias_span);
            }
            UseTree::Glob { prefix, span } => {
                self.emit_use_path(prefix);
                if !prefix.segments.is_empty() {
                    self.push_synth("::", span.start);
                }
                self.push_seg("*", *span, SegmentKind::Rewritten);
            }
            UseTree::SelfRef { alias, span } => {
                let kind =
                    if alias.is_none() && self.source.get(span.start..span.end) == Some("self") {
                        SegmentKind::Copied
                    } else {
                        SegmentKind::Rewritten
                    };
                self.push_seg("self", *span, kind);
                if let Some((a, a_span)) = alias {
                    self.push_seg(" as ", *span, SegmentKind::Rewritten);
                    self.emit_ident(a, *a_span);
                }
            }
            UseTree::Group {
                prefix,
                items,
                span,
            } => {
                if let Some(p) = prefix {
                    self.emit_use_path(p);
                    if !p.segments.is_empty() {
                        self.push_synth("::", span.start);
                    }
                }
                self.push_synth("{", span.start);
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        self.push_synth(", ", span.start);
                    }
                    self.emit_use_tree(item);
                }
                self.push_synth("}", span.end);
            }
        }
    }

    fn emit_generics(&mut self, generics: &GenericParams) {
        self.push_synth("<", generics.span.start);
        for (i, param) in generics.params.iter().enumerate() {
            if i > 0 {
                self.push_synth(", ", generics.span.start);
            }
            match param {
                GenericParam::Lifetime { name, span } => {
                    self.push_seg(&format!("'{name}"), *span, SegmentKind::Rewritten);
                }
                GenericParam::Type { name, span } => {
                    self.emit_ident(name, *span);
                }
            }
        }
        self.push_synth(">", generics.span.end);
    }

    fn emit_where(&mut self, wc: &WhereClause) {
        self.push_seg(" where ", wc.span, SegmentKind::Rewritten);
        for (i, pred) in wc.predicates.iter().enumerate() {
            if i > 0 {
                self.push_synth(", ", wc.span.start);
            }
            match pred {
                WherePredicate::Implements {
                    target,
                    bounds,
                    span,
                } => {
                    self.push_seg(&lower_ident(target), *span, SegmentKind::Rewritten);
                    self.push_synth(": ", span.start);
                    for (bi, bound) in bounds.iter().enumerate() {
                        if bi > 0 {
                            self.push_synth(" + ", span.start);
                        }
                        self.emit_type(bound);
                    }
                }
                WherePredicate::TypeOutlives {
                    target,
                    lifetime,
                    span,
                } => {
                    self.push_seg(
                        &format!("{}: '{lifetime}", lower_ident(target)),
                        *span,
                        SegmentKind::Rewritten,
                    );
                }
                WherePredicate::LifetimeOutlives {
                    longer,
                    shorter,
                    span,
                } => {
                    self.push_seg(
                        &format!("'{longer}: '{shorter}"),
                        *span,
                        SegmentKind::Rewritten,
                    );
                }
            }
        }
    }

    fn emit_params(&mut self, params: &[Param], anchor: usize) {
        self.push_synth("(", anchor);
        for (i, param) in params.iter().enumerate() {
            if i > 0 {
                self.push_synth(", ", anchor);
            }
            match param {
                Param::SelfParam { kind, span } => {
                    let s = match kind {
                        SelfKind::Owned => "self",
                        SelfKind::OwnedMut => "mut self",
                        SelfKind::Borrow => "&self",
                        SelfKind::BorrowMut => "&mut self",
                    };
                    self.push_seg(s, *span, SegmentKind::Rewritten);
                }
                Param::Typed { pattern, ty, span } => {
                    self.emit_pattern(pattern);
                    self.push_synth(": ", span.start);
                    self.emit_type(ty);
                }
            }
        }
        self.push_synth(")", anchor);
    }

    fn emit_function(&mut self, f: &FunctionDecl) {
        self.emit_docs(&f.docs, f.span.start);
        for attr in &f.attrs {
            self.emit_attr(attr);
            self.push_synth("\n", attr.span.end);
        }
        self.push_indent(f.span.start);
        self.emit_visibility(&f.visibility, f.span);
        if f.is_const {
            self.push_seg("const ", f.span, SegmentKind::Rewritten);
        }
        if f.is_async {
            self.push_seg("async ", f.span, SegmentKind::Rewritten);
        }
        self.push_seg("fn ", f.span, SegmentKind::Rewritten);
        self.emit_ident(&f.name, f.name_span);
        if let Some(generics) = &f.generics {
            self.emit_generics(generics);
        }
        self.emit_params(&f.params, f.name_span.end);
        self.push_synth(" -> ", f.returns_span.start);
        self.emit_type(&f.return_type);
        if let Some(wc) = &f.where_clause {
            self.emit_where(wc);
        }
        self.push_synth(" {\n", f.span.start);
        self.indent += 1;
        for stmt in &f.body {
            self.emit_stmt(stmt);
        }
        self.indent = self.indent.saturating_sub(1);
        self.push_indent(f.span.end);
        self.push_synth("}\n", f.span.end);
    }

    fn emit_function_sig(&mut self, f: &FunctionSig) {
        self.emit_docs(&f.docs, f.span.start);
        for attr in &f.attrs {
            self.emit_attr(attr);
            self.push_synth("\n", attr.span.end);
        }
        self.push_indent(f.span.start);
        if f.is_async {
            self.push_seg("async ", f.span, SegmentKind::Rewritten);
        }
        self.push_seg("fn ", f.span, SegmentKind::Rewritten);
        self.emit_ident(&f.name, f.name_span);
        if let Some(generics) = &f.generics {
            self.emit_generics(generics);
        }
        self.emit_params(&f.params, f.name_span.end);
        self.push_synth(" -> ", f.returns_span.start);
        self.emit_type(&f.return_type);
        if let Some(wc) = &f.where_clause {
            self.emit_where(wc);
        }
        self.push_synth(";\n", f.span.end);
    }

    fn emit_sub(&mut self, s: &SubDecl) {
        self.emit_docs(&s.docs, s.span.start);
        for attr in &s.attrs {
            self.emit_attr(attr);
            self.push_synth("\n", attr.span.end);
        }
        self.push_indent(s.span.start);
        self.emit_visibility(&s.visibility, s.span);
        if s.is_const {
            self.push_seg("const ", s.span, SegmentKind::Rewritten);
        }
        if s.is_async {
            self.push_seg("async ", s.span, SegmentKind::Rewritten);
        }
        self.push_seg("fn ", s.span, SegmentKind::Rewritten);
        self.emit_ident(&s.name, s.name_span);
        if let Some(generics) = &s.generics {
            self.emit_generics(generics);
        }
        self.emit_params(&s.params, s.span.start);
        if let Some(wc) = &s.where_clause {
            self.emit_where(wc);
        }
        self.push_synth(" {\n", s.span.start);
        self.indent += 1;
        for stmt in &s.body {
            self.emit_stmt(stmt);
        }
        self.indent = self.indent.saturating_sub(1);
        self.push_indent(s.span.end);
        self.push_synth("}\n", s.span.end);
    }

    fn emit_sub_sig(&mut self, s: &SubSig) {
        self.emit_docs(&s.docs, s.span.start);
        for attr in &s.attrs {
            self.emit_attr(attr);
            self.push_synth("\n", attr.span.end);
        }
        self.push_indent(s.span.start);
        if s.is_async {
            self.push_seg("async ", s.span, SegmentKind::Rewritten);
        }
        self.push_seg("fn ", s.span, SegmentKind::Rewritten);
        self.emit_ident(&s.name, s.name_span);
        if let Some(generics) = &s.generics {
            self.emit_generics(generics);
        }
        self.emit_params(&s.params, s.span.start);
        if let Some(wc) = &s.where_clause {
            self.emit_where(wc);
        }
        self.push_synth(";\n", s.span.end);
    }

    fn emit_struct(&mut self, st: &StructDecl) {
        self.emit_docs(&st.docs, st.span.start);
        for attr in &st.attrs {
            self.emit_attr(attr);
            self.push_synth("\n", attr.span.end);
        }
        self.push_indent(st.span.start);
        self.emit_visibility(&st.visibility, st.span);
        self.push_seg("struct ", st.span, SegmentKind::Rewritten);
        self.push_seg(&lower_ident(&st.name), st.span, SegmentKind::Rewritten);
        if let Some(generics) = &st.generics {
            self.emit_generics(generics);
        }
        if let Some(wc) = &st.where_clause {
            self.emit_where(wc);
        }
        self.push_synth(" {\n", st.span.start);
        self.indent += 1;
        for field in &st.fields {
            self.emit_spanned_docs(&field.docs);
            for attr in &field.attrs {
                self.emit_attr(attr);
                self.push_synth("\n", attr.span.end);
            }
            self.push_indent(field.span.start);
            self.emit_visibility(&field.visibility, field.span);
            self.push_seg(
                &lower_ident(&field.name),
                field.span,
                SegmentKind::Rewritten,
            );
            self.push_synth(": ", field.span.start);
            self.emit_type(&field.ty);
            self.push_synth(",\n", field.span.end);
        }
        self.indent = self.indent.saturating_sub(1);
        self.push_indent(st.span.end);
        self.push_synth("}\n", st.span.end);
    }

    fn emit_enum(&mut self, en: &EnumDecl) {
        self.emit_docs(&en.docs, en.span.start);
        for attr in &en.attrs {
            self.emit_attr(attr);
            self.push_synth("\n", attr.span.end);
        }
        self.push_indent(en.span.start);
        self.emit_visibility(&en.visibility, en.span);
        self.push_seg("enum ", en.span, SegmentKind::Rewritten);
        self.push_seg(&lower_ident(&en.name), en.span, SegmentKind::Rewritten);
        if let Some(generics) = &en.generics {
            self.emit_generics(generics);
        }
        if let Some(wc) = &en.where_clause {
            self.emit_where(wc);
        }
        self.push_synth(" {\n", en.span.start);
        self.indent += 1;
        for variant in &en.variants {
            self.emit_spanned_docs(&variant.docs);
            for attr in &variant.attrs {
                self.emit_attr(attr);
                self.push_synth("\n", attr.span.end);
            }
            self.push_indent(variant.span.start);
            self.push_seg(
                &lower_ident(&variant.name),
                variant.span,
                SegmentKind::Rewritten,
            );
            match &variant.payload {
                VariantPayload::Unit => {}
                VariantPayload::Tuple(tys) => {
                    self.push_synth("(", variant.span.start);
                    for (i, ty) in tys.iter().enumerate() {
                        if i > 0 {
                            self.push_synth(", ", variant.span.start);
                        }
                        self.emit_type(ty);
                    }
                    self.push_synth(")", variant.span.end);
                }
                VariantPayload::Struct(fields) => {
                    self.push_synth(" { ", variant.span.start);
                    for (i, field) in fields.iter().enumerate() {
                        if i > 0 {
                            self.push_synth(", ", field.span.start);
                        }
                        self.push_seg(
                            &lower_ident(&field.name),
                            field.span,
                            SegmentKind::Rewritten,
                        );
                        self.push_synth(": ", field.span.start);
                        self.emit_type(&field.ty);
                    }
                    self.push_synth(" }", variant.span.end);
                }
            }
            self.push_synth(",\n", variant.span.end);
        }
        self.indent = self.indent.saturating_sub(1);
        self.push_indent(en.span.end);
        self.push_synth("}\n", en.span.end);
    }

    fn emit_trait(&mut self, tr: &TraitDecl) {
        let has_async_fn = tr.items.iter().any(|item| match item {
            TraitItem::FunctionSig(f) => f.is_async,
            TraitItem::SubSig(s) => s.is_async,
            TraitItem::Function(f) => f.is_async,
            TraitItem::Sub(s) => s.is_async,
            TraitItem::AssocType { .. } => false,
        });
        if has_async_fn {
            self.push_indent(tr.span.start);
            self.push_synth("#[allow(async_fn_in_trait)]\n", tr.span.start);
        }
        self.emit_docs(&tr.docs, tr.span.start);
        for attr in &tr.attrs {
            self.emit_attr(attr);
            self.push_synth("\n", attr.span.end);
        }
        self.push_indent(tr.span.start);
        self.emit_visibility(&tr.visibility, tr.span);
        self.push_seg("trait ", tr.span, SegmentKind::Rewritten);
        self.push_seg(&lower_ident(&tr.name), tr.span, SegmentKind::Rewritten);
        if let Some(generics) = &tr.generics {
            self.emit_generics(generics);
        }
        if let Some(wc) = &tr.where_clause {
            self.emit_where(wc);
        }
        self.push_synth(" {\n", tr.span.start);
        self.indent += 1;
        for item in &tr.items {
            match item {
                TraitItem::AssocType {
                    docs,
                    attrs,
                    name,
                    span,
                } => {
                    self.emit_spanned_docs(docs);
                    for attr in attrs {
                        self.emit_attr(attr);
                        self.push_synth("\n", attr.span.end);
                    }
                    self.push_indent(span.start);
                    self.push_seg(
                        &format!("type {}", lower_ident(name)),
                        *span,
                        SegmentKind::Rewritten,
                    );
                    self.push_synth(";\n", span.end);
                }
                TraitItem::FunctionSig(f) => self.emit_function_sig(f),
                TraitItem::SubSig(s) => self.emit_sub_sig(s),
                TraitItem::Function(f) => self.emit_function(f),
                TraitItem::Sub(s) => self.emit_sub(s),
            }
        }
        self.indent = self.indent.saturating_sub(1);
        self.push_indent(tr.span.end);
        self.push_synth("}\n", tr.span.end);
    }

    fn emit_impl(&mut self, im: &ImplDecl) {
        self.emit_docs(&im.docs, im.span.start);
        for attr in &im.attrs {
            self.emit_attr(attr);
            self.push_synth("\n", attr.span.end);
        }
        self.push_indent(im.span.start);
        self.push_seg("impl", im.span, SegmentKind::Rewritten);
        if let Some(generics) = &im.generics {
            self.emit_generics(generics);
        }
        self.push_synth(" ", im.span.start);
        if let Some(tr) = &im.trait_type {
            self.emit_type(tr);
            self.push_seg(" for ", im.span, SegmentKind::Rewritten);
        }
        self.emit_type(&im.self_type);
        if let Some(wc) = &im.where_clause {
            self.emit_where(wc);
        }
        self.push_synth(" {\n", im.span.start);
        self.indent += 1;
        for item in &im.items {
            match item {
                ImplItem::AssocType {
                    docs,
                    attrs,
                    name,
                    ty,
                    span,
                } => {
                    self.emit_spanned_docs(docs);
                    for attr in attrs {
                        self.emit_attr(attr);
                        self.push_synth("\n", attr.span.end);
                    }
                    self.push_indent(span.start);
                    self.push_seg(
                        &format!("type {} = ", lower_ident(name)),
                        *span,
                        SegmentKind::Rewritten,
                    );
                    self.emit_type(ty);
                    self.push_synth(";\n", span.end);
                }
                ImplItem::Function(f) => self.emit_function(f),
                ImplItem::Sub(s) => self.emit_sub(s),
            }
        }
        self.indent = self.indent.saturating_sub(1);
        self.push_indent(im.span.end);
        self.push_synth("}\n", im.span.end);
    }

    fn emit_stmt(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::Use(u) => self.emit_use(u),
            Stmt::Const(c) => self.emit_const(c),
            Stmt::Static(s) => self.emit_static(s),
            Stmt::Dim(d) => self.emit_dim(d),
            Stmt::Using(u) => self.emit_using(u),
            Stmt::Return { value, span } => {
                self.push_indent(span.start);
                self.push_seg("return", *span, SegmentKind::Rewritten);
                if let Some(expr) = value {
                    self.push_synth(" ", span.start);
                    self.emit_expr(expr);
                }
                self.push_synth(";\n", span.end);
            }
            Stmt::Break { label, value, span } => {
                self.push_indent(span.start);
                self.push_seg("break", *span, SegmentKind::Rewritten);
                if let Some((lbl, lbl_span)) = label {
                    self.push_synth(" '", lbl_span.start);
                    self.push_seg(lbl, *lbl_span, SegmentKind::Copied);
                }
                if let Some(expr) = value {
                    self.push_synth(" ", span.start);
                    self.emit_expr(expr);
                }
                self.push_synth(";\n", span.end);
            }
            Stmt::Continue { label, span } => {
                self.push_indent(span.start);
                self.push_seg("continue", *span, SegmentKind::Rewritten);
                if let Some((lbl, lbl_span)) = label {
                    self.push_synth(" '", lbl_span.start);
                    self.push_seg(lbl, *lbl_span, SegmentKind::Copied);
                }
                self.push_synth(";\n", span.end);
            }
            Stmt::If(i) => self.emit_if(i),
            Stmt::Loop(l) => self.emit_loop(l),
            Stmt::Block(b) => self.emit_block_stmt(b),
            Stmt::While(w) => self.emit_while(w),
            Stmt::For(f) => self.emit_for(f),
            Stmt::Match(m) => self.emit_match(m),
            Stmt::Assign {
                target,
                op,
                value,
                span,
            } => {
                self.push_indent(span.start);
                self.emit_expr(target);
                let op_str = match op {
                    AssignOp::Assign => " = ",
                    AssignOp::AddAssign => " += ",
                    AssignOp::SubAssign => " -= ",
                    AssignOp::MulAssign => " *= ",
                    AssignOp::DivAssign => " /= ",
                    AssignOp::RemAssign => " %= ",
                    AssignOp::BitAndAssign => " &= ",
                    AssignOp::BitOrAssign => " |= ",
                    AssignOp::BitXorAssign => " ^= ",
                    AssignOp::ShlAssign => " <<= ",
                    AssignOp::ShrAssign => " >>= ",
                };
                self.push_seg(op_str, *span, SegmentKind::Rewritten);
                self.emit_expr(value);
                self.push_synth(";\n", span.end);
            }
            Stmt::Expr { expr, span } => {
                self.push_indent(span.start);
                self.emit_expr(expr);
                if matches!(expr, Expr::OpaqueMacro(mac) if mac.delim == MacroDelim::Brace) {
                    self.push_synth("\n", span.end);
                } else {
                    self.push_synth(";\n", span.end);
                }
            }
        }
    }

    fn emit_dim(&mut self, d: &DimStmt) {
        self.push_indent(d.span.start);
        let kw = if d.is_mutable { "let mut " } else { "let " };
        self.push_seg(kw, d.span, SegmentKind::Rewritten);
        self.emit_pattern(&d.pattern);
        if let Some(ty) = &d.ty {
            self.push_synth(": ", d.span.start);
            self.emit_type(ty);
        }
        if let Some(val) = &d.value {
            self.push_synth(" = ", d.span.start);
            let wrap_init = d.else_body.is_some() && needs_let_else_init_parens(val);
            self.emit_expr_with_parens(val, wrap_init);
            if let Some(else_body) = &d.else_body {
                self.push_synth(" else {\n", d.span.start);
                self.indent += 1;
                for stmt in else_body {
                    self.emit_stmt(stmt);
                }
                self.indent = self.indent.saturating_sub(1);
                self.push_indent(d.span.end);
                self.push_synth("};\n", d.span.end);
            } else {
                self.push_synth(";\n", d.span.end);
            }
        } else {
            self.push_synth(";\n", d.span.end);
        }
    }

    fn emit_condition(&mut self, cond: &Condition) {
        match cond {
            Condition::Expr(e) => self.emit_header_expr(e),
            Condition::Chain { terms, .. } => {
                for (i, term) in terms.iter().enumerate() {
                    if i > 0 {
                        self.push_synth(" && ", condition_term_span(term).start);
                    }
                    match term {
                        ConditionTerm::Let {
                            pattern,
                            expr,
                            span,
                        } => {
                            self.push_seg("let ", *span, SegmentKind::Rewritten);
                            self.emit_pattern(pattern);
                            self.push_synth(" = ", span.start);
                            self.emit_header_expr(expr);
                        }
                        ConditionTerm::Expr(e) => self.emit_header_expr(e),
                    }
                }
            }
        }
    }

    fn emit_label_prefix(&mut self, label: &Option<(String, Span)>) {
        if let Some((lbl, lbl_span)) = label {
            self.push_synth("'", lbl_span.start);
            self.push_seg(lbl, *lbl_span, SegmentKind::Copied);
            self.push_synth(": ", lbl_span.end);
        }
    }

    fn emit_using(&mut self, u: &UsingStmt) {
        let target_start = expr_span(&u.target).start;
        self.push_indent(u.span.start);
        self.push_synth("{\n", u.span.start);
        self.indent += 1;
        self.push_indent(u.span.start);
        self.push_synth("let ", u.binding_span.start);
        self.emit_ident(&u.binding, u.binding_span);
        let borrow_op = if u.is_mutable { " = &mut " } else { " = &" };
        self.push_synth(borrow_op, target_start);
        let wrap_target = needs_unary_operand_parens(&u.target);
        self.emit_expr_with_parens(&u.target, wrap_target);
        self.push_synth(";\n", target_start);
        for stmt in &u.body {
            self.emit_stmt(stmt);
        }
        self.indent = self.indent.saturating_sub(1);
        self.push_indent(u.span.end);
        self.push_synth("}\n", u.span.end);
    }

    fn emit_if(&mut self, i: &IfStmt) {
        self.push_indent(i.span.start);
        self.push_seg("if ", i.span, SegmentKind::Rewritten);
        self.emit_condition(&i.condition);
        self.push_synth(" {\n", i.span.start);
        self.indent += 1;
        for stmt in &i.then_body {
            self.emit_stmt(stmt);
        }
        self.indent = self.indent.saturating_sub(1);
        for (cond, body) in &i.else_if_branches {
            self.push_indent(i.span.start);
            self.push_seg("} else if ", i.span, SegmentKind::Rewritten);
            self.emit_condition(cond);
            self.push_synth(" {\n", i.span.start);
            self.indent += 1;
            for stmt in body {
                self.emit_stmt(stmt);
            }
            self.indent = self.indent.saturating_sub(1);
        }
        if let Some(else_body) = &i.else_body {
            self.push_indent(i.span.start);
            self.push_seg("} else {\n", i.span, SegmentKind::Rewritten);
            self.indent += 1;
            for stmt in else_body {
                self.emit_stmt(stmt);
            }
            self.indent = self.indent.saturating_sub(1);
        }
        self.push_indent(i.span.end);
        self.push_synth("}\n", i.span.end);
    }

    fn emit_loop(&mut self, l: &LoopStmt) {
        self.push_indent(l.span.start);
        self.emit_label_prefix(&l.label);
        self.push_seg("loop", l.span, SegmentKind::Rewritten);
        self.push_synth(" {\n", l.span.start);
        self.indent += 1;
        for stmt in &l.body {
            self.emit_stmt(stmt);
        }
        self.indent = self.indent.saturating_sub(1);
        self.push_indent(l.span.end);
        self.push_synth("}\n", l.span.end);
    }

    fn emit_block_stmt(&mut self, b: &BlockStmt) {
        self.push_indent(b.span.start);
        self.emit_label_prefix(&b.label);
        self.push_synth("{\n", b.span.start);
        self.indent += 1;
        for stmt in &b.body {
            self.emit_stmt(stmt);
        }
        self.indent = self.indent.saturating_sub(1);
        self.push_indent(b.span.end);
        self.push_synth("}\n", b.span.end);
    }

    fn emit_while(&mut self, w: &WhileStmt) {
        self.push_indent(w.span.start);
        self.emit_label_prefix(&w.label);
        self.push_seg("while ", w.span, SegmentKind::Rewritten);
        self.emit_condition(&w.condition);
        self.push_synth(" {\n", w.span.start);
        self.indent += 1;
        for stmt in &w.body {
            self.emit_stmt(stmt);
        }
        self.indent = self.indent.saturating_sub(1);
        self.push_indent(w.span.end);
        self.push_synth("}\n", w.span.end);
    }

    fn emit_for(&mut self, f: &ForStmt) {
        self.push_indent(f.span.start);
        self.emit_label_prefix(&f.label);
        self.push_seg("for ", f.span, SegmentKind::Rewritten);
        self.emit_pattern(&f.pattern);
        self.push_seg(" in ", f.span, SegmentKind::Rewritten);
        self.emit_header_expr(&f.iter);
        self.push_synth(" {\n", f.span.start);
        self.indent += 1;
        for stmt in &f.body {
            self.emit_stmt(stmt);
        }
        self.indent = self.indent.saturating_sub(1);
        self.push_indent(f.span.end);
        self.push_synth("}\n", f.span.end);
    }

    fn emit_match(&mut self, m: &MatchStmt) {
        self.push_indent(m.span.start);
        self.push_seg("match ", m.span, SegmentKind::Rewritten);
        self.emit_header_expr(&m.scrutinee);
        self.push_synth(" {\n", m.span.start);
        self.indent += 1;
        for arm in &m.arms {
            self.emit_case_arm(arm);
        }
        self.indent = self.indent.saturating_sub(1);
        self.push_indent(m.span.end);
        self.push_synth("};\n", m.span.end);
    }

    fn emit_case_arm(&mut self, arm: &CaseArm) {
        self.push_indent(arm.span.start);
        self.emit_pattern(&arm.pattern);
        if let Some(guard) = &arm.guard {
            self.push_seg(" if ", arm.span, SegmentKind::Rewritten);
            self.emit_expr(guard);
        }
        match &arm.body {
            CaseArmBody::Block { stmts, yield_expr } => {
                self.push_synth(" => {\n", arm.span.start);
                self.indent += 1;
                for stmt in stmts {
                    self.emit_stmt(stmt);
                }
                if let Some(y) = yield_expr {
                    self.push_indent(expr_span(y).start);
                    self.emit_expr(y);
                    self.push_synth("\n", arm.span.end);
                }
                self.indent = self.indent.saturating_sub(1);
                self.push_indent(arm.span.end);
                self.push_synth("}\n", arm.span.end);
            }
            CaseArmBody::Expr(expr) => {
                self.push_synth(" => ", arm.span.start);
                self.emit_expr(expr);
                self.push_synth(",\n", arm.span.end);
            }
        }
    }

    fn emit_type(&mut self, ty: &TypeExpr) {
        match ty {
            TypeExpr::Unit { span } => {
                self.push_seg("()", *span, SegmentKind::Copied);
            }
            TypeExpr::Never { span } => {
                self.push_seg("!", *span, SegmentKind::Copied);
            }
            TypeExpr::AssocBinding { name, ty, span } => {
                self.emit_ident(name, *span);
                self.push_synth(" = ", span.start);
                self.emit_type(ty);
            }
            TypeExpr::Path {
                roots,
                segments,
                args,
                span,
            } => {
                self.emit_path_roots(roots);
                let lowered_segs: Vec<String> = segments.iter().map(|s| lower_ident(s)).collect();
                self.push_seg(&lowered_segs.join("::"), *span, SegmentKind::Rewritten);
                if !args.is_empty() {
                    self.push_synth("<", span.start);
                    for (i, arg) in args.iter().enumerate() {
                        if i > 0 {
                            self.push_synth(", ", span.start);
                        }
                        self.emit_type(arg);
                    }
                    self.push_synth(">", span.end);
                }
            }
            TypeExpr::Lifetime { name, span } => {
                self.push_seg(&format!("'{name}"), *span, SegmentKind::Rewritten);
            }
            TypeExpr::Borrow {
                lifetime,
                is_mutable,
                inner,
                span,
            } => {
                let mut prefix = String::from("&");
                if let Some(lt) = lifetime {
                    prefix.push('\'');
                    prefix.push_str(lt);
                    prefix.push(' ');
                }
                if *is_mutable {
                    prefix.push_str("mut ");
                }
                self.push_seg(&prefix, *span, SegmentKind::Rewritten);
                let wrap_dyn = matches!(
                    inner.as_ref(),
                    TypeExpr::DynTrait { bounds, .. } if bounds.len() > 1
                );
                if wrap_dyn {
                    self.push_synth("(", span.start);
                    self.emit_type(inner);
                    self.push_synth(")", span.end);
                } else {
                    self.emit_type(inner);
                }
            }
            TypeExpr::Tuple { elems, span } => {
                self.push_synth("(", span.start);
                for (i, elem) in elems.iter().enumerate() {
                    if i > 0 {
                        self.push_synth(", ", span.start);
                    }
                    self.emit_type(elem);
                }
                if elems.len() == 1 {
                    self.push_synth(",", span.end);
                }
                self.push_synth(")", span.end);
            }
            TypeExpr::Slice { elem, span } => {
                self.push_synth("[", span.start);
                self.emit_type(elem);
                self.push_synth("]", span.end);
            }
            TypeExpr::Array { elem, len, span } => {
                self.push_synth("[", span.start);
                self.emit_type(elem);
                self.push_synth("; ", span.start);
                self.emit_array_length(len);
                self.push_synth("]", span.end);
            }
            TypeExpr::ImplTrait { bounds, span } => {
                self.push_seg("impl ", *span, SegmentKind::Rewritten);
                self.emit_trait_bounds(bounds, *span);
            }
            TypeExpr::DynTrait { bounds, span } => {
                self.push_seg("dyn ", *span, SegmentKind::Rewritten);
                self.emit_trait_bounds(bounds, *span);
            }
        }
    }

    fn emit_trait_bounds(&mut self, bounds: &[ImplBound], span: Span) {
        for (i, bound) in bounds.iter().enumerate() {
            if i > 0 {
                self.push_synth(" + ", span.start);
            }
            match bound {
                ImplBound::Lifetime { name, span: bspan } => {
                    self.push_seg(&format!("'{name}"), *bspan, SegmentKind::Rewritten);
                }
                ImplBound::TraitPath { ty, .. } => {
                    self.emit_type(ty);
                }
                ImplBound::FnTrait {
                    kind,
                    args,
                    return_type,
                    span: bspan,
                } => {
                    self.push_seg(kind.as_str(), *bspan, SegmentKind::Rewritten);
                    self.push_synth("(", bspan.start);
                    for (j, arg) in args.iter().enumerate() {
                        if j > 0 {
                            self.push_synth(", ", bspan.start);
                        }
                        self.emit_type(arg);
                    }
                    self.push_synth(")", bspan.end);
                    if let Some(rt) = return_type {
                        self.push_synth(" -> ", bspan.end);
                        self.emit_type(rt);
                    }
                }
            }
        }
    }

    fn emit_pattern(&mut self, pat: &Pattern) {
        match pat {
            Pattern::Wildcard { span } => self.push_seg("_", *span, SegmentKind::Copied),
            Pattern::Rest { span } => self.push_seg("..", *span, SegmentKind::Copied),
            Pattern::Ident {
                is_mutable,
                name,
                span,
            } => {
                if *is_mutable {
                    self.push_seg("mut ", *span, SegmentKind::Rewritten);
                    self.push_seg(&lower_ident(name), *span, SegmentKind::Rewritten);
                } else {
                    self.emit_ident(name, *span);
                }
            }
            Pattern::Ref {
                is_mutable,
                inner,
                span,
            } => {
                if *is_mutable {
                    self.push_seg("&mut ", *span, SegmentKind::Rewritten);
                } else {
                    self.push_seg("&", *span, SegmentKind::Rewritten);
                }
                self.emit_pattern(inner);
            }
            Pattern::Path {
                roots, segments, ..
            } => {
                self.emit_path_roots(roots);
                for (i, (seg, seg_span)) in segments.iter().enumerate() {
                    if i > 0 {
                        self.push_synth("::", seg_span.start);
                    }
                    self.emit_ident(seg, *seg_span);
                }
            }
            Pattern::Literal { raw, span } => self.push_seg(raw, *span, SegmentKind::Copied),
            Pattern::Range {
                start,
                end,
                inclusive,
                span,
            } => {
                let op = if *inclusive { "..=" } else { ".." };
                self.push_seg(&format!("{start}{op}{end}"), *span, SegmentKind::Copied);
            }
            Pattern::Or { pats, span } => {
                for (i, p) in pats.iter().enumerate() {
                    if i > 0 {
                        self.push_synth(" | ", span.start);
                    }
                    self.emit_pattern(p);
                }
            }
            Pattern::Tuple { elems, span } => {
                self.push_synth("(", span.start);
                for (i, elem) in elems.iter().enumerate() {
                    if i > 0 {
                        self.push_synth(", ", span.start);
                    }
                    self.emit_pattern(elem);
                }
                if elems.len() == 1 {
                    self.push_synth(",", span.end);
                }
                self.push_synth(")", span.end);
            }
            Pattern::TupleVariant {
                roots,
                path,
                elems,
                span,
            } => {
                self.emit_path_roots(roots);
                let lowered_segs: Vec<String> = path.iter().map(|s| lower_ident(s)).collect();
                self.push_seg(&lowered_segs.join("::"), *span, SegmentKind::Rewritten);
                self.push_synth("(", span.start);
                for (i, elem) in elems.iter().enumerate() {
                    if i > 0 {
                        self.push_synth(", ", span.start);
                    }
                    self.emit_pattern(elem);
                }
                self.push_synth(")", span.end);
            }
        }
    }

    fn emit_header_expr(&mut self, expr: &Expr) {
        let needs_parens = contains_bare_struct_lit(expr);
        self.emit_expr_with_parens(expr, needs_parens);
    }

    fn emit_postfix_receiver(&mut self, receiver: &Expr) {
        if let Expr::Paren { inner, .. } = receiver
            && matches!(inner.as_ref(), Expr::Spawn { .. })
        {
            self.emit_expr(inner);
            return;
        }
        let wrap = needs_postfix_receiver_parens(receiver);
        self.emit_expr_with_parens(receiver, wrap);
    }

    fn emit_expr_with_parens(&mut self, expr: &Expr, needs_parens: bool) {
        let span = expr_span(expr);
        if needs_parens {
            self.push_synth("(", span.start);
            self.emit_expr(expr);
            self.push_synth(")", span.end);
        } else {
            self.emit_expr(expr);
        }
    }

    fn emit_expr(&mut self, expr: &Expr) {
        match expr {
            Expr::Ident { name, span } => self.emit_ident(name, *span),
            Expr::Path {
                roots,
                segments,
                turbofish,
                ..
            } => {
                self.emit_path_roots(roots);
                for (i, (seg, seg_span)) in segments.iter().enumerate() {
                    if i > 0 {
                        self.push_synth("::", seg_span.start);
                    }
                    self.emit_ident(seg, *seg_span);
                    for (seg_idx, args) in turbofish {
                        if *seg_idx == i {
                            self.emit_turbofish(args, seg_span.end);
                        }
                    }
                }
            }
            Expr::Literal { raw, span } => self.push_seg(raw, *span, SegmentKind::Copied),
            Expr::StructLit {
                roots,
                path,
                fields,
                rest,
                span,
            } => {
                self.emit_path_roots(roots);
                for (i, (seg, seg_span)) in path.iter().enumerate() {
                    if i > 0 {
                        self.push_synth("::", seg_span.start);
                    }
                    self.emit_ident(seg, *seg_span);
                }
                self.push_synth(" { ", span.start);
                for (i, (fname, val, fspan)) in fields.iter().enumerate() {
                    if i > 0 {
                        self.push_synth(", ", fspan.start);
                    }
                    self.push_seg(&lower_ident(fname), *fspan, SegmentKind::Rewritten);
                    if let Some(v) = val {
                        self.push_synth(": ", fspan.start);
                        self.emit_expr(v);
                    }
                }
                if let Some(r) = rest {
                    if !fields.is_empty() {
                        self.push_synth(", ", expr_span(r).start);
                    }
                    self.push_synth("..", expr_span(r).start);
                    self.emit_expr(r);
                }
                self.push_synth(" }", span.end);
            }
            Expr::Index {
                receiver,
                index,
                span,
            } => {
                self.emit_postfix_receiver(receiver);
                self.push_synth("[", span.start);
                self.emit_expr(index);
                self.push_synth("]", span.end);
            }
            Expr::Range {
                start,
                end,
                inclusive,
                span,
            } => {
                if let Some(s_expr) = start {
                    let wrap = matches!(
                        s_expr.as_ref(),
                        Expr::If(_) | Expr::Match(_) | Expr::Block(_)
                    );
                    self.emit_expr_with_parens(s_expr, wrap);
                }
                let op = if *inclusive { "..=" } else { ".." };
                self.push_seg(op, *span, SegmentKind::Rewritten);
                if let Some(e_expr) = end {
                    let wrap = matches!(
                        e_expr.as_ref(),
                        Expr::If(_) | Expr::Match(_) | Expr::Block(_)
                    );
                    self.emit_expr_with_parens(e_expr, wrap);
                }
            }
            Expr::Paren { inner, span } => {
                self.push_synth("(", span.start);
                self.emit_expr(inner);
                self.push_synth(")", span.end);
            }
            Expr::Borrow {
                is_mutable,
                inner,
                span,
            } => {
                let op = if *is_mutable { "&mut " } else { "&" };
                self.push_seg(op, *span, SegmentKind::Rewritten);
                let wrap = needs_unary_operand_parens(inner);
                self.emit_expr_with_parens(inner, wrap);
            }
            Expr::Move { inner, span } => match inner.as_ref() {
                Expr::Closure(closure) => {
                    self.emit_closure_with_move(closure, true, *span);
                }
                _ => {
                    self.diagnostics.push(
                        Diagnostic::error(
                            DiagnosticOrigin::Lower,
                            "Move expression is only valid when wrapping a closure",
                            *span,
                        )
                        .with_code("VR2002"),
                    );
                }
            },
            Expr::Spawn { inner, span } => {
                self.push_seg("std::thread::spawn(", *span, SegmentKind::Rewritten);
                self.emit_expr(inner);
                self.push_synth(")", span.end);
            }
            Expr::Channel { capacity, span } => match capacity {
                None => {
                    self.push_seg("std::sync::mpsc::channel()", *span, SegmentKind::Rewritten);
                }
                Some(cap) => {
                    self.push_seg(
                        "std::sync::mpsc::sync_channel(",
                        *span,
                        SegmentKind::Rewritten,
                    );
                    self.emit_expr(cap);
                    self.push_synth(")", span.end);
                }
            },
            Expr::Await {
                inner, await_span, ..
            } => {
                self.emit_postfix_receiver(inner);
                self.push_seg(".await", *await_span, SegmentKind::Copied);
            }
            Expr::Try {
                inner, qmark_span, ..
            } => {
                self.emit_postfix_receiver(inner);
                self.push_seg("?", *qmark_span, SegmentKind::Copied);
            }
            Expr::Field {
                base,
                field,
                field_span,
                span,
            } => {
                self.emit_postfix_receiver(base);
                self.push_synth(".", span.start);
                self.emit_ident(field, *field_span);
            }
            Expr::Call { callee, args, span } => {
                self.emit_postfix_receiver(callee);
                self.push_synth("(", span.start);
                for (i, arg) in args.iter().enumerate() {
                    if i > 0 {
                        self.push_synth(", ", span.start);
                    }
                    self.emit_expr(arg);
                }
                self.push_synth(")", span.end);
            }
            Expr::MethodCall {
                receiver,
                method,
                method_span,
                turbofish,
                args,
                span,
            } => {
                self.emit_postfix_receiver(receiver);
                self.push_synth(".", span.start);
                self.emit_ident(method, *method_span);
                if !turbofish.is_empty() {
                    self.emit_turbofish(turbofish, method_span.end);
                }
                self.push_synth("(", span.start);
                for (i, arg) in args.iter().enumerate() {
                    if i > 0 {
                        self.push_synth(", ", span.start);
                    }
                    self.emit_expr(arg);
                }
                self.push_synth(")", span.end);
            }
            Expr::Binary {
                left,
                op,
                right,
                span,
            } => {
                let parent_prec = binary_precedence(*op);
                let wrap_left = needs_binary_child_parens(left, parent_prec, false)
                    || (matches!(op, BinaryOp::Lt | BinaryOp::Le | BinaryOp::Shl)
                        && ends_with_cast(left));
                let wrap_right = needs_binary_child_parens(right, parent_prec, true);
                self.emit_expr_with_parens(left, wrap_left);
                let op_str = match op {
                    BinaryOp::Add => " + ",
                    BinaryOp::Sub => " - ",
                    BinaryOp::Mul => " * ",
                    BinaryOp::Div => " / ",
                    BinaryOp::Rem => " % ",
                    BinaryOp::BitAnd => " & ",
                    BinaryOp::BitOr => " | ",
                    BinaryOp::BitXor => " ^ ",
                    BinaryOp::Shl => " << ",
                    BinaryOp::Shr => " >> ",
                    BinaryOp::Eq => " == ",
                    BinaryOp::NotEq => " != ",
                    BinaryOp::Lt => " < ",
                    BinaryOp::Le => " <= ",
                    BinaryOp::Gt => " > ",
                    BinaryOp::Ge => " >= ",
                    BinaryOp::And => " && ",
                    BinaryOp::Or => " || ",
                };
                self.push_seg(op_str, *span, SegmentKind::Rewritten);
                self.emit_expr_with_parens(right, wrap_right);
            }
            Expr::Cast {
                expr, ty, as_span, ..
            } => {
                let wrap = needs_cast_operand_parens(expr);
                self.emit_expr_with_parens(expr, wrap);
                self.push_seg(" as ", *as_span, SegmentKind::Rewritten);
                self.emit_type(ty);
            }
            Expr::Unary { op, inner, span } => {
                let op_str = match op {
                    UnaryOp::Neg => "-",
                    UnaryOp::Not => "!",
                    UnaryOp::Deref => "*",
                };
                self.push_seg(op_str, *span, SegmentKind::Rewritten);
                let wrap = needs_unary_operand_parens(inner);
                self.emit_expr_with_parens(inner, wrap);
            }
            Expr::Tuple { elems, span } => {
                self.push_synth("(", span.start);
                for (i, elem) in elems.iter().enumerate() {
                    if i > 0 {
                        self.push_synth(", ", span.start);
                    }
                    self.emit_expr(elem);
                }
                if elems.len() == 1 {
                    self.push_synth(",", span.end);
                }
                self.push_synth(")", span.end);
            }
            Expr::ArrayLit { elems, span } => {
                self.push_synth("[", span.start);
                for (i, elem) in elems.iter().enumerate() {
                    if i > 0 {
                        self.push_synth(", ", span.start);
                    }
                    self.emit_expr(elem);
                }
                self.push_synth("]", span.end);
            }
            Expr::ArrayRepeat { value, len, span } => {
                self.push_synth("[", span.start);
                self.emit_expr(value);
                self.push_synth("; ", span.start);
                self.emit_array_length(len);
                self.push_synth("]", span.end);
            }
            Expr::Closure(closure) => {
                self.emit_closure_with_move(closure, closure.is_move, closure.span);
            }
            Expr::If(if_expr) => self.emit_if_expr(if_expr),
            Expr::Match(match_expr) => self.emit_match_expr(match_expr),
            Expr::Block(block_expr) => self.emit_block_expr(block_expr),
            Expr::OpaqueMacro(mac) => self.emit_macro(mac),
        }
    }

    fn emit_turbofish(&mut self, args: &[TypeExpr], anchor: usize) {
        self.push_synth("::<", anchor);
        for (i, arg) in args.iter().enumerate() {
            if i > 0 {
                self.push_synth(", ", anchor);
            }
            self.emit_type(arg);
        }
        self.push_synth(">", anchor);
    }

    fn emit_match_expr(&mut self, m: &MatchStmt) {
        self.push_seg("match ", m.span, SegmentKind::Rewritten);
        self.emit_header_expr(&m.scrutinee);
        self.push_synth(" {\n", m.span.start);
        self.indent += 1;
        for arm in &m.arms {
            self.emit_case_arm(arm);
        }
        self.indent = self.indent.saturating_sub(1);
        self.push_indent(m.span.end);
        self.push_synth("}", m.span.end);
    }

    fn emit_block_expr(&mut self, b: &BlockExpr) {
        self.emit_label_prefix(&b.label);
        self.push_synth("{\n", b.span.start);
        self.indent += 1;
        for stmt in &b.body {
            self.emit_stmt(stmt);
        }
        if let Some(y) = &b.yield_expr {
            self.push_indent(expr_span(y).start);
            self.emit_expr(y);
            self.push_synth("\n", b.span.end);
        }
        self.indent = self.indent.saturating_sub(1);
        self.push_indent(b.span.end);
        self.push_synth("}", b.span.end);
    }

    fn emit_if_expr(&mut self, i: &IfExpr) {
        self.push_seg("if ", i.span, SegmentKind::Rewritten);
        self.emit_condition(&i.condition);
        self.push_synth(" ", i.span.start);
        self.emit_if_branch(&i.then_branch);
        for (cond, branch) in &i.else_if_branches {
            self.push_seg(" else if ", i.span, SegmentKind::Rewritten);
            self.emit_condition(cond);
            self.push_synth(" ", i.span.start);
            self.emit_if_branch(branch);
        }
        self.push_seg(" else ", i.span, SegmentKind::Rewritten);
        self.emit_if_branch(&i.else_branch);
    }

    fn emit_if_branch(&mut self, branch: &IfBranch) {
        if branch.stmts.is_empty()
            && let Some(yield_expr) = &branch.yield_expr
        {
            self.push_synth("{ ", branch.span.start);
            self.emit_expr(yield_expr);
            self.push_synth(" }", branch.span.end);
            return;
        }
        self.push_synth("{\n", branch.span.start);
        self.indent += 1;
        for stmt in &branch.stmts {
            self.emit_stmt(stmt);
        }
        if let Some(yield_expr) = &branch.yield_expr {
            self.push_indent(expr_span(yield_expr).start);
            self.emit_expr(yield_expr);
            self.push_synth("\n", branch.span.end);
        }
        self.indent = self.indent.saturating_sub(1);
        self.push_indent(branch.span.end);
        self.push_synth("}", branch.span.end);
    }

    fn emit_closure_with_move(&mut self, closure: &ClosureExpr, is_move: bool, span: Span) {
        if is_move {
            self.push_seg("move ", span, SegmentKind::Rewritten);
        }
        self.push_synth("|", closure.span.start);
        for (i, param) in closure.params.iter().enumerate() {
            if i > 0 {
                self.push_synth(", ", param.span.start);
            }
            self.emit_pattern(&param.pattern);
            if let Some(ty) = &param.ty {
                self.push_synth(": ", param.span.start);
                self.emit_type(ty);
            }
        }
        self.push_synth("| ", closure.span.start);
        match &closure.kind {
            ClosureKind::ExprFunction(body) => {
                self.emit_expr(body);
            }
            ClosureKind::BlockFunction {
                return_type,
                body,
                yield_expr,
            } => {
                if let Some(rt) = return_type {
                    self.push_synth("-> ", closure.span.start);
                    self.emit_type(rt);
                    self.push_synth(" ", closure.span.start);
                }
                self.push_synth("{\n", closure.span.start);
                self.indent += 1;
                for stmt in body {
                    self.emit_stmt(stmt);
                }
                if let Some(y) = yield_expr {
                    self.push_indent(expr_span(y).start);
                    self.emit_expr(y);
                    self.push_synth("\n", closure.span.end);
                }
                self.indent = self.indent.saturating_sub(1);
                self.push_indent(closure.span.end);
                self.push_synth("}", closure.span.end);
            }
            ClosureKind::Sub(body) => {
                self.push_synth("{\n", closure.span.start);
                self.indent += 1;
                for stmt in body {
                    self.emit_stmt(stmt);
                }
                self.indent = self.indent.saturating_sub(1);
                self.push_indent(closure.span.end);
                self.push_synth("}", closure.span.end);
            }
        }
    }
}

pub(crate) const fn binary_precedence(op: BinaryOp) -> u8 {
    match op {
        BinaryOp::Or => 1,
        BinaryOp::And => 2,
        BinaryOp::Eq
        | BinaryOp::NotEq
        | BinaryOp::Lt
        | BinaryOp::Le
        | BinaryOp::Gt
        | BinaryOp::Ge => 3,
        BinaryOp::BitOr => 4,
        BinaryOp::BitXor => 5,
        BinaryOp::BitAnd => 6,
        BinaryOp::Shl | BinaryOp::Shr => 7,
        BinaryOp::Add | BinaryOp::Sub => 8,
        BinaryOp::Mul | BinaryOp::Div | BinaryOp::Rem => 9,
    }
}

pub(crate) fn needs_binary_child_parens(child: &Expr, parent_prec: u8, is_right: bool) -> bool {
    match child {
        Expr::Binary { op, .. } => {
            let child_prec = binary_precedence(*op);
            child_prec < parent_prec || (is_right && child_prec == parent_prec)
        }
        Expr::Closure(_) | Expr::Range { .. } | Expr::If(_) | Expr::Match(_) | Expr::Block(_) => {
            true
        }
        _ => false,
    }
}

pub(crate) fn needs_cast_operand_parens(inner: &Expr) -> bool {
    matches!(
        inner,
        Expr::Binary { .. }
            | Expr::Range { .. }
            | Expr::Closure(_)
            | Expr::If(_)
            | Expr::Match(_)
            | Expr::Block(_)
            | Expr::Move { .. }
            | Expr::Spawn { .. }
    )
}

pub(crate) fn needs_unary_operand_parens(inner: &Expr) -> bool {
    matches!(
        inner,
        Expr::Binary { .. }
            | Expr::Cast { .. }
            | Expr::Closure(_)
            | Expr::If(_)
            | Expr::Match(_)
            | Expr::Block(_)
            | Expr::Range { .. }
    )
}

pub(crate) fn needs_postfix_receiver_parens(receiver: &Expr) -> bool {
    matches!(
        receiver,
        Expr::Unary { .. }
            | Expr::Binary { .. }
            | Expr::Cast { .. }
            | Expr::Borrow { .. }
            | Expr::Move { .. }
            | Expr::Closure(_)
            | Expr::If(_)
            | Expr::Match(_)
            | Expr::Block(_)
            | Expr::Range { .. }
    )
}

fn ends_with_cast(expr: &Expr) -> bool {
    match expr {
        Expr::Cast { .. } => true,
        Expr::Binary { right, .. } => ends_with_cast(right),
        Expr::Unary { inner, .. } | Expr::Borrow { inner, .. } => {
            !needs_unary_operand_parens(inner) && ends_with_cast(inner)
        }
        _ => false,
    }
}

pub(crate) fn needs_let_else_init_parens(expr: &Expr) -> bool {
    match expr {
        Expr::If(_) | Expr::Match(_) | Expr::Block(_) | Expr::StructLit { .. } => true,
        Expr::Closure(c) => match &c.kind {
            ClosureKind::ExprFunction(body) => needs_let_else_init_parens(body),
            ClosureKind::BlockFunction { .. } | ClosureKind::Sub(_) => true,
        },
        Expr::Move { inner, .. } => needs_let_else_init_parens(inner),
        Expr::Borrow { inner, .. } | Expr::Unary { inner, .. } => {
            !needs_unary_operand_parens(inner) && needs_let_else_init_parens(inner)
        }
        Expr::Binary { op, right, .. } => {
            !needs_binary_child_parens(right, binary_precedence(*op), true)
                && needs_let_else_init_parens(right)
        }
        Expr::Range { end: Some(e), .. } => {
            !matches!(e.as_ref(), Expr::If(_) | Expr::Match(_) | Expr::Block(_))
                && needs_let_else_init_parens(e)
        }
        Expr::OpaqueMacro(m) => m.delim == MacroDelim::Brace,
        _ => false,
    }
}

pub(crate) fn contains_bare_struct_lit(expr: &Expr) -> bool {
    match expr {
        Expr::StructLit { .. } => true,
        Expr::Binary { left, right, .. } => {
            contains_bare_struct_lit(left) || contains_bare_struct_lit(right)
        }
        Expr::Cast { expr, .. } => contains_bare_struct_lit(expr),
        Expr::Unary { inner, .. }
        | Expr::Borrow { inner, .. }
        | Expr::Move { inner, .. }
        | Expr::Await { inner, .. }
        | Expr::Try { inner, .. } => contains_bare_struct_lit(inner),
        Expr::Field { base, .. } => contains_bare_struct_lit(base),
        Expr::MethodCall { receiver, .. } | Expr::Index { receiver, .. } => {
            contains_bare_struct_lit(receiver)
        }
        Expr::Range { start, end, .. } => {
            start.as_deref().is_some_and(contains_bare_struct_lit)
                || end.as_deref().is_some_and(contains_bare_struct_lit)
        }
        _ => false,
    }
}

fn expr_span(expr: &Expr) -> Span {
    match expr {
        Expr::Ident { span, .. }
        | Expr::Path { span, .. }
        | Expr::Literal { span, .. }
        | Expr::StructLit { span, .. }
        | Expr::Index { span, .. }
        | Expr::Range { span, .. }
        | Expr::Paren { span, .. }
        | Expr::Borrow { span, .. }
        | Expr::Move { span, .. }
        | Expr::Spawn { span, .. }
        | Expr::Channel { span, .. }
        | Expr::Await { span, .. }
        | Expr::Try { span, .. }
        | Expr::Field { span, .. }
        | Expr::Call { span, .. }
        | Expr::MethodCall { span, .. }
        | Expr::Binary { span, .. }
        | Expr::Cast { span, .. }
        | Expr::Unary { span, .. }
        | Expr::Tuple { span, .. }
        | Expr::ArrayLit { span, .. }
        | Expr::ArrayRepeat { span, .. } => *span,
        Expr::Closure(c) => c.span,
        Expr::If(i) => i.span,
        Expr::Match(m) => m.span,
        Expr::Block(b) => b.span,
        Expr::OpaqueMacro(m) => m.span,
    }
}

fn condition_term_span(term: &ConditionTerm) -> Span {
    match term {
        ConditionTerm::Let { span, .. } => *span,
        ConditionTerm::Expr(e) => expr_span(e),
    }
}

fn item_span(item: &Item) -> Span {
    match item {
        Item::Use(u) => u.span,
        Item::Module(m) => m.span,
        Item::TypeAlias(t) => t.span,
        Item::Const(c) => c.span,
        Item::Static(s) => s.span,
        Item::Function(f) => f.span,
        Item::Sub(s) => s.span,
        Item::Struct(st) => st.span,
        Item::Enum(en) => en.span,
        Item::Trait(tr) => tr.span,
        Item::Impl(im) => im.span,
        Item::OpaqueMacro(m) => m.span,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vr_syntax::ClosureParam;

    fn sample_using_module() -> (String, AstModule) {
        let vr = String::from(
            "Sub append_entry(entry: String)\n    Dim Mutable buffer = Vec::new()\n    Using Borrow Mutable out = buffer\n        out.push(entry)\n    End Using\nEnd Sub\n",
        );
        let span = Span::new(0, vr.len());
        let module = AstModule {
            inner_docs: vec![],
            inner_attrs: vec![],
            items: vec![Item::Sub(SubDecl {
                docs: vec![],
                attrs: vec![],
                visibility: Visibility::Private,
                is_const: false,
                is_async: false,
                name: String::from("append_entry"),
                name_span: Span::new(4, 16),
                generics: None,
                params: vec![Param::Typed {
                    pattern: Pattern::Ident {
                        is_mutable: false,
                        name: String::from("entry"),
                        span: Span::new(17, 22),
                    },
                    ty: TypeExpr::Path {
                        roots: vec![],
                        segments: vec![String::from("String")],
                        args: vec![],
                        span,
                    },
                    span,
                }],
                where_clause: None,
                body: vec![
                    Stmt::Dim(DimStmt {
                        is_mutable: true,
                        pattern: Pattern::Ident {
                            is_mutable: false,
                            name: String::from("buffer"),
                            span,
                        },
                        ty: None,
                        value: Some(Expr::Call {
                            callee: Box::new(Expr::Ident {
                                name: String::from("Vec::new"),
                                span,
                            }),
                            args: vec![],
                            span,
                        }),
                        else_body: None,
                        span,
                    }),
                    Stmt::Using(UsingStmt {
                        is_mutable: true,
                        binding: String::from("out"),
                        binding_span: span,
                        target: Expr::Ident {
                            name: String::from("buffer"),
                            span,
                        },
                        body: vec![Stmt::Expr {
                            expr: Expr::MethodCall {
                                receiver: Box::new(Expr::Ident {
                                    name: String::from("out"),
                                    span,
                                }),
                                method: String::from("push"),
                                method_span: Span::new(112, 116),
                                turbofish: vec![],
                                args: vec![Expr::Ident {
                                    name: String::from("entry"),
                                    span,
                                }],
                                span,
                            },
                            span,
                        }],
                        span,
                    }),
                ],
                span,
            })],
            span,
        };
        (vr, module)
    }

    #[test]
    fn lowers_using_borrow_mutable_to_lexical_block_deterministically() -> Result<(), LowerError> {
        let (vr, module) = sample_using_module();
        let lowerer = Lowerer::new();
        let out1 = lowerer.lower_module(&vr, &module)?;
        let out2 = lowerer.lower_module(&vr, &module)?;
        assert_eq!(out1, out2);

        assert!(out1.rs_source.contains("let mut buffer = Vec::new();"));
        assert!(
            out1.rs_source
                .contains("{\n        let out = &mut buffer;\n")
        );
        assert!(out1.rs_source.contains("out.push(entry);\n"));
        assert_eq!(out1.span_map.header().rs_len, out1.rs_source.len());
        assert_eq!(out1.span_map.header().source_len, vr.len());
        Ok(())
    }

    #[test]
    fn lowers_bodyless_trait_method_signature_with_semicolon() -> Result<(), LowerError> {
        let vr = String::from(
            "Public Trait Container\n    Type Item\n    Function pop(Borrow Mutable self) Returns Option Of Self.Item\nEnd Trait\n",
        );
        let s = Span::new(0, vr.len());
        let module = AstModule {
            inner_docs: vec![],
            inner_attrs: vec![],
            items: vec![Item::Trait(TraitDecl {
                docs: vec![],
                attrs: vec![],
                visibility: Visibility::Public,
                name: String::from("Container"),
                generics: None,
                where_clause: None,
                items: vec![
                    TraitItem::AssocType {
                        docs: vec![],
                        attrs: vec![],
                        name: String::from("Item"),
                        span: s,
                    },
                    TraitItem::FunctionSig(FunctionSig {
                        docs: vec![],
                        attrs: vec![],
                        is_async: false,
                        name: String::from("pop"),
                        name_span: s,
                        generics: None,
                        params: vec![Param::SelfParam {
                            kind: SelfKind::BorrowMut,
                            span: s,
                        }],
                        returns_span: s,
                        return_type: TypeExpr::Path {
                            roots: vec![],
                            segments: vec![String::from("Option")],
                            args: vec![TypeExpr::Path {
                                roots: vec![],
                                segments: vec![String::from("Self"), String::from("Item")],
                                args: vec![],
                                span: s,
                            }],
                            span: s,
                        },
                        where_clause: None,
                        span: s,
                    }),
                ],
                span: s,
            })],
            span: s,
        };

        let out = Lowerer::new().lower_module(&vr, &module)?;
        assert!(out.rs_source.contains("pub trait Container {"));
        assert!(out.rs_source.contains("type Item;"));
        assert!(
            out.rs_source
                .contains("fn pop(&mut self) -> Option<Self::Item>;")
        );
        Ok(())
    }

    #[test]
    fn lowers_precedence_parens_deref_and_one_tuples() -> Result<(), LowerError> {
        let vr = String::from("Sub demo()\nEnd Sub\n");
        let s = Span::new(0, vr.len());

        // (a + b) * c
        let add_then_mul = Expr::Binary {
            left: Box::new(Expr::Binary {
                left: Box::new(Expr::Ident {
                    name: String::from("a"),
                    span: s,
                }),
                op: BinaryOp::Add,
                right: Box::new(Expr::Ident {
                    name: String::from("b"),
                    span: s,
                }),
                span: s,
            }),
            op: BinaryOp::Mul,
            right: Box::new(Expr::Ident {
                name: String::from("c"),
                span: s,
            }),
            span: s,
        };

        // !(a == b)
        let not_eq = Expr::Unary {
            op: UnaryOp::Not,
            inner: Box::new(Expr::Binary {
                left: Box::new(Expr::Ident {
                    name: String::from("a"),
                    span: s,
                }),
                op: BinaryOp::Eq,
                right: Box::new(Expr::Ident {
                    name: String::from("b"),
                    span: s,
                }),
                span: s,
            }),
            span: s,
        };

        // (-x).abs()
        let neg_abs = Expr::MethodCall {
            receiver: Box::new(Expr::Unary {
                op: UnaryOp::Neg,
                inner: Box::new(Expr::Ident {
                    name: String::from("x"),
                    span: s,
                }),
                span: s,
            }),
            method: String::from("abs"),
            method_span: s,
            turbofish: vec![],
            args: vec![],
            span: s,
        };

        // *x > 0
        let deref_gt = Expr::Binary {
            left: Box::new(Expr::Unary {
                op: UnaryOp::Deref,
                inner: Box::new(Expr::Ident {
                    name: String::from("x"),
                    span: s,
                }),
                span: s,
            }),
            op: BinaryOp::Gt,
            right: Box::new(Expr::Literal {
                raw: String::from("0"),
                span: s,
            }),
            span: s,
        };

        // 1-tuple Dim (v,): (i32,) = (1,)
        let one_tuple = Stmt::Dim(DimStmt {
            is_mutable: false,
            pattern: Pattern::Tuple {
                elems: vec![Pattern::Ident {
                    is_mutable: false,
                    name: String::from("v"),
                    span: s,
                }],
                span: s,
            },
            ty: Some(TypeExpr::Tuple {
                elems: vec![TypeExpr::Path {
                    roots: vec![],
                    segments: vec![String::from("i32")],
                    args: vec![],
                    span: s,
                }],
                span: s,
            }),
            value: Some(Expr::Tuple {
                elems: vec![Expr::Literal {
                    raw: String::from("1"),
                    span: s,
                }],
                span: s,
            }),
            else_body: None,
            span: s,
        });

        let module = AstModule {
            inner_docs: vec![],
            inner_attrs: vec![],
            items: vec![Item::Sub(SubDecl {
                docs: vec![],
                attrs: vec![],
                visibility: Visibility::Private,
                is_const: false,
                is_async: false,
                name: String::from("demo"),
                name_span: s,
                generics: None,
                params: vec![],
                where_clause: None,
                body: vec![
                    Stmt::Expr {
                        expr: add_then_mul,
                        span: s,
                    },
                    Stmt::Expr {
                        expr: not_eq,
                        span: s,
                    },
                    Stmt::Expr {
                        expr: neg_abs,
                        span: s,
                    },
                    Stmt::Expr {
                        expr: deref_gt,
                        span: s,
                    },
                    one_tuple,
                ],
                span: s,
            })],
            span: s,
        };

        let out = Lowerer::new().lower_module(&vr, &module)?;
        assert!(out.rs_source.contains("(a + b) * c;"));
        assert!(out.rs_source.contains("!(a == b);"));
        assert!(out.rs_source.contains("(-x).abs();"));
        assert!(out.rs_source.contains("*x > 0;"));
        assert!(out.rs_source.contains("let (v,): (i32,) = (1,);"));
        Ok(())
    }

    #[test]
    fn move_expr_validates_closure_and_avoids_duplicate_move() -> Result<(), LowerError> {
        let vr = String::from("Sub test()\nEnd Sub\n");
        let s = Span::new(0, vr.len());

        // Move wrapping an already-move closure must not emit `move move`.
        let valid_mod = AstModule {
            inner_docs: vec![],
            inner_attrs: vec![],
            items: vec![Item::Sub(SubDecl {
                docs: vec![],
                attrs: vec![],
                visibility: Visibility::Private,
                is_const: false,
                is_async: false,
                name: String::from("ok_move"),
                name_span: s,
                generics: None,
                params: vec![],
                where_clause: None,
                body: vec![Stmt::Expr {
                    expr: Expr::Move {
                        inner: Box::new(Expr::Closure(ClosureExpr {
                            is_move: true,
                            params: vec![ClosureParam {
                                pattern: Pattern::Ident {
                                    is_mutable: false,
                                    name: String::from("x"),
                                    span: s,
                                },
                                ty: None,
                                span: s,
                            }],
                            kind: ClosureKind::ExprFunction(Box::new(Expr::Ident {
                                name: String::from("x"),
                                span: s,
                            })),
                            span: s,
                        })),
                        span: s,
                    },
                    span: s,
                }],
                span: s,
            })],
            span: s,
        };

        let out = Lowerer::new().lower_module(&vr, &valid_mod)?;
        assert!(out.rs_source.contains("move |x| x;"));
        assert!(!out.rs_source.contains("move move"));

        // Move wrapping a non-closure expression returns VR2002 LowerError.
        let invalid_mod = AstModule {
            inner_docs: vec![],
            inner_attrs: vec![],
            items: vec![Item::Sub(SubDecl {
                docs: vec![],
                attrs: vec![],
                visibility: Visibility::Private,
                is_const: false,
                is_async: false,
                name: String::from("bad_move"),
                name_span: s,
                generics: None,
                params: vec![],
                where_clause: None,
                body: vec![Stmt::Expr {
                    expr: Expr::Move {
                        inner: Box::new(Expr::Ident {
                            name: String::from("x"),
                            span: s,
                        }),
                        span: s,
                    },
                    span: s,
                }],
                span: s,
            })],
            span: s,
        };

        let err = Lowerer::new().lower_module(&vr, &invalid_mod);
        assert!(matches!(
            err,
            Err(LowerError { ref diagnostics })
                if diagnostics.len() == 1 && diagnostics[0].code.as_deref() == Some("VR2002")
        ));
        Ok(())
    }

    #[test]
    fn lowers_closures_and_concurrency_primitives() -> Result<(), LowerError> {
        let vr = String::from("Sub run()\nEnd Sub\n");
        let s = Span::new(0, vr.len());
        let module = AstModule {
            inner_docs: vec![],
            inner_attrs: vec![],
            items: vec![Item::Sub(SubDecl {
                docs: vec![],
                attrs: vec![],
                visibility: Visibility::Private,
                is_const: false,
                is_async: false,
                name: String::from("run"),
                name_span: s,
                generics: None,
                params: vec![],
                where_clause: None,
                body: vec![
                    Stmt::Dim(DimStmt {
                        is_mutable: false,
                        pattern: Pattern::Tuple {
                            elems: vec![
                                Pattern::Ident {
                                    is_mutable: false,
                                    name: String::from("tx"),
                                    span: s,
                                },
                                Pattern::Ident {
                                    is_mutable: false,
                                    name: String::from("rx"),
                                    span: s,
                                },
                            ],
                            span: s,
                        },
                        ty: None,
                        value: Some(Expr::Channel {
                            capacity: None,
                            span: s,
                        }),
                        else_body: None,
                        span: s,
                    }),
                    Stmt::Expr {
                        expr: Expr::Spawn {
                            inner: Box::new(Expr::Closure(ClosureExpr {
                                is_move: true,
                                params: vec![],
                                kind: ClosureKind::Sub(vec![Stmt::Expr {
                                    expr: Expr::Closure(ClosureExpr {
                                        is_move: false,
                                        params: vec![ClosureParam {
                                            pattern: Pattern::Ident {
                                                is_mutable: false,
                                                name: String::from("x"),
                                                span: s,
                                            },
                                            ty: None,
                                            span: s,
                                        }],
                                        kind: ClosureKind::ExprFunction(Box::new(Expr::Ident {
                                            name: String::from("x"),
                                            span: s,
                                        })),
                                        span: s,
                                    }),
                                    span: s,
                                }]),
                                span: s,
                            })),
                            span: s,
                        },
                        span: s,
                    },
                ],
                span: s,
            })],
            span: s,
        };

        let out = Lowerer::new().lower_module(&vr, &module)?;
        assert!(
            out.rs_source
                .contains("let (tx, rx) = std::sync::mpsc::channel();")
        );
        assert!(out.rs_source.contains("std::thread::spawn(move || {"));
        assert!(out.rs_source.contains("|x| x;"));
        Ok(())
    }

    #[test]
    fn projects_exact_field_span_as_single_copied_segment() -> Result<(), LowerError> {
        let vr = "Sub show()\n    acc.balance\nEnd Sub\n";
        let field_start = vr.find("balance").unwrap_or(0);
        let field_span = Span::new(field_start, field_start + "balance".len());
        let acc_start = vr.find("acc").unwrap_or(0);
        let acc_span = Span::new(acc_start, acc_start + 3);
        let expr_span = Span::new(acc_start, field_span.end);
        let full_span = Span::new(0, vr.len());

        let module = AstModule {
            inner_docs: vec![],
            inner_attrs: vec![],
            items: vec![Item::Sub(SubDecl {
                docs: vec![],
                attrs: vec![],
                visibility: Visibility::Private,
                is_const: false,
                is_async: false,
                name: String::from("show"),
                name_span: Span::new(4, 8),
                generics: None,
                params: vec![],
                where_clause: None,
                body: vec![Stmt::Expr {
                    expr: Expr::Field {
                        base: Box::new(Expr::Ident {
                            name: String::from("acc"),
                            span: acc_span,
                        }),
                        field: String::from("balance"),
                        field_span,
                        span: expr_span,
                    },
                    span: expr_span,
                }],
                span: full_span,
            })],
            span: full_span,
        };

        let out = Lowerer::new().lower_module(vr, &module)?;
        let rs_field_start = out.rs_source.find("balance").unwrap_or(0);
        let rs_field_span = Span::new(rs_field_start, rs_field_start + "balance".len());
        let mapped = out.span_map.rs_to_vr(rs_field_span);

        assert_eq!(mapped.vr_span, field_span);
        assert!(mapped.single_copied_segment);
        assert_eq!(mapped.kind, SegmentKind::Copied);
        assert_eq!(
            vr.get(mapped.vr_span.start..mapped.vr_span.end),
            Some("balance")
        );
        Ok(())
    }

    #[test]
    fn preserves_doc_comments_through_parse_lower_and_format() -> Result<(), LowerError> {
        let vr = "\
//! Inner module doc
/// Outer function doc
Public Function id(x: i32) Returns i32
    Return x
End Function
";
        let parsed = vr_syntax::parse(vr);
        assert!(parsed.diagnostics.is_empty());
        let lowered = Lowerer::new().lower_module(vr, &parsed.module)?;
        assert!(lowered.rs_source.contains("//! Inner module doc\n"));
        assert!(lowered.rs_source.contains("/// Outer function doc\n"));

        let formatted = crate::Formatter::new().format_module(&parsed.module);
        assert!(formatted.contains("//! Inner module doc\n"));
        assert!(formatted.contains("/// Outer function doc\n"));
        Ok(())
    }

    #[test]
    fn preserves_field_variant_and_assoc_type_doc_comments() -> Result<(), LowerError> {
        let vr = "\
Public Struct S
    /// field doc
    Public x: i32
End Struct

Public Enum E
    /// variant doc
    Unit
End Enum

Public Trait T
    /// assoc doc
    Type Item
End Trait

Impl T For S
    /// impl assoc doc
    Type Item = i32
End Impl
";
        let parsed = vr_syntax::parse(vr);
        assert!(
            parsed.diagnostics.is_empty(),
            "unexpected diagnostics: {:?}",
            parsed.diagnostics
        );

        let lowered = Lowerer::new().lower_module(vr, &parsed.module)?;
        assert!(lowered.rs_source.contains("/// field doc\n"));
        assert!(lowered.rs_source.contains("/// variant doc\n"));
        assert!(lowered.rs_source.contains("/// assoc doc\n"));
        assert!(lowered.rs_source.contains("/// impl assoc doc\n"));

        let formatted = crate::Formatter::new().format_module(&parsed.module);
        assert!(formatted.contains("/// field doc\n"));
        assert!(formatted.contains("/// variant doc\n"));
        assert!(formatted.contains("/// assoc doc\n"));
        assert!(formatted.contains("/// impl assoc doc\n"));
        Ok(())
    }

    #[test]
    fn maps_escaped_ident_as_rewritten_and_projects_per_root_and_self_alias_spans()
    -> Result<(), LowerError> {
        let vr = "\
Use foo::{self As f}
Public(In super::super::missing_mod) Function `match`(`match`: i32) Returns i32
    Return `match`
End Function
";
        let parsed = vr_syntax::parse(vr);
        assert!(
            parsed.diagnostics.is_empty(),
            "unexpected diagnostics: {:?}",
            parsed.diagnostics
        );
        let lowered = Lowerer::new().lower_module(vr, &parsed.module)?;

        // 1. `` `match` `` (7 bytes) -> `r#match` (7 bytes) MUST be Rewritten (never Copied).
        let rs_match_pos = lowered.rs_source.find("r#match").unwrap_or(0);
        assert!(rs_match_pos > 0);
        let proj_match = lowered
            .span_map
            .rs_to_vr(Span::new(rs_match_pos, rs_match_pos + "r#match".len()));
        assert!(
            !proj_match.single_copied_segment,
            "escaped ident `match` -> r#match must not be tagged Copied"
        );
        assert_eq!(
            vr.get(proj_match.vr_span.start..proj_match.vr_span.end),
            Some("`match`")
        );

        // 2. Per-root exact span projection for `Public(In super::super::missing_mod)`:
        //    first `super` and second `super` must map to their own exact slices (not col 1 `Public`).
        let first_rs_super = lowered.rs_source.find("super").unwrap_or(0);
        let second_rs_super = lowered
            .rs_source
            .get(first_rs_super + 5..)
            .and_then(|rest| rest.find("super"))
            .map_or(0, |off| first_rs_super + 5 + off);
        assert!(first_rs_super > 0 && second_rs_super > first_rs_super);

        let proj_super1 = lowered
            .span_map
            .rs_to_vr(Span::new(first_rs_super, first_rs_super + 5));
        let proj_super2 = lowered
            .span_map
            .rs_to_vr(Span::new(second_rs_super, second_rs_super + 5));
        assert!(proj_super1.single_copied_segment);
        assert!(proj_super2.single_copied_segment);
        assert_eq!(
            vr.get(proj_super1.vr_span.start..proj_super1.vr_span.end),
            Some("super")
        );
        assert_eq!(
            vr.get(proj_super2.vr_span.start..proj_super2.vr_span.end),
            Some("super")
        );
        assert!(
            proj_super2.vr_span.start > proj_super1.vr_span.end,
            "second super must map strictly after first super"
        );

        // 3. `Use foo::{self As f}`: `self` must be Rewritten (not Copied with enclosing `self As f` span).
        let rs_self_pos = lowered.rs_source.find("self as f").unwrap_or(0);
        assert!(rs_self_pos > 0);
        let proj_self = lowered
            .span_map
            .rs_to_vr(Span::new(rs_self_pos, rs_self_pos + 4));
        assert!(
            !proj_self.single_copied_segment,
            "self in `self As f` must not be Copied with enclosing span"
        );
        Ok(())
    }
}
