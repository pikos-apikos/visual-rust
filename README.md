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
| `crates/vr-syntax` | Case-sensitive PascalCase `Keyword` table, deterministic `Lexer`, recursive-descent `Parser`, and Visual Rust AST definitions. |
| `crates/vr-lower` | Deterministic `.vr -> .rs` `Lowerer`, bidirectional `.rs -> .vr` `Unlowerer` with fail-closed `UnsupportedRust` (`VR3001`) diagnostics (keeping `unsafe`, raw pointers, inline assembly `asm!`/`global_asm!`/`naked_asm!`, `extern`, function-local `mod`, const generics, higher-ranked `dyn`/generic bounds `for<'a>`, relaxed `?Trait`, nested `impl Trait`, and value-position `loop` fail-closed), and canonical `Formatter`. |
| `crates/vr-cli` | The `vr` CLI binary (`check`, `build`, `fmt`, `emit-rs`, `from-rs`, `--json`) with structured exit codes and `.vr` span-mapped `rustc` diagnostics. |
| `crates/vr-bench` | Empirical `.rs` vs `.vr` LLM benchmark harness (`vr-bench`) with 20 curated paired tasks (10 Pilot v0.1 + 10 Hard v0.2), versioned symmetric prompt suites (`v0.1`/`v0.2`), and shared `rustc` Edition 2024 test runner. |
| `crates/vr-conformance` | Adversarial differential conformance suite (`vr-conformance`) verifying 56 paired `.vr`/`.rs` edge cases across 13 categories on Rust Edition 2024 as a fail-closed CI regression gate (strictly separate from `vr-bench`). |
| `pilots/ts-rust-scanner` | Authoritative Visual Rust (`.vr`) TypeScript scanner pilot (`9` `.vr` modules under `src/*.vr` compiled directly via `build.rs -> $OUT_DIR/generated/*.rs` with zero opaque Rust attributes/macros, plus standalone `reference/*.rs` baseline and differential tests). |
| `pilots/ts-rust-scanner-bench` | Reproducible upstream audit (`pingdotgg/ts-rust`) and isolated `-C opt-level=3` differential correctness + ABBA performance benchmark runner (`vr-pilot-ts`, strictly separate from `vr-bench`). |

## CLI Quickstart

```bash
# Build the workspace
cargo build --workspace

# Inspect available commands
cargo run -p vr-cli -- --help

# Type- and borrow-check a Visual Rust file via rustc (with .vr span mapping)
cargo run -p vr-cli -- check path/to/file.vr
cargo run -p vr-cli -- check path/to/file.vr --json

# Compile a Visual Rust file into a native Rust library or binary artifact
cargo run -p vr-cli -- build path/to/file.vr --crate-type lib -o libdemo.rlib
cargo run -p vr-cli -- build path/to/main.vr --crate-type bin -o demo

# Format a Visual Rust file canonically (stdout, --check, or atomic --write / -i)
cargo run -p vr-cli -- fmt path/to/file.vr
cargo run -p vr-cli -- fmt path/to/file.vr --check
cargo run -p vr-cli -- fmt path/to/file.vr --write

# Bidirectional transformation (.vr <-> .rs)
cargo run -p vr-cli -- emit-rs path/to/file.vr [--json]
cargo run -p vr-cli -- from-rs path/to/file.rs [--json]

# Run the empirical benchmark baseline (20 paired tasks across pilot-v0.1 + hard-v0.2)
cargo run -p vr-bench -- baseline --suite all
cargo run -p vr-bench -- baseline --suite hard-v0.2
cargo run -p vr-bench -- list --suite hard-v0.2 --json
cargo run -p vr-bench -- prompt --task ac_01_channel_worker --lang vr
cargo run -p vr-bench -- eval --suite hard-v0.2 --prompt-version v0.2 --driver /path/to/driver --arms rs,vr-0shot,vr-fewshot --max-repairs 3 --receipt out.json
cargo run -p vr-bench -- merge-receipts --input a.json --input b.json --output combined.json --markdown target/report.md
```

## Adversarial Differential Conformance Suite

`crates/vr-conformance` provides an automated, fail-closed differential regression gate across **56 curated paired `.vr`/`.rs` fixtures** spanning **13 language-surface categories**:

- **37 Positive fixtures (`P01..P37`):** Sequential `Using Borrow Mutable`, nested reborrows and lifetime shortening, two-phase borrows, early `Return`/`?` control flow, RAII `Drop` order across `?` error propagation, safe std-only `async`/`await` + `Send` + cancellation drop order, shadowing and value/macro namespace hygiene, multibyte UTF-8 identifiers and literals, generic lifetime/`Where` bounds and nested `Of` types, an omnibus formatter/round-trip stability fixture, Wave 1 promoted fixtures (`P12..P17`), Wave 2 promoted fixtures (`P18..P22`), Wave 3 promoted fixtures (`P23..P26`), and 11 Wave 4 fixtures (`P27..P37`: bitwise ops/compound assigns, labeled loops/blocks with `Break`/`Continue`, `If Let`/Rust Edition 2024 let-chains/`Dim..Else`, or/range/double-ref/tuple-rest patterns, generalized parameter patterns, value-position `If`/`Match`/`Block` and block-bodied `Function` closures with `Yield`, uninitialized `Dim`, expression turbofish, struct functional update `..expr`, brace-macro statements, top-level `Type` aliases, `Const Function`/`Const Sub`, const arithmetic/shift array lengths, `Dyn` trait objects, never type `!`, Rust inline generic bounds normalized to `Where`, function-local `Use`/`Const`/`Static`, inline `Module name Block ... End Module`, and associated-type bindings `Of Item = T`). Each compiles both native `.rs` and lowered `.vr` under `rustc --edition 2024 --crate-type bin -D warnings`, compares exit status + stdout + stderr byte-for-byte, and verifies lowering determinism, formatter idempotence (`R2`), round-trip stability (`R3`), and reverse unlowering.
- **8 Negative compile-reject fixtures (`N01..N08`):** `E0502`, `E0499`, `E0597`, `E0596`, `E0277` (`?` and non-`Send` across `.await`), `E0308` with multibyte UTF-8 Unicode-scalar column precision, and `E0425` inside an opaque `println!` macro (verifying call-site mapping, macro/opaque note, `suggestion_retained == false`, and zero temp-path leakage). Zero false acceptance is permitted.
- **11 Negative fail-closed unlower fixtures (`U01..U11`):** Verifies that `Unlowerer::unlower_to_ast` and `Unlowerer::unlower` both reject unsupported Rust constructs (`unsafe`, raw pointers, inline assembly `asm!`/`global_asm!`/`naked_asm!`, `extern`, function-local `mod`, const generics, higher-ranked `dyn for<'a> Fn(...)`, nested `impl Trait`, value-position `loop` and labeled `loop` expressions, and HRTBs `for<'a>`) with `VR3001` at the exact `.rs` token span.

> **Scope Disclaimer:** The conformance suite produces adversarial differential regression evidence over 56 curated fixtures. It is **not** a formal verification proof, is strictly separate from the `vr-bench` empirical LLM benchmark, and makes no claims regarding unimplemented contract syntax (`Requires`/`Ensures`/`Invariant`).

All fixtures live as standalone files under `crates/vr-conformance/fixtures/` (`source.vr`, `reference.rs`, `expected.json`) and are auto-discovered at runtime. Category `C08_utf8_multibyte_spans` (`P09`, `N07`) intentionally stores real multibyte UTF-8 bytes in its standalone `source.vr` and `reference.rs` files on disk, while all Rust source code, docs, `expected.json` manifests, and non-C08 fixtures remain pure ASCII. See [crates/vr-conformance/fixtures/README.md](crates/vr-conformance/fixtures/README.md) for the `expected.json` schema and instructions to add new fixtures without modifying runner code.

```bash
# Run conformance unit and 56-fixture end-to-end tests
cargo test -p vr-conformance

# Run the CLI gate directly (exits 0 iff all 56/56 fixtures pass)
cargo run -p vr-conformance -- run
cargo run -p vr-conformance -- run --fixtures-dir path/to/custom/fixtures
cargo run -p vr-conformance -- run --json
cargo run -p vr-conformance -- run --markdown target/vr-conformance-report.md
```

## Real-World Pilot (`pingdotgg/ts-rust` Scanner Subsystem)

`pilots/ts-rust-scanner` and `pilots/ts-rust-scanner-bench` evaluate Visual Rust against a real-world Rust TypeScript scanner (`pingdotgg/ts-rust`, pinned commit `91f3d021c4f1f102cebee704ac285e85ae0c8ff5`) without vendoring or modifying upstream files:

- **Authoritative `.vr` Scanner Modules (`pilots/ts-rust-scanner/src/*.vr`):** 9 version-controlled Visual Rust modules compiled directly via `build.rs -> $OUT_DIR/generated/*.rs -> rustc` with zero opaque Rust attributes/macros and zero embedded source strings, backed by [specs/ts-rust-scanner.allium](specs/ts-rust-scanner.allium).
- **Fail-Closed Upstream Audit & Wave 1-4 Delta (10/10 Proof):** Audits all 10 upstream scanner/utility files (11,586 lines, `0` lossy conversions). After Wave 1 (`P12..P17`), Wave 2 (`P18..P22`), Wave 3 (`P23..P26`), and Wave 4 (`P27..P37`), **all 10/10 unmodified upstream files** (`comment_ranges.rs`, `mod.rs`, `regexp.rs`, `scanner_ls.rs`, `scanner_p1.rs`, `scanner_p2.rs`, `unicode_properties.rs`, `scanner_util.rs`, `js_case_tables.rs`, and `scanner_test.rs`) round-trip `.rs -> .vr -> .rs` with zero hand edits (`R2` formatter idempotent, `R3` byte-exact, `0` raw `VR3001` diagnostics, down `-100.0%` from the M2 baseline of `3206`), and pass upstream `go_baselines units_emit::scanner_parser` (`17/17`) and `goport_core --lib scanner_test` (`3/3`) identically.
- **Differential Correctness & ABBA Benchmark:** Isolated `-C opt-level=3` builds comparing authoritative `.vr` modules against standalone `pilots/ts-rust-scanner/reference/*.rs` across 23 correctness cases (`23/23` byte-identical) and 15 corpus cases (`1 KiB`..`1 MiB`).
- **Report & Receipt:** See [docs/pilots/ts-rust-scanner-pilot.md](docs/pilots/ts-rust-scanner-pilot.md) and [docs/pilots/ts-rust-scanner-pilot-receipt.json](docs/pilots/ts-rust-scanner-pilot-receipt.json) (strictly separate from LLM/agent productivity; zero LLM claims).

```bash
# Test authoritative .vr scanner crate against native Rust reference
cargo test -p ts-rust-scanner --all-features

# Run isolated .vr vs reference differential benchmark
cargo run -p ts-rust-scanner-bench -- kernel

# Run full upstream audit + benchmark against a local checkout pinned to 91f3d021c4f1f102cebee704ac285e85ae0c8ff5
cargo run -p ts-rust-scanner-bench -- all --upstream <upstream-checkout> \
  --receipt docs/pilots/ts-rust-scanner-pilot-receipt.json \
  --markdown docs/pilots/ts-rust-scanner-pilot.md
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

### Pilot v0.1 Empirical Results (120 Planned Cells: 10 Tasks x 2 Phases x 3 Arms x 2 Models)

Evaluated with `vr-bench eval` against `deepseek-v4.1-flash` and `gemini-4-neon-medium` (`rustc 1.100.1`, `K = 3`, `134/135` attempts `provider_exact` token accounting). Small-N (`N = 10`) high-ceiling pilot; note also that `rs_reminder.md` included general Rust checklist reminders (e.g., `Debug`/`PartialEq` derives, iterator chains, explicit type annotations) absent from `vr_grammar_card.md`, so the Pilot v0.1 `rs` vs `vr-0shot` gap reflects both Rust pre-training prior bias and this prompt-content asymmetry. Full tables, per-model breakdown, failure taxonomy, and caveats are in [docs/benchmarks/pilot-llm-eval-v0.1.md](docs/benchmarks/pilot-llm-eval-v0.1.md) and [docs/benchmarks/pilot-llm-eval-v0.1.json](docs/benchmarks/pilot-llm-eval-v0.1.json).

| Arm (Combined, 2 Models) | 1st-Pass Compile | 1st-Pass Conform | Init Pass@3 | Mean Repairs (Pass / Capped) | Edit Pass@3 | Post-Edit Regression | Total Tokens |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `rs` | 20/20 (100.0%) | 18/20 (90.0%) | 20/20 (100.0%) | 0.10 / 0.10 | 20/20 (100.0%) | 0/20 (0.0%) | 566107 |
| `vr-0shot` | 17/20 (85.0%) | 14/20 (70.0%) | 19/20 (95.0%) | 0.37 / 0.50 | 19/19 (100.0%) | 0/19 (0.0%) | 690231 |
| `vr-fewshot` | 19/20 (95.0%) | 16/20 (80.0%) | 20/20 (100.0%) | 0.20 / 0.20 | 20/20 (100.0%) | 0/20 (0.0%) | 618006 |

### Hard Suite v0.2 Empirical Results (180 Planned Cells: 10 Hard Tasks x 2 Phases x 3 Arms x 3 Models)

Evaluated with `vr-bench eval --suite hard-v0.2 --prompt-version v0.2` against `deepseek-v4.1-flash`, `gemini-4-neon-medium`, and `gpt-6.3-astra` (`rustc 1.100.1`, `K = 3`, `205/206` attempts `provider_exact` token accounting, symmetric `5,164`-char `v0.2` prompts with byte-identical submission checklists). Native `.rs` still saturated at `100.0%` (`30/30` init, `30/30` edit) across all three model families; `vr-fewshot` reached `96.7%` Init Pass@3 (`29/30`) and `100.0%` Edit Pass@3 (`29/29`, `0.0%` regression) with `0` test assertion failures, isolating two concrete `.vr` surface-grammar friction points (multi-arg `Of` parenthesization / tuple confusion on `h04` `Impl Fn(i32) Returns (Result Of i32, String)` and `h02` `Borrow (Window Of Lifetime a, Lifetime b)`, and backtick-escaping keyword variant `Sub` on `h03`/`h09`). Full tables, per-model/category/task breakdown, failure taxonomy, and caveats are in [docs/benchmarks/hard-suite-eval-v0.2.md](docs/benchmarks/hard-suite-eval-v0.2.md) and [docs/benchmarks/hard-suite-eval-v0.2.json](docs/benchmarks/hard-suite-eval-v0.2.json).

| Arm (Combined, 3 Models) | 1st-Pass Compile | 1st-Pass Conform | Init Pass@3 | Mean Repairs (Pass / Capped) | Edit Pass@3 | Post-Edit Regression | Total Tokens |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `rs` | 30/30 (100.0%) | 30/30 (100.0%) | 30/30 (100.0%) | 0.00 / 0.00 | 30/30 (100.0%) | 0/30 (0.0%) | 978580 |
| `vr-0shot` | 24/30 (80.0%) | 24/30 (80.0%) | 29/30 (96.7%) | 0.28 / 0.37 | 28/29 (96.6%) | 1/29 (3.4%) | 1534150 |
| `vr-fewshot` | 26/30 (86.7%) | 25/30 (83.3%) | 29/30 (96.7%) | 0.17 / 0.27 | 29/29 (100.0%) | 0/29 (0.0%) | 1301063 |

See [docs/GRAMMAR.md](docs/GRAMMAR.md), [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md), and [specs/visual-rust.allium](specs/visual-rust.allium) for the complete normative specification.

## License

Licensed under the [Apache License, Version 2.0](LICENSE).
