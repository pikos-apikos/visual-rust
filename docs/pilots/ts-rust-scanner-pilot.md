# Visual Rust Real-World Pilot: Authoritative `.vr` TypeScript Scanner & `pingdotgg/ts-rust` Audit

> **Scope & Honesty Statement:** This pilot separates three distinct artifacts: (1) unmodified upstream `pingdotgg/ts-rust` baseline tests and a 10-file fail-closed `.rs -> .vr` conversion audit (Wave 4 status: **`10/10` unmodified upstream files converted (11,586 lines)** -- all 10 files round-trip `.rs -> .vr -> .rs` with zero hand edits, `0` raw `VR3001` diagnostics, `0` lossy conversions, `R2` formatter idempotence, and `R3` byte-exact lowering stability, down `-100.0%` from the preserved M2 baseline of `3206`, and pass upstream `go_baselines units_emit::scanner_parser` 17/17 and `goport_core --lib scanner_test` 3/3 identically); (2) 9 **authoritative, version-controlled Visual Rust (`.vr`) modules** under `pilots/ts-rust-scanner/src/*.vr` compiled directly via `build.rs -> $OUT_DIR/generated/*.rs -> rustc` with **zero opaque Rust attributes/macros** and **zero embedded source strings**, accompanied by a formal Allium v3 specification in `specs/ts-rust-scanner.allium`; and (3) isolated `-C opt-level=3` differential correctness and ABBA performance benchmarks against standalone native Rust reference modules in `pilots/ts-rust-scanner/reference/*.rs`. Compiler conformance, runtime performance, and AI-agent productivity are kept strictly separate: **LLM/agent productivity was not evaluated (zero LLM claims)**, this is **not** formal verification, and contract syntax (`Requires`/`Ensures`/`Invariant`) is not implemented.

## 1. Upstream Module Lineage & Status

Formal behavioral specification: [`specs/ts-rust-scanner.allium`](../../specs/ts-rust-scanner.allium) (verified with `allium check specs` and `allium analyse specs`: 0 diagnostics, 0 findings).

| Upstream `pingdotgg/ts-rust` File | Authoritative `.vr` Module | Status | Notes |
| --- | --- | --- | --- |
| `crates/ts_goport/src/frontend/scanner/mod.rs` | `pilots/ts-rust-scanner/src/lib.rs` | `CONVERTED_UNMODIFIED` (Wave 3) | Unmodified upstream module-wiring file converts `.rs -> .vr -> .rs` with 0 hand edits (`R2`/`R3` stable); pilot crate wiring in `src/lib.rs`. |
| `crates/ts_goport/src/frontend/scanner/comment_ranges.rs` | `pilots/ts-rust-scanner/src/comment_ranges.vr` | `CONVERTED_UNMODIFIED` (Wave 4a) | Unmodified upstream file converts `.rs -> .vr -> .rs` with 0 hand edits (`R2`/`R3` stable, 5856 B -> 4901 B `.vr` -> 4654 B `.rs`). |
| `crates/ts_goport/src/frontend/scanner/regexp.rs` | `pilots/ts-rust-scanner/src/regexp.vr` | `CONVERTED_UNMODIFIED` (Wave 4b) | Unmodified upstream file converts `.rs -> .vr -> .rs` with 0 hand edits (`R2`/`R3` stable, 76568 B -> 56392 B `.vr` -> 55301 B `.rs`). |
| `crates/ts_goport/src/frontend/scanner/scanner_p1.rs` | `pilots/ts-rust-scanner/src/scanner_p1.vr` | `CONVERTED_UNMODIFIED` (Wave 4c) | Unmodified upstream file converts `.rs -> .vr -> .rs` with 0 hand edits (`R2`/`R3` stable, 88139 B -> 76035 B `.vr` -> 72412 B `.rs`). |
| `crates/ts_goport/src/frontend/scanner/scanner_p2.rs` | `pilots/ts-rust-scanner/src/scanner_p2.vr` | `CONVERTED_UNMODIFIED` (Wave 4c) | Unmodified upstream file converts `.rs -> .vr -> .rs` with 0 hand edits (`R2`/`R3` stable, 76188 B -> 62130 B `.vr` -> 59331 B `.rs`). |
| `crates/ts_goport/src/frontend/scanner/scanner_ls.rs` | `pilots/ts-rust-scanner/src/scanner_ls.vr` | `CONVERTED_UNMODIFIED` (Wave 2) | Unmodified upstream file converts `.rs -> .vr -> .rs` with 0 hand edits (`R2`/`R3` stable); authoritative pilot driver also maintained in `scanner_ls.vr`. |
| `crates/ts_goport/src/frontend/scanner/unicode_properties.rs` | `pilots/ts-rust-scanner/src/unicode_properties.vr` | `CONVERTED_UNMODIFIED` (Wave 3) | Unmodified upstream file converts `.rs -> .vr -> .rs` with 0 hand edits (`R2`/`R3` stable, 10697 B -> 9686 B `.vr` -> 7422 B `.rs`). |
| `crates/ts_goport/src/scanner_util.rs` | `pilots/ts-rust-scanner/src/scanner_util.vr` | `CONVERTED_UNMODIFIED` (Wave 4c) | Unmodified upstream file converts `.rs -> .vr -> .rs` with 0 hand edits (`R2`/`R3` stable, 156643 B -> 137700 B `.vr` -> 122896 B `.rs`). |
| `crates/ts_goport/src/scanner_util/js_case_tables.rs` | _(converted in Wave 2 proof)_ | `CONVERTED_UNMODIFIED` (Wave 2) | Unmodified upstream static lookup table converts `.rs -> .vr -> .rs` with 0 hand edits (`R2`/`R3` stable, 16110 B -> 16153 B `.vr` -> 14431 B `.rs`). |
| `crates/ts_goport/src/scanner_util/scanner_test.rs` | `pilots/ts-rust-scanner/tests/differential.rs` | `CONVERTED_UNMODIFIED` (Wave 3) | Unmodified upstream test file converts `.rs -> .vr -> .rs` with 0 hand edits (`R2`/`R3` stable, passes `goport_core --lib scanner_test` 3/3). |
| _(support modules)_ | `char_codes.vr`, `token_kinds.vr` | `SUPPORT_MODULES` | Authoritative `.vr` character predicates, checksum helper, and token/comment/fault AST data types. |

## 2. Unmodified Upstream Baseline & 10-File Fail-Closed Audit

- **Upstream Repository:** `https://github.com/pingdotgg/ts-rust`
- **Pinned Commit:** `91f3d021c4f1f102cebee704ac285e85ae0c8ff5`
- **Observed HEAD Match:** `true` (`91f3d021c4f1f102cebee704ac285e85ae0c8ff5`)
- **Build Note:** `make` is absent on this host; default `ts_goport` jemalloc feature requires `make`, so unmodified upstream baseline tests run with `--no-default-features`.

### Unmodified Upstream Baseline Tests

| Suite | Command | Exit | Elapsed (ms) | Result Summary |
| --- | --- | --- | --- | --- |
| `go_baselines_scanner_parser` | `(in <upstream-checkout>) cargo test -p ts_goport --no-default-features --test go_baselines units_emit::scanner_parser` | 0 | 63 | `test result: ok. 17 passed; 0 failed; 0 ignored; 0 measured; 1776 filtered out; finished in 0.01s` |
| `ts_goport_lib` | `(in <upstream-checkout>) cargo test -p ts_goport --no-default-features --lib` | 101 | 143 | `test result: FAILED. 121 passed; 2 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.10s` |

### Preserved M2 Baseline Audit (before Wave 1/Wave 2)

- **Files Audited:** 10 (436859 bytes, 11586 lines)
- **Files Converted (M2 baseline):** 0/10 (`0` lossy conversions -- strict fail-closed behavior; see Wave 4 section below for current `10/10` conversion status)
- **Total Raw `VR3001` Diagnostics (M2 baseline):** 3206 _(includes parser-recovery cascades after initial unsupported constructs; preserved in `docs/pilots/ts-rust-scanner-pilot-receipt.json`)_

| Relative Path | Bytes | Lines | Converted | Raw VR3001 | Top Blocker Classes |
| --- | --- | --- | --- | --- | --- |
| `crates/ts_goport/src/frontend/scanner/comment_ranges.rs` | 5856 | 162 | false | 83 | `other_unsupported_rust_or_cascade` (77), `implicit_tail_expression` (3), `crate_path_keyword_collision` (2) |
| `crates/ts_goport/src/frontend/scanner/mod.rs` | 412 | 15 | false | 11 | `other_unsupported_rust_or_cascade` (6), `grouped_glob_use_tree` (5) |
| `crates/ts_goport/src/frontend/scanner/regexp.rs` | 76568 | 1807 | false | 675 | `other_unsupported_rust_or_cascade` (634), `ident_keyword_collision` (13), `as_numeric_cast` (9) |
| `crates/ts_goport/src/frontend/scanner/scanner_ls.rs` | 1480 | 36 | false | 11 | `other_unsupported_rust_or_cascade` (7), `crate_path_keyword_collision` (2), `anonymous_lifetime` (1) |
| `crates/ts_goport/src/frontend/scanner/scanner_p1.rs` | 88139 | 1979 | false | 740 | `other_unsupported_rust_or_cascade` (688), `implicit_tail_expression` (29), `ident_keyword_collision` (11) |
| `crates/ts_goport/src/frontend/scanner/scanner_p2.rs` | 76188 | 1764 | false | 799 | `other_unsupported_rust_or_cascade` (765), `as_numeric_cast` (15), `implicit_tail_expression` (7) |
| `crates/ts_goport/src/frontend/scanner/unicode_properties.rs` | 10697 | 578 | false | 9 | `other_unsupported_rust_or_cascade` (7), `crate_path_keyword_collision` (1), `expr_bodied_match_arm` (1) |
| `crates/ts_goport/src/scanner_util.rs` | 156643 | 4677 | false | 844 | `other_unsupported_rust_or_cascade` (754), `implicit_tail_expression` (29), `as_numeric_cast` (19) |
| `crates/ts_goport/src/scanner_util/js_case_tables.rs` | 16110 | 444 | false | 8 | `other_unsupported_rust_or_cascade` (4), `pub_restricted_visibility` (4) |
| `crates/ts_goport/src/scanner_util/scanner_test.rs` | 4766 | 124 | false | 26 | `other_unsupported_rust_or_cascade` (23), `crate_path_keyword_collision` (1), `grouped_glob_use_tree` (1) |

### Promoted Conformance Fixtures (`U12..U22` -> `P12..P22`)

All 11 primary upstream blockers originally locked as fail-closed `U12..U22` fixtures in M2 have been promoted across Wave 1 (`P12..P17`) and Wave 2 (`P18..P22`) into runnable positive differential fixtures in `crates/vr-conformance/fixtures/P12_*..P22_*` under category `C13_real_world_ts_rust_fail_closed` (auto-discovered with zero changes to `crates/vr-conformance/src/`):

| Original M2 Blocker | Promoted Positive Fixture | Directory | Blocker Class | Wave |
| --- | --- | --- | --- | --- |
| `U12` | `P12` | `P12_crate_super_self_path_roots` | `crate_path_keyword_collision` | Wave 1 |
| `U13` | `P13` | `P13_grouped_and_glob_use_trees` | `grouped_glob_use_tree` | Wave 1 |
| `U14` | `P14` | `P14_escaped_keyword_identifiers` | `ident_end_keyword_collision` | Wave 1 |
| `U15` | `P18` | `P18_static_table_items` | `static_table_item` | Wave 2 |
| `U16` | `P19` | `P19_const_items` | `const_table_item` | Wave 2 |
| `U17` | `P15` | `P15_byte_char_and_string_literals` | `byte_literal` | Wave 1 |
| `U18` | `P16` | `P16_as_cast_precedence_and_types` | `as_numeric_cast` | Wave 1 |
| `U19` | `P20` | `P20_anonymous_lifetime` | `anonymous_lifetime` | Wave 2 |
| `U20` | `P21` | `P21_implicit_tail_expressions` | `implicit_tail_expression` | Wave 2 |
| `U21` | `P22` | `P22_expression_bodied_match_arms` | `expr_bodied_match_arm` | Wave 2 |
| `U22` | `P17` | `P17_restricted_visibility` | `pub_super_visibility` | Wave 1 |

### Wave 1 Empirical Upstream Delta

Following Wave 1 language extensions (qualified `crate::`/`super::`/`self::` path roots, grouped/glob `Use` trees, lossless backtick-escaped keyword identifiers and `r#` raw identifiers, byte literals `b'...'`/`b"..."`, `As` cast expressions, and `Public(Super)`/`Public(In ...)` visibility), fixtures `U12`, `U13`, `U14`, `U17`, `U18`, and `U22` were promoted to runnable positive differential fixtures `P12..P17` while `U15`, `U16`, `U19`, `U20`, and `U21` remain strictly fail-closed for Wave 2. Note that [`docs/pilots/ts-rust-scanner-pilot-receipt.json`](ts-rust-scanner-pilot-receipt.json) is the preserved M2 baseline receipt (`total_raw_vr3001 = 3206` at commit `1a36620`) against which the Wave 1 delta (`3206 -> 2783`, `-423` / `-13.2%`) is measured:

| Metric (10 Unmodified Upstream Files, 11586 Lines) | Baseline (M2) | Wave 1 | Delta |
| --- | --- | --- | --- |
| Files converted (fail-closed, 0 lossy) | `0/10` | `0/10` | `0` |
| Total raw `VR3001` diagnostics | `3206` | `2783` | `-423` (`-13.2%`) |
| `crate_path_keyword_collision` | `>0` | `0` | Resolved (`P12`) |
| `grouped_glob_use_tree` | `>0` | `0` | Resolved (`P13`) |
| `ident_keyword_collision` | `>0` | `0` | Resolved (`P14`) |
| `byte_literal` | `>0` | `0` | Resolved (`P15`) |
| `as_numeric_cast` | `>0` | `0` | Resolved (`P16`) |
| `pub_restricted_visibility` | `>0` | `0` | Resolved (`P17`) |

### Wave 2 Empirical Upstream Delta & Unmodified Upstream Conversion Proof

Following Wave 2 language extensions (`Static` and `Const` items, fixed-size arrays `[T; N]` and `[e; N]`/`[e1, ...]`, anonymous `Lifetime _` in borrow and generic type-arg positions, Rust implicit tail-expression normalization, and expression-bodied `Match Case pat => expr` arms), fixtures `U15`, `U16`, `U19`, `U20`, and `U21` were promoted to runnable positive differential fixtures `P18..P22` while `U01..U11` remain strictly fail-closed:

| Metric (10 Unmodified Upstream Files, 11586 Lines) | Baseline (M2) | Wave 1 | Wave 2 | Delta vs M2 |
| --- | --- | --- | --- | --- |
| Files converted (fail-closed, 0 lossy) | `0/10` | `0/10` | **`2/10`** | **`+2` files** |
| Total raw `VR3001` diagnostics | `3206` | `2783` | **`2554`** | **`-652` (`-20.3%`)** |
| `anonymous_lifetime` | `2` | `2` | **`0`** | Resolved (`P20`) |
| `expr_bodied_match_arm` | `9` | `10` | **`0`** | Resolved (`P22`) |
| `implicit_tail_expression` | `78` | `123` | **`25`** | Function/sub/closure tails resolved (`P21`); nested/value-position tails remain fail-closed |

#### Converted Unmodified Upstream Files (Zero Hand Edits)

Both converted upstream files were round-tripped end-to-end via `vr from-rs <file>` -> `.vr` -> `vr emit-rs` -> `.rs` with zero hand edits (`R2` `.vr` byte-exact and `R3` emitted `.rs` byte-identical):

| Upstream File | Orig `.rs` Bytes / SHA-256 | Generated `.vr` Bytes / SHA-256 | Emitted `.rs` Bytes / SHA-256 | R2 / R3 |
| --- | --- | --- | --- | --- |
| `crates/ts_goport/src/frontend/scanner/scanner_ls.rs` | `1480` / `9e8911dca2c2b4228c27fca2f932a48121a48bd3b4bdd936278615f6c52c33ce` | `1220` / `ad75bfab0e328cf4799268ca0d88759c60c022354b27f17cde8d76ede896b336` | `1156` / `827ef4e68a0dab1105c430cef934e75a13bd19698145c566132f36e0fa3baf1d` | `true` / `true` |
| `crates/ts_goport/src/scanner_util/js_case_tables.rs` | `16110` / `7913e856ef2d50781fb2c72d89c0fc72d1cbada948a4f9a7fe2984afdb12d515` | `16153` / `6afa5062553c518fa92197ed09923dc287b4d7e27051b2823c4de79f2526f1d2` | `14431` / `4d15dfd5746d1c3fbeb5cba02139b9ef66ba48ee08dc0c69b2fed7cf928fd390` | `true` / `true` |

#### Isolated Upstream Test Proof (Baseline vs Converted)

Two clean read-only exports of `<upstream-checkout>` at pinned commit `91f3d021c4f1f102cebee704ac285e85ae0c8ff5` were tested with isolated `CARGO_TARGET_DIR` (replacing ONLY `scanner_ls.rs` and `js_case_tables.rs` in the converted tree with `.vr`-emitted `.rs`):

| Upstream Suite | Baseline (`91f3d021`) | Converted (`scanner_ls.rs` + `js_case_tables.rs` via `.vr`) | Parity |
| --- | --- | --- | --- |
| `cargo test -p ts_goport --no-default-features --test go_baselines units_emit::scanner_parser` | `17 passed; 0 failed; 1776 filtered out` (exit `0`) | `17 passed; 0 failed; 1776 filtered out` (exit `0`) | **Exact 17/17 PASS** |
| `cargo test -p ts_goport --no-default-features --lib` | `118 passed; 5 failed` (pre-existing flaky failures in unrelated `format::*` tests) | `119 passed; 4 failed` (pre-existing flaky failures in unrelated `format::*` tests; 0 scanner/case-table failures) | **0 scanner/case-table regressions** |

See the `wave2_upstream_conversion_proof` object in [`docs/pilots/ts-rust-scanner-pilot-receipt.json`](ts-rust-scanner-pilot-receipt.json) for machine-readable hashes and audit totals.

### Wave 3 Empirical Upstream Delta & 5/10 Unmodified Upstream Conversion Proof

Following Wave 3 language extensions (external `Module` declarations, closure parameter patterns including `Borrow [Mutable]`, value-position tail `match`/`if` normalization into explicit `Return` statements, and argument/return-position `Impl Trait` types), 4 new runnable positive differential fixtures (`P23..P26`) were added under category `C13_real_world_ts_rust_fail_closed` (45 total conformance fixtures: 26 positive, 8 negative compile, 11 fail-closed unlower `U01..U11`):

| Metric (10 Unmodified Upstream Files, 11586 Lines) | Baseline (M2) | Wave 1 | Wave 2 | Wave 3 | Delta vs M2 |
| --- | --- | --- | --- | --- | --- |
| Files converted (fail-closed, 0 lossy) | `0/10` | `0/10` | `2/10` | **`5/10`** | **`+5` files** |
| Total raw `VR3001` diagnostics | `3206` | `2783` | `2554` | **`2431`** | **`-775` (`-24.2%`)** |
| `implicit_tail_expression` | `78` | `123` | `25` | **`14`** | Tail `match`/`if` resolved (`P25`) |

#### Converted Unmodified Upstream Files (Wave 3: 5/10, Zero Hand Edits)

All 5 converted upstream files were round-tripped end-to-end via `vr from-rs <file>` -> `.vr` -> `vr emit-rs` -> `.rs` with zero hand edits (`R2` `.vr` byte-exact and `R3` emitted `.rs` byte-identical):

| Upstream File | Orig `.rs` Bytes / SHA-256 | Generated `.vr` Bytes / SHA-256 | Emitted `.rs` Bytes / SHA-256 | R2 / R3 |
| --- | --- | --- | --- | --- |
| `crates/ts_goport/src/frontend/scanner/mod.rs` | `412` / `ee68183988d2988057ef7459d7340c7aee51a91009cdddfa6f61ef97602eceff` | `406` / `e121e9f87f82638801fc70ced66c2041cdcc152cd6e2bbd3d2eceabe6942ec4e` | `366` / `3d11e374a16f50bd6445f7a01c3d36ff2c03cd4878303131ca13a62d2bb8f5ec` | `true` / `true` |
| `crates/ts_goport/src/frontend/scanner/scanner_ls.rs` | `1480` / `9e8911dca2c2b4228c27fca2f932a48121a48bd3b4bdd936278615f6c52c33ce` | `1220` / `ad75bfab0e328cf4799268ca0d88759c60c022354b27f17cde8d76ede896b336` | `1156` / `827ef4e68a0dab1105c430cef934e75a13bd19698145c566132f36e0fa3baf1d` | `true` / `true` |
| `crates/ts_goport/src/frontend/scanner/unicode_properties.rs` | `10697` / `5b4222ed949103f41db144740676c25e451b7a7f489512a5eb679365380cce80` | `9686` / `a3954811ff46ebd88277dce642414a10be4aacf157d20e2378d3b3e75a72b9ef` | `7422` / `dae7d8d5c141d40e0a4c88e32fed871b870f9b803a4f87316cd16fa728078370` | `true` / `true` |
| `crates/ts_goport/src/scanner_util/js_case_tables.rs` | `16110` / `7913e856ef2d50781fb2c72d89c0fc72d1cbada948a4f9a7fe2984afdb12d515` | `16153` / `6afa5062553c518fa92197ed09923dc287b4d7e27051b2823c4de79f2526f1d2` | `14431` / `4d15dfd5746d1c3fbeb5cba02139b9ef66ba48ee08dc0c69b2fed7cf928fd390` | `true` / `true` |
| `crates/ts_goport/src/scanner_util/scanner_test.rs` | `4766` / `d22c430914db05b1ad02b36881a701b60a94933d304095678135084ed00e2b0f` | `4158` / `394e89d1009f64d920df9364380bbbd6b53d739dd77e2a20f702dca3df2e10fc` | `3831` / `1c6bc7e72b787ecc405ce431e3d1f224593b6d3ef37bff7ccbc987602d6a6bc9` | `true` / `true` |

#### Isolated Upstream Test Proof (Wave 3: 5 Converted Files)

In a clean read-only export of `<upstream-checkout>` at pinned commit `91f3d021c4f1f102cebee704ac285e85ae0c8ff5`, all 5 converted upstream files were replaced with `.vr`-emitted `.rs` (zero hand edits) and tested:

| Upstream Suite | Converted (5 files via `.vr`) | Parity |
| --- | --- | --- |
| `cargo test -p ts_goport --no-default-features --test go_baselines units_emit::scanner_parser` | `17 passed; 0 failed; 1776 filtered out` (exit `0`) | **Exact 17/17 PASS** |
| `cargo test -p goport_core --no-default-features --lib scanner_test` | `3 passed; 0 failed; 579 filtered out` (exit `0`) | **Exact 3/3 PASS** |

See the `wave3_upstream_conversion_proof` object in [`docs/pilots/ts-rust-scanner-pilot-receipt.json`](ts-rust-scanner-pilot-receipt.json) for machine-readable hashes and audit totals.

### Wave 4 Empirical Upstream Delta & 10/10 Unmodified Upstream Conversion Proof

Following Wave 4 language extensions (PR 4a: lexer keyword-before-`!` fix, bitwise ops/compound assigns, labeled loops/blocks with `Break`/`Continue`, `If Let`/Rust Edition 2024 let-chains/`Dim..Else`, or/range/double-ref patterns, generalized parameter patterns, value-position `If`, block-bodied closures with `Yield`; PR 4b: value-position `Match` and `Block` expressions, uninitialized `Dim`, expression turbofish, struct functional update `..expr`, brace-macro statements; PR 4c: top-level `Type` aliases, `Const Function`/`Const Sub`, const arithmetic/shift array lengths, `Dyn` trait objects, never type `!`, Rust inline generic bounds normalized to `Where`, function-local `Use`/`Const`/`Static`, inline `Module name Block ... End Module`, associated-type bindings `Of Item = T`, and tuple rest patterns `..`), 11 new runnable positive differential fixtures (`P27..P37`) were added (56 total conformance fixtures: 37 positive `P01..P37`, 8 negative compile `N01..N08`, 11 fail-closed unlower `U01..U11`):

| Metric (10 Unmodified Upstream Files, 11586 Lines) | Baseline (M2) | Wave 1 | Wave 2 | Wave 3 | Wave 4 | Delta vs M2 |
| --- | --- | --- | --- | --- | --- | --- |
| Files converted (fail-closed, 0 lossy) | `0/10` | `0/10` | `2/10` | `5/10` | **`10/10`** | **`+10` files (100%)** |
| Total raw `VR3001` diagnostics | `3206` | `2783` | `2554` | `2431` | **`0`** | **`-3206` (`-100.0%`)** |

#### Converted Unmodified Upstream Files (Wave 4: 10/10, Zero Hand Edits)

All 10 unmodified upstream files were round-tripped end-to-end via `vr from-rs <file>` -> `.vr` -> `vr fmt --check` (`R2`) -> `vr emit-rs` -> `.rs` (`R3`) with zero hand edits:

| Upstream File | Orig `.rs` Bytes / SHA-256 | Generated `.vr` Bytes / SHA-256 | Emitted `.rs` Bytes / SHA-256 | R2 / R3 |
| --- | --- | --- | --- | --- |
| `crates/ts_goport/src/frontend/scanner/comment_ranges.rs` | `5856` / `f772a1a0131795cc9ea4c1709978c2f3b05d5f4d3f37c06d08a4c0a218893dcb` | `4901` / `b02776f567caf2d96f3f590e42c3bdac54ad6b34435e194663e3eb8a4df2aa31` | `4654` / `ad095973e8607054fa3dd49dbb964ae7be62592c54e5f61d324f5a62583a1c12` | `true` / `true` |
| `crates/ts_goport/src/frontend/scanner/mod.rs` | `412` / `ee68183988d2988057ef7459d7340c7aee51a91009cdddfa6f61ef97602eceff` | `406` / `e121e9f87f82638801fc70ced66c2041cdcc152cd6e2bbd3d2eceabe6942ec4e` | `366` / `3d11e374a16f50bd6445f7a01c3d36ff2c03cd4878303131ca13a62d2bb8f5ec` | `true` / `true` |
| `crates/ts_goport/src/frontend/scanner/regexp.rs` | `76568` / `fb7d83e1a10c7d9dcbeef45bf46bd3e29859e0914667ab42abc8f57bd562f794` | `56392` / `5bc71dcc964c87dd2df56e80e199b6926cd4f3ead6295c3d683a4b959a900065` | `55301` / `4f4f009a75cb6ad24fc9e3033c6fb6edcafcd40171a366ce396b11053038ee36` | `true` / `true` |
| `crates/ts_goport/src/frontend/scanner/scanner_ls.rs` | `1480` / `9e8911dca2c2b4228c27fca2f932a48121a48bd3b4bdd936278615f6c52c33ce` | `1220` / `ad75bfab0e328cf4799268ca0d88759c60c022354b27f17cde8d76ede896b336` | `1156` / `827ef4e68a0dab1105c430cef934e75a13bd19698145c566132f36e0fa3baf1d` | `true` / `true` |
| `crates/ts_goport/src/frontend/scanner/scanner_p1.rs` | `88139` / `7a26d2792dc601f7a4652381074342b120f538548dd7259626c3906dbc601b0e` | `76035` / `1e67260627c5bcce46177e4363119e9949fe20e2ad4e01c97647ce7f42e19861` | `72412` / `fca0c3dc3ebef34dd068be6ab879d2684b38cea00bddffeac8181e9a9b211d74` | `true` / `true` |
| `crates/ts_goport/src/frontend/scanner/scanner_p2.rs` | `76188` / `da1faa266d7668b8c15425afdbb295061751cb0ea5755dffcc86a0b9b4f8b216` | `62130` / `eb314f633d2722542a7f2091886ed2743d3253917d7360207407cdc2a015e2dd` | `59331` / `5b5baba71d92a7f9baa3015459b23d821720aad1f82d37071bf83ade5fe4611f` | `true` / `true` |
| `crates/ts_goport/src/frontend/scanner/unicode_properties.rs` | `10697` / `5b4222ed949103f41db144740676c25e451b7a7f489512a5eb679365380cce80` | `9686` / `a3954811ff46ebd88277dce642414a10be4aacf157d20e2378d3b3e75a72b9ef` | `7422` / `dae7d8d5c141d40e0a4c88e32fed871b870f9b803a4f87316cd16fa728078370` | `true` / `true` |
| `crates/ts_goport/src/scanner_util.rs` | `156643` / `2c35a008d99f3ae0e047177d783dd90ac8d3174321bf49eaa3b465d15d4813d9` | `137700` / `3ed0d933d91012ec3ac869959ec37b797862294e086d19b888c00ef346e30631` | `122896` / `501cbd4f621a47fe5c79657b4b02f8e9ab1462cd32bfe024d164e25c2f3cf522` | `true` / `true` |
| `crates/ts_goport/src/scanner_util/js_case_tables.rs` | `16110` / `7913e856ef2d50781fb2c72d89c0fc72d1cbada948a4f9a7fe2984afdb12d515` | `16153` / `6afa5062553c518fa92197ed09923dc287b4d7e27051b2823c4de79f2526f1d2` | `14431` / `4d15dfd5746d1c3fbeb5cba02139b9ef66ba48ee08dc0c69b2fed7cf928fd390` | `true` / `true` |
| `crates/ts_goport/src/scanner_util/scanner_test.rs` | `4766` / `d22c430914db05b1ad02b36881a701b60a94933d304095678135084ed00e2b0f` | `4158` / `394e89d1009f64d920df9364380bbbd6b53d739dd77e2a20f702dca3df2e10fc` | `3831` / `1c6bc7e72b787ecc405ce431e3d1f224593b6d3ef37bff7ccbc987602d6a6bc9` | `true` / `true` |

#### Isolated Upstream Behavioral Proof (Wave 4: All 10/10 Files Replaced via `.vr`)

In an isolated copy of `<upstream-checkout>` at pinned commit `91f3d021c4f1f102cebee704ac285e85ae0c8ff5`, ALL 10 upstream scanner/utility files were replaced with `.vr`-emitted `.rs` (zero hand edits) and tested:

| Upstream Suite | Converted (All 10/10 files via `.vr`) | Parity |
| --- | --- | --- |
| `cargo test -p ts_goport --no-default-features --test go_baselines units_emit::scanner_parser` | `17 passed; 0 failed; 1776 filtered out` (exit `0`) | **Exact 17/17 PASS** |
| `cargo test -p goport_core --no-default-features --lib scanner_test` | `3 passed; 0 failed; 579 filtered out` (exit `0`) | **Exact 3/3 PASS** |

See the `wave4_upstream_conversion_proof` object in [`docs/pilots/ts-rust-scanner-pilot-receipt.json`](ts-rust-scanner-pilot-receipt.json) for machine-readable SHA-256 hashes and audit totals.

## 3. Authoritative Visual Rust (`.vr`) Scanner Modules & Differential Benchmark

- **Toolchain:** `rustc 1.100.1 (20ddd0171 2026-11-25)`
- **Isolated Compile Command:** `rustc -C opt-level=3 --edition 2021 --crate-type bin -o <out> <src>`
- **Authoritative Module Invariants (9 `.vr` files, 0 opaque attrs/macros):** `all_deterministic=true`, `all_r2_idempotent=true`, `all_r3_stable=true`
- **Total Source Bytes:** authoritative `.vr` = 35281 B, lowered `.rs` = 29099 B, native reference `.rs` = 28763 B

### Per-Module Authoritative `.vr` Verification

| Module | `.vr` Bytes | Lowered `.rs` Bytes | Reference `.rs` Bytes | Det. | R2 | R3 |
| --- | --- | --- | --- | --- | --- | --- |
| `char_codes` | 2097 | 1618 | 1581 | true | true | true |
| `comment_ranges` | 4345 | 3590 | 3411 | true | true | true |
| `regexp` | 2628 | 2192 | 1449 | true | true | true |
| `scanner_ls` | 1989 | 1710 | 1372 | true | true | true |
| `scanner_p1` | 14699 | 11651 | 13125 | true | true | true |
| `scanner_p2` | 3585 | 2819 | 3329 | true | true | true |
| `scanner_util` | 1215 | 1069 | 925 | true | true | true |
| `token_kinds` | 3591 | 3594 | 2869 | true | true | true |
| `unicode_properties` | 1132 | 856 | 702 | true | true | true |

### Isolated Compile Time & Binary Size (`-C opt-level=3`)

| Binary Variant | Cold Compile (ms) | Warmed Median (ms) | Warmed Min..Max (ms) | Binary Size (bytes) |
| --- | --- | --- | --- | --- |
| Native Reference (`reference/*.rs`) | 200 | 194 | 190..202 | 4528320 |
| Authoritative `.vr` (`src/*.vr` -> lowered `.rs`) | 186 | 193 | 189..215 | 4529264 |

### Differential Correctness (Authoritative `.vr` vs Native Reference `.rs`)

- **Result:** 23/23 cases byte-identical (`all_correctness_passed=true`)

| Case | Kind | Variant | Bytes | Tokens | Comments | Faults | Checksum | Byte-Identical |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `comments` | `snippet` | `std` | 85 | 11 | 4 | 0 | `42556d570bbe2593` | true |
| `unicode_idents` | `snippet` | `std` | 41 | 11 | 0 | 0 | `ede5266b884393ef` | true |
| `escaped_strings` | `snippet` | `std` | 64 | 11 | 0 | 0 | `fe9df2e25a62a011` | true |
| `template_literals` | `snippet` | `std` | 55 | 6 | 0 | 0 | `dd98ef255c0a4589` | true |
| `regex_vs_division` | `snippet` | `std` | 79 | 18 | 0 | 0 | `be6c99d3b8303601` | true |
| `jsx_basics` | `snippet` | `jsx` | 78 | 27 | 0 | 0 | `488c130dda402b88` | true |
| `malformed_tokens` | `snippet` | `std` | 63 | 11 | 1 | 4 | `fccc58f734db08aa` | true |
| `eof_handling` | `snippet` | `std` | 40 | 1 | 1 | 0 | `f6a51369473e092e` | true |
| `js_1KiB` | `corpus` | `std` | 1024 | 257 | 7 | 0 | `0a3ddc55293583cb` | true |
| `js_100KiB` | `corpus` | `std` | 102400 | 25757 | 629 | 0 | `15780132a3955aaf` | true |
| `js_1MiB` | `corpus` | `std` | 1048576 | 263753 | 6433 | 0 | `1b9e0b08e2361c17` | true |
| `ts_1KiB` | `corpus` | `std` | 1024 | 277 | 6 | 0 | `9758ea3c69b7d8a9` | true |
| `ts_100KiB` | `corpus` | `std` | 102400 | 28502 | 528 | 0 | `89697fc71253ae0f` | true |
| `ts_1MiB` | `corpus` | `std` | 1048576 | 291871 | 5406 | 1 | `1cfda06b51ae64f9` | true |
| `jsx_1KiB` | `corpus` | `jsx` | 1024 | 339 | 0 | 0 | `88c7b6dadb191d44` | true |
| `jsx_100KiB` | `corpus` | `jsx` | 102400 | 34126 | 0 | 0 | `a7bd969c26de70c3` | true |
| `jsx_1MiB` | `corpus` | `jsx` | 1048576 | 349527 | 0 | 0 | `6b886bfc1f351ff6` | true |
| `unicode_1KiB` | `corpus` | `std` | 1024 | 135 | 14 | 1 | `43bc7814e7b2d52c` | true |
| `unicode_100KiB` | `corpus` | `std` | 102400 | 13473 | 1348 | 0 | `7f6d3a48294eef0e` | true |
| `unicode_1MiB` | `corpus` | `std` | 1048576 | 137971 | 13798 | 0 | `3d4737df094131c2` | true |
| `pathological_1KiB` | `corpus` | `std` | 1024 | 215 | 8 | 8 | `ee876756f61e5452` | true |
| `pathological_100KiB` | `corpus` | `std` | 102400 | 21939 | 732 | 731 | `b56383c375653bdd` | true |
| `pathological_1MiB` | `corpus` | `std` | 1048576 | 224696 | 7490 | 7490 | `0361b229ea7c82c4` | true |

### Statistical Performance Benchmark (ABBA Interleaved, `-C opt-level=3`)

Cold runs: 5 fresh process invocations per binary (`warmup=0, iters=1`). Warmed runs: 15 timed iterations per binary in strict ABBA order (`warmup=5`).

#### Warmed Runs (15 Timed Iterations)

| Case | Bytes | Tokens | RS Median (ns) | VR Median (ns) | VR/RS | RS p95 (ns) | VR p95 (ns) | VR MiB/s | VR ns/tok | VR RSS (KiB) |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `js_1KiB` | 1024 | 257 | 1052 | 982 | 0.933x | 2885 | 2885 | 994.46 | 3.82 | 2460 |
| `js_100KiB` | 102400 | 25757 | 97945 | 95580 | 0.976x | 126388 | 112612 | 1021.72 | 3.71 | 3084 |
| `js_1MiB` | 1048576 | 263753 | 1033537 | 1008570 | 0.976x | 1894138 | 1052363 | 991.50 | 3.82 | 7580 |
| `ts_1KiB` | 1024 | 277 | 1753 | 1042 | 0.594x | 3927 | 1984 | 937.20 | 3.76 | 2460 |
| `ts_100KiB` | 102400 | 28502 | 104577 | 101512 | 0.971x | 121619 | 208872 | 962.02 | 3.56 | 3084 |
| `ts_1MiB` | 1048576 | 291871 | 1092909 | 1078892 | 0.987x | 1154385 | 1229576 | 926.88 | 3.70 | 7592 |
| `jsx_1KiB` | 1024 | 339 | 1273 | 1212 | 0.952x | 2446 | 2374 | 805.74 | 3.58 | 2456 |
| `jsx_100KiB` | 102400 | 34126 | 126440 | 126919 | 1.004x | 143380 | 141386 | 769.44 | 3.72 | 3084 |
| `jsx_1MiB` | 1048576 | 349527 | 1343972 | 1245907 | 0.927x | 1403303 | 1305580 | 802.63 | 3.56 | 7576 |
| `unicode_1KiB` | 1024 | 135 | 1273 | 2014 | 1.582x | 2204 | 3246 | 484.89 | 14.92 | 2468 |
| `unicode_100KiB` | 102400 | 13473 | 123442 | 121379 | 0.983x | 146266 | 222379 | 804.56 | 9.01 | 2996 |
| `unicode_1MiB` | 1048576 | 137971 | 1290131 | 1277637 | 0.990x | 1318985 | 1319086 | 782.69 | 9.26 | 6716 |
| `pathological_1KiB` | 1024 | 215 | 882 | 852 | 0.966x | 2334 | 2375 | 1146.20 | 3.96 | 2460 |
| `pathological_100KiB` | 102400 | 21939 | 83628 | 83777 | 1.002x | 94949 | 96823 | 1165.67 | 3.82 | 3080 |
| `pathological_1MiB` | 1048576 | 224696 | 882343 | 880048 | 0.997x | 973124 | 943618 | 1136.30 | 3.92 | 7580 |

#### Cold Runs (5 Fresh Process Invocations)

| Case | Bytes | RS Cold Median (ns) | VR Cold Median (ns) | VR/RS | RS Cold p95 (ns) | VR Cold p95 (ns) | VR RSS (KiB) |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `js_1KiB` | 1024 | 3366 | 3466 | 1.030x | 16451 | 3697 | 2460 |
| `js_100KiB` | 102400 | 98385 | 96091 | 0.977x | 111390 | 105910 | 3084 |
| `js_1MiB` | 1048576 | 1022064 | 1007338 | 0.986x | 1079514 | 1090165 | 7580 |
| `ts_1KiB` | 1024 | 2856 | 2775 | 0.972x | 2866 | 2996 | 2460 |
| `ts_100KiB` | 102400 | 104998 | 103686 | 0.988x | 130856 | 105839 | 3084 |
| `ts_1MiB` | 1048576 | 1089622 | 1100202 | 1.010x | 1191204 | 1219386 | 7580 |
| `jsx_1KiB` | 1024 | 2926 | 3076 | 1.051x | 6692 | 4760 | 2460 |
| `jsx_100KiB` | 102400 | 127140 | 152167 | 1.197x | 149292 | 240112 | 3084 |
| `jsx_1MiB` | 1048576 | 1340306 | 1251628 | 0.934x | 1388877 | 1885973 | 7580 |
| `unicode_1KiB` | 1024 | 2565 | 2515 | 0.981x | 2716 | 4308 | 2460 |
| `unicode_100KiB` | 102400 | 124344 | 122361 | 0.984x | 139453 | 183085 | 2996 |
| `unicode_1MiB` | 1048576 | 1293016 | 1295361 | 1.002x | 1520625 | 1299137 | 6716 |
| `pathological_1KiB` | 1024 | 2836 | 2835 | 1.000x | 4658 | 3146 | 2460 |
| `pathological_100KiB` | 102400 | 83386 | 84418 | 1.012x | 90870 | 121689 | 3084 |
| `pathological_1MiB` | 1048576 | 886972 | 872714 | 0.984x | 931875 | 882493 | 7580 |

## 4. Reproduction Commands & Non-Claims

```bash
# Build and run differential tests on the authoritative .vr scanner crate
cargo test -p ts-rust-scanner --all-features

# Run the 56-fixture adversarial conformance gate (including P12..P37)
cargo run -p vr-conformance -- run

# Run the isolated .vr vs reference benchmark
cargo run -p ts-rust-scanner-bench -- kernel

# Run full upstream audit + benchmark against a local checkout pinned to 91f3d021c4f1f102cebee704ac285e85ae0c8ff5
cargo run -p ts-rust-scanner-bench -- all --upstream <upstream-checkout> \
--receipt docs/pilots/ts-rust-scanner-pilot-receipt.json \
--markdown docs/pilots/ts-rust-scanner-pilot.md

# Verify Allium v3 specifications (visual-rust.allium + ts-rust-scanner.allium)
allium check specs && allium analyse specs
```

- **LLM / Agent Productivity:** Not evaluated in this pilot (zero LLM claims; see `crates/vr-bench` for the separate empirical LLM benchmark protocol).
- **Formal Verification:** Differential testing and Allium modeling provide regression and specification-consistency evidence, not a formal verification proof.
- **Contract Syntax:** `Requires`/`Ensures`/`Invariant` contract syntax is not implemented and is not claimed.
