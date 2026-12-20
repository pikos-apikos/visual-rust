#![forbid(unsafe_code)]

pub mod ast;
pub mod lexer;
pub mod parser;
pub mod token;

pub use ast::{
    AssignOp, AstModule, BinaryOp, CaseArm, ClosureExpr, ClosureKind, ClosureParam, DimStmt,
    EnumDecl, EnumVariant, Expr, ForStmt, FunctionDecl, FunctionSig, GenericParam, GenericParams,
    IfStmt, ImplDecl, ImplItem, Item, MacroDelim, MatchStmt, OpaqueAttr, OpaqueMacro, Param,
    Pattern, SelfKind, Stmt, StructDecl, StructField, SubDecl, SubSig, TraitDecl, TraitItem,
    TypeExpr, UnaryOp, UseDecl, UsingStmt, VariantPayload, Visibility, WhereClause, WherePredicate,
    WhileStmt,
};
pub use lexer::{LexOutput, Lexer};
pub use parser::{ParseOutput, Parser, parse};
pub use token::{Keyword, Token, TokenKind};
