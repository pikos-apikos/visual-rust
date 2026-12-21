# Visual Rust (.vr) Normative Grammar (Milestone 0)

This document defines the normative lexical rules, grammar, and syntactic conventions for Visual Rust (`.vr`) Milestone 0.

## 1. Lexical Rules

### 1.1 Encoding and Whitespace
- Source files are UTF-8 text.
- Horizontal whitespace (`' '`, `'\t'`) separates tokens and carries no semantic meaning. Indentation is conventional only.
- Newlines (`\n` or `\r\n`) are significant statement terminators.
- Semicolons (`;`) are NOT valid statement terminators in `.vr` source outside opaque Rust islands and fixed-size array delimiters (`[T; N]` / `[e; N]`).

### 1.2 Comments
- Line comments begin with `//` and extend to the end of the line (not including the newline).
- Doc comments begin with `///` (outer) or `//!` (inner) and are preserved as attached documentation trivia.
- Block comments `/* ... */` support nesting, matching Rust.

### 1.3 Keywords
Keywords are **case-sensitive** and written in canonical PascalCase (except `self`):

```text
Use        As         Module     Public     Crate      Super
Async      Function   Sub        Dim        Struct     Enum
Trait      Impl       Type       Const      Static     Returns
Of         Lifetime   Where      Implements Outlives   If
Then       Else       Match      Case       While      Let
In         For        Return     Mutable    Move       Borrow
Using      Spawn      Channel    End        Self       self
```

### 1.4 Identifiers and Backtick Escaping
- In the std-only lexer, identifiers start with `_` or any Unicode alphabetic scalar (`char::is_alphabetic`) and continue with `_` or any Unicode alphanumeric scalar (`char::is_alphanumeric`).
- **Case-insensitive keyword reservation:** An unescaped identifier MUST NOT match any Visual Rust keyword case-insensitively (for example, `function`, `FUNCTION`, `using`, `borrow`, `end`, `as` are rejected as invalid identifiers with `VR0004`). Exceptions: (1) lowercase `crate` or `super` immediately followed on the same line (with optional spaces/tabs) by `::` is lexed as a qualified path root (`crate::`, `super::`); (2) lowercase `static` immediately following the `Lifetime` keyword (`Lifetime static`) is lexed as the built-in `'static` lifetime name without `VR0004`.
- **Backtick-escaped identifiers (Wave 1):** Any valid Rust identifier (other than `_` and raw-forbidden `crate`, `super`, `self`, `Self`) may be escaped in backticks as `` `ident` `` (for example, `` `end` ``, `` `dim` ``, `` `match` ``). Lowering emits plain `ident` for non-Rust keywords (`end`, `dim`) and Rust raw identifier `r#ident` for strict/reserved Rust keywords (`r#match`, `r#type`). Escaped identifiers are accepted everywhere an identifier is valid except lifetimes and `.await`.
- `Self` refers to the implementing type; `self` refers to the receiver parameter/value (and `self::` in path root position).

### 1.5 Literals
- Integer literals: decimal (`42`, `1_000`), hex (`0xff`), octal (`0o77`), binary (`0b1010`), optional type suffix (`42u64`, `10usize`).
- Floating-point literals: `3.14`, `1.0e-5`, optional suffix (`f32`, `f64`).
- String literals: double-quoted `"..."` with Rust escape sequences; raw strings `r#"..."#`.
- Character literals: `'a'`, `'\n'`.
- Byte literals (Wave 1): ASCII byte char literals `b'x'`, `b'\n'`, `b'\x00'` and ASCII byte string literals `b"..."` (raw byte strings `br"..."` / `br#"..."#` remain fail-closed).
- Boolean literals: `true`, `false`.

### 1.6 Operators and Punctuation
- Assignment and compound assignment: `=`, `+=`, `-=`, `*=`, `/=`, `%=`
- Comparison: `==`, `!=`, `<`, `<=`, `>`, `>=`
- Logical: `&&`, `||`, `!`
- Arithmetic and bitwise: `+`, `-`, `*`, `/`, `%`, `&`, `|`, `^`, `<<`, `>>`
- Delimiters and punctuation: `(`, `)`, `[`, `]`, `{`, `}`, `,`, `:`, `::`, `.`, `..`, `..=`, `=>`, `?`, `_`

### 1.7 Statement Separation and Line Continuation
- A newline terminates the current statement unless the parser is inside:
  1. Parentheses `(...)`, brackets `[...]`, or braces `{...}` (including struct literals and opaque macro bodies).
  2. Immediately after a binary operator (`+`, `-`, `*`, `/`, `%`, `&&`, `||`, `==`, `!=`, `<`, `<=`, `>`, `>=`, `=`, `=>`, `,`).
  3. Immediately before a leading `.` on the next non-blank line (chained method calls such as `.iter()\n    .filter(...)\n    .collect()`).
  4. Immediately before a leading `Where` on the next non-blank line continuing a `Function`, `Sub`, `Struct`, `Enum`, `Trait`, or `Impl` header.
- Blank lines and comment-only lines are ignored between statements.

## 2. Named Block Terminators

Every block-structured construct closes with an explicit named `End` terminator:

| Construct | Opening Keyword(s) | Closing Terminator |
|-----------|--------------------|--------------------|
| Function | `[Public] [Async] Function` | `End Function` |
| Subroutine | `[Public] [Async] Sub` | `End Sub` |
| Conditional | `If <cond> Then` | `End If` |
| While / While Let | `While <cond>` / `While Let <pat> = <expr>` | `End While` |
| For loop | `For <pat> In <expr>` | `End For` |
| Pattern match | `Match <expr>` | `End Match` |
| Scoped borrow | `Using Borrow [Mutable] <ident> = <expr>` | `End Using` |
| Struct | `[Public] Struct` | `End Struct` |
| Enum | `[Public] Enum` | `End Enum` |
| Trait | `[Public] Trait` | `End Trait` |
| Impl | `Impl` | `End Impl` |

## 3. Normative EBNF Grammar (M0)

```ebnf
Module          := { OuterAttr | InnerAttr | Item | NEWLINE } EOF ;

Visibility      := "Public" [ "(" ( "Crate" | "Super" | "In" VisPath ) ")" ] ;
VisPath         := ( "crate::" | "super::" { "super::" } ) Ident { "::" Ident } ;

Item            := UseDecl
                 | ModuleDecl
                 | ConstDecl
                 | StaticDecl
                 | FunctionDecl
                 | SubDecl
                 | StructDecl
                 | EnumDecl
                 | TraitDecl
                 | ImplDecl
                 | OpaqueMacro ;

ModuleDecl      := { OuterAttr } [ Visibility ] "Module" Ident NEWLINE ;
(* Inline module blocks (`Module name { ... }`) are rejected. *)

ConstDecl       := { OuterAttr } [ Visibility ] "Const" Ident ":" TypeExpr "=" Expr NEWLINE ;
StaticDecl      := { OuterAttr } [ Visibility ] "Static" Ident ":" TypeExpr "=" Expr NEWLINE ;
(* `Static Mutable` and `Const Function` / `Const Sub` are rejected. *)

UseDecl         := [ Visibility ] "Use" UseTree NEWLINE ;
UseTree         := UsePath [ "As" Ident ]
                 | UsePath "::" "*"
                 | "*"
                 | [ UsePath "::" ] "{" UseTree { "," UseTree } [ "," ] "}"
                 | "self" [ "As" Ident ] ;
(* Standalone `"*"` is permitted only inside prefixed `{ ... }` groups (e.g. `Use foo::{a, *}`).
   Empty `{}`, top-level `Use *`, unprefixed `Use { * }`, bare `Use self`, and alias `_` are rejected. *)
UsePath         := [ PathRoots ] Ident { "::" Ident } ;
PathRoots       := "crate::" | "self::" | "super::" { "super::" } ;

FunctionDecl    := { OuterAttr } [ Visibility ] [ "Async" ] "Function" Ident
                   [ GenericParams ] "(" [ ParamList ] ")" "Returns" TypeExpr
                   [ [ NEWLINE ] WhereClause ] NEWLINE
                   { Stmt }
                   "End" "Function" NEWLINE ;

SubDecl         := { OuterAttr } [ Visibility ] [ "Async" ] "Sub" Ident
                   [ GenericParams ] "(" [ ParamList ] ")"
                   [ [ NEWLINE ] WhereClause ] NEWLINE
                   { Stmt }
                   "End" "Sub" NEWLINE ;

ParamList       := Param { "," Param } [ "," ] ;
Param           := SelfParam | Ident ":" TypeExpr ;
SelfParam       := [ "Borrow" [ "Mutable" ] ] "self" | "Mutable" "self" ;

GenericParams   := "Of" GenericParam { "," GenericParam } ;
GenericParam    := "Lifetime" Ident | Ident ;
(* Constraint: all Lifetime params MUST precede all type params. *)

WhereClause     := "Where" WherePred { "," WherePred } ;
WherePred       := Ident "Implements" TraitBound { "+" TraitBound }
                 | Ident "Outlives" "Lifetime" Ident
                 | "Lifetime" Ident "Outlives" "Lifetime" Ident ;
TraitBound      := Path [ GenericArgs ] ;

StructDecl      := { OuterAttr } [ Visibility ] "Struct" Ident
                   [ GenericParams ] [ WhereClause ] NEWLINE
                   { StructField }
                   "End" "Struct" NEWLINE ;
StructField     := { OuterAttr } [ Visibility ] Ident ":" TypeExpr NEWLINE ;

EnumDecl        := { OuterAttr } [ Visibility ] "Enum" Ident
                   [ GenericParams ] [ WhereClause ] NEWLINE
                   { EnumVariant }
                   "End" "Enum" NEWLINE ;
EnumVariant     := { OuterAttr } Ident [ VariantPayload ] NEWLINE ;
VariantPayload  := "(" TypeExpr { "," TypeExpr } [ "," ] ")"
                 | "{" StructFieldInline { "," StructFieldInline } [ "," ] "}" ;
StructFieldInline := Ident ":" TypeExpr ;

TraitDecl       := { OuterAttr } [ Visibility ] "Trait" Ident
                   [ GenericParams ] [ WhereClause ] NEWLINE
                   { TraitItem }
                   "End" "Trait" NEWLINE ;
TraitItem       := AssocTypeDecl | FunctionSig | SubSig | FunctionDecl | SubDecl ;
AssocTypeDecl   := "Type" Ident NEWLINE ;
FunctionSig     := [ "Async" ] "Function" Ident [ GenericParams ]
                   "(" [ ParamList ] ")" "Returns" TypeExpr [ WhereClause ] NEWLINE ;
SubSig          := [ "Async" ] "Sub" Ident [ GenericParams ]
                   "(" [ ParamList ] ")" [ WhereClause ] NEWLINE ;

ImplDecl        := { OuterAttr } "Impl" [ GenericParams ]
                   [ TypeExpr "For" ] TypeExpr [ WhereClause ] NEWLINE
                   { ImplItem }
                   "End" "Impl" NEWLINE ;
ImplItem        := AssocTypeDef | FunctionDecl | SubDecl ;
AssocTypeDef    := "Type" Ident "=" TypeExpr NEWLINE ;

Stmt            := DimStmt
                 | UsingStmt
                 | ReturnStmt
                 | IfStmt
                 | WhileStmt
                 | ForStmt
                 | MatchStmt
                 | AssignStmt
                 | ExprStmt ;

DimStmt         := "Dim" [ "Mutable" ] Pattern [ ":" TypeExpr ] "=" Expr NEWLINE ;

UsingStmt       := "Using" "Borrow" [ "Mutable" ] Ident "=" Expr NEWLINE
                   { Stmt }
                   "End" "Using" NEWLINE ;

ReturnStmt      := "Return" [ Expr ] NEWLINE ;
(* In Function: Expr is required. In Sub: Expr must be omitted (bare Return). *)

IfStmt          := "If" Expr "Then" NEWLINE
                   { Stmt }
                   { "Else" "If" Expr "Then" NEWLINE { Stmt } }
                   [ "Else" NEWLINE { Stmt } ]
                   "End" "If" NEWLINE ;

WhileStmt       := "While" ( "Let" Pattern "=" Expr | Expr ) NEWLINE
                   { Stmt }
                   "End" "While" NEWLINE ;

ForStmt         := "For" Pattern "In" Expr NEWLINE
                   { Stmt }
                   "End" "For" NEWLINE ;

MatchStmt       := "Match" Expr NEWLINE
                   { CaseArm }
                   "End" "Match" NEWLINE ;
CaseArm         := "Case" Pattern [ "If" Expr ] "=>" Expr NEWLINE
                 | "Case" Pattern [ "If" Expr ] NEWLINE { Stmt } ;
(* Expression-bodied `Case` arms cannot contain `Return`; use a block-bodied `Case` arm instead. *)

AssignStmt      := Expr ( "=" | "+=" | "-=" | "*=" | "/=" | "%=" ) Expr NEWLINE ;
ExprStmt        := Expr NEWLINE ;

TypeExpr        := "Impl" ImplBound { "+" ImplBound }
                 | "Borrow" [ "Lifetime" ( Ident | "_" ) ] [ "Mutable" ] TypeExpr
                 | "(" [ TypeExpr { "," TypeExpr } [ "," ] ] ")"
                 | "[" TypeExpr [ ";" ArrayLength ] "]"
                 | TypePath [ "Of" TypeArg { "," TypeArg } ] ;
ImplBound       := "Lifetime" Ident
                 | ( "Fn" | "FnMut" | "FnOnce" ) "(" [ TypeExpr { "," TypeExpr } [ "," ] ] ")" [ "Returns" TypeExpr ]
                 | TypePath [ "Of" TypeArg { "," TypeArg } ] ;
TypePath        := [ PathRoots ] ( "Self" | Ident ) { ( "::" | "." ) Ident } ;
TypeArg         := "Lifetime" ( Ident | "_" ) | TypeExpr ;
ArrayLength     := IntLit | Path ;
(* Anonymous `Lifetime _` is permitted in Borrow types and TypeArgs, and rejected in GenericParams, WhereClause, and ImplBound.
   `Impl` trait types are permitted ONLY as top-level Function/Sub parameter types or top-level Function return types,
   must include at least one trait bound, and disallow duplicate lifetimes, `For`, `?Trait`, `dyn`, and qualified `Fn` bounds. *)

Pattern         := "_"
                 | Literal
                 | "Borrow" [ "Mutable" ] Pattern
                 | [ "Mutable" ] Ident
                 | Path [ "(" [ Pattern { "," Pattern } [ "," ] ] ")" ]
                 | "(" [ Pattern { "," Pattern } [ "," ] ] ")" ;

Expr            := ClosureExpr
                 | SpawnExpr
                 | ChannelExpr
                 | BorrowExpr
                 | MoveExpr
                 | RangeExpr ;

RangeExpr       := BinaryExpr [ ( ".." | "..=" ) [ BinaryExpr ] ]
                 | ( ".." | "..=" ) [ BinaryExpr ] ;

BinaryExpr      := CastExpr { BinaryOp CastExpr } ;
CastExpr        := UnaryExpr { "As" CastType } ;
(* CastType uses single-arg Of mode; `<` and `>` terminate CastType so `x As i32 < y` parses cleanly. *)
BinaryOp        := "||" | "&&" | "==" | "!=" | "<" | "<=" | ">" | ">="
                 | "+" | "-" | "*" | "/" | "%" ;

ClosureExpr     := [ "Move" ] "Function" "(" [ ClosureParams ] ")" "=>" Expr
                 | [ "Move" ] "Function" "(" [ ClosureParams ] ")" "Returns" TypeExpr NEWLINE
                   { Stmt } "End" "Function"
                 | [ "Move" ] "Sub" "(" [ ClosureParams ] ")" NEWLINE
                   { Stmt } "End" "Sub" ;
ClosureParams   := ClosureParam { "," ClosureParam } [ "," ] ;
ClosureParam    := Pattern [ ":" TypeArg ] ;
(* Zero-heuristic `Of` disambiguation: in comma-separated `TypeArg` positions (`Of` arguments,
   `Impl Fn(...)` arguments, tuple elements, and `ClosureParam` type annotations), multi-arg `Of`
   types are parenthesized `(Result Of i32, String)`, and tuples whose first element ends in `Of`
   parenthesize their first element `((Option Of i32), String)`. *)

SpawnExpr       := "Spawn" Expr ;
ChannelExpr     := "Channel" "(" [ Expr ] ")" ;
BorrowExpr      := "Borrow" [ "Mutable" ] UnaryExpr ;
MoveExpr        := "Move" ClosureExpr ;
UnaryExpr       := ( "-" | "!" | "*" ) UnaryExpr | PostfixExpr ;

PostfixExpr     := PrimaryExpr { PostfixOp } ;
PostfixOp       := "." Ident "(" [ ArgList ] ")"
                 | "." Ident
                 | ".await"
                 | "?"
                 | "(" [ ArgList ] ")"
                 | "[" Expr "]" ;
ArgList         := Expr { "," Expr } [ "," ] ;

PrimaryExpr     := Path [ StructLitBody ]
                 | Literal
                 | "(" Expr ")"
                 | "(" [ Expr "," { Expr "," } [ Expr ] ] ")"
                 | "[" [ Expr ";" ArrayLength | Expr { "," Expr } [ "," ] ] "]"
                 | OpaqueMacro ;
StructLitBody   := "{" [ StructLitField { "," StructLitField } [ "," ] ] "}" ;
StructLitField  := Ident [ ":" Expr ] ;
Path            := [ PathRoots ] ( "Self" | "self" | Ident ) { "::" Ident } ;

OpaqueAttr      := "#" [ "!" ] "[" RawRustTokenTree "]" ;
OpaqueMacro     := Path "!" ( "(" RawRustTokenTree ")"
                            | "[" RawRustTokenTree "]"
                            | "{" RawRustTokenTree "}" ) ;
```

## 4. Semantic & Syntactic Rules Summary

1. **Functions vs Subroutines:**
   - `Function` MUST declare `Returns <TypeExpr>` and return values via explicit `Return <expr>` statements.
   - `Sub` implicitly returns `()` and allows bare `Return` (early exit).
   - Implicit tail expressions are NOT permitted in `.vr`.
2. **Associated Type Projections:**
   - Inside `Trait` and `Impl` blocks, associated type projections on `Self` or generic type parameters use dot notation (`Self.Item`, `T.Item`) and lower to `Self::Item`, `T::Item`.
3. **Generics, `Of` Disambiguation, and Bounds:**
   - Generic parameters are introduced with `Of`, with all `Lifetime` parameters strictly before type parameters (`Of Lifetime a, T`).
   - All trait and lifetime bounds live in `Where` clauses (`T Implements PartialOrd`, `T Outlives Lifetime a`, `Lifetime a Outlives Lifetime b`).
   - **Two-level `Of` disambiguation:**
     - Top-level generic type applications accept comma-separated `TypeArg` lists (`Result Of Vec Of String, TransferError`), stopping before an outer parameter, struct/variant field, `Where` predicate, or untyped closure parameter (`Function(x: Vec Of i32, y) => y`).
     - Inside tuple types `(A, B)`, each element parses with single-argument `Of` (`(Vec Of i32, String)` -> `(Vec<i32>, String)`); multi-argument `Of` types inside tuples or nested inside another `Of` are grouped with parentheses (`((Result Of i32, String), bool)`, `Option Of (Result Of i32, String)`, `Result Of (HashMap Of String, i32), String`).
4. **Explicit Concurrency Primitives:**
   - `Channel()` lowers to `std::sync::mpsc::channel()`.
   - `Channel(n)` lowers to `std::sync::mpsc::sync_channel(n)`.
   - `Spawn expr` lowers to `std::thread::spawn(expr)`.
5. **Opaque Rust Islands:**
   - Outer/inner attributes (`#[...]`, `#![...]`) and function-like macro invocations (`path!(...)`, `path![...]`, `path!{...}`) are captured as verbatim Rust token trees.
   - Procedural macros execute only on lowered `.rs` output and never inspect `.vr` syntax directly.
