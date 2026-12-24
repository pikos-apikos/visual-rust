#![forbid(unsafe_code)]

pub mod ast;
pub mod lexer;
pub mod opaque_guard;
pub mod parser;
pub mod token;

pub use ast::{
    ArrayLength, AssignOp, AstModule, BinaryOp, BlockExpr, BlockStmt, CaseArm, CaseArmBody,
    ClosureExpr, ClosureKind, ClosureParam, Condition, ConditionTerm, ConstDecl, DimStmt, EnumDecl,
    EnumVariant, Expr, FnTraitKind, ForStmt, FunctionDecl, FunctionSig, GenericParam,
    GenericParams, IfBranch, IfExpr, IfStmt, ImplBound, ImplDecl, ImplItem, Item, LoopStmt,
    MacroDelim, MatchStmt, ModuleDecl, OpaqueAttr, OpaqueMacro, Param, Pattern, SelfKind,
    StaticDecl, Stmt, StructDecl, StructField, SubDecl, SubSig, TraitDecl, TraitItem,
    TypeAliasDecl, TypeExpr, UnaryOp, UseDecl, UsePath, UseTree, UsingStmt, VariantPayload,
    Visibility, WhereClause, WherePredicate, WhileStmt,
};
pub use lexer::{LexOutput, Lexer};
pub use parser::{ParseOutput, Parser, parse};
pub use token::{
    Keyword, PathRootKind, Token, TokenKind, canonical_vr_ident, is_rust_raw_forbidden,
    is_rust_raw_keyword, lower_ident, needs_vr_backtick,
};
