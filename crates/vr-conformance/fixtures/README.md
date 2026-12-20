# Visual Rust Conformance Fixtures

This directory contains standalone, auto-discovered conformance fixtures executed by `vr-conformance`.
You can add new positive, negative compile-reject, or fail-closed unlower fixtures **without modifying a single line of Rust runner code**.

## Directory Layout

Each subdirectory under `crates/vr-conformance/fixtures/` is one self-contained fixture:

```text
crates/vr-conformance/fixtures/
  README.md
  P01_<slug>/
    source.vr         # Visual Rust source
    reference.rs      # Native Rust reference
    expected.json     # Declarative expectations
    prefix.rs         # Optional pure-ASCII Rust prefix wrapped around both sources at compile time
    suffix.rs         # Optional pure-ASCII Rust suffix wrapped around both sources at compile time
  N01_<slug>/
    source.vr         # Visual Rust source expected to fail rustc
    reference.rs      # Native Rust reference expected to fail rustc identically
    expected.json     # Declarative expectations
  U01_<slug>/
    reference.rs      # Unsupported native Rust source (MUST NOT contain source.vr)
    expected.json     # Declarative expectations
```

- Top-level regular files (such as this `README.md`) are ignored by auto-discovery.
- Fixtures are deterministically sorted by kind (`positive`, `negative_compile`, `negative_unlower`) and then natural fixture `id` (`P01..P17`, `N01..N08`, `U01..U11`, `U15`, `U16`, `U19..U21`, ...).
- `negative_unlower` fixtures MUST NOT include `source.vr`; the loader fails closed if one is present.
- Optional `prefix.rs` and `suffix.rs` fragments are allowed ONLY on `positive` fixtures (pure ASCII); the loader fails closed if present on `negative_compile` or `negative_unlower` fixtures. Determinism, R2, R3, reverse-unlower, and SHA-256 checks always operate on the raw `source.vr` and `reference.rs`.

## `expected.json` Schema

All `expected.json` files must be valid, pure-ASCII RFC 8259 JSON objects.

### Common Fields (All Kinds)

| Field | Type | Description |
| --- | --- | --- |
| `id` | `string` | Unique fixture identifier (e.g. `"P01"`, `"N01"`, `"U01"`). |
| `category` | `string` | Language-surface category key (e.g. `"C01_borrow_scope_aliasing"`). |
| `description` | `string` | Short human-readable summary of what the fixture tests. |
| `kind` | `string` | One of `"positive"`, `"negative_compile"`, or `"negative_unlower"`. |
| `expected_verdict` | `string` | Expected receipt verdict (`"compile_run_match"`, `"compile_reject_match"`, or `"fail_closed_unlower"`). |

### Kind: `"positive"`

Requires `source.vr`, `reference.rs`, and `expected.json`:

| Field | Type | Description |
| --- | --- | --- |
| `expected_exit_code` | `integer` | Expected process exit code for both native `.rs` and lowered `.vr` binaries (typically `0`, or `1` for `Result::Err` from `main`). |

Example:

```json
{
  "id": "P12",
  "category": "C01_borrow_scope_aliasing",
  "description": "Sequential mutable borrows with return",
  "kind": "positive",
  "expected_verdict": "compile_run_match",
  "expected_exit_code": 0
}
```

### Kind: `"negative_compile"`

Requires `source.vr`, `reference.rs`, and `expected.json`:

| Field | Type | Description |
| --- | --- | --- |
| `expected_code` | `string` | Expected `rustc` error code (e.g. `"E0502"`, `"E0308"`). |
| `allow_codeless_error` | `string \| null` | Optional error message substring accepted when newer `rustc` emits a specialized codeless error for this class (e.g. `"future cannot be sent between threads safely"`). |
| `codeless_error_tag` | `string \| null` | Optional synthetic tag recorded in `observed_codes` when `allow_codeless_error` matches (defaults to `"codeless_error"`). |
| `error_class` | `string` | Machine-readable diagnostic class label. |
| `expected_line` | `integer` | Expected 1-based line number in `source.vr` for the mapped primary span. |
| `expected_col` | `integer \| null` | Optional expected 1-based Unicode scalar column in `source.vr`. |
| `expected_anchor` | `string` | Expected token/slice anchor at the mapped `.vr` primary span. |
| `expect_macro_note` | `boolean` | If `true`, requires a macro/opaque origin note on the mapped diagnostic. |
| `expect_opaque_segment` | `boolean` | If `true`, requires the primary span to map through an opaque segment. |
| `expect_suggestion_suppressed` | `boolean` | If `true`, requires `suggestion_retained == false` on all mapped spans. |

Example:

```json
{
  "id": "N09",
  "category": "C01_borrow_scope_aliasing",
  "description": "E0382: use of moved value",
  "kind": "negative_compile",
  "expected_verdict": "compile_reject_match",
  "expected_code": "E0382",
  "allow_codeless_error": null,
  "error_class": "use_after_move",
  "expected_line": 4,
  "expected_col": 13,
  "expected_anchor": "s",
  "expect_macro_note": false,
  "expect_opaque_segment": false,
  "expect_suggestion_suppressed": false
}
```

### Kind: `"negative_unlower"`

Requires `reference.rs` and `expected.json` (and MUST NOT contain `source.vr`):

| Field | Type | Description |
| --- | --- | --- |
| `expected_code` | `string` | Expected unlowerer diagnostic code (`"VR3001"`). |
| `expected_token` | `string` | Exact slice of `reference.rs` expected at the primary diagnostic span. |
| `error_class` | `string` | Machine-readable unsupported-construct class label. |

Example:

```json
{
  "id": "U12",
  "category": "C11_unsupported_rust_fail_closed",
  "description": "Fail-closed VR3001 on union item",
  "kind": "negative_unlower",
  "expected_verdict": "fail_closed_unlower",
  "expected_code": "VR3001",
  "expected_token": "union",
  "error_class": "unsupported_union"
}
```

## How to Add a New Fixture

1. Create a new directory under `crates/vr-conformance/fixtures/` named `<ID>_<snake_case_slug>/`.
2. Add `reference.rs`, `expected.json`, and (for `positive` or `negative_compile`) `source.vr`.
3. Run the conformance suite (or test your directory in isolation using `--fixtures-dir`):

```bash
cargo run -p vr-conformance -- run
cargo run -p vr-conformance -- run --fixtures-dir path/to/custom/fixtures
```

No Rust runner code changes are required.

## Encoding Policy (Pure ASCII vs Category C08 UTF-8 Fixtures)

- **All Rust source files (`src/*.rs`), documentation, `expected.json` files, and all non-C08 fixture files MUST be 100% pure ASCII.**
- **Category `C08_utf8_multibyte_spans` (`P09`, `N07`)** intentionally stores real multibyte UTF-8 bytes directly in `source.vr` and `reference.rs` on disk so lexer, parser, formatter, round-trip, and Unicode-scalar column mapping are exercised on authentic UTF-8 files.
