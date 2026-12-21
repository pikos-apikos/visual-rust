# Standard Rust (.rs) Reference Reminder (v0.2)

Standard Rust (`rustc` Edition 2021) is compiled directly as a library crate (`--crate-type lib --crate-name solution`) and tested against an external integration test harness.

## Lexical & Statement Rules
- Statements end with semicolons `;`. Blocks are delimited with balanced curly braces `{ ... }`.
- Rust keywords are lowercase (`use`, `as`, `mod`, `pub`, `crate`, `super`, `async`, `fn`, `let`, `struct`, `enum`, `trait`, `impl`, `type`, `const`, `static`, `where`, `if`, `else`, `match`, `while`, `in`, `for`, `return`, `mut`, `move`, `ref`, `Self`, `self`).
- Raw identifiers use `r#ident` for strict or reserved Rust keywords when needed, avoiding collisions with reserved names in module, field, or variable positions.
- Every block and grouping delimiter `{ ... }`, `( ... )`, and `[ ... ]` must be balanced cleanly across nested expressions, matches, and function bodies.
- Literals: decimal/hex/octal/binary ints, floats, strings, raw strings, chars, ASCII byte literals (`b'x'`, `b"..."`), `true`, `false`.

## Visibility, Modules, Imports & Constants
- Visibility modifiers: `pub`, `pub(crate)`, `pub(super)`, `pub(in crate::path)`, `pub(in super::path)`.
- External module declarations: `[pub] mod name;` (prefer flat single-file library modules for self-contained tasks).
- Imports: `use path;`, `use path as alias;`, `use crate::a::{b, c as d, self};`, `use super::prelude::*;`.
- Constants & Statics: `const NAME: Type = expr;` and `static NAME: Type = expr;` (prefer immutable statics and clear constant expressions).

## Functions, Methods & Closures
- Value functions: `[pub] [async] fn name<...>(params) -> Type where ... { ... }`. Explicit `return expr;` or a final tail expression returns the value.
- Unit functions omit `-> Type` and may use bare `return;` or fall through cleanly at the closing brace.
- Self receivers: `self`, `mut self`, `&self`, `&mut self` (choose by ownership: consume, mutate, or borrow).
- Closures: `[move] |params| expr`, `[move] |params| -> T { ... }`, `[move] |params| { ... }`. Closure parameters accept destructuring patterns (`(a, _)`, `&x`, `&mut x`, `&(a, b)`).

## Types, Generics, Lifetimes & Borrowing
- Generic parameters and arguments use angle brackets `<...>`: `Vec<i32>`, `Box<Node>`, `Result<i32, String>`, `Option<Result<i32, String>>`, and nested tuples `((Option<i32>), String)` or `(Option<i32>, String)` directly.
- All lifetime parameters precede type parameters (`<'a, 'b, T>`), and lifetime outlives relationships (`where 'a: 'b`) express return-slice validity clearly.
- Reference types: `&T`, `&mut T`, `&'a T`, `&'_ T`, `&'static str`.
- Argument/return `impl Trait` types (in top-level parameter or return positions): `impl Fn(i32) -> i32`, `impl FnMut(i64) -> i64`, `impl FnOnce(&str) + Send + 'static`.
- Arrays & slices: `[T]`, `[T; N]`, `[e1, e2]`, `[val; N]`. Tuples: `()`, `(T,)`, `(T, U)`.
- Trait bounds may be placed cleanly in `where` clauses: `where T: Clone + PartialOrd, T: 'a, 'a: 'b`.
- Associated type projections on `Self` or generic type parameters use `::` (`Self::Item`, `R::State`).
- Bindings: `let x = expr;`, `let mut y: i32 = 0;` (prefer explicit mutability only where mutated).
- Lexical borrow scopes `{ let r = &mut place; ... }` release mutable borrows cleanly before subsequent shared reads or reborrows on `place`.

## Control Flow, Standard Library & Hygiene
- Control flow: `if cond { ... } else if cond { ... } else { ... }`, `while cond { ... }`, `while let pat = expr { ... }`, `for pat in iter { ... }`, `match expr { pat [if guard] => expr, pat => { ... } }`, numeric casts `expr as Type`, `.await`, `?`, `std::sync::mpsc::channel()`, `std::sync::mpsc::sync_channel(cap)`, `std::thread::spawn(move || ...)`, attributes `#[...]`, and macros (`vec![...]`, `format!(...)`).
- Ownership and collections: use `Box<T>` for recursive enum variants, `.into_iter()` when consuming owned collections, `.iter().copied()` for `Copy` elements, and checked methods (`checked_add`, `checked_sub`, `checked_mul`, `checked_div`, `checked_rem`, `checked_neg`) when overflow must be reported cleanly as an error variant.
- Write clear, warning-free Edition 2021 Rust (`-D warnings`) across modules without dead code, unused variables, or unnecessary mutability.

## Submission Checklist
- Stick strictly to the Rust standard library (`std`) with zero external crates and zero `unsafe` code.
- Derive standard traits (`Debug`, `Clone`, `Copy`, `PartialEq`, `Eq`) on every public struct and enum whenever the specification or tests inspect, compare, or clone values.
- Match every required public item name, field visibility, parameter type, return type, and error variant from the specification exactly.
- Prefer explicit type annotations on accumulators, collection results, and `Result`/`Option` boundaries so type inference never becomes ambiguous.
- Handle edge cases cleanly (empty slices, checked integer arithmetic for overflow, short-circuit error ordering, and preserving existing APIs on edits).
- Return ONLY complete, self-contained library code in a single fenced code block with no prose outside it.
