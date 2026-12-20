# Visual Rust Empirical LLM Benchmark Pilot Report (v0.1)

> **Scope & Honesty Statement:** This report publishes real empirical evaluation results from Pilot v0.1 (`120` planned cells: `10` tasks x `2` phases x `3` arms x `2` pinned model families) executed against the shared `rustc` backend and hidden test suites in `crates/vr-bench`. **Small-N Caveat:** `N = 10` tasks per model is a small, high-ceiling pilot (both models score `90%` first-pass conformance and `100%` Pass@K on native `.rs`); these results establish baseline measurement methodology and prior-bias behavior rather than statistically powered superiority claims. **Prompt-Content Confound Caveat:** Although `vr_grammar_card.md` and `rs_reminder.md` have exact character-count parity (`3,965` chars each), `rs_reminder.md` includes general Rust checklist reminders (e.g., deriving `Debug`/`Clone`/`Copy`/`PartialEq`/`Eq`, iterator chains, explicit type annotations, std-only) absent from `vr_grammar_card.md`; consequently, the Pilot v0.1 `rs` vs `vr-0shot` gap reflects both Rust pre-training prior bias and this prompt-content asymmetry (see Section 6).

- **Toolchain:** `rustc 1.100.1 (20ddd0171 2026-11-25)`
- **Models Evaluated:** `deepseek-v4.1-flash`, `gemini-4-neon-medium`
- **Tasks:** 10 (5 categories x 2 tasks; 120 planned cells = 119 executed + 1 skipped edit)
- **Max Repairs (K):** 3 (fresh isolated driver process per attempt)
- **Token Accounting:** `134/135` attempts recorded with `provider_exact` usage (`1` attempt `unavailable` due to `"driver exited with non-zero status (code 1)"`, `115.2 s` latency, `failure_bucket: driver_error_or_timeout` on `deepseek-v4.1-flash` `bs_02_buffer_stats` `vr-0shot` attempt 1)
- **Prompt Hashes:** `vr_grammar_card=fnv1a64:d2915af6cf24d6e3` (3965 chars), `rs_reminder=fnv1a64:2dc8cb42411b38ab` (3965 chars, exact char-count parity), `vr_fewshot_examples=fnv1a64:49e26894d63d577c` (4 strictly task-disjoint `.vr` examples)
- **Machine-Readable Receipt:** [`docs/benchmarks/pilot-llm-eval-v0.1.json`](pilot-llm-eval-v0.1.json)

## 1. Combined Overall Summary (All Models)

| Arm | 1st-Pass Compile | 1st-Pass Conform | Init Pass@K | Mean Repairs (Pass / Capped) | Edit Pass@K | Post-Edit Regression | Total Tokens |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `rs` | 20/20 (100.0%) | 18/20 (90.0%) | 20/20 (100.0%) | 0.10 / 0.10 | 20/20 (100.0%) | 0/20 (0.0%) | 566107 |
| `vr-0shot` | 17/20 (85.0%) | 14/20 (70.0%) | 19/20 (95.0%) | 0.37 / 0.50 | 19/19 (100.0%) | 0/19 (0.0%) | 690231 |
| `vr-fewshot` | 19/20 (95.0%) | 16/20 (80.0%) | 20/20 (100.0%) | 0.20 / 0.20 | 20/20 (100.0%) | 0/20 (0.0%) | 618006 |

## 2. Per-Model Breakdown

### Model: `deepseek-v4.1-flash`

| Arm | 1st-Pass Compile | 1st-Pass Conform | Init Pass@K | Mean Repairs (Pass / Capped) | Edit Pass@K | Post-Edit Regression | Total Tokens |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `rs` | 10/10 (100.0%) | 9/10 (90.0%) | 10/10 (100.0%) | 0.10 / 0.10 | 10/10 (100.0%) | 0/10 (0.0%) | 232317 |
| `vr-0shot` | 7/10 (70.0%) | 5/10 (50.0%) | 9/10 (90.0%) | 0.67 / 0.90 | 9/9 (100.0%) | 0/9 (0.0%) | 333272 |
| `vr-fewshot` | 9/10 (90.0%) | 7/10 (70.0%) | 10/10 (100.0%) | 0.30 / 0.30 | 10/10 (100.0%) | 0/10 (0.0%) | 271375 |

### Model: `gemini-4-neon-medium`

| Arm | 1st-Pass Compile | 1st-Pass Conform | Init Pass@K | Mean Repairs (Pass / Capped) | Edit Pass@K | Post-Edit Regression | Total Tokens |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `rs` | 10/10 (100.0%) | 9/10 (90.0%) | 10/10 (100.0%) | 0.10 / 0.10 | 10/10 (100.0%) | 0/10 (0.0%) | 333790 |
| `vr-0shot` | 10/10 (100.0%) | 9/10 (90.0%) | 10/10 (100.0%) | 0.10 / 0.10 | 10/10 (100.0%) | 0/10 (0.0%) | 356959 |
| `vr-fewshot` | 10/10 (100.0%) | 9/10 (90.0%) | 10/10 (100.0%) | 0.10 / 0.10 | 10/10 (100.0%) | 0/10 (0.0%) | 346631 |

## 3. Per-Category Breakdown (Combined Across Both Models)

| Category | `rs` (C0 / P0 / P@K / Edit) | `vr-0shot` (C0 / P0 / P@K / Edit) | `vr-fewshot` (C0 / P0 / P@K / Edit) |
| --- | --- | --- | --- |
| `greenfield_basics` | 4/4 / 4/4 / 4/4 / 4/4 | 4/4 / 3/4 / 4/4 / 4/4 | 4/4 / 3/4 / 4/4 / 4/4 |
| `borrow_scope_refactor` | 4/4 / 4/4 / 4/4 / 4/4 | 3/4 / 3/4 / 3/4 / 3/3 | 4/4 / 4/4 / 4/4 / 4/4 |
| `lifetime_trait_bounds` | 4/4 / 4/4 / 4/4 / 4/4 | 4/4 / 4/4 / 4/4 / 4/4 | 4/4 / 4/4 / 4/4 / 4/4 |
| `iterator_closure_bugfix` | 4/4 / 4/4 / 4/4 / 4/4 | 3/4 / 3/4 / 4/4 / 4/4 | 3/4 / 3/4 / 4/4 / 4/4 |
| `async_channel_concurrency` | 4/4 / 2/4 / 4/4 / 4/4 | 3/4 / 1/4 / 4/4 / 4/4 | 4/4 / 2/4 / 4/4 / 4/4 |

## 4. Failure Taxonomy (All Attempts)

| Failure Bucket | `rs` | `vr-0shot` | `vr-fewshot` |
| --- | --- | --- | --- |
| `vr_lex_error` | 0 | 2 | 0 |
| `vr_parse_error` | 0 | 1 | 0 |
| `vr_lower_error` | 0 | 0 | 0 |
| `rustc_syntax_or_type_error` | 0 | 4 | 2 |
| `rustc_borrow_error` | 0 | 1 | 0 |
| `test_assertion_failure` | 2 | 2 | 2 |
| `driver_error_or_timeout` | 0 | 1 | 0 |

## 5. Structural Token Breakdown (All Attempts)

| Arm | Initial Input | Repair Input | Generation | Total Tokens | Tokens to Green | Grammar/Reminder Est | Few-Shot Est | Task Prompt Est | Repair Context Est |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `rs` | 517204 | 27754 | 21149 | 566107 | 566107 | 41664 | 0 | 4937 | 667 |
| `vr-0shot` | 511544 | 114536 | 64151 | 690231 | 653245 | 48608 | 0 | 5713 | 3895 |
| `vr-fewshot` | 532855 | 51243 | 33908 | 618006 | 618006 | 43648 | 28028 | 5406 | 996 |

## 6. Honest Findings & Discussion

- **Where `.rs` beats `.vr`:** Native Rust (`rs`) led overall on first-pass compilation (`100%` vs `85%` `vr-0shot` / `95%` `vr-fewshot`), first-pass conformance (`90%` vs `70%` / `80%`), mean repair iterations (`0.10` vs `0.50` / `0.20`), and total inference tokens (`566,107` vs `690,231` / `618,006`). This reflects both massive Rust pre-training exposure versus zero `.vr` pre-training exposure and the prompt-content asymmetry disclosed below.
- **Pre-training prior bias and few-shot learnability:** On `deepseek-v4.1-flash`, `vr-0shot` suffered `3` `.vr` surface syntax failures (`2` `VR0004` keyword collisions on `ac_01_channel_worker`, `1` `VR1003` parse error on `bs_02_buffer_stats`) and `1` `E0596` borrow error plus `1` non-zero driver exit (`"driver exited with non-zero status (code 1)"`, `115.2 s` latency, `failure_bucket: driver_error_or_timeout`, leaving `bs_02_buffer_stats` init failed and its chained edit skipped). Adding `4` strictly task-disjoint `.vr` examples (`vr-fewshot`) eliminated **100% of `.vr` lex, parse, lower, and borrow errors** (`0/0/0/0`), raised `deepseek-v4.1-flash` Init Pass@K to `10/10` (`100%`), cut mean repairs by `67%` (`0.90 -> 0.30`), and saved `61,897` tokens (`-18.6%`) compared to `vr-0shot` despite the larger prompt.
- **Prompt-content confound (`rs_reminder.md` vs `vr_grammar_card.md`):** While `vr_grammar_card.md` and `rs_reminder.md` achieved exact character-count parity (`3,965` chars each), `rs_reminder.md` included general Rust checklist reminders (deriving `Debug`/`Clone`/`Copy`/`PartialEq`/`Eq`, iterator chains, explicit type annotations, std-only) that were omitted from `vr_grammar_card.md`. Those reminders overlap directly with several observed `deepseek-v4.1-flash` `vr-0shot` failures (missing `Debug`/`PartialEq` derives on `Grade`/`TransferError` and an `E0308` `&i64` type mismatch). Causal attribution is therefore qualified: the Pilot v0.1 `rs` vs `vr-0shot` gap reflects **both** Rust pre-training prior bias **and** this prompt-content asymmetry. Pilot v0.2 will eliminate this confound by symmetrically aligning non-syntax checklist hints across both arms (the committed Pilot v0.1 prompt artifacts remain frozen so the published prompt hashes stay exact).
- **Zero-shot learnability on stronger reasoning models:** `gemini-4-neon-medium` achieved **exact parity across `rs`, `vr-0shot`, and `vr-fewshot`** (`10/10` first-pass compile, `9/10` first-pass conform, `10/10` Init Pass@K, `0.10` mean repairs, `10/10` Edit Pass@K, `0/10` regression) from the 3,965-character grammar card alone, with only `+6.9%` (`vr-0shot`) / `+3.8%` (`vr-fewshot`) total token overhead relative to `rs`.
- **Chained edit stability:** Every executed edit cell across both models and all 3 arms passed on attempt `0` (`59/59` = `100.0%` Edit Pass@K, `0/59` = `0.0%` post-edit regression).
- **Small-N ceiling effect (next step):** Because `N = 10` self-contained tasks already saturate near `90%-100%` for frontier models, expanding the corpus to harder multi-file/lifetime/concurrency tasks (towards the full 100-task 5x20 benchmark) is necessary to separate `.rs` and `.vr` under non-ceiling error pressure.

## 7. Reproduction Protocol

`vr-bench merge-receipts --markdown` deterministically reproduces the machine-generated summary tables (combined overall summary, per-model breakdown, failure taxonomy, and structural token breakdown) from the raw JSON receipt. Write its output to a non-clobbering path (such as `target/pilot-llm-eval-v0.1-summary.md`) rather than overwriting this hand-annotated narrative report (`docs/benchmarks/pilot-llm-eval-v0.1.md`).

```bash
# Verify prompt parity, disjointness, and offline mock-driver evaluation harness (no live LLM calls)
cargo test -p vr-bench --all-targets

# Run a live evaluation using any stdin/stdout JSON driver matching schema_version 1
cargo run -p vr-bench -- eval \
  --driver /path/to/model-driver \
  --arms rs,vr-0shot,vr-fewshot \
  --max-repairs 3 \
  --receipt target/model-receipt.json

# Merge per-model receipts deterministically into a combined receipt and summary tables
cargo run -p vr-bench -- merge-receipts \
  --input target/model-a.json \
  --input target/model-b.json \
  --output docs/benchmarks/pilot-llm-eval-v0.1.json \
  --markdown target/pilot-llm-eval-v0.1-summary.md
```
