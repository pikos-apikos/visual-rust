# Visual Rust (.vr) Canonical Grammar Reference

Visual Rust (`.vr`) is an explicit, newline-terminated surface syntax that lowers deterministically to native Rust compiled by `rustc` with zero custom runtime.

## Lexical & Statement Rules
- Statements end with a newline. Do NOT write semicolons `;` outside fixed-size array brackets (`[T; N]`, `[expr; N]`) or opaque Rust macros/attributes.
- Keywords are case-sensitive PascalCase (except `self`): `Use`, `As`, `Public`, `Crate`, `Super`, `Async`, `Function`, `Sub`, `Dim`, `Struct`, `Enum`, `Trait`, `Impl`, `Type`, `Const`, `Static`, `Returns`, `Of`, `Lifetime`, `Where`, `Implements`, `Outlives`, `If`, `Then`, `Else`, `Match`, `Case`, `While`, `Let`, `In`, `For`, `Return`, `Mutable`, `Move`, `Borrow`, `Using`, `Spawn`, `Channel`, `End`, `Self`, `self`.
- Unescaped identifiers cannot match any keyword case-insensitively. Exception: `crate::` / `super::` path roots and `Lifetime static`. Any identifier colliding with a keyword (such as `` `end` ``, `` `match` ``, `` `type` ``) may be escaped in backticks.
- Every block closes with its named terminator: `End Function`, `End Sub`, `End If`, `End While`, `End For`, `End Match`, `End Using`, `End Struct`, `End Enum`, `End Trait`, `End Impl`.
- Literals: decimal/hex/octal/binary ints, floats, strings, raw strings, chars, ASCII byte literals (`b'x'`, `b"..."`), `true`, `false`.

## Visibility, Imports & Constants
- Visibility: `Public`, `Public(Crate)`, `Public(Super)`, `Public(In crate::path)`, `Public(In super::path)`.
- Imports: `Use path`, `Use path As alias`, `Use crate::a::{b, c As d, self}`, `Use super::prelude::*`.
- Constants & Statics: `Const NAME: Type = expr` and `Static NAME: Type = expr` (no `Static Mutable`, no `Const Function`).

## Functions, Subroutines & Closures
- Value-returning functions: `[Public] [Async] Function name [Of ...] (params) Returns Type [Where ...] ... End Function`. Explicit `Return expr` is required (no implicit tail expressions).
- Unit subroutines: `[Public] [Async] Sub name [Of ...] (params) [Where ...] ... End Sub`. Bare `Return` only.
- Self receivers: `self`, `Mutable self`, `Borrow self`, `Borrow Mutable self`.
- Closures: `Function(x) => expr`, `Function(x) Returns T ... End Function`, `Sub(x) ... End Sub`, with optional `Move` prefix.

## Types, Generics, Lifetimes & Borrowing
- Generic params and arguments use `Of` (never `<...>`): `Vec Of i32`, `Result Of i32, String`, `Option Of (Result Of i32, String)`. All `Lifetime` params precede type params (`Of Lifetime a, T`).
- Borrow types: `Borrow T`, `Borrow Mutable T`, `Borrow Lifetime a T`, `Borrow Lifetime _ T`, `Borrow Lifetime static str`.
- Arrays & slices: `[T]`, `[T; N]`, `[e1, e2]`, `[val; N]`. Tuples: `()`, `(T,)`, `(T, U)`.
- Trait bounds live only in `Where` clauses: `Where T Implements Clone + PartialOrd, T Outlives Lifetime a, Lifetime a Outlives Lifetime b`.
- Associated type projections on `Self` or in-scope generic params use dot notation (`Self.Item`, `T.Item`).
- Bindings: `Dim x = expr`, `Dim Mutable y: i32 = 0` (initializer required).
- Scoped borrows: `Using Borrow x = place ... End Using` and `Using Borrow Mutable x = place ... End Using` (lowers to `{ let x = &[mut] place; ... }`).

## Control Flow, Casts, Concurrency & Opaque Rust
- `If cond Then ... Else If cond Then ... Else ... End If`; `While cond ... End While`; `While Let pat = expr ... End While`; `For pat In iter ... End For`.
- `Match expr` with block arms (`Case pat [If guard]\n ...`) or expression arms (`Case pat [If guard] => expr`, no `Return`), closed by `End Match`.
- Casts: `expr As Type`. Postfix `.await` and `?` match Rust.
- Concurrency: `Channel()`, `Channel(cap)`, `Spawn expr`.
- Attributes (`#[...]`, `#![...]`) and function-like macros (`vec![...]`, `format!(...)`, `println!(...)`) pass verbatim Rust token trees.
- Return ONLY complete, self-contained `.vr` library code with no prose outside a single code block.
