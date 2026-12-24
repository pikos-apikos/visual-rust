use vr_syntax::{
    ArrayLength, AssignOp, AstModule, BinaryOp, BlockExpr, CaseArmBody, ClosureExpr, ClosureKind,
    ClosureParam, Condition, ConditionTerm, ConstDecl, Expr, FunctionDecl, FunctionSig,
    GenericParam, GenericParams, IfBranch, IfExpr, ImplBound, ImplItem, Item, MacroDelim,
    MatchStmt, ModuleDecl, OpaqueAttr, OpaqueMacro, Param, PathRootKind, Pattern, SelfKind,
    StaticDecl, Stmt, SubDecl, SubSig, TraitItem, TypeAliasDecl, TypeExpr, UnaryOp, UseDecl,
    UsePath, UseTree, VariantPayload, Visibility, WhereClause, WherePredicate, canonical_vr_ident,
};

use crate::lowerer::{
    binary_precedence, needs_binary_child_parens, needs_cast_operand_parens,
    needs_postfix_receiver_parens, needs_unary_operand_parens,
};

fn needs_vr_postfix_receiver_parens(receiver: &Expr) -> bool {
    needs_postfix_receiver_parens(receiver) || matches!(receiver, Expr::Spawn { .. })
}

/// Canonical, deterministic `.vr` AST pretty-printer.
#[derive(Debug, Default)]
pub struct Formatter;

impl Formatter {
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    #[must_use]
    pub fn format_module(&self, module: &AstModule) -> String {
        let mut fmt = VrFmt::new();
        fmt.format_module(module);
        fmt.out
    }
}

struct VrFmt {
    out: String,
    type_params: Vec<String>,
}

impl VrFmt {
    fn new() -> Self {
        Self {
            out: String::new(),
            type_params: Vec::new(),
        }
    }

    fn push_generics_scope(&mut self, generics: Option<&GenericParams>) -> usize {
        let saved = self.type_params.len();
        if let Some(g) = generics {
            for param in &g.params {
                if let GenericParam::Type { name, .. } = param {
                    self.type_params.push(name.clone());
                }
            }
        }
        saved
    }

    fn pop_generics_scope(&mut self, saved: usize) {
        self.type_params.truncate(saved);
    }

    fn is_associated_projection_root(&self, segment: &str) -> bool {
        segment == "Self" || self.type_params.iter().any(|tp| tp == segment)
    }

    fn push_indent(&mut self, indent: usize) {
        for _ in 0..indent {
            self.out.push_str("    ");
        }
    }

    fn format_spanned_docs(&mut self, docs: &[(String, vr_spans::Span)], indent: usize) {
        for (doc, _) in docs {
            self.push_indent(indent);
            self.out.push_str(doc);
            self.out.push('\n');
        }
    }

    fn format_docs(&mut self, docs: &[String], indent: usize) {
        for doc in docs {
            self.push_indent(indent);
            self.out.push_str(doc);
            self.out.push('\n');
        }
    }

    fn format_module(&mut self, module: &AstModule) {
        self.format_docs(&module.inner_docs, 0);
        for attr in &module.inner_attrs {
            self.format_attr(attr, 0);
            self.out.push('\n');
        }
        for (idx, item) in module.items.iter().enumerate() {
            if idx > 0 {
                self.out.push('\n');
            }
            self.format_item(item);
        }
    }

    fn format_attr(&mut self, attr: &OpaqueAttr, indent: usize) {
        self.push_indent(indent);
        if attr.is_inner {
            self.out.push_str("#![");
        } else {
            self.out.push_str("#[");
        }
        self.out.push_str(&attr.raw_tokens);
        self.out.push(']');
    }

    fn format_macro(&mut self, mac: &OpaqueMacro) {
        for (i, seg) in mac.path.iter().enumerate() {
            if i > 0 {
                self.out.push_str("::");
            }
            self.push_ident(seg);
        }
        self.out.push('!');
        let (open, close) = match mac.delim {
            MacroDelim::Paren => ('(', ')'),
            MacroDelim::Bracket => ('[', ']'),
            MacroDelim::Brace => ('{', '}'),
        };
        self.out.push(open);
        self.out.push_str(&mac.raw_tokens);
        self.out.push(close);
    }

    fn push_ident(&mut self, name: &str) {
        self.out.push_str(&canonical_vr_ident(name));
    }

    fn format_path_roots(&mut self, roots: &[(PathRootKind, vr_spans::Span)]) {
        for (root, _) in roots {
            self.out.push_str(root.as_str());
            self.out.push_str("::");
        }
    }

    fn format_visibility(&mut self, vis: &Visibility) {
        match vis {
            Visibility::Private => {}
            Visibility::Public => self.out.push_str("Public "),
            Visibility::PublicCrate => self.out.push_str("Public(Crate) "),
            Visibility::PublicSuper => self.out.push_str("Public(Super) "),
            Visibility::PublicIn {
                roots, segments, ..
            } => {
                self.out.push_str("Public(In ");
                self.format_path_roots(roots);
                for (i, (seg, _)) in segments.iter().enumerate() {
                    if i > 0 {
                        self.out.push_str("::");
                    }
                    self.push_ident(seg);
                }
                self.out.push_str(") ");
            }
        }
    }

    fn format_generics(&mut self, generics: &GenericParams) {
        self.out.push_str(" Of ");
        for (i, param) in generics.params.iter().enumerate() {
            if i > 0 {
                self.out.push_str(", ");
            }
            match param {
                GenericParam::Lifetime { name, .. } => {
                    self.out.push_str("Lifetime ");
                    self.out.push_str(name);
                }
                GenericParam::Type { name, .. } => self.push_ident(name),
            }
        }
    }

    fn format_where(&mut self, wc: &WhereClause) {
        self.format_where_inner(wc, false);
    }

    fn format_where_before_eq(&mut self, wc: &WhereClause) {
        self.format_where_inner(wc, true);
    }

    fn format_where_inner(&mut self, wc: &WhereClause, eq_terminates: bool) {
        self.out.push_str(" Where ");
        for (i, pred) in wc.predicates.iter().enumerate() {
            if i > 0 {
                self.out.push_str(", ");
            }
            match pred {
                WherePredicate::Implements { target, bounds, .. } => {
                    self.push_ident(target);
                    self.out.push_str(" Implements ");
                    for (bi, bound) in bounds.iter().enumerate() {
                        if bi > 0 {
                            self.out.push_str(" + ");
                        }
                        if eq_terminates && Self::type_contains_assoc_binding(bound) {
                            self.out.push('(');
                            self.format_type(bound);
                            self.out.push(')');
                        } else {
                            self.format_type(bound);
                        }
                    }
                }
                WherePredicate::TypeOutlives {
                    target, lifetime, ..
                } => {
                    self.push_ident(target);
                    self.out.push_str(" Outlives Lifetime ");
                    self.out.push_str(lifetime);
                }
                WherePredicate::LifetimeOutlives {
                    longer, shorter, ..
                } => {
                    self.out.push_str("Lifetime ");
                    self.out.push_str(longer);
                    self.out.push_str(" Outlives Lifetime ");
                    self.out.push_str(shorter);
                }
            }
        }
    }

    fn format_params(&mut self, params: &[Param]) {
        self.out.push('(');
        for (i, param) in params.iter().enumerate() {
            if i > 0 {
                self.out.push_str(", ");
            }
            match param {
                Param::SelfParam { kind, .. } => match kind {
                    SelfKind::Owned => self.out.push_str("self"),
                    SelfKind::OwnedMut => self.out.push_str("Mutable self"),
                    SelfKind::Borrow => self.out.push_str("Borrow self"),
                    SelfKind::BorrowMut => self.out.push_str("Borrow Mutable self"),
                },
                Param::Typed { pattern, ty, .. } => {
                    self.format_pattern(pattern);
                    self.out.push_str(": ");
                    self.format_type(ty);
                }
            }
        }
        self.out.push(')');
    }

    fn format_closure_params(&mut self, params: &[ClosureParam]) {
        for (i, p) in params.iter().enumerate() {
            if i > 0 {
                self.out.push_str(", ");
            }
            self.format_pattern(&p.pattern);
            if let Some(ty) = &p.ty {
                self.out.push_str(": ");
                self.format_type_arg(ty);
            }
        }
    }

    fn format_module_decl(&mut self, m: &ModuleDecl, indent: usize) {
        self.format_docs(&m.docs, indent);
        for attr in &m.attrs {
            self.format_attr(attr, indent);
            self.out.push('\n');
        }
        self.push_indent(indent);
        self.format_visibility(&m.visibility);
        self.out.push_str("Module ");
        self.push_ident(&m.name);
        if let Some(items) = &m.items {
            self.out.push_str(" Block\n");
            for (idx, item) in items.iter().enumerate() {
                if idx > 0 {
                    self.out.push('\n');
                }
                self.format_item_indented(item, indent + 1);
            }
            self.push_indent(indent);
            self.out.push_str("End Module\n");
        } else {
            self.out.push('\n');
        }
    }

    fn format_type_alias(&mut self, t: &TypeAliasDecl, indent: usize) {
        let saved = self.push_generics_scope(t.generics.as_ref());
        self.format_docs(&t.docs, indent);
        for attr in &t.attrs {
            self.format_attr(attr, indent);
            self.out.push('\n');
        }
        self.push_indent(indent);
        self.format_visibility(&t.visibility);
        self.out.push_str("Type ");
        self.push_ident(&t.name);
        if let Some(g) = &t.generics {
            self.format_generics(g);
        }
        if let Some(w) = &t.where_clause {
            self.format_where_before_eq(w);
        }
        self.out.push_str(" = ");
        self.format_type(&t.ty);
        self.out.push('\n');
        self.pop_generics_scope(saved);
    }

    fn format_item(&mut self, item: &Item) {
        self.format_item_indented(item, 0);
    }

    fn format_item_indented(&mut self, item: &Item, indent: usize) {
        match item {
            Item::Use(u) => self.format_use(u, indent),
            Item::Module(m) => self.format_module_decl(m, indent),
            Item::TypeAlias(t) => self.format_type_alias(t, indent),
            Item::Const(c) => self.format_const(c, indent),
            Item::Static(s) => self.format_static(s, indent),
            Item::Function(f) => self.format_function(f, indent),
            Item::Sub(s) => self.format_sub(s, indent),
            Item::OpaqueMacro(m) => {
                self.push_indent(indent);
                self.format_macro(m);
                self.out.push('\n');
            }
            Item::Struct(st) => {
                let saved = self.push_generics_scope(st.generics.as_ref());
                self.format_docs(&st.docs, indent);
                for attr in &st.attrs {
                    self.format_attr(attr, indent);
                    self.out.push('\n');
                }
                self.push_indent(indent);
                self.format_visibility(&st.visibility);
                self.out.push_str("Struct ");
                self.push_ident(&st.name);
                if let Some(g) = &st.generics {
                    self.format_generics(g);
                }
                if let Some(w) = &st.where_clause {
                    self.format_where(w);
                }
                self.out.push('\n');
                for f in &st.fields {
                    self.format_spanned_docs(&f.docs, indent + 1);
                    for attr in &f.attrs {
                        self.format_attr(attr, indent + 1);
                        self.out.push('\n');
                    }
                    self.push_indent(indent + 1);
                    self.format_visibility(&f.visibility);
                    self.push_ident(&f.name);
                    self.out.push_str(": ");
                    self.format_type(&f.ty);
                    self.out.push('\n');
                }
                self.push_indent(indent);
                self.out.push_str("End Struct\n");
                self.pop_generics_scope(saved);
            }
            Item::Enum(en) => {
                let saved = self.push_generics_scope(en.generics.as_ref());
                self.format_docs(&en.docs, indent);
                for attr in &en.attrs {
                    self.format_attr(attr, indent);
                    self.out.push('\n');
                }
                self.push_indent(indent);
                self.format_visibility(&en.visibility);
                self.out.push_str("Enum ");
                self.push_ident(&en.name);
                if let Some(g) = &en.generics {
                    self.format_generics(g);
                }
                if let Some(w) = &en.where_clause {
                    self.format_where(w);
                }
                self.out.push('\n');
                for v in &en.variants {
                    self.format_spanned_docs(&v.docs, indent + 1);
                    for attr in &v.attrs {
                        self.format_attr(attr, indent + 1);
                        self.out.push('\n');
                    }
                    self.push_indent(indent + 1);
                    self.push_ident(&v.name);
                    match &v.payload {
                        VariantPayload::Unit => {}
                        VariantPayload::Tuple(tys) => {
                            self.out.push('(');
                            for (i, ty) in tys.iter().enumerate() {
                                if i > 0 {
                                    self.out.push_str(", ");
                                }
                                self.format_type_arg(ty);
                            }
                            self.out.push(')');
                        }
                        VariantPayload::Struct(fields) => {
                            self.out.push_str(" { ");
                            for (i, f) in fields.iter().enumerate() {
                                if i > 0 {
                                    self.out.push_str(", ");
                                }
                                self.push_ident(&f.name);
                                self.out.push_str(": ");
                                self.format_type(&f.ty);
                            }
                            self.out.push_str(" }");
                        }
                    }
                    self.out.push('\n');
                }
                self.push_indent(indent);
                self.out.push_str("End Enum\n");
                self.pop_generics_scope(saved);
            }
            Item::Trait(tr) => {
                let saved = self.push_generics_scope(tr.generics.as_ref());
                self.format_docs(&tr.docs, indent);
                for attr in &tr.attrs {
                    self.format_attr(attr, indent);
                    self.out.push('\n');
                }
                self.push_indent(indent);
                self.format_visibility(&tr.visibility);
                self.out.push_str("Trait ");
                self.push_ident(&tr.name);
                if let Some(g) = &tr.generics {
                    self.format_generics(g);
                }
                if let Some(w) = &tr.where_clause {
                    self.format_where(w);
                }
                self.out.push('\n');
                for trait_item in &tr.items {
                    match trait_item {
                        TraitItem::AssocType {
                            docs, attrs, name, ..
                        } => {
                            self.format_spanned_docs(docs, indent + 1);
                            for attr in attrs {
                                self.format_attr(attr, indent + 1);
                                self.out.push('\n');
                            }
                            self.push_indent(indent + 1);
                            self.out.push_str("Type ");
                            self.push_ident(name);
                            self.out.push('\n');
                        }
                        TraitItem::FunctionSig(sig) => self.format_function_sig(sig, indent + 1),
                        TraitItem::SubSig(sig) => self.format_sub_sig(sig, indent + 1),
                        TraitItem::Function(f) => self.format_function(f, indent + 1),
                        TraitItem::Sub(s) => self.format_sub(s, indent + 1),
                    }
                }
                self.push_indent(indent);
                self.out.push_str("End Trait\n");
                self.pop_generics_scope(saved);
            }
            Item::Impl(im) => {
                let saved = self.push_generics_scope(im.generics.as_ref());
                self.format_docs(&im.docs, indent);
                for attr in &im.attrs {
                    self.format_attr(attr, indent);
                    self.out.push('\n');
                }
                self.push_indent(indent);
                self.out.push_str("Impl");
                if let Some(g) = &im.generics {
                    self.format_generics(g);
                }
                self.out.push(' ');
                if let Some(tr) = &im.trait_type {
                    self.format_type(tr);
                    self.out.push_str(" For ");
                }
                self.format_type(&im.self_type);
                if let Some(w) = &im.where_clause {
                    self.format_where(w);
                }
                self.out.push('\n');
                for impl_item in &im.items {
                    match impl_item {
                        ImplItem::AssocType {
                            docs,
                            attrs,
                            name,
                            ty,
                            ..
                        } => {
                            self.format_spanned_docs(docs, indent + 1);
                            for attr in attrs {
                                self.format_attr(attr, indent + 1);
                                self.out.push('\n');
                            }
                            self.push_indent(indent + 1);
                            self.out.push_str("Type ");
                            self.push_ident(name);
                            self.out.push_str(" = ");
                            self.format_type(ty);
                            self.out.push('\n');
                        }
                        ImplItem::Function(f) => self.format_function(f, indent + 1),
                        ImplItem::Sub(s) => self.format_sub(s, indent + 1),
                    }
                }
                self.push_indent(indent);
                self.out.push_str("End Impl\n");
                self.pop_generics_scope(saved);
            }
        }
    }

    fn format_use(&mut self, u: &UseDecl, indent: usize) {
        self.format_docs(&u.docs, indent);
        for attr in &u.attrs {
            self.format_attr(attr, indent);
            self.out.push('\n');
        }
        self.push_indent(indent);
        self.format_visibility(&u.visibility);
        self.out.push_str("Use ");
        self.format_use_tree(&u.tree);
        self.out.push('\n');
    }

    fn format_const(&mut self, c: &ConstDecl, indent: usize) {
        self.format_docs(&c.docs, indent);
        for attr in &c.attrs {
            self.format_attr(attr, indent);
            self.out.push('\n');
        }
        self.push_indent(indent);
        self.format_visibility(&c.visibility);
        self.out.push_str("Const ");
        self.push_ident(&c.name);
        self.out.push_str(": ");
        self.format_type_before_eq(&c.ty);
        self.out.push_str(" = ");
        self.format_expr(&c.value, indent);
        self.out.push('\n');
    }

    fn format_static(&mut self, s: &StaticDecl, indent: usize) {
        self.format_docs(&s.docs, indent);
        for attr in &s.attrs {
            self.format_attr(attr, indent);
            self.out.push('\n');
        }
        self.push_indent(indent);
        self.format_visibility(&s.visibility);
        self.out.push_str("Static ");
        self.push_ident(&s.name);
        self.out.push_str(": ");
        self.format_type_before_eq(&s.ty);
        self.out.push_str(" = ");
        self.format_expr(&s.value, indent);
        self.out.push('\n');
    }

    fn format_array_length(&mut self, len: &ArrayLength) {
        match len {
            ArrayLength::IntegerLit { raw, .. } => self.out.push_str(raw),
            ArrayLength::Path { expr, .. } | ArrayLength::Expr { expr, .. } => {
                self.format_expr(expr, 0);
            }
        }
    }

    fn format_use_path(&mut self, p: &UsePath) {
        self.format_path_roots(&p.roots);
        for (i, (seg, _)) in p.segments.iter().enumerate() {
            if i > 0 {
                self.out.push_str("::");
            }
            self.push_ident(seg);
        }
    }

    fn format_use_tree(&mut self, tree: &UseTree) {
        match tree {
            UseTree::Path(p) => self.format_use_path(p),
            UseTree::Alias { path, alias, .. } => {
                self.format_use_path(path);
                self.out.push_str(" As ");
                self.push_ident(alias);
            }
            UseTree::Glob { prefix, .. } => {
                self.format_use_path(prefix);
                if !prefix.segments.is_empty() {
                    self.out.push_str("::");
                }
                self.out.push('*');
            }
            UseTree::SelfRef { alias, .. } => {
                self.out.push_str("self");
                if let Some((a, _)) = alias {
                    self.out.push_str(" As ");
                    self.push_ident(a);
                }
            }
            UseTree::Group { prefix, items, .. } => {
                if let Some(p) = prefix {
                    self.format_use_path(p);
                    if !p.segments.is_empty() {
                        self.out.push_str("::");
                    }
                }
                self.out.push('{');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        self.out.push_str(", ");
                    }
                    self.format_use_tree(item);
                }
                self.out.push('}');
            }
        }
    }

    fn format_function_sig(&mut self, f: &FunctionSig, indent: usize) {
        let saved = self.push_generics_scope(f.generics.as_ref());
        self.format_docs(&f.docs, indent);
        for attr in &f.attrs {
            self.format_attr(attr, indent);
            self.out.push('\n');
        }
        self.push_indent(indent);
        if f.is_async {
            self.out.push_str("Async ");
        }
        self.out.push_str("Function ");
        self.push_ident(&f.name);
        if let Some(g) = &f.generics {
            self.format_generics(g);
        }
        self.format_params(&f.params);
        self.out.push_str(" Returns ");
        self.format_type(&f.return_type);
        if let Some(w) = &f.where_clause {
            self.format_where(w);
        }
        self.out.push('\n');
        self.pop_generics_scope(saved);
    }

    fn format_sub_sig(&mut self, s: &SubSig, indent: usize) {
        let saved = self.push_generics_scope(s.generics.as_ref());
        self.format_docs(&s.docs, indent);
        for attr in &s.attrs {
            self.format_attr(attr, indent);
            self.out.push('\n');
        }
        self.push_indent(indent);
        if s.is_async {
            self.out.push_str("Async ");
        }
        self.out.push_str("Sub ");
        self.push_ident(&s.name);
        if let Some(g) = &s.generics {
            self.format_generics(g);
        }
        self.format_params(&s.params);
        if let Some(w) = &s.where_clause {
            self.format_where(w);
        }
        self.out.push('\n');
        self.pop_generics_scope(saved);
    }

    fn format_function(&mut self, f: &FunctionDecl, indent: usize) {
        let saved = self.push_generics_scope(f.generics.as_ref());
        self.format_docs(&f.docs, indent);
        for attr in &f.attrs {
            self.format_attr(attr, indent);
            self.out.push('\n');
        }
        self.push_indent(indent);
        self.format_visibility(&f.visibility);
        if f.is_const {
            self.out.push_str("Const ");
        }
        if f.is_async {
            self.out.push_str("Async ");
        }
        self.out.push_str("Function ");
        self.push_ident(&f.name);
        if let Some(g) = &f.generics {
            self.format_generics(g);
        }
        self.format_params(&f.params);
        self.out.push_str(" Returns ");
        self.format_type(&f.return_type);
        if let Some(w) = &f.where_clause {
            self.format_where(w);
        }
        self.out.push('\n');
        for stmt in &f.body {
            self.format_stmt(stmt, indent + 1);
        }
        self.push_indent(indent);
        self.out.push_str("End Function\n");
        self.pop_generics_scope(saved);
    }

    fn format_sub(&mut self, s: &SubDecl, indent: usize) {
        let saved = self.push_generics_scope(s.generics.as_ref());
        self.format_docs(&s.docs, indent);
        for attr in &s.attrs {
            self.format_attr(attr, indent);
            self.out.push('\n');
        }
        self.push_indent(indent);
        self.format_visibility(&s.visibility);
        if s.is_const {
            self.out.push_str("Const ");
        }
        if s.is_async {
            self.out.push_str("Async ");
        }
        self.out.push_str("Sub ");
        self.push_ident(&s.name);
        if let Some(g) = &s.generics {
            self.format_generics(g);
        }
        self.format_params(&s.params);
        if let Some(w) = &s.where_clause {
            self.format_where(w);
        }
        self.out.push('\n');
        for stmt in &s.body {
            self.format_stmt(stmt, indent + 1);
        }
        self.push_indent(indent);
        self.out.push_str("End Sub\n");
        self.pop_generics_scope(saved);
    }

    fn format_stmt(&mut self, stmt: &Stmt, indent: usize) {
        match stmt {
            Stmt::Use(u) => self.format_use(u, indent),
            Stmt::Const(c) => self.format_const(c, indent),
            Stmt::Static(s) => self.format_static(s, indent),
            Stmt::Dim(d) => {
                self.push_indent(indent);
                self.out
                    .push_str(if d.is_mutable { "Dim Mutable " } else { "Dim " });
                self.format_pattern(&d.pattern);
                if let Some(ty) = &d.ty {
                    self.out.push_str(": ");
                    self.format_type_before_eq(ty);
                }
                if let Some(val) = &d.value {
                    self.out.push_str(" = ");
                    self.format_expr(val, indent);
                    if let Some(else_body) = &d.else_body {
                        self.out.push_str(" Else\n");
                        for s in else_body {
                            self.format_stmt(s, indent + 1);
                        }
                        self.push_indent(indent);
                        self.out.push_str("End Dim\n");
                    } else {
                        self.out.push('\n');
                    }
                } else {
                    self.out.push('\n');
                }
            }
            Stmt::Using(u) => {
                self.push_indent(indent);
                self.out.push_str(if u.is_mutable {
                    "Using Borrow Mutable "
                } else {
                    "Using Borrow "
                });
                self.push_ident(&u.binding);
                self.out.push_str(" = ");
                self.format_expr(&u.target, indent);
                self.out.push('\n');
                for s in &u.body {
                    self.format_stmt(s, indent + 1);
                }
                self.push_indent(indent);
                self.out.push_str("End Using\n");
            }
            Stmt::Return { value, .. } => {
                self.push_indent(indent);
                self.out.push_str("Return");
                if let Some(v) = value {
                    self.out.push(' ');
                    self.format_expr(v, indent);
                }
                self.out.push('\n');
            }
            Stmt::Break { label, value, .. } => {
                self.push_indent(indent);
                self.out.push_str("Break");
                if let Some((lbl, _)) = label {
                    self.out.push_str(" '");
                    self.out.push_str(lbl);
                }
                if let Some(v) = value {
                    self.out.push(' ');
                    self.format_expr(v, indent);
                }
                self.out.push('\n');
            }
            Stmt::Continue { label, .. } => {
                self.push_indent(indent);
                self.out.push_str("Continue");
                if let Some((lbl, _)) = label {
                    self.out.push_str(" '");
                    self.out.push_str(lbl);
                }
                self.out.push('\n');
            }
            Stmt::Assign {
                target, op, value, ..
            } => {
                self.push_indent(indent);
                self.format_expr(target, indent);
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
                self.out.push_str(op_str);
                self.format_expr(value, indent);
                self.out.push('\n');
            }
            Stmt::Expr { expr, .. } => {
                self.push_indent(indent);
                self.format_expr(expr, indent);
                self.out.push('\n');
            }
            Stmt::If(i) => {
                self.push_indent(indent);
                self.out.push_str("If ");
                self.format_condition(&i.condition, indent);
                self.out.push_str(" Then\n");
                for s in &i.then_body {
                    self.format_stmt(s, indent + 1);
                }
                for (c, b) in &i.else_if_branches {
                    self.push_indent(indent);
                    self.out.push_str("Else If ");
                    self.format_condition(c, indent);
                    self.out.push_str(" Then\n");
                    for s in b {
                        self.format_stmt(s, indent + 1);
                    }
                }
                if let Some(eb) = &i.else_body {
                    self.push_indent(indent);
                    self.out.push_str("Else\n");
                    for s in eb {
                        self.format_stmt(s, indent + 1);
                    }
                }
                self.push_indent(indent);
                self.out.push_str("End If\n");
            }
            Stmt::Loop(l) => {
                self.push_indent(indent);
                self.format_label_prefix(&l.label);
                self.out.push_str("Loop\n");
                for s in &l.body {
                    self.format_stmt(s, indent + 1);
                }
                self.push_indent(indent);
                self.out.push_str("End Loop\n");
            }
            Stmt::Block(b) => {
                self.push_indent(indent);
                self.format_label_prefix(&b.label);
                self.out.push_str("Block\n");
                for s in &b.body {
                    self.format_stmt(s, indent + 1);
                }
                self.push_indent(indent);
                self.out.push_str("End Block\n");
            }
            Stmt::While(w) => {
                self.push_indent(indent);
                self.format_label_prefix(&w.label);
                self.out.push_str("While ");
                self.format_condition(&w.condition, indent);
                self.out.push('\n');
                for s in &w.body {
                    self.format_stmt(s, indent + 1);
                }
                self.push_indent(indent);
                self.out.push_str("End While\n");
            }
            Stmt::For(f) => {
                self.push_indent(indent);
                self.format_label_prefix(&f.label);
                self.out.push_str("For ");
                self.format_pattern(&f.pattern);
                self.out.push_str(" In ");
                self.format_expr(&f.iter, indent);
                self.out.push('\n');
                for s in &f.body {
                    self.format_stmt(s, indent + 1);
                }
                self.push_indent(indent);
                self.out.push_str("End For\n");
            }
            Stmt::Match(m) => {
                self.push_indent(indent);
                self.format_match_body(m, indent);
                self.out.push('\n');
            }
        }
    }

    fn type_contains_assoc_binding(ty: &TypeExpr) -> bool {
        match ty {
            TypeExpr::AssocBinding { .. } => true,
            TypeExpr::Path { args, .. } => args.iter().any(Self::type_contains_assoc_binding),
            TypeExpr::Borrow { inner, .. } => Self::type_contains_assoc_binding(inner),
            TypeExpr::DynTrait { bounds, .. } | TypeExpr::ImplTrait { bounds, .. } => {
                bounds.iter().any(|b| match b {
                    ImplBound::TraitPath { ty, .. } => Self::type_contains_assoc_binding(ty),
                    ImplBound::FnTrait {
                        args, return_type, ..
                    } => {
                        args.iter().any(Self::type_contains_assoc_binding)
                            || return_type
                                .as_deref()
                                .is_some_and(Self::type_contains_assoc_binding)
                    }
                    ImplBound::Lifetime { .. } => false,
                })
            }
            _ => false,
        }
    }

    fn type_needs_grouping_in_arg(ty: &TypeExpr) -> bool {
        match ty {
            TypeExpr::Path { args, .. } => args.len() > 1,
            TypeExpr::Borrow { inner, .. } => Self::type_needs_grouping_in_arg(inner),
            TypeExpr::DynTrait { bounds, .. } => {
                bounds.len() > 1
                    || bounds.iter().any(|b| match b {
                        ImplBound::TraitPath { ty, .. } => {
                            Self::type_needs_grouping_in_arg(ty)
                                || Self::type_contains_assoc_binding(ty)
                        }
                        ImplBound::FnTrait { return_type, .. } => {
                            return_type.as_deref().is_some_and(|rt| {
                                Self::type_needs_grouping_in_arg(rt)
                                    || Self::type_contains_assoc_binding(rt)
                            })
                        }
                        ImplBound::Lifetime { .. } => false,
                    })
            }
            _ => false,
        }
    }

    fn type_ends_in_of(ty: &TypeExpr) -> bool {
        match ty {
            TypeExpr::Path { args, .. } => !args.is_empty(),
            TypeExpr::Borrow { inner, .. } => Self::type_ends_in_of(inner),
            TypeExpr::DynTrait { bounds, .. } => bounds.last().is_some_and(|b| match b {
                ImplBound::TraitPath { ty, .. } => Self::type_ends_in_of(ty),
                ImplBound::FnTrait { return_type, .. } => {
                    return_type.as_deref().is_some_and(Self::type_ends_in_of)
                }
                ImplBound::Lifetime { .. } => false,
            }),
            _ => false,
        }
    }

    fn format_type_before_eq(&mut self, ty: &TypeExpr) {
        match ty {
            TypeExpr::DynTrait { .. } if Self::type_contains_assoc_binding(ty) => {
                self.out.push('(');
                self.format_type(ty);
                self.out.push(')');
            }
            TypeExpr::Borrow {
                lifetime,
                is_mutable,
                inner,
                ..
            } if Self::type_contains_assoc_binding(inner) => {
                self.out.push_str("Borrow ");
                if let Some(lt) = lifetime {
                    self.out.push_str("Lifetime ");
                    self.out.push_str(lt);
                    self.out.push(' ');
                }
                if *is_mutable {
                    self.out.push_str("Mutable ");
                }
                self.format_type_before_eq(inner);
            }
            _ => self.format_type(ty),
        }
    }

    fn format_type_arg(&mut self, ty: &TypeExpr) {
        if Self::type_needs_grouping_in_arg(ty) {
            self.out.push('(');
            self.format_type(ty);
            self.out.push(')');
        } else if let TypeExpr::Tuple { elems, .. } = ty
            && elems.len() >= 2
            && Self::type_ends_in_of(&elems[0])
        {
            self.out.push('(');
            self.out.push('(');
            self.format_type(&elems[0]);
            self.out.push(')');
            for e in &elems[1..] {
                self.out.push_str(", ");
                self.format_type_arg(e);
            }
            self.out.push(')');
        } else if let TypeExpr::Borrow {
            lifetime,
            is_mutable,
            inner,
            ..
        } = ty
        {
            self.out.push_str("Borrow ");
            if let Some(lt) = lifetime {
                self.out.push_str("Lifetime ");
                self.out.push_str(lt);
                self.out.push(' ');
            }
            if *is_mutable {
                self.out.push_str("Mutable ");
            }
            self.format_type_arg(inner);
        } else {
            self.format_type(ty);
        }
    }

    fn format_type(&mut self, ty: &TypeExpr) {
        match ty {
            TypeExpr::Unit { .. } => self.out.push_str("()"),
            TypeExpr::Never { .. } => self.out.push('!'),
            TypeExpr::AssocBinding { name, ty, .. } => {
                self.push_ident(name);
                self.out.push_str(" = ");
                self.format_type_arg(ty);
            }
            TypeExpr::Path {
                roots,
                segments,
                args,
                ..
            } => {
                self.format_path_roots(roots);
                let use_dot = roots.is_empty()
                    && segments.len() > 1
                    && segments
                        .first()
                        .is_some_and(|root| self.is_associated_projection_root(root));
                let sep = if use_dot { "." } else { "::" };
                for (i, seg) in segments.iter().enumerate() {
                    if i > 0 {
                        self.out.push_str(sep);
                    }
                    self.push_ident(seg);
                }
                if !args.is_empty() {
                    self.out.push_str(" Of ");
                    for (i, a) in args.iter().enumerate() {
                        if i > 0 {
                            self.out.push_str(", ");
                        }
                        self.format_type_arg(a);
                    }
                }
            }
            TypeExpr::Lifetime { name, .. } => {
                self.out.push_str("Lifetime ");
                self.out.push_str(name);
            }
            TypeExpr::Borrow {
                lifetime,
                is_mutable,
                inner,
                ..
            } => {
                self.out.push_str("Borrow ");
                if let Some(lt) = lifetime {
                    self.out.push_str("Lifetime ");
                    self.out.push_str(lt);
                    self.out.push(' ');
                }
                if *is_mutable {
                    self.out.push_str("Mutable ");
                }
                self.format_type(inner);
            }
            TypeExpr::Tuple { elems, .. } => {
                self.out.push('(');
                for (i, e) in elems.iter().enumerate() {
                    if i > 0 {
                        self.out.push_str(", ");
                    }
                    self.format_type_arg(e);
                }
                if elems.len() == 1 {
                    self.out.push(',');
                }
                self.out.push(')');
            }
            TypeExpr::Slice { elem, .. } => {
                self.out.push('[');
                self.format_type(elem);
                self.out.push(']');
            }
            TypeExpr::Array { elem, len, .. } => {
                self.out.push('[');
                self.format_type(elem);
                self.out.push_str("; ");
                self.format_array_length(len);
                self.out.push(']');
            }
            TypeExpr::ImplTrait { bounds, .. } => {
                self.out.push_str("Impl ");
                self.format_trait_bounds(bounds);
            }
            TypeExpr::DynTrait { bounds, .. } => {
                self.out.push_str("Dyn ");
                self.format_trait_bounds(bounds);
            }
        }
    }

    fn format_trait_bounds(&mut self, bounds: &[ImplBound]) {
        for (i, bound) in bounds.iter().enumerate() {
            if i > 0 {
                self.out.push_str(" + ");
            }
            match bound {
                ImplBound::Lifetime { name, .. } => {
                    self.out.push_str("Lifetime ");
                    self.out.push_str(name);
                }
                ImplBound::TraitPath { ty, .. } => {
                    self.format_type(ty);
                }
                ImplBound::FnTrait {
                    kind,
                    args,
                    return_type,
                    ..
                } => {
                    self.out.push_str(kind.as_str());
                    self.out.push('(');
                    for (j, arg) in args.iter().enumerate() {
                        if j > 0 {
                            self.out.push_str(", ");
                        }
                        self.format_type_arg(arg);
                    }
                    self.out.push(')');
                    if let Some(rt) = return_type {
                        self.out.push_str(" Returns ");
                        self.format_type(rt);
                    }
                }
            }
        }
    }

    fn format_pattern(&mut self, pat: &Pattern) {
        match pat {
            Pattern::Wildcard { .. } => self.out.push('_'),
            Pattern::Rest { .. } => self.out.push_str(".."),
            Pattern::Ident {
                is_mutable, name, ..
            } => {
                if *is_mutable {
                    self.out.push_str("Mutable ");
                }
                self.push_ident(name);
            }
            Pattern::Ref {
                is_mutable, inner, ..
            } => {
                self.out.push_str("Borrow ");
                if *is_mutable {
                    self.out.push_str("Mutable ");
                }
                self.format_pattern(inner);
            }
            Pattern::Path {
                roots, segments, ..
            } => {
                self.format_path_roots(roots);
                for (i, (seg, _)) in segments.iter().enumerate() {
                    if i > 0 {
                        self.out.push_str("::");
                    }
                    self.push_ident(seg);
                }
            }
            Pattern::Literal { raw, .. } => self.out.push_str(raw),
            Pattern::Range {
                start,
                end,
                inclusive,
                ..
            } => {
                self.out.push_str(start);
                self.out.push_str(if *inclusive { "..=" } else { ".." });
                self.out.push_str(end);
            }
            Pattern::Or { pats, .. } => {
                for (i, p) in pats.iter().enumerate() {
                    if i > 0 {
                        self.out.push_str(" | ");
                    }
                    self.format_pattern(p);
                }
            }
            Pattern::Tuple { elems, .. } => {
                self.out.push('(');
                for (i, e) in elems.iter().enumerate() {
                    if i > 0 {
                        self.out.push_str(", ");
                    }
                    self.format_pattern(e);
                }
                if elems.len() == 1 {
                    self.out.push(',');
                }
                self.out.push(')');
            }
            Pattern::TupleVariant {
                roots, path, elems, ..
            } => {
                self.format_path_roots(roots);
                for (i, seg) in path.iter().enumerate() {
                    if i > 0 {
                        self.out.push_str("::");
                    }
                    self.push_ident(seg);
                }
                self.out.push('(');
                for (i, e) in elems.iter().enumerate() {
                    if i > 0 {
                        self.out.push_str(", ");
                    }
                    self.format_pattern(e);
                }
                self.out.push(')');
            }
        }
    }

    fn format_expr_with_parens(&mut self, expr: &Expr, indent: usize, needs_parens: bool) {
        if needs_parens {
            self.out.push('(');
            self.format_expr(expr, indent);
            self.out.push(')');
        } else {
            self.format_expr(expr, indent);
        }
    }

    fn format_expr(&mut self, expr: &Expr, indent: usize) {
        match expr {
            Expr::Ident { name, .. } => self.push_ident(name),
            Expr::Path {
                roots,
                segments,
                turbofish,
                ..
            } => {
                self.format_path_roots(roots);
                for (i, (seg, _)) in segments.iter().enumerate() {
                    if i > 0 {
                        self.out.push_str("::");
                    }
                    self.push_ident(seg);
                    for (seg_idx, args) in turbofish {
                        if *seg_idx == i {
                            self.format_turbofish(args);
                        }
                    }
                }
            }
            Expr::Literal { raw, .. } => self.out.push_str(raw),
            Expr::StructLit {
                roots,
                path,
                fields,
                rest,
                ..
            } => {
                self.format_path_roots(roots);
                for (i, (seg, _)) in path.iter().enumerate() {
                    if i > 0 {
                        self.out.push_str("::");
                    }
                    self.push_ident(seg);
                }
                self.out.push_str(" { ");
                for (i, (fname, val, _)) in fields.iter().enumerate() {
                    if i > 0 {
                        self.out.push_str(", ");
                    }
                    self.push_ident(fname);
                    if let Some(v) = val {
                        self.out.push_str(": ");
                        self.format_expr(v, indent);
                    }
                }
                if let Some(r) = rest {
                    if !fields.is_empty() {
                        self.out.push_str(", ");
                    }
                    self.out.push_str("..");
                    self.format_expr(r, indent);
                }
                self.out.push_str(" }");
            }
            Expr::Index {
                receiver, index, ..
            } => {
                let wrap = needs_vr_postfix_receiver_parens(receiver);
                self.format_expr_with_parens(receiver, indent, wrap);
                self.out.push('[');
                self.format_expr(index, indent);
                self.out.push(']');
            }
            Expr::Range {
                start,
                end,
                inclusive,
                ..
            } => {
                if let Some(s_expr) = start {
                    let wrap = matches!(
                        s_expr.as_ref(),
                        Expr::If(_)
                            | Expr::Match(_)
                            | Expr::Block(_)
                            | Expr::Spawn { .. }
                            | Expr::Move { .. }
                    );
                    self.format_expr_with_parens(s_expr, indent, wrap);
                }
                self.out.push_str(if *inclusive { "..=" } else { ".." });
                if let Some(e_expr) = end {
                    let wrap = matches!(
                        e_expr.as_ref(),
                        Expr::If(_)
                            | Expr::Match(_)
                            | Expr::Block(_)
                            | Expr::Spawn { .. }
                            | Expr::Move { .. }
                    );
                    self.format_expr_with_parens(e_expr, indent, wrap);
                }
            }
            Expr::Paren { inner, .. } => {
                self.out.push('(');
                self.format_expr(inner, indent);
                self.out.push(')');
            }
            Expr::Borrow {
                is_mutable, inner, ..
            } => {
                self.out.push_str(if *is_mutable {
                    "Borrow Mutable "
                } else {
                    "Borrow "
                });
                let wrap = needs_unary_operand_parens(inner)
                    || matches!(inner.as_ref(), Expr::Spawn { .. } | Expr::Move { .. });
                self.format_expr_with_parens(inner, indent, wrap);
            }
            Expr::Move { inner, .. } => match inner.as_ref() {
                Expr::Closure(closure) => {
                    self.format_closure_with_move(closure, true, indent);
                }
                _ => {
                    self.out.push_str("Move ");
                    self.format_expr(inner, indent);
                }
            },
            Expr::Spawn { inner, .. } => {
                self.out.push_str("Spawn ");
                self.format_expr(inner, indent);
            }
            Expr::Channel { capacity, .. } => {
                self.out.push_str("Channel(");
                if let Some(c) = capacity {
                    self.format_expr(c, indent);
                }
                self.out.push(')');
            }
            Expr::Await { inner, .. } => {
                let wrap = needs_vr_postfix_receiver_parens(inner);
                self.format_expr_with_parens(inner, indent, wrap);
                self.out.push_str(".await");
            }
            Expr::Try { inner, .. } => {
                let wrap = needs_vr_postfix_receiver_parens(inner);
                self.format_expr_with_parens(inner, indent, wrap);
                self.out.push('?');
            }
            Expr::Field { base, field, .. } => {
                let wrap = needs_vr_postfix_receiver_parens(base);
                self.format_expr_with_parens(base, indent, wrap);
                self.out.push('.');
                self.push_ident(field);
            }
            Expr::Call { callee, args, .. } => {
                let wrap = needs_vr_postfix_receiver_parens(callee);
                self.format_expr_with_parens(callee, indent, wrap);
                self.out.push('(');
                for (i, a) in args.iter().enumerate() {
                    if i > 0 {
                        self.out.push_str(", ");
                    }
                    self.format_expr(a, indent);
                }
                self.out.push(')');
            }
            Expr::MethodCall {
                receiver,
                method,
                turbofish,
                args,
                ..
            } => {
                let wrap = needs_vr_postfix_receiver_parens(receiver);
                self.format_expr_with_parens(receiver, indent, wrap);
                self.out.push('.');
                self.push_ident(method);
                if !turbofish.is_empty() {
                    self.format_turbofish(turbofish);
                }
                self.out.push('(');
                for (i, a) in args.iter().enumerate() {
                    if i > 0 {
                        self.out.push_str(", ");
                    }
                    self.format_expr(a, indent);
                }
                self.out.push(')');
            }
            Expr::Binary {
                left, op, right, ..
            } => {
                let parent_prec = binary_precedence(*op);
                let wrap_left = needs_binary_child_parens(left, parent_prec, false)
                    || matches!(left.as_ref(), Expr::Spawn { .. } | Expr::Move { .. });
                let wrap_right = needs_binary_child_parens(right, parent_prec, true)
                    || matches!(right.as_ref(), Expr::Spawn { .. } | Expr::Move { .. });
                self.format_expr_with_parens(left, indent, wrap_left);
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
                self.out.push_str(op_str);
                self.format_expr_with_parens(right, indent, wrap_right);
            }
            Expr::Cast { expr, ty, .. } => {
                let wrap = needs_cast_operand_parens(expr);
                self.format_expr_with_parens(expr, indent, wrap);
                self.out.push_str(" As ");
                self.format_type_arg(ty);
            }
            Expr::Unary { op, inner, .. } => {
                self.out.push_str(match op {
                    UnaryOp::Neg => "-",
                    UnaryOp::Not => "!",
                    UnaryOp::Deref => "*",
                });
                let wrap = needs_unary_operand_parens(inner)
                    || matches!(inner.as_ref(), Expr::Spawn { .. } | Expr::Move { .. });
                self.format_expr_with_parens(inner, indent, wrap);
            }
            Expr::Tuple { elems, .. } => {
                self.out.push('(');
                for (i, e) in elems.iter().enumerate() {
                    if i > 0 {
                        self.out.push_str(", ");
                    }
                    self.format_expr(e, indent);
                }
                if elems.len() == 1 {
                    self.out.push(',');
                }
                self.out.push(')');
            }
            Expr::ArrayLit { elems, .. } => {
                if elems.len() <= 4 {
                    self.out.push('[');
                    for (i, e) in elems.iter().enumerate() {
                        if i > 0 {
                            self.out.push_str(", ");
                        }
                        self.format_expr(e, indent);
                    }
                    self.out.push(']');
                } else {
                    self.out.push_str("[\n");
                    for e in elems {
                        self.push_indent(indent + 1);
                        self.format_expr(e, indent + 1);
                        self.out.push_str(",\n");
                    }
                    self.push_indent(indent);
                    self.out.push(']');
                }
            }
            Expr::ArrayRepeat { value, len, .. } => {
                self.out.push('[');
                self.format_expr(value, indent);
                self.out.push_str("; ");
                self.format_array_length(len);
                self.out.push(']');
            }
            Expr::Closure(c) => self.format_closure_with_move(c, c.is_move, indent),
            Expr::If(i) => self.format_if_expr(i, indent),
            Expr::Match(m) => self.format_match_body(m, indent),
            Expr::Block(b) => self.format_block_expr(b, indent),
            Expr::OpaqueMacro(m) => self.format_macro(m),
        }
    }

    fn format_turbofish(&mut self, args: &[TypeExpr]) {
        self.out.push_str("::<");
        for (i, arg) in args.iter().enumerate() {
            if i > 0 {
                self.out.push_str(", ");
            }
            self.format_type_arg(arg);
        }
        self.out.push('>');
    }

    fn format_match_body(&mut self, m: &MatchStmt, indent: usize) {
        self.out.push_str("Match ");
        self.format_expr(&m.scrutinee, indent);
        self.out.push('\n');
        for arm in &m.arms {
            self.push_indent(indent + 1);
            self.out.push_str("Case ");
            self.format_pattern(&arm.pattern);
            if let Some(g) = &arm.guard {
                self.out.push_str(" If ");
                self.format_expr(g, indent + 1);
            }
            match &arm.body {
                CaseArmBody::Block { stmts, yield_expr } => {
                    self.out.push('\n');
                    for s in stmts {
                        self.format_stmt(s, indent + 2);
                    }
                    if let Some(y) = yield_expr {
                        self.push_indent(indent + 2);
                        self.out.push_str("Yield ");
                        self.format_expr(y, indent + 2);
                        self.out.push('\n');
                    }
                }
                CaseArmBody::Expr(expr) => {
                    self.out.push_str(" => ");
                    self.format_expr(expr, indent + 1);
                    self.out.push('\n');
                }
            }
        }
        self.push_indent(indent);
        self.out.push_str("End Match");
    }

    fn format_block_expr(&mut self, b: &BlockExpr, indent: usize) {
        self.format_label_prefix(&b.label);
        self.out.push_str("Block\n");
        for s in &b.body {
            self.format_stmt(s, indent + 1);
        }
        if let Some(y) = &b.yield_expr {
            self.push_indent(indent + 1);
            self.out.push_str("Yield ");
            self.format_expr(y, indent + 1);
            self.out.push('\n');
        }
        self.push_indent(indent);
        self.out.push_str("End Block");
    }

    fn format_label_prefix(&mut self, label: &Option<(String, vr_spans::Span)>) {
        if let Some((lbl, _)) = label {
            self.out.push('\'');
            self.out.push_str(lbl);
            self.out.push_str(": ");
        }
    }

    fn format_condition(&mut self, cond: &Condition, indent: usize) {
        match cond {
            Condition::Expr(e) => self.format_expr(e, indent),
            Condition::Chain { terms, .. } => {
                for (i, term) in terms.iter().enumerate() {
                    if i > 0 {
                        self.out.push_str(" && ");
                    }
                    match term {
                        ConditionTerm::Let { pattern, expr, .. } => {
                            self.out.push_str("Let ");
                            self.format_pattern(pattern);
                            self.out.push_str(" = ");
                            self.format_expr(expr, indent);
                        }
                        ConditionTerm::Expr(e) => self.format_expr(e, indent),
                    }
                }
            }
        }
    }

    fn format_if_expr(&mut self, i: &IfExpr, indent: usize) {
        let is_inline = |b: &IfBranch| {
            b.stmts.is_empty()
                && b.yield_expr
                    .as_deref()
                    .is_some_and(|e| !matches!(e, Expr::If(_) | Expr::Match(_) | Expr::Block(_)))
        };
        let all_inline = is_inline(&i.then_branch)
            && i.else_if_branches.iter().all(|(_, b)| is_inline(b))
            && is_inline(&i.else_branch);
        if all_inline {
            self.out.push_str("If ");
            self.format_condition(&i.condition, indent);
            self.out.push_str(" Then ");
            if let Some(y) = &i.then_branch.yield_expr {
                self.format_expr(y, indent);
            }
            for (c, b) in &i.else_if_branches {
                self.out.push_str(" Else If ");
                self.format_condition(c, indent);
                self.out.push_str(" Then ");
                if let Some(y) = &b.yield_expr {
                    self.format_expr(y, indent);
                }
            }
            self.out.push_str(" Else ");
            if let Some(y) = &i.else_branch.yield_expr {
                self.format_expr(y, indent);
            }
            self.out.push_str(" End If");
            return;
        }
        self.out.push_str("If ");
        self.format_condition(&i.condition, indent);
        self.out.push_str(" Then\n");
        self.format_if_branch_block(&i.then_branch, indent + 1);
        for (c, b) in &i.else_if_branches {
            self.push_indent(indent);
            self.out.push_str("Else If ");
            self.format_condition(c, indent);
            self.out.push_str(" Then\n");
            self.format_if_branch_block(b, indent + 1);
        }
        self.push_indent(indent);
        self.out.push_str("Else\n");
        self.format_if_branch_block(&i.else_branch, indent + 1);
        self.push_indent(indent);
        self.out.push_str("End If");
    }

    fn format_if_branch_block(&mut self, branch: &IfBranch, indent: usize) {
        for s in &branch.stmts {
            self.format_stmt(s, indent);
        }
        if let Some(y) = &branch.yield_expr {
            self.push_indent(indent);
            self.out.push_str("Yield ");
            self.format_expr(y, indent);
            self.out.push('\n');
        }
    }

    fn format_closure_with_move(&mut self, c: &ClosureExpr, is_move: bool, indent: usize) {
        if is_move {
            self.out.push_str("Move ");
        }
        match &c.kind {
            ClosureKind::ExprFunction(body) => {
                self.out.push_str("Function(");
                self.format_closure_params(&c.params);
                self.out.push_str(") => ");
                self.format_expr(body, indent);
            }
            ClosureKind::BlockFunction {
                return_type,
                body,
                yield_expr,
            } => {
                self.out.push_str("Function(");
                self.format_closure_params(&c.params);
                self.out.push(')');
                if let Some(rt) = return_type {
                    self.out.push_str(" Returns ");
                    self.format_type(rt);
                }
                self.out.push('\n');
                for s in body {
                    self.format_stmt(s, indent + 1);
                }
                if let Some(y) = yield_expr {
                    self.push_indent(indent + 1);
                    self.out.push_str("Yield ");
                    self.format_expr(y, indent + 1);
                    self.out.push('\n');
                }
                self.push_indent(indent);
                self.out.push_str("End Function");
            }
            ClosureKind::Sub(body) => {
                self.out.push_str("Sub(");
                self.format_closure_params(&c.params);
                self.out.push_str(")\n");
                for s in body {
                    self.format_stmt(s, indent + 1);
                }
                self.push_indent(indent);
                self.out.push_str("End Sub");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vr_spans::Span;
    use vr_syntax::{
        EnumDecl, EnumVariant, ImplDecl, StructDecl, StructField, TraitDecl, UsingStmt,
    };

    #[test]
    fn formats_using_borrow_canonically() {
        let s = Span::point(0);
        let module = AstModule {
            inner_docs: vec![],
            inner_attrs: vec![],
            items: vec![Item::Sub(SubDecl {
                docs: vec![],
                attrs: vec![],
                visibility: Visibility::Public,
                is_const: false,
                is_async: false,
                name: String::from("touch"),
                name_span: s,
                generics: None,
                params: vec![],
                where_clause: None,
                body: vec![Stmt::Using(UsingStmt {
                    is_mutable: false,
                    binding: String::from("view"),
                    binding_span: s,
                    target: Expr::Ident {
                        name: String::from("data"),
                        span: s,
                    },
                    body: vec![Stmt::Return {
                        value: None,
                        span: s,
                    }],
                    span: s,
                })],
                span: s,
            })],
            span: s,
        };

        let formatted = Formatter::new().format_module(&module);
        assert_eq!(
            formatted,
            "Public Sub touch()\n    Using Borrow view = data\n        Return\n    End Using\nEnd Sub\n"
        );
    }

    #[test]
    fn preserves_attrs_where_clauses_items_variants_and_closure_param_types() {
        let s = Span::point(0);
        let derive_attr = OpaqueAttr {
            is_inner: false,
            raw_tokens: String::from("derive(Debug)"),
            span: s,
        };
        let field_attr = OpaqueAttr {
            is_inner: false,
            raw_tokens: String::from("allow(dead_code)"),
            span: s,
        };
        let wc = WhereClause {
            predicates: vec![WherePredicate::Implements {
                target: String::from("T"),
                bounds: vec![TypeExpr::Path {
                    roots: vec![],
                    segments: vec![String::from("Clone")],
                    args: vec![],
                    span: s,
                }],
                span: s,
            }],
            span: s,
        };

        let module = AstModule {
            inner_docs: vec![],
            inner_attrs: vec![],
            items: vec![
                Item::Struct(StructDecl {
                    docs: vec![],
                    attrs: vec![derive_attr.clone()],
                    visibility: Visibility::Public,
                    name: String::from("Boxed"),
                    generics: Some(GenericParams {
                        params: vec![GenericParam::Type {
                            name: String::from("T"),
                            span: s,
                        }],
                        span: s,
                    }),
                    where_clause: Some(wc.clone()),
                    fields: vec![StructField {
                        docs: vec![],
                        attrs: vec![field_attr.clone()],
                        visibility: Visibility::Private,
                        name: String::from("inner"),
                        ty: TypeExpr::Path {
                            roots: vec![],
                            segments: vec![String::from("T")],
                            args: vec![],
                            span: s,
                        },
                        span: s,
                    }],
                    span: s,
                }),
                Item::Enum(EnumDecl {
                    docs: vec![],
                    attrs: vec![derive_attr.clone()],
                    visibility: Visibility::Public,
                    name: String::from("Event"),
                    generics: None,
                    where_clause: Some(wc.clone()),
                    variants: vec![
                        EnumVariant {
                            docs: vec![],
                            attrs: vec![field_attr.clone()],
                            name: String::from("Pair"),
                            payload: VariantPayload::Tuple(vec![
                                TypeExpr::Path {
                                    roots: vec![],
                                    segments: vec![String::from("i32")],
                                    args: vec![],
                                    span: s,
                                },
                                TypeExpr::Path {
                                    roots: vec![],
                                    segments: vec![String::from("String")],
                                    args: vec![],
                                    span: s,
                                },
                            ]),
                            span: s,
                        },
                        EnumVariant {
                            docs: vec![],
                            attrs: vec![],
                            name: String::from("Named"),
                            payload: VariantPayload::Struct(vec![StructField {
                                docs: vec![],
                                attrs: vec![],
                                visibility: Visibility::Private,
                                name: String::from("code"),
                                ty: TypeExpr::Path {
                                    roots: vec![],
                                    segments: vec![String::from("u16")],
                                    args: vec![],
                                    span: s,
                                },
                                span: s,
                            }]),
                            span: s,
                        },
                    ],
                    span: s,
                }),
                Item::Trait(TraitDecl {
                    docs: vec![],
                    attrs: vec![derive_attr.clone()],
                    visibility: Visibility::Public,
                    name: String::from("Container"),
                    generics: None,
                    where_clause: Some(wc.clone()),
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
                }),
                Item::Impl(ImplDecl {
                    docs: vec![],
                    attrs: vec![derive_attr],
                    generics: Some(GenericParams {
                        params: vec![GenericParam::Type {
                            name: String::from("T"),
                            span: s,
                        }],
                        span: s,
                    }),
                    trait_type: Some(TypeExpr::Path {
                        roots: vec![],
                        segments: vec![String::from("Container")],
                        args: vec![],
                        span: s,
                    }),
                    self_type: TypeExpr::Path {
                        roots: vec![],
                        segments: vec![String::from("Boxed")],
                        args: vec![TypeExpr::Path {
                            roots: vec![],
                            segments: vec![String::from("T")],
                            args: vec![],
                            span: s,
                        }],
                        span: s,
                    },
                    where_clause: Some(wc),
                    items: vec![
                        ImplItem::AssocType {
                            docs: vec![],
                            attrs: vec![],
                            name: String::from("Item"),
                            ty: TypeExpr::Path {
                                roots: vec![],
                                segments: vec![String::from("T")],
                                args: vec![],
                                span: s,
                            },
                            span: s,
                        },
                        ImplItem::Sub(SubDecl {
                            docs: vec![],
                            attrs: vec![],
                            visibility: Visibility::Private,
                            is_const: false,
                            is_async: false,
                            name: String::from("apply"),
                            name_span: s,
                            generics: None,
                            params: vec![],
                            where_clause: None,
                            body: vec![Stmt::Expr {
                                expr: Expr::Closure(ClosureExpr {
                                    is_move: false,
                                    params: vec![ClosureParam {
                                        pattern: Pattern::Ident {
                                            is_mutable: false,
                                            name: String::from("n"),
                                            span: s,
                                        },
                                        ty: Some(TypeExpr::Path {
                                            roots: vec![],
                                            segments: vec![String::from("i64")],
                                            args: vec![],
                                            span: s,
                                        }),
                                        span: s,
                                    }],
                                    kind: ClosureKind::ExprFunction(Box::new(Expr::Unary {
                                        op: UnaryOp::Deref,
                                        inner: Box::new(Expr::Ident {
                                            name: String::from("n"),
                                            span: s,
                                        }),
                                        span: s,
                                    })),
                                    span: s,
                                }),
                                span: s,
                            }],
                            span: s,
                        }),
                    ],
                    span: s,
                }),
            ],
            span: s,
        };

        let out = Formatter::new().format_module(&module);
        assert!(
            out.contains("#[derive(Debug)]\nPublic Struct Boxed Of T Where T Implements Clone")
        );
        assert!(out.contains("    #[allow(dead_code)]\n    inner: T"));
        assert!(out.contains("#[derive(Debug)]\nPublic Enum Event Where T Implements Clone"));
        assert!(out.contains("    #[allow(dead_code)]\n    Pair(i32, String)"));
        assert!(out.contains("    Named { code: u16 }"));
        assert!(out.contains("Public Trait Container Where T Implements Clone"));
        assert!(out.contains("    Type Item\n    Function pop(Borrow Mutable self) Returns Option Of Self.Item\nEnd Trait"));
        assert!(out.contains("Impl Of T Container For Boxed Of T Where T Implements Clone"));
        assert!(out.contains("    Type Item = T"));
        assert!(out.contains("Function(n: i64) => *n"));
    }

    #[test]
    fn preserves_generic_type_param_projection_and_deduplicates_move_closure() {
        let s = Span::point(0);
        let module = AstModule {
            inner_docs: vec![],
            inner_attrs: vec![],
            items: vec![Item::Function(FunctionDecl {
                docs: vec![],
                attrs: vec![],
                visibility: Visibility::Public,
                is_const: false,
                is_async: false,
                name: String::from("take_first"),
                name_span: s,
                generics: Some(GenericParams {
                    params: vec![GenericParam::Type {
                        name: String::from("T"),
                        span: s,
                    }],
                    span: s,
                }),
                params: vec![Param::Typed {
                    pattern: Pattern::Ident {
                        is_mutable: false,
                        name: String::from("c"),
                        span: s,
                    },
                    ty: TypeExpr::Borrow {
                        lifetime: None,
                        is_mutable: true,
                        inner: Box::new(TypeExpr::Path {
                            roots: vec![],
                            segments: vec![String::from("T")],
                            args: vec![],
                            span: s,
                        }),
                        span: s,
                    },
                    span: s,
                }],
                returns_span: s,
                return_type: TypeExpr::Path {
                    roots: vec![],
                    segments: vec![String::from("Option")],
                    args: vec![TypeExpr::Path {
                        roots: vec![],
                        segments: vec![String::from("T"), String::from("Item")],
                        args: vec![],
                        span: s,
                    }],
                    span: s,
                },
                where_clause: Some(WhereClause {
                    predicates: vec![WherePredicate::Implements {
                        target: String::from("T"),
                        bounds: vec![TypeExpr::Path {
                            roots: vec![],
                            segments: vec![String::from("Container")],
                            args: vec![],
                            span: s,
                        }],
                        span: s,
                    }],
                    span: s,
                }),
                body: vec![
                    Stmt::Expr {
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
                    },
                    Stmt::Return {
                        value: Some(Expr::MethodCall {
                            receiver: Box::new(Expr::Ident {
                                name: String::from("c"),
                                span: s,
                            }),
                            method: String::from("pop"),
                            method_span: s,
                            turbofish: vec![],
                            args: vec![],
                            span: s,
                        }),
                        span: s,
                    },
                ],
                span: s,
            })],
            span: s,
        };

        let out = Formatter::new().format_module(&module);
        assert!(out.contains("Returns Option Of T.Item Where T Implements Container"));
        assert!(out.contains("Move Function(x) => x"));
        assert!(!out.contains("Move Move"));
    }
}
