# Visual Rust Empirical LLM Benchmark Report: Hard Suite v0.2

> **Scope & Honesty Statement:** This report publishes real empirical evaluation results from Hard Suite v0.2 (`180` planned cells: `10` harder paired tasks x `2` phases x `3` arms x `3` pinned model families) executed against the shared `rustc` backend and hidden test suites in `crates/vr-bench`. **Small-N & Ceiling Caveat:** Even after raising task complexity (multi-scope reborrows, dual lifetime outlives bounds, stateful `While Let` frame machines, `Impl FnMut` closure accumulators, trait associated types, recursive `Box<Expr>` evaluators, and sliding-window ledgers) and eliminating the Pilot v0.1 prompt-content confound via symmetric `v0.2` prompts, all three frontier model families still scored `10/10` (`100.0%`) first-pass conformance and `10/10` (`100.0%`) chained edits on native `.rs`. Consequently, these results establish an honest cross-family comparison under symmetric prompts and pinpoint concrete `.vr` surface-grammar friction points rather than claiming `.vr` superiority over `.rs`.

- **Suite / Prompt Version:** `hard-v0.2` / `v0.2` (receipt schema `v2`)
- **Toolchain:** `rustc 1.100.1 (20ddd0171 2026-11-25)`
- **Models Evaluated:** `deepseek-v4.1-flash`, `gemini-4-neon-medium`, `gpt-6.3-astra`
- **Tasks:** 10 (`h01..h10`, 5 hard categories x 2 tasks; 180 planned cells = 178 executed + 2 skipped edits)
- **Max Repairs (K):** 3 (fresh isolated driver process per attempt)
- **Token Accounting:** `205/206` total attempts recorded with `provider_exact` usage (`60/60` on `rs`, `75/76` on `vr-0shot`, `70/70` on `vr-fewshot`; `1` attempt `unavailable` due to `"driver exited with non-zero status (code 1)"` on `deepseek-v4.1-flash` `h01_scope_reborrow_conflict` `vr-0shot` init attempt 0, so `vr-0shot` `tokens_to_green` is explicitly reported as `N/A (75/76 accounted)` rather than under-reported)
- **Prompt Hashes (v0.2):** `vr_grammar_card=fnv1a64:8bbd5208d1bca9f0` (`5,164` chars), `rs_reminder=fnv1a64:5ae05cf4f54dabfd` (`5,164` chars, exact char-count parity and byte-identical `## Submission Checklist`), `vr_fewshot_examples=fnv1a64:22cdeea57543e27d` (4 strictly task-disjoint Wave 3 `.vr` examples)
- **Machine-Readable Receipt:** [`docs/benchmarks/hard-suite-eval-v0.2.json`](hard-suite-eval-v0.2.json)

## 1. Combined Overall Summary (All 3 Models)

| Arm | 1st-Pass Compile | 1st-Pass Conform | Init Pass@3 | Mean Repairs (Pass / Capped) | Edit Pass@3 | Post-Edit Regression | Total Tokens |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `rs` | 30/30 (100.0%) | 30/30 (100.0%) | 30/30 (100.0%) | 0.00 / 0.00 | 30/30 (100.0%) | 0/30 (0.0%) | 978580 |
| `vr-0shot` | 24/30 (80.0%) | 24/30 (80.0%) | 29/30 (96.7%) | 0.28 / 0.37 | 28/29 (96.6%) | 1/29 (3.4%) | 1534150 |
| `vr-fewshot` | 26/30 (86.7%) | 25/30 (83.3%) | 29/30 (96.7%) | 0.17 / 0.27 | 29/29 (100.0%) | 0/29 (0.0%) | 1301063 |

## 2. Methodology & Symmetric v0.2 Prompt Controls

Hard Suite v0.2 fixes the prompt-content confound documented in [Pilot v0.1](pilot-llm-eval-v0.1.md) while keeping the frozen Pilot v0.1 prompt artifacts (`crates/vr-bench/prompts/*.md`) completely untouched:

1. **Symmetric v0.2 prompts (`crates/vr-bench/prompts/v02/`):** Both `vr_grammar_card.md` and `rs_reminder.md` are `5,164` ASCII characters and share a **byte-identical `## Submission Checklist`** (std-only, zero `unsafe`, deriving `Debug`/`Clone`/`Copy`/`PartialEq`/`Eq`, exact API matching, explicit accumulator types, checked integer arithmetic, edge-case handling, and single fenced code block).
2. **Task-disjoint Wave 3 few-shot examples:** `v02/vr_fewshot_examples.md` contains 4 valid, parse-and-lower-verified Wave 3 `.vr` examples (verified by unit tests to have zero task IDs, zero task symbol names, and zero >=32-char spec shingles in common with all 20 tasks, while parsing and lowering cleanly).
3. **10 harder paired tasks (`h01..h10`):** Stratified across 5 categories (`hard_borrow_lifetimes`, `hard_state_machines`, `hard_closures_errors`, `hard_traits_containers`, `hard_recursive_ledger`), each verified by `vr-bench baseline --suite hard-v0.2` to compile under `rustc -D warnings --edition 2021`, pass both initial and edit hidden test suites, and satisfy R2/R3 round-trip stability.

## 3. Per-Model Breakdown

### Model: `deepseek-v4.1-flash`

| Arm | 1st-Pass Compile | 1st-Pass Conform | Init Pass@3 | Mean Repairs (Pass / Capped) | Edit Pass@3 | Post-Edit Regression | Total Tokens |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `rs` | 10/10 (100.0%) | 10/10 (100.0%) | 10/10 (100.0%) | 0.00 / 0.00 | 10/10 (100.0%) | 0/10 (0.0%) | 215805 |
| `vr-0shot` | 7/10 (70.0%) | 7/10 (70.0%) | 10/10 (100.0%) | 0.60 / 0.60 | 10/10 (100.0%) | 0/10 (0.0%) | 572826 |
| `vr-fewshot` | 8/10 (80.0%) | 7/10 (70.0%) | 10/10 (100.0%) | 0.40 / 0.40 | 10/10 (100.0%) | 0/10 (0.0%) | 373657 |

### Model: `gemini-4-neon-medium`

| Arm | 1st-Pass Compile | 1st-Pass Conform | Init Pass@3 | Mean Repairs (Pass / Capped) | Edit Pass@3 | Post-Edit Regression | Total Tokens |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `rs` | 10/10 (100.0%) | 10/10 (100.0%) | 10/10 (100.0%) | 0.00 / 0.00 | 10/10 (100.0%) | 0/10 (0.0%) | 347901 |
| `vr-0shot` | 8/10 (80.0%) | 8/10 (80.0%) | 10/10 (100.0%) | 0.20 / 0.20 | 9/10 (90.0%) | 1/10 (10.0%) | 501574 |
| `vr-fewshot` | 9/10 (90.0%) | 9/10 (90.0%) | 10/10 (100.0%) | 0.10 / 0.10 | 10/10 (100.0%) | 0/10 (0.0%) | 445818 |

### Model: `gpt-6.3-astra`

| Arm | 1st-Pass Compile | 1st-Pass Conform | Init Pass@3 | Mean Repairs (Pass / Capped) | Edit Pass@3 | Post-Edit Regression | Total Tokens |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `rs` | 10/10 (100.0%) | 10/10 (100.0%) | 10/10 (100.0%) | 0.00 / 0.00 | 10/10 (100.0%) | 0/10 (0.0%) | 414874 |
| `vr-0shot` | 9/10 (90.0%) | 9/10 (90.0%) | 9/10 (90.0%) | 0.00 / 0.30 | 9/9 (100.0%) | 0/9 (0.0%) | 459750 |
| `vr-fewshot` | 9/10 (90.0%) | 9/10 (90.0%) | 9/10 (90.0%) | 0.00 / 0.30 | 9/9 (100.0%) | 0/9 (0.0%) | 481588 |

## 4. Per-Category & Per-Task Breakdown (Combined Across All 3 Models)

### By Category

| Category | `rs` (C0 / P0 / P@3 / Edit) | `vr-0shot` (C0 / P0 / P@3 / Edit) | `vr-fewshot` (C0 / P0 / P@3 / Edit) |
| --- | --- | --- | --- |
| `hard_borrow_lifetimes` | 6/6 / 6/6 / 6/6 / 6/6 | 4/6 / 4/6 / 6/6 / 6/6 | 6/6 / 6/6 / 6/6 / 6/6 |
| `hard_closures_errors` | 6/6 / 6/6 / 6/6 / 6/6 | 3/6 / 3/6 / 5/6 / 4/5 | 3/6 / 3/6 / 5/6 / 5/5 |
| `hard_recursive_ledger` | 6/6 / 6/6 / 6/6 / 6/6 | 5/6 / 5/6 / 6/6 / 6/6 | 5/6 / 5/6 / 6/6 / 6/6 |
| `hard_state_machines` | 6/6 / 6/6 / 6/6 / 6/6 | 6/6 / 6/6 / 6/6 / 6/6 | 6/6 / 6/6 / 6/6 / 6/6 |
| `hard_traits_containers` | 6/6 / 6/6 / 6/6 / 6/6 | 6/6 / 6/6 / 6/6 / 6/6 | 6/6 / 5/6 / 6/6 / 6/6 |

### By Task

| Task ID | `rs` (P0 / P@3 / Edit) | `vr-0shot` (P0 / P@3 / Edit) | `vr-fewshot` (P0 / P@3 / Edit) |
| --- | --- | --- | --- |
| `h01_scope_reborrow_conflict` | 3/3 / 3/3 / 3/3 | 2/3 / 3/3 / 3/3 | 3/3 / 3/3 / 3/3 |
| `h02_dual_lifetime_slices` | 3/3 / 3/3 / 3/3 | 2/3 / 3/3 / 3/3 | 3/3 / 3/3 / 3/3 |
| `h03_frame_machine_whilelet` | 3/3 / 3/3 / 3/3 | 3/3 / 3/3 / 3/3 | 3/3 / 3/3 / 3/3 |
| `h04_closure_iterator_accumulator` | 3/3 / 3/3 / 3/3 | 1/3 / 2/3 / 1/2 | 0/3 / 2/3 / 2/2 |
| `h05_trait_assoc_state_machine` | 3/3 / 3/3 / 3/3 | 3/3 / 3/3 / 3/3 | 3/3 / 3/3 / 3/3 |
| `h06_error_pipeline_enum` | 3/3 / 3/3 / 3/3 | 2/3 / 3/3 / 3/3 | 3/3 / 3/3 / 3/3 |
| `h07_nested_grid_refactor` | 3/3 / 3/3 / 3/3 | 3/3 / 3/3 / 3/3 | 3/3 / 3/3 / 3/3 |
| `h08_generic_bag_ownership` | 3/3 / 3/3 / 3/3 | 3/3 / 3/3 / 3/3 | 2/3 / 3/3 / 3/3 |
| `h09_recursive_expr_eval` | 3/3 / 3/3 / 3/3 | 2/3 / 3/3 / 3/3 | 2/3 / 3/3 / 3/3 |
| `h10_ledger_sliding_window` | 3/3 / 3/3 / 3/3 | 3/3 / 3/3 / 3/3 | 3/3 / 3/3 / 3/3 |

## 5. Failure Taxonomy (All Attempts)

| Failure Bucket | `rs` | `vr-0shot` | `vr-fewshot` |
| --- | --- | --- | --- |
| `vr_lex_error` | 0 | 2 | 0 |
| `vr_parse_error` | 0 | 8 | 6 |
| `vr_lower_error` | 0 | 0 | 0 |
| `rustc_syntax_or_type_error` | 0 | 6 | 5 |
| `rustc_borrow_error` | 0 | 2 | 1 |
| `test_assertion_failure` | 0 | 0 | 0 |
| `driver_error_or_timeout` | 0 | 1 | 0 |

## 6. Structural Token Breakdown & Accounting Coverage (All Attempts)

| Arm | Initial Input | Repair Input | Generation | Total Tokens | Tokens to Green | Accounted Attempts | Grammar/Reminder Est | Few-Shot Est | Task Prompt Est | Repair Context Est |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `rs` | 926180 | 0 | 52400 | 978580 | 978580 | 60/60 | 77460 | 0 | 25142 | 0 |
| `vr-0shot` | 1055848 | 271148 | 207154 | 1534150 | N/A (75/76 accounted) | 75/76 | 98116 | 0 | 33563 | 11329 |
| `vr-fewshot` | 982595 | 170165 | 148303 | 1301063 | 1214307 | 70/70 | 90370 | 67060 | 31669 | 10195 |

## 7. Honest Findings & Discussion

- **Native `.rs` wins on every headline metric and still saturates at 100%:** Across all three model families (`deepseek-v4.1-flash`, `gemini-4-neon-medium`, and `gpt-6.3-astra`), native Rust achieved `30/30` (`100.0%`) first-pass compilation, `30/30` (`100.0%`) first-pass conformance, `0.00` mean repairs, `30/30` (`100.0%`) chained edits, `0/30` regressions, and the lowest total token usage (`978,580` tokens vs `1,534,150` `+56.8%` for `vr-0shot` and `1,301,063` `+33.0%` for `vr-fewshot`). Even on harder self-contained single-file tasks (`50-150` LOC) with symmetric prompts, frontier models' massive Rust pre-training prior keeps `.rs` at the ceiling.
- **Few-shot `.vr` examples strongly improve `.vr` reliability and cut total tokens:** Comparing `vr-fewshot` against `vr-0shot`, adding 4 strictly task-disjoint Wave 3 `.vr` examples raised first-pass compilation (`80.0% -> 86.7%`), raised first-pass conformance (`80.0% -> 83.3%`), cut mean repairs (`0.37 -> 0.27` capped), eliminated `100%` of `vr_lex_error` (`2 -> 0`), achieved `100.0%` (`29/29`) Edit Pass@3 with `0.0%` post-edit regression, and reduced total inference tokens by `-15.2%` (`1,534,150 -> 1,301,063`) despite the larger prompt. On `hard_borrow_lifetimes` (`h01`, `h02`), `vr-fewshot` matched `.rs` at `6/6` (`100%`) first-pass compile and conform across all 3 models.
- **Zero semantic/logic failures across all 180 cells:** `test_assertion_failure` was `0` across all three arms (`rs`, `vr-0shot`, `vr-fewshot`). Once code compiled and satisfied the API signature, every single `.vr` solution passed the hidden behavioral test suites on the first run.
- **Two concrete `.vr` surface-grammar friction points explain almost the entire `.vr` gap:**
  1. **Multi-arg `Of` parenthesization / tuple confusion (`h04_closure_iterator_accumulator` and `h02_dual_lifetime_slices`):** Every single failed init cell (`gpt-6.3-astra` `vr-0shot` and `vr-fewshot`) and the sole failed edit cell (`gemini-4-neon-medium` `vr-0shot` edit) occurred on `h04_closure_iterator_accumulator` with `E0107` (`enum takes 2 generic arguments but 1 generic argument was supplied`) when models *added* grouping parentheses on `map_pairs`'s `mapper` parameter (`mapper: Impl Fn(i32) Returns (Result Of i32, String)`), which Visual Rust parses as a 2-tuple `(Result<i32>, String)` in top-level `Returns` position (the accepted syntax is unparenthesized `mapper: Impl Fn(i32) Returns Result Of i32, String`); subsequent repair attempts then tried unsupported top-level `Type` aliases (`VR1004`). The same multi-arg `Of` parenthesization / tuple-confusion pattern also caused `gemini-4-neon-medium` `h02_dual_lifetime_slices` `vr-0shot` init attempt 0 (`w: Borrow (Window Of Lifetime a, Lifetime b)` -> `&(Window<'a>, 'b)` -> `E0107`, fixed on attempt 1 by removing the parentheses). Excluding `h04`, `gpt-6.3-astra` scored `9/9` (`100%`) first-pass compile, `9/9` first-pass conform, and `9/9` edits on both `vr-0shot` and `vr-fewshot`; `gemini-4-neon-medium` scored `9/9` first-pass and `9/9` edits on `vr-fewshot`.
  2. **Keyword collision on domain enum variant `Sub` (`h03`, `h09`):** Because `Sub` is a Visual Rust keyword, `deepseek-v4.1-flash` hit `VR1003` when writing `Sub` instead of backtick-escaped `` `Sub` `` on `h03` edit (`vr-0shot` and `vr-fewshot`, 1 repair each) and `h09` init (`vr-fewshot` took 1 repair; `vr-0shot` took 2 repairs: attempt 0 `Sub` `VR1003`, attempt 1 `E0596` borrow error, attempt 2 pass).
- **Pilot v0.1 vs Hard Suite v0.2 comparison:** Removing the Pilot v0.1 prompt-content confound raised `deepseek-v4.1-flash` `vr-0shot` first-pass conformance from `50.0%` (`5/10` in v0.1) to `70.0%` (`7/10` in v0.2) and Init Pass@3 from `90.0%` to `100.0%` even on harder tasks. At the same time, native `.rs` remained at `100.0%` (`30/30`), showing that breaking the `.rs` ceiling for frontier models will require multi-module / cross-file architecture tasks or larger real-world refactoring corpora rather than harder single-file self-contained functions.

## 8. Reproduction Protocol

`vr-bench merge-receipts --markdown` deterministically reproduces the machine-generated summary tables from the raw JSON receipt. Write its output to a non-clobbering path (such as `target/hard-suite-eval-v0.2-summary.md`) rather than overwriting this hand-annotated narrative report (`docs/benchmarks/hard-suite-eval-v0.2.md`).

```bash
# Verify prompt parity, v0.1 hash freeze, disjointness, 20-task baseline, and offline mock tests
cargo test -p vr-bench --all-targets

# Verify the 10-task Hard Suite v0.2 paired reference baseline (.rs and .vr)
cargo run -p vr-bench -- baseline --suite hard-v0.2

# Run a live evaluation using any stdin/stdout JSON driver
cargo run -p vr-bench -- eval \
  --suite hard-v0.2 \
  --prompt-version v0.2 \
  --driver /path/to/model-driver \
  --model-id <model-name> \
  --arms rs,vr-0shot,vr-fewshot \
  --max-repairs 3 \
  --receipt target/model-receipt.json

# Merge per-model receipts deterministically into a combined receipt and summary tables
cargo run -p vr-bench -- merge-receipts \
  --input target/model-a.json \
  --input target/model-b.json \
  --input target/model-c.json \
  --output docs/benchmarks/hard-suite-eval-v0.2.json \
  --markdown target/hard-suite-eval-v0.2-summary.md
```
