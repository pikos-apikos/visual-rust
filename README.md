# Visual Rust (`.vr`)

**Rust semantics. Visual Basic readability. Agent-first design.**

> *Less syntax noise. More semantic signal.*
> *The same machine. A different language of thought.*

Visual Rust is an alternative, high-readability surface syntax over native Rust that lowers deterministically to `.rs` and compiles directly with `rustc` and `cargo`. It introduces **zero custom runtime**, **zero altered memory rules**, and **full borrow-checker safety** -- while making ownership, mutability, lifetimes, trait bounds, and block boundaries unmistakable for both humans and AI coding agents.

## Why Visual Rust?

- **Explicit ownership & borrow scopes:** `Dim`, `Mutable`, `Move`, `Borrow`, `Borrow Mutable`, and lexical `Using Borrow ... End Using` scopes surface borrow lifetimes visually while `rustc` NLL remains the sole borrow checker.
- **Named block terminators:** `End Function`, `End Sub`, `End If`, `End While`, `End For`, `End Match`, `End Using`, `End Struct`, `End Enum`, `End Trait`, and `End Impl` eliminate brace-matching drift and syntax-repair loops.
- **Clear `Function` vs `Sub` separation:** `Function` declares `Returns <Type>` with explicit `Return <expr>` statements; `Sub` returns unit `()` and allows bare `Return`. No implicit tail expressions.
- **Exact diagnostic span mapping:** `rustc --message-format=json` errors and warnings map cleanly back to `.vr` line/column spans via deterministic `SpanMap` segments.

## Syntax Showcase

### (a) Async & Explicit Borrow Scopes (`Using Borrow Mutable`)

```text
Public Async Function collect_receipts(
    amounts: Borrow [u64]
) Returns Result Of Vec Of String, TransferError
    Dim Mutable buffer: Vec Of String = Vec::new()

    For amount In amounts
        Dim receipt = authorize_transfer(*amount).await?
        Using Borrow Mutable out = buffer
            out.push(receipt)
        End Using
    End For

    Return Ok(buffer)
End Function
```

### (b) Lifetimes & `Where` Trait Bounds

```text
Public Function largest Of Lifetime a, T(
    first: Borrow Lifetime a T,
    second: Borrow Lifetime a T
) Returns Borrow Lifetime a T
    Where T Implements PartialOrd, T Outlives Lifetime a
    If first >= second Then
        Return first
    Else
        Return second
    End If
End Function
```

### (c) Iterators & `Function` vs `Sub` Closures

```text
Public Function sum_positive_squares(values: Borrow [i64]) Returns i64
    Dim total: i64 = values
        .iter()
        .copied()
        .filter(Function(x) => *x > 0)
        .map(Function(x) => x * x)
        .sum()
    Return total
End Function

Public Sub log_all(values: Borrow [i64])
    values.iter().for_each(Sub(x)
        println!("{}", x)
    End Sub)
End Sub
```

### (d) Traits & Associated Types (`Self.Item` & `Match` / `Case`)

```text
Public Trait Container
    Type Item
    Function pop(Borrow Mutable self) Returns Option Of Self.Item
End Trait

Public Struct List Of T
    items: Vec Of T
End Struct

Impl Of T Container For List Of T
    Type Item = T

    Function pop(Borrow Mutable self) Returns Option Of Self.Item
        Match self.items.pop()
            Case Some(value)
                Return Some(value)
            Case None
                Return None
        End Match
    End Function
End Impl
```

### (e) Explicit Concurrency (`Channel`, `Spawn`, `While Let`)

```text
Public Sub run_worker(jobs: Vec Of String)
    Dim (tx, rx) = Channel()

    Dim handle = Spawn Move Function() Returns usize
        Dim Mutable count: usize = 0
        While Let Ok(job) = rx.recv()
            println!("processing: {}", job)
            count += 1
        End While
        Return count
    End Function

    For job In jobs
        Dim _ = tx.send(job)
    End For
    drop(tx)
    Dim _ = handle.join()
End Sub
```

## Workspace Architecture

| Crate | Purpose |
|-------|---------|
| `crates/vr-spans` | Byte-offset `Span`, UTF-8 `LineIndex`, `SourceFile`, `Diagnostic`, deterministic `SpanMap`, and `rustc --message-format=json` span translation. |
| `crates/vr-syntax` | Case-sensitive PascalCase `Keyword` table, deterministic `Lexer`, and Milestone 0 AST definitions. |
| `crates/vr-lower` | Deterministic `.vr -> .rs` `Lowerer`, M0 `.rs -> .vr` `Unlowerer` with structured `UnsupportedRust` diagnostics, and canonical `Formatter`. |
| `crates/vr-cli` | The `vr` CLI binary with structured exit codes and zero-panic error reporting. |

## Milestone 0 Status

Milestone 0 delivers the normative grammar, formal Allium specification, `SpanMap` and `rustc` JSON diagnostic mapper (`vr-spans`), full `.vr` lexer and AST (`vr-syntax`), deterministic AST lowerer/formatter and M0 unlowering guard (`vr-lower`), and the `vr` CLI scaffold (`vr-cli`). Full `.vr` source parsing and full `.rs -> .vr` AST unlowering are scheduled for Milestone 1 (`vr build`, `vr emit-rs`, and `vr fmt` currently return a structured Milestone 1 diagnostic rather than silently succeeding).

## CLI Quickstart Preview

```bash
# Build the workspace
cargo build --workspace

# Inspect available commands
cargo run -p vr-cli -- --help

# Print toolchain version
cargo run -p vr-cli -- version

# Run the M0 lexical checker on a Visual Rust source file
cargo run -p vr-cli -- check path/to/file.vr

# Validate a Rust file against the M0 unlowering guard
cargo run -p vr-cli -- from-rs path/to/file.rs

# Milestone 1 pipeline commands (currently emit VR4001 pending M1 parser)
vr build <file.vr>
vr emit-rs <file.vr>
vr fmt <file.vr>
```

## Empirical AI-Agent Readability Hypothesis

Visual Rust is designed around a falsifiable research hypothesis: *Can explicit surface syntax measurably improve AI coding-agent first-pass compilation, test conformance, repair iterations, and edit regression rate on native Rust semantics?*

| Dimension | Protocol Summary |
|-----------|------------------|
| Corpus | 100 self-contained tasks stratified 5 x 20 (Ownership/Borrowing, Lifetimes/Generics, Async/Concurrency, Traits/Enums/Match, Iterators/Closures) |
| Experimental Design | Paired within-task, within-model, counterbalanced AB/BA across fresh sessions |
| Prior-Bias Controls | Fixed-budget `.vr` grammar card (~1.5k tokens) + matched `.rs` reminder, plus few-shot/parity arm |
| Backend | Shared `rustc` version and hidden test suite; `.vr` receives mapped diagnostics via `vr-spans` |
| Primary Metrics | `pass@1_compile`, `pass@1_test`, repair iterations to green, edit regression rate |
| Statistical Tests | Exact McNemar's test (Holm-Bonferroni) for binary outcomes; Wilcoxon signed-rank + 10k bootstrap 95% CI for counts |

See [docs/GRAMMAR.md](docs/GRAMMAR.md), [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md), and [specs/visual-rust.allium](specs/visual-rust.allium) for the complete normative specification.

## License

Licensed under the [Apache License, Version 2.0](LICENSE).
