use vr_spans::Span;

use crate::token::PathRootKind;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AstModule {
    pub inner_docs: Vec<String>,
    pub inner_attrs: Vec<OpaqueAttr>,
    pub items: Vec<Item>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Visibility {
    Private,
    Public,
    PublicCrate,
    PublicSuper,
    PublicIn {
        roots: Vec<(PathRootKind, Span)>,
        segments: Vec<(String, Span)>,
        span: Span,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpaqueAttr {
    pub is_inner: bool,
    pub raw_tokens: String,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MacroDelim {
    Paren,
    Bracket,
    Brace,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpaqueMacro {
    pub path: Vec<String>,
    pub delim: MacroDelim,
    pub raw_tokens: String,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    Use(UseDecl),
    Module(ModuleDecl),
    TypeAlias(TypeAliasDecl),
    Const(ConstDecl),
    Static(StaticDecl),
    Function(FunctionDecl),
    Sub(SubDecl),
    Struct(StructDecl),
    Enum(EnumDecl),
    Trait(TraitDecl),
    Impl(ImplDecl),
    OpaqueMacro(OpaqueMacro),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleDecl {
    pub docs: Vec<String>,
    pub attrs: Vec<OpaqueAttr>,
    pub visibility: Visibility,
    pub module_kw_span: Span,
    pub name: String,
    pub name_span: Span,
    pub items: Option<Vec<Item>>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeAliasDecl {
    pub docs: Vec<String>,
    pub attrs: Vec<OpaqueAttr>,
    pub visibility: Visibility,
    pub name: String,
    pub name_span: Span,
    pub generics: Option<GenericParams>,
    pub where_clause: Option<WhereClause>,
    pub ty: TypeExpr,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConstDecl {
    pub docs: Vec<String>,
    pub attrs: Vec<OpaqueAttr>,
    pub visibility: Visibility,
    pub name: String,
    pub name_span: Span,
    pub ty: TypeExpr,
    pub value: Expr,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaticDecl {
    pub docs: Vec<String>,
    pub attrs: Vec<OpaqueAttr>,
    pub visibility: Visibility,
    pub name: String,
    pub name_span: Span,
    pub ty: TypeExpr,
    pub value: Expr,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArrayLength {
    IntegerLit { raw: String, span: Span },
    Path { expr: Box<Expr>, span: Span },
    Expr { expr: Box<Expr>, span: Span },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UseDecl {
    pub docs: Vec<String>,
    pub attrs: Vec<OpaqueAttr>,
    pub visibility: Visibility,
    pub tree: UseTree,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsePath {
    pub roots: Vec<(PathRootKind, Span)>,
    pub segments: Vec<(String, Span)>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UseTree {
    Path(UsePath),
    Alias {
        path: UsePath,
        alias: String,
        alias_span: Span,
        span: Span,
    },
    Glob {
        prefix: UsePath,
        span: Span,
    },
    SelfRef {
        alias: Option<(String, Span)>,
        span: Span,
    },
    Group {
        prefix: Option<UsePath>,
        items: Vec<UseTree>,
        span: Span,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GenericParams {
    pub params: Vec<GenericParam>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GenericParam {
    Lifetime { name: String, span: Span },
    Type { name: String, span: Span },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WhereClause {
    pub predicates: Vec<WherePredicate>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WherePredicate {
    Implements {
        target: String,
        bounds: Vec<TypeExpr>,
        span: Span,
    },
    TypeOutlives {
        target: String,
        lifetime: String,
        span: Span,
    },
    LifetimeOutlives {
        longer: String,
        shorter: String,
        span: Span,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelfKind {
    Owned,
    OwnedMut,
    Borrow,
    BorrowMut,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Param {
    SelfParam {
        kind: SelfKind,
        span: Span,
    },
    Typed {
        pattern: Pattern,
        ty: TypeExpr,
        span: Span,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FunctionDecl {
    pub docs: Vec<String>,
    pub attrs: Vec<OpaqueAttr>,
    pub visibility: Visibility,
    pub is_const: bool,
    pub is_async: bool,
    pub name: String,
    pub name_span: Span,
    pub generics: Option<GenericParams>,
    pub params: Vec<Param>,
    pub returns_span: Span,
    pub return_type: TypeExpr,
    pub where_clause: Option<WhereClause>,
    pub body: Vec<Stmt>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubDecl {
    pub docs: Vec<String>,
    pub attrs: Vec<OpaqueAttr>,
    pub visibility: Visibility,
    pub is_const: bool,
    pub is_async: bool,
    pub name: String,
    pub name_span: Span,
    pub generics: Option<GenericParams>,
    pub params: Vec<Param>,
    pub where_clause: Option<WhereClause>,
    pub body: Vec<Stmt>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StructDecl {
    pub docs: Vec<String>,
    pub attrs: Vec<OpaqueAttr>,
    pub visibility: Visibility,
    pub name: String,
    pub generics: Option<GenericParams>,
    pub where_clause: Option<WhereClause>,
    pub fields: Vec<StructField>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StructField {
    pub docs: Vec<(String, Span)>,
    pub attrs: Vec<OpaqueAttr>,
    pub visibility: Visibility,
    pub name: String,
    pub ty: TypeExpr,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnumDecl {
    pub docs: Vec<String>,
    pub attrs: Vec<OpaqueAttr>,
    pub visibility: Visibility,
    pub name: String,
    pub generics: Option<GenericParams>,
    pub where_clause: Option<WhereClause>,
    pub variants: Vec<EnumVariant>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnumVariant {
    pub docs: Vec<(String, Span)>,
    pub attrs: Vec<OpaqueAttr>,
    pub name: String,
    pub payload: VariantPayload,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VariantPayload {
    Unit,
    Tuple(Vec<TypeExpr>),
    Struct(Vec<StructField>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraitDecl {
    pub docs: Vec<String>,
    pub attrs: Vec<OpaqueAttr>,
    pub visibility: Visibility,
    pub name: String,
    pub generics: Option<GenericParams>,
    pub where_clause: Option<WhereClause>,
    pub items: Vec<TraitItem>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FunctionSig {
    pub docs: Vec<String>,
    pub attrs: Vec<OpaqueAttr>,
    pub is_async: bool,
    pub name: String,
    pub name_span: Span,
    pub generics: Option<GenericParams>,
    pub params: Vec<Param>,
    pub returns_span: Span,
    pub return_type: TypeExpr,
    pub where_clause: Option<WhereClause>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubSig {
    pub docs: Vec<String>,
    pub attrs: Vec<OpaqueAttr>,
    pub is_async: bool,
    pub name: String,
    pub name_span: Span,
    pub generics: Option<GenericParams>,
    pub params: Vec<Param>,
    pub where_clause: Option<WhereClause>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TraitItem {
    AssocType {
        docs: Vec<(String, Span)>,
        attrs: Vec<OpaqueAttr>,
        name: String,
        span: Span,
    },
    FunctionSig(FunctionSig),
    SubSig(SubSig),
    Function(FunctionDecl),
    Sub(SubDecl),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImplDecl {
    pub docs: Vec<String>,
    pub attrs: Vec<OpaqueAttr>,
    pub generics: Option<GenericParams>,
    pub trait_type: Option<TypeExpr>,
    pub self_type: TypeExpr,
    pub where_clause: Option<WhereClause>,
    pub items: Vec<ImplItem>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImplItem {
    AssocType {
        docs: Vec<(String, Span)>,
        attrs: Vec<OpaqueAttr>,
        name: String,
        ty: TypeExpr,
        span: Span,
    },
    Function(FunctionDecl),
    Sub(SubDecl),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssignOp {
    Assign,
    AddAssign,
    SubAssign,
    MulAssign,
    DivAssign,
    RemAssign,
    BitAndAssign,
    BitOrAssign,
    BitXorAssign,
    ShlAssign,
    ShrAssign,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Condition {
    Expr(Expr),
    Chain {
        terms: Vec<ConditionTerm>,
        span: Span,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConditionTerm {
    Let {
        pattern: Pattern,
        expr: Expr,
        span: Span,
    },
    Expr(Expr),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stmt {
    Use(UseDecl),
    Const(ConstDecl),
    Static(StaticDecl),
    Dim(DimStmt),
    Using(UsingStmt),
    Return {
        value: Option<Expr>,
        span: Span,
    },
    Break {
        label: Option<(String, Span)>,
        value: Option<Expr>,
        span: Span,
    },
    Continue {
        label: Option<(String, Span)>,
        span: Span,
    },
    If(IfStmt),
    Loop(LoopStmt),
    Block(BlockStmt),
    While(WhileStmt),
    For(ForStmt),
    Match(MatchStmt),
    Assign {
        target: Expr,
        op: AssignOp,
        value: Expr,
        span: Span,
    },
    Expr {
        expr: Expr,
        span: Span,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DimStmt {
    pub is_mutable: bool,
    pub pattern: Pattern,
    pub ty: Option<TypeExpr>,
    pub value: Option<Expr>,
    pub else_body: Option<Vec<Stmt>>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsingStmt {
    pub is_mutable: bool,
    pub binding: String,
    pub binding_span: Span,
    pub target: Expr,
    pub body: Vec<Stmt>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IfStmt {
    pub condition: Condition,
    pub then_body: Vec<Stmt>,
    pub else_if_branches: Vec<(Condition, Vec<Stmt>)>,
    pub else_body: Option<Vec<Stmt>>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IfBranch {
    pub stmts: Vec<Stmt>,
    pub yield_expr: Option<Box<Expr>>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IfExpr {
    pub condition: Condition,
    pub then_branch: IfBranch,
    pub else_if_branches: Vec<(Condition, IfBranch)>,
    pub else_branch: IfBranch,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoopStmt {
    pub label: Option<(String, Span)>,
    pub body: Vec<Stmt>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockStmt {
    pub label: Option<(String, Span)>,
    pub body: Vec<Stmt>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockExpr {
    pub label: Option<(String, Span)>,
    pub body: Vec<Stmt>,
    pub yield_expr: Option<Box<Expr>>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WhileStmt {
    pub label: Option<(String, Span)>,
    pub condition: Condition,
    pub body: Vec<Stmt>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForStmt {
    pub label: Option<(String, Span)>,
    pub pattern: Pattern,
    pub iter: Expr,
    pub body: Vec<Stmt>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchStmt {
    pub scrutinee: Expr,
    pub arms: Vec<CaseArm>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaseArmBody {
    Block {
        stmts: Vec<Stmt>,
        yield_expr: Option<Box<Expr>>,
    },
    Expr(Expr),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaseArm {
    pub pattern: Pattern,
    pub guard: Option<Expr>,
    pub body: CaseArmBody,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FnTraitKind {
    Fn,
    FnMut,
    FnOnce,
}

impl FnTraitKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Fn => "Fn",
            Self::FnMut => "FnMut",
            Self::FnOnce => "FnOnce",
        }
    }

    #[must_use]
    pub fn from_ident(name: &str) -> Option<Self> {
        match name {
            "Fn" => Some(Self::Fn),
            "FnMut" => Some(Self::FnMut),
            "FnOnce" => Some(Self::FnOnce),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImplBound {
    Lifetime {
        name: String,
        span: Span,
    },
    TraitPath {
        ty: TypeExpr,
        span: Span,
    },
    FnTrait {
        kind: FnTraitKind,
        args: Vec<TypeExpr>,
        return_type: Option<Box<TypeExpr>>,
        span: Span,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TypeExpr {
    Unit {
        span: Span,
    },
    Never {
        span: Span,
    },
    AssocBinding {
        name: String,
        ty: Box<TypeExpr>,
        span: Span,
    },
    Path {
        roots: Vec<(PathRootKind, Span)>,
        segments: Vec<String>,
        args: Vec<TypeExpr>,
        span: Span,
    },
    Lifetime {
        name: String,
        span: Span,
    },
    Borrow {
        lifetime: Option<String>,
        is_mutable: bool,
        inner: Box<TypeExpr>,
        span: Span,
    },
    Tuple {
        elems: Vec<TypeExpr>,
        span: Span,
    },
    Slice {
        elem: Box<TypeExpr>,
        span: Span,
    },
    Array {
        elem: Box<TypeExpr>,
        len: ArrayLength,
        span: Span,
    },
    ImplTrait {
        bounds: Vec<ImplBound>,
        span: Span,
    },
    DynTrait {
        bounds: Vec<ImplBound>,
        span: Span,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pattern {
    Wildcard {
        span: Span,
    },
    Rest {
        span: Span,
    },
    Ident {
        is_mutable: bool,
        name: String,
        span: Span,
    },
    Ref {
        is_mutable: bool,
        inner: Box<Pattern>,
        span: Span,
    },
    Path {
        roots: Vec<(PathRootKind, Span)>,
        segments: Vec<(String, Span)>,
        span: Span,
    },
    Literal {
        raw: String,
        span: Span,
    },
    Range {
        start: String,
        end: String,
        inclusive: bool,
        span: Span,
    },
    Or {
        pats: Vec<Pattern>,
        span: Span,
    },
    Tuple {
        elems: Vec<Pattern>,
        span: Span,
    },
    TupleVariant {
        roots: Vec<(PathRootKind, Span)>,
        path: Vec<String>,
        elems: Vec<Pattern>,
        span: Span,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    BitAnd,
    BitOr,
    BitXor,
    Shl,
    Shr,
    Eq,
    NotEq,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Neg,
    Not,
    Deref,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClosureParam {
    pub pattern: Pattern,
    pub ty: Option<TypeExpr>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClosureKind {
    ExprFunction(Box<Expr>),
    BlockFunction {
        return_type: Option<Box<TypeExpr>>,
        body: Vec<Stmt>,
        yield_expr: Option<Box<Expr>>,
    },
    Sub(Vec<Stmt>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClosureExpr {
    pub is_move: bool,
    pub params: Vec<ClosureParam>,
    pub kind: ClosureKind,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Expr {
    Ident {
        name: String,
        span: Span,
    },
    Path {
        roots: Vec<(PathRootKind, Span)>,
        segments: Vec<(String, Span)>,
        turbofish: Vec<(usize, Vec<TypeExpr>)>,
        span: Span,
    },
    Literal {
        raw: String,
        span: Span,
    },
    StructLit {
        roots: Vec<(PathRootKind, Span)>,
        path: Vec<(String, Span)>,
        fields: Vec<(String, Option<Expr>, Span)>,
        rest: Option<Box<Expr>>,
        span: Span,
    },
    Index {
        receiver: Box<Expr>,
        index: Box<Expr>,
        span: Span,
    },
    Range {
        start: Option<Box<Expr>>,
        end: Option<Box<Expr>>,
        inclusive: bool,
        span: Span,
    },
    Borrow {
        is_mutable: bool,
        inner: Box<Expr>,
        span: Span,
    },
    Move {
        inner: Box<Expr>,
        span: Span,
    },
    Spawn {
        inner: Box<Expr>,
        span: Span,
    },
    Channel {
        capacity: Option<Box<Expr>>,
        span: Span,
    },
    Await {
        inner: Box<Expr>,
        await_span: Span,
        span: Span,
    },
    Try {
        inner: Box<Expr>,
        qmark_span: Span,
        span: Span,
    },
    Field {
        base: Box<Expr>,
        field: String,
        field_span: Span,
        span: Span,
    },
    Call {
        callee: Box<Expr>,
        args: Vec<Expr>,
        span: Span,
    },
    MethodCall {
        receiver: Box<Expr>,
        method: String,
        method_span: Span,
        turbofish: Vec<TypeExpr>,
        args: Vec<Expr>,
        span: Span,
    },
    Binary {
        left: Box<Expr>,
        op: BinaryOp,
        right: Box<Expr>,
        span: Span,
    },
    Cast {
        expr: Box<Expr>,
        ty: TypeExpr,
        as_span: Span,
        span: Span,
    },
    Unary {
        op: UnaryOp,
        inner: Box<Expr>,
        span: Span,
    },
    Paren {
        inner: Box<Expr>,
        span: Span,
    },
    Tuple {
        elems: Vec<Expr>,
        span: Span,
    },
    ArrayLit {
        elems: Vec<Expr>,
        span: Span,
    },
    ArrayRepeat {
        value: Box<Expr>,
        len: ArrayLength,
        span: Span,
    },
    Closure(ClosureExpr),
    If(Box<IfExpr>),
    Match(Box<MatchStmt>),
    Block(Box<BlockExpr>),
    OpaqueMacro(OpaqueMacro),
}
