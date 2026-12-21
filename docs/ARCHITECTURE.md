# Visual Rust (.vr) Architecture & Transformation Contract

## 1. Design Philosophy

Visual Rust (`.vr`) is an alternative, high-readability surface syntax over native Rust:

- **Zero custom runtime:** Every valid `.vr` module lowers directly to idiomatic, warning-free Rust (`.rs`) compiled by `rustc` / `cargo`.
- **Zero altered memory semantics:** Rust's borrow checker (NLL), ownership rules, trait solver, and type system are untouched.
- **Agent-first clarity:** Explicit keywords (`Dim`, `Mutable`, `Move`, `Borrow`, `Borrow Mutable`, `Using Borrow ... End Using`, `Function` vs `Sub`) and named block terminators (`End Function`, `End If`, `End Using`, `End Match`, etc.) eliminate delimiter-matching drift and surface ownership transitions explicitly.

## 2. Crate Architecture

The workspace is structured into four minimal, `#![forbid(unsafe_code)]`, zero-panic crates:

| Crate | Responsibility |
|-------|----------------|
| `vr-spans` | Byte-offset `Span`, UTF-8 `LineIndex` (1-based line, Unicode scalar column), `SourceFile`, structured `Diagnostic`, deterministic `SpanMap`, bidirectional `.vr <-> .rs` span projection, and `rustc --message-format=json` diagnostic translation. |
| `vr-syntax` | Case-sensitive PascalCase `Keyword` table, `Token`/`TokenKind`, deterministic `Lexer` (with case-insensitive keyword collision detection and newline statement handling), and M0 AST types (`AstModule`, `Item`, `Stmt`, `Expr`, `TypeExpr`, `Pattern`, `WhereClause`, `OpaqueAttr`, `OpaqueMacro`). |
| `vr-lower` | Deterministic `.vr -> .rs` `Lowerer` (emitting `.rs` + `SpanMap`), `.rs -> .vr` `Unlowerer` (with structured `UnsupportedRust` diagnostics), and canonical `.vr` `Formatter`. |
| `vr-cli` | The `vr` binary (`check`, `build`, `emit-rs`, `from-rs`, `fmt`, `version`, `--help`) with deterministic exit codes and structured error reporting. |

**Milestone 0 Implementation Status:** The `vr-spans` span/diagnostic engine, `vr-syntax` lexer and AST, `vr-lower` AST lowerer/formatter and M0 unlowering guard, and `vr-cli` command surface are implemented and tested. Full `.vr` source parsing and full `.rs -> .vr` AST unlowering are scheduled for Milestone 1; accordingly, `vr build`, `vr emit-rs`, and `vr fmt` return a structured `VR4001` diagnostic with non-zero exit status until Milestone 1 lands.

## 3. `Using Borrow` vs Rust NLL Contract

Visual Rust introduces lexical borrow scopes:

```text
Dim Mutable buffer: Vec Of String = Vec::new()

Using Borrow view = buffer
    log(view.len())
End Using

Using Borrow Mutable out = buffer
    out.push(entry)
End Using
```

Lowering rule:
- `Using Borrow name = place ... End Using` lowers to:
  ```rust
  {
      let name = &place;
      ...
  }
  ```
- `Using Borrow Mutable name = place ... End Using` lowers to:
  ```rust
  {
      let name = &mut place;
      ...
  }
  ```
  Per native Rust rules, `Using Borrow Mutable name = place` requires `place` to be a mutable binding (`Dim Mutable`) or a mutable dereference (`*mut_ref`); passing an immutable binding or an immutable `Borrow Mutable` parameter directly without dereferencing is rejected by `rustc` (`E0596`) just as in native Rust.

**Contract:**
1. Lexical `Using Borrow` scopes are a **strict syntactic refinement** of Rust NLL: every valid `.vr` program lowers to valid `.rs`, and `rustc` NLL remains the sole borrow checker.
2. Visual Rust implements **zero custom borrow checking**. If a borrow conflicts with another live reference, `rustc` reports the borrow-checker error and `vr-spans` maps the diagnostic spans directly back to the `.vr` source.

## 4. Bidirectional Transformation Contract (`.vr <-> .rs`)

### 4.1 Lowering (`.vr -> .rs`)
Key deterministic lowering rules:
- Visibility: `Public` -> `pub`; `Public(Crate)` -> `pub(crate)`; `Public(Super)` -> `pub(super)`; `Public(In crate::a::b)` -> `pub(in crate::a::b)`.
- Qualified path roots & `Use` trees (Wave 1): `crate::`, `super::` (repeatable), `self::`, grouped `{...}`, aliased `As`, and glob `::*` lower losslessly to Rust paths and `use` trees.
- Lossless backtick-escaped identifiers (Wave 1): `` `ident` `` lowers via `lower_ident` to plain `ident` for non-Rust keywords (`` `end` `` -> `end`, `` `dim` `` -> `dim`) and to `r#ident` for strict/reserved Rust keywords (`` `match` `` -> `r#match`, `` `type` `` -> `r#type`). Canonical formatting (`canonical_vr_ident`) escapes any identifier colliding case-insensitively with a `.vr` keyword or requiring `r#` in Rust.
- Byte literals & `As` casts (Wave 1): `b'x'`/`b"..."` lower verbatim as `Copied` segments; `expr As Type` lowers to `expr as Type`, and casts on the left-hand side of `<`/`<=` are automatically parenthesized as `(expr as Type) < rhs` so `rustc` never misinterprets `<` as generic arguments.
- `Const`, `Static`, fixed arrays, anonymous `Lifetime _`, and expression-bodied `Case` arms (Wave 2): `Const NAME: Type = Expr` / `Static NAME: Type = Expr` lower to `const` / `static` (`Static Mutable` / `static mut` and `Const Function` / `const fn` remain fail-closed); `[T; N]` and `[e; N]` / `[e1, ...]` lower deterministically (arrays with `> 4` elements format multiline with trailing comma for R2 idempotence); `Lifetime _` lowers to `'_` in borrow and generic type-arg positions (rejected in generic decls and `Where` bounds); `Case pat => expr` lowers to `pat => expr,` with trailing `;` on `match { ... };`; Rust implicit tail expressions in `fn -> T`, `fn ()`, and `|...| -> T` normalize to explicit `Return` / statement in `.vr` during unlowering.
- External `Module` declarations, closure parameter patterns, value-position tail `match`/`if` normalization, and argument/return-position `Impl Trait` types (Wave 3):
  - `[Visibility] Module name` lowers to `[vis ]mod name;` with exact `SpanMap` segments; inline `Module name { ... }` / `mod name { ... }` and nested `mod` inside blocks remain fail-closed (`VR1004`/`VR3001` at exact `mod` span).
  - Closure parameters accept full `Pattern` syntax including `Borrow [Mutable] pat` (`&[mut ]pat`), tuple/wildcard/typed patterns; Rust `ref`/`ref mut` binding patterns remain fail-closed (`VR3001`).
  - Value-position tail `match` (no trailing `;`) and `if ... else` chains (no trailing `;`, final `else` required) at the end of `fn -> T` or typed block closures normalize into block-bodied `Case`/`If` branches with explicit `Return` statements in `.vr` (non-tail value `if`/`match`, tail `if` without `else`, and nested value `if`/`match` inside arms/branches remain fail-closed `VR3001`).
  - Argument-position and return-position `Impl Bound { + Bound }` (`impl FnOnce(&T) + Send + 'static` <-> `Impl FnOnce(Borrow T) + Send + Lifetime static`) are supported ONLY at top-level function/sub parameter or Function return positions; struct fields, enum payloads, `Dim` annotations, `Where` clauses, and nested positions (e.g. `Option<impl Trait>`) remain fail-closed (`VR1004`/`VR3001`).
- `Function f Of Lifetime a, T(x: Borrow Lifetime a T) Returns Borrow Lifetime a T Where T Implements PartialOrd, T Outlives Lifetime a ... End Function`
  -> `fn f<'a, T>(x: &'a T) -> &'a T where T: PartialOrd, T: 'a { ... }`.
- `Sub s(x: i32) ... End Sub` -> `fn s(x: i32) { ... }`.
- `Dim x = expr` -> `let x = expr;`; `Dim Mutable x = expr` -> `let mut x = expr;`.
- `Return expr` -> `return expr;`; bare `Return` (in `Sub`) -> `return;`.
- `Self.Item` / `T.Item` -> `Self::Item` / `T::Item`.
- Closures:
  - `Function(x) => expr` -> `|x| expr`
  - `Function(x) Returns T ... End Function` -> `|x| -> T { ... }`
  - `Sub(x) ... End Sub` -> `|x| { ... }`
  - `Move <closure>` -> `move <closure>`
- Concurrency:
  - `Channel()` -> `std::sync::mpsc::channel()`
  - `Channel(n)` -> `std::sync::mpsc::sync_channel(n)`
  - `Spawn expr` -> `std::thread::spawn(expr)`
- Postfix `.await` and `?` pass through unchanged.

### 4.2 Bidirectional Contract: Unlowering (`.rs -> .vr`)
Unlowering is strictly defined on the **supported Rust image** (the subset of Rust reachable from `.vr` lowering plus Wave 2/3 tail-expression normalizations).

Unsupported Rust constructs MUST NOT be silently dropped or mis-translated; instead, `Unlowerer` returns a structured `UnsupportedRust` (`VR3001`) diagnostic carrying the exact `.rs` byte span. Explicitly unsupported constructs include:
- `unsafe` blocks, functions, traits, and impls
- `extern` blocks and ABIs
- Inline `mod name { ... }` blocks and nested `mod` declarations inside blocks
- `static mut`, `const fn`, associated `const`/`static`, and const generics
- Higher-ranked trait bounds (HRTBs, `for<'a>`)
- Raw pointers (`*const T`, `*mut T`)
- `ref` / `ref mut` bindings in patterns
- `if let` expressions/statements
- `loop`, `break`, `continue`, and labeled blocks/loops
- Non-tail value-position `if`/`match`/block expressions and tail `if` without `else`
- Trait objects (`dyn Trait`) and nested/non-signature `impl Trait` types (e.g. struct fields, `let` annotations, `Option<impl Trait>`)

### 4.3 Target Bidirectional Contract: Round-Trip Equations
Let `L: VR -> RS` be lowering, `U: RS_M0 -> VR` be unlowering, and `F: VR -> VR` be canonical formatting (R1 is enforced in M0; R2 and R3 are target contracts verified once the M1 parser and M1 AST unlowerer land):

- **R1 (Lowering Determinism):** For any valid `.vr` input `s`, `L(s)` produces byte-identical `.rs` output and byte-identical `SpanMap` on every run.
- **R2 (Canonical Format Idempotence):** For any valid `.vr` input `s`, `F(F(s)) == F(s)` and `L(F(s)) == L(s)`.
- **R3 (AST/Lowering Round-Trip Equivalence):** For any valid `.vr` input `s`, `L(U(L(s))) == L(s)` (and `U(L(s)) == F(s)` on canonicalized M0 forms).

## 5. Proc-Macro Boundary

- Attributes (`#[...]`, `#![...]`) and function-like macro invocations (`path!(...)`, `path![...]`, `path!{...}`) are treated as **opaque Rust islands**.
- Their token trees are preserved verbatim during lowering and tagged with `SegmentKind::Opaque` in the `SpanMap`.
- Procedural macros run strictly during `rustc` compilation of the lowered `.rs` file and never observe `.vr` source syntax.

## 6. `SpanMap` Schema & `rustc` JSON Diagnostic Translation

### 6.1 `SpanMap` Schema
Every lowering pass produces a `SpanMap` consisting of:
- **Header:**
  - `schema_version: u32` (M0 = `1`)
  - `source_digest: String` (deterministic content digest of `.vr` bytes)
  - `lowered_digest: String` (deterministic content digest of `.rs` bytes)
  - `source_len: usize` (`.vr` byte length)
  - `rs_len: usize` (`.rs` byte length)
- **Segments (`Vec<SpanSegment>`):**
  - Strictly sorted by `gen_start` ascending, non-overlapping (`seg[i].gen_end <= seg[i+1].gen_start`), and bounded by `rs_len` and `source_len`.
  - Fields:
    - `gen_start: usize`, `gen_end: usize` (byte range in generated `.rs`)
    - `orig_start: usize`, `orig_end: usize` (byte range in original `.vr`)
    - `kind: SegmentKind` (`Copied | Rewritten | Synthetic | Opaque`)
    - `anchor_start: usize` (fallback `.vr` byte anchor when `kind == Synthetic` or zero-width)

### 6.2 `rustc --message-format=json` Translation Algorithm
Given a `rustc` JSON diagnostic with one or more `spans` (each having `byte_start`, `byte_end`, `is_primary`, `label`, `suggested_replacement`, and optional `expansion` chain):

1. **Multi-span preservation:** Every span in the diagnostic (primary and secondary labels) is translated independently; no secondary span is dropped.
2. **Macro expansion handling:** If a `rustc` span originates inside a macro expansion (`expansion` present) or lands in an `Opaque` segment, walk up to the outermost call-site span in the generated `.rs` file, map it to the `Opaque` call-site `.vr` span, and attach a `note` diagnostic explaining that the error originated inside macro expansion.
3. **Segment projection:**
   - Single `Copied` segment covering `[byte_start, byte_end]` with identical length: exact sub-offset linear projection:
     `vr_start = seg.orig_start + (byte_start - seg.gen_start)`, `vr_end = seg.orig_start + (byte_end - seg.gen_start)`.
   - `Rewritten` segment: map to `[seg.orig_start, seg.orig_end]`.
   - `Synthetic` segment (e.g., generated `;` or `{}`): map to the zero-width or enclosing anchor `[seg.anchor_start, seg.anchor_start]` (clamped to `source_len`).
   - Multi-segment span: compute the convex hull `[min(orig_start), max(orig_end)]` across overlapping non-synthetic segments (falling back to anchor if all segments are synthetic).
   - EOF / out-of-range span: clamp cleanly to `[source_len, source_len]`.
4. **Machine-applicable suggestions:** A `rustc` `suggested_replacement` is retained **only** when the span falls strictly inside a single `SegmentKind::Copied` segment whose `.vr` and `.rs` slices are byte-identical. Otherwise, the suggestion is suppressed (converted to prose note if helpful) so Rust syntax suggestions never corrupt `.vr` source.
5. **Line/Column resolution:** Byte offsets are converted via `LineIndex` to 1-based line numbers and 1-based Unicode scalar columns.

## 7. Empirical LLM Benchmark Methodology

Visual Rust's central research hypothesis is testable:

> *Does explicit surface syntax (named block terminators, lexical `Using Borrow` scopes, explicit `Where` bounds, and `Function`/`Sub` separation) measurably improve AI coding-agent reliability on Rust semantics without altering `rustc`?*

### 7.1 Corpus Design (100 Tasks, 5x20 Stratified)
Five categories of 20 self-contained tasks each (100 tasks total), each with identical hidden unit/property test suites executed against the shared `rustc` backend:
1. **Ownership & Borrowing (20 tasks):** mutable aliasing, partial borrows, scoped mutation, move vs borrow transitions.
2. **Lifetimes & Generics (20 tasks):** explicit lifetime parameters, multi-bound `Where` clauses, outlives constraints.
3. **Async & Concurrency (20 tasks):** `Async Function`, `.await`, channels, thread spawning, structured message loops.
4. **Traits, Enums & Pattern Matching (20 tasks):** associated types, generic impls, exhaustive `Match`/`Case` trees.
5. **Iterators & Closures (20 tasks):** `Function` vs `Sub` closures, `Move` captures, chained iterator pipelines.

### 7.2 Experimental Protocol
- **Paired within-task, within-model counterbalanced design:** Every model solves every task in both `.rs` (control) and `.vr` (treatment), with order counterbalanced (AB/BA) across independent fresh sessions.
- **Pre-training prior-bias controls:** Because frontier LLMs have massive Rust pre-training exposure and zero `.vr` pre-training exposure, the benchmark provides a fixed-size concise `.vr` grammar card (~1.5k tokens) in the `.vr` prompt and an equivalent-length Rust style/task reminder in the `.rs` prompt, plus a separate **few-shot / fine-tuned parity arm** to separate syntax learnability from pre-training familiarity.
- **Shared `rustc` backend:** Both arms compile through the exact same `rustc` version and test harness; `.vr` arms receive `.vr`-mapped diagnostics from `vr-spans`.

### 7.3 Metrics & Statistical Analysis
- **Primary metrics:**
  - First-pass compilation rate (`pass@1_compile`)
  - First-pass test conformance rate (`pass@1_test`)
  - Repair iterations to green (bounded budget, e.g., max 5 turns)
  - Edit regression rate (fraction of repair edits introducing new syntax/delimiter errors)
- **Secondary metrics:** Token count to green, wall-clock repair latency, diagnostic-to-fix localization accuracy.
- **Statistical tests:**
  - Paired binary outcomes (`pass@1_compile`, `pass@1_test`): exact McNemar's test with Holm-Bonferroni correction across categories.
  - Paired count/continuous outcomes (repair iterations, regression rate): two-sided Wilcoxon signed-rank test with bootstrap 95% confidence intervals (10,000 resamples).
