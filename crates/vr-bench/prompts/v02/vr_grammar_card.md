# Visual Rust (.vr) Canonical Grammar Reference (v0.2)

Visual Rust (`.vr`) is an explicit, newline-terminated surface syntax that lowers deterministically to native Rust (`rustc` Edition 2021) with zero custom runtime.

## Lexical & Statement Rules
- Statements end with a newline. Do NOT write semicolons `;` outside fixed-size array brackets (`[T; N]`, `[val; N]`) or opaque Rust macros/attributes.
- Keywords are case-sensitive PascalCase (except `self`): `Use`, `As`, `Module`, `Public`, `Crate`, `Super`, `Async`, `Function`, `Sub`, `Dim`, `Struct`, `Enum`, `Trait`, `Impl`, `Type`, `Const`, `Static`, `Returns`, `Of`, `Lifetime`, `Where`, `Implements`, `Outlives`, `If`, `Then`, `Else`, `Match`, `Case`, `While`, `Let`, `In`, `For`, `Return`, `Mutable`, `Move`, `Borrow`, `Using`, `Spawn`, `Channel`, `End`, `Self`, `self`.
- Unescaped identifiers cannot match any keyword case-insensitively (exceptions: `crate::` / `super::` path roots and `Lifetime static`). Colliding names (such as `` `end` ``, `` `type` ``) may be escaped in backticks.
- Every block closes with its named terminator: `End Function`, `End Sub`, `End If`, `End While`, `End For`, `End Match`, `End Using`, `End Struct`, `End Enum`, `End Trait`, `End Impl`.
- Literals: decimal/hex/octal/binary ints, floats, strings, raw strings, chars, ASCII byte literals (`b'x'`, `b"..."`), `true`, `false`.

## Visibility, Modules, Imports & Constants
- Visibility: `Public`, `Public(Crate)`, `Public(Super)`, `Public(In crate::path)`, `Public(In super::path)`.
- External modules: `[Public] Module name` (no inline `Module name { ... }`).
- Imports: `Use path`, `Use path As alias`, `Use crate::a::{b, c As d, self}`, `Use super::prelude::*`.
- Constants & Statics: `Const NAME: Type = expr` and `Static NAME: Type = expr` (no `Static Mutable`, no `Const Function`).

## Functions, Subroutines & Closures
- Value functions: `[Public] [Async] Function name [Of ...] (params) Returns Type [Where ...] ... End Function`. Explicit `Return expr` is required (no implicit tail expressions).
- Unit subroutines: `[Public] [Async] Sub name [Of ...] (params) [Where ...] ... End Sub`. Bare `Return` only.
- Self receivers: `self`, `Mutable self`, `Borrow self`, `Borrow Mutable self`.
- Closures: `[Move] Function(params) => expr`, `[Move] Function(params) Returns T ... End Function`, `[Move] Sub(params) ... End Sub`. Closure params accept patterns (`(a, _)`, `Borrow x`, `Borrow Mutable x`, `Borrow (a, b)`).

## Types, Generics, Lifetimes & Borrowing
- Generics use `Of` (never `<...>`): `Vec Of i32`, `Box Of Node`, `Result Of i32, String`. In comma-separated type-arg positions (`Of` args, `Impl Fn(...)` args, tuple elements, closure param types), parenthesize multi-arg `Of` types `(Result Of i32, String)` and tuples starting with `Of` `((Option Of i32), String)`.
- All `Lifetime` params precede type params (`Of Lifetime a, Lifetime b, T`).
- Borrow types: `Borrow T`, `Borrow Mutable T`, `Borrow Lifetime a T`, `Borrow Lifetime _ T`, `Borrow Lifetime static str`.
- Argument/return `Impl` traits (top-level param/return only): `Impl Fn(i32) Returns i32`, `Impl FnMut(i64) Returns i64`, `Impl FnOnce(Borrow str) + Send + Lifetime static`.
- Arrays & slices: `[T]`, `[T; N]`, `[e1, e2]`, `[val; N]`. Tuples: `()`, `(T,)`, `(T, U)`.
- Trait bounds live only in `Where` clauses: `Where T Implements Clone + PartialOrd, T Outlives Lifetime a, Lifetime a Outlives Lifetime b`.
- Associated projections on `Self` or generic params use dot notation (`Self.Item`, `R.State`).
- Bindings: `Dim x = expr`, `Dim Mutable y: i32 = 0` (initializer required).
- Scoped borrows: `Using Borrow x = place ... End Using` and `Using Borrow Mutable x = place ... End Using`.

## Control Flow, Unsupported Constructs & Opaque Rust
- Supported: `If cond Then ... Else If cond Then ... Else ... End If`, `While cond ... End While`, `While Let pat = expr ... End While`, `For pat In iter ... End For`, `Match expr` with `Case pat [If guard]` block arms or `Case pat [If guard] => expr` (no `Return`), `End Match`, `expr As Type`, `.await`, `?`, `Channel()`, `Channel(cap)`, `Spawn expr`, attributes `#[...]`, and macros (`vec![...]`, `format!(...)`).
- Unsupported (avoid): `If Let`, `break`, `continue`, `loop`, `dyn`, `for<'a>`, `ref` binding patterns, and `unsafe`.

## Submission Checklist
- Stick strictly to the Rust standard library (`std`) with zero external crates and zero `unsafe` code.
- Derive standard traits (`Debug`, `Clone`, `Copy`, `PartialEq`, `Eq`) on every public struct and enum whenever the specification or tests inspect, compare, or clone values.
- Match every required public item name, field visibility, parameter type, return type, and error variant from the specification exactly.
- Prefer explicit type annotations on accumulators, collection results, and `Result`/`Option` boundaries so type inference never becomes ambiguous.
- Handle edge cases cleanly (empty slices, checked integer arithmetic for overflow, short-circuit error ordering, and preserving existing APIs on edits).
- Return ONLY complete, self-contained library code in a single fenced code block with no prose outside it.
