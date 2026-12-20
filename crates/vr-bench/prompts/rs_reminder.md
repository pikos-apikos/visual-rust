# Standard Rust (.rs) Reference Reminder

Standard Rust (`rustc` Edition 2021) is compiled directly as a library crate (`--crate-type lib --crate-name solution`) and tested against an external integration test harness.

## Lexical & Statement Rules
- Statements end with semicolons `;`. Blocks are delimited with curly braces `{ ... }`.
- Rust keywords are lowercase (`use`, `as`, `pub`, `crate`, `super`, `async`, `fn`, `let`, `struct`, `enum`, `trait`, `impl`, `type`, `const`, `static`, `where`, `if`, `else`, `match`, `while`, `in`, `for`, `return`, `mut`, `move`, `ref`, `Self`, `self`).
- Raw identifiers use `r#ident` for strict or reserved Rust keywords when needed.
- Every block delimiter `{`, `(`, `[` must be balanced cleanly.
- Literals: decimal/hex/octal/binary ints, floats, strings, raw strings, chars, ASCII byte literals (`b'x'`, `b"..."`), `true`, `false`.

## Visibility, Imports & Constants
- Visibility: `pub`, `pub(crate)`, `pub(super)`, `pub(in crate::path)`, `pub(in super::path)`.
- Imports: `use path;`, `use path as alias;`, `use crate::a::{b, c as d, self};`, `use super::prelude::*;`.
- Constants & Statics: `const NAME: Type = expr;` and `static NAME: Type = expr;` (prefer immutable statics and clear constant expressions).

## Functions, Methods & Closures
- Functions: `[pub] [async] fn name<...>(params) -> Type where ... { ... }`. Explicit `return expr;` or a final tail expression returns the value.
- Unit functions omit `-> Type` and may use bare `return;` or fall through at the closing brace.
- Self receivers: `self`, `mut self`, `&self`, `&mut self`.
- Closures: `|x| expr`, `|x| -> T { ... }`, `|x| { ... }`, with optional `move` prefix when capturing owned values by move across threads or returned futures.

## Types, Generics, Lifetimes & Borrowing
- Generic params and arguments use angle brackets `<...>`: `Vec<i32>`, `Result<i32, String>`, `Option<Result<i32, String>>`. Lifetime params precede type params (`<'a, T>`).
- Reference types: `&T`, `&mut T`, `&'a T`, `&'_ T`, `&'static str`.
- Arrays & slices: `[T]`, `[T; N]`, `[e1, e2]`, `[val; N]`. Tuples: `()`, `(T,)`, `(T, U)`.
- Trait bounds may be placed in `where` clauses: `where T: Clone + PartialOrd, T: 'a, 'a: 'b`.
- Associated type projections on `Self` or generic type parameters use `::` (`Self::Item`, `T::Item`).
- Bindings: `let x = expr;`, `let mut y: i32 = 0;`.
- Lexical borrow scopes `{ let r = &mut place; ... }` release borrows cleanly before subsequent shared reads or mutations on `place`.

## Control Flow, Casts, Concurrency & Standard Library
- `if cond { ... } else if cond { ... } else { ... }`; `while cond { ... }`; `while let pat = expr { ... }`; `for pat in iter { ... }`.
- `match expr { pat [if guard] => expr, pat => { ... } }`.
- Numeric/primitive casts: `expr as Type`. Postfix `.await` and `?` follow standard Rust semantics.
- Concurrency: `std::sync::mpsc::channel()`, `std::sync::mpsc::sync_channel(cap)`, `std::thread::spawn(move || ...)`.
- Attributes (`#[derive(...)]`, `#[allow(...)]`) and standard macros (`vec![...]`, `format!(...)`, `println!(...)`) work normally.
- Avoid `unsafe` code and avoid external crates (stick strictly to the Rust standard library `std`).
- Standard iterator chains (`.iter()`, `.copied()`, `.filter(...)`, `.map(...)`, `.sum()`, `.count()`, `.collect()`) work directly on slices and collections without needing manual index loops.
- Prefer explicit type annotations on collection results, accumulators, and error types across `Result<T, E>` or `Option<T>` boundaries.
- Derive standard traits (`Debug`, `Clone`, `Copy`, `PartialEq`, `Eq`) on structs and enums whenever tests inspect, compare, or clone values.
- Ensure every required `pub` function, struct, enum, or trait matches the exact signature and semantics in the task specification so the external test suite compiles cleanly.
- Return ONLY complete, self-contained `.rs` library code with no prose outside a single code block.
