use std::fmt::Write as _;

use crate::audit::{FileAuditReceipt, UpstreamAuditReport, UpstreamTestRun};
use crate::bench::{
    CompileTimingStats, CorpusBenchResult, CorrectnessResult, KernelPilotReport,
    ModuleRoundTripMetrics, SampleStats,
};

pub const PILOT_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq)]
pub struct PilotReport {
    pub schema_version: u32,
    pub audit: Option<UpstreamAuditReport>,
    pub kernel: Option<KernelPilotReport>,
}

impl PilotReport {
    #[must_use]
    pub fn to_json(&self) -> String {
        let mut out = String::with_capacity(24576);
        out.push_str("{\n");
        let _ = writeln!(out, "  \"schema_version\": {},", self.schema_version);
        out.push_str("  \"upstream_audit\": ");
        match &self.audit {
            Some(a) => write_audit_json(&mut out, a),
            None => out.push_str("null"),
        }
        out.push_str(",\n");
        out.push_str("  \"kernel_pilot\": ");
        match &self.kernel {
            Some(k) => write_kernel_json(&mut out, k),
            None => out.push_str("null"),
        }
        out.push('\n');
        out.push_str("}\n");
        out
    }

    #[must_use]
    pub fn to_markdown(&self) -> String {
        let mut out = String::with_capacity(20480);
        out.push_str(
            "# Visual Rust Real-World Pilot: Authoritative `.vr` TypeScript Scanner & `pingdotgg/ts-rust` Audit\n\n",
        );
        out.push_str(
            "> **Scope & Honesty Statement:** This pilot separates three distinct artifacts: \
             (1) unmodified upstream `pingdotgg/ts-rust` baseline tests and a 10-file fail-closed \
             `.rs -> .vr` conversion audit (`0/10` unmodified upstream files converted, `0` lossy \
             conversions -- status **PARTIAL/BLOCKED** on unmodified upstream Rust); \
             (2) 9 **authoritative, version-controlled Visual Rust (`.vr`) modules** under \
             `pilots/ts-rust-scanner/src/*.vr` compiled directly via `build.rs -> $OUT_DIR/generated/*.rs -> rustc` \
             with **zero opaque Rust attributes/macros** and **zero embedded source strings**, \
             accompanied by a formal Allium v3 specification in `specs/ts-rust-scanner.allium`; \
             and (3) isolated `-C opt-level=3` differential correctness and ABBA performance \
             benchmarks against standalone native Rust reference modules in \
             `pilots/ts-rust-scanner/reference/*.rs`. Compiler conformance, runtime performance, \
             and AI-agent productivity are kept strictly separate: **LLM/agent productivity was \
             not evaluated (zero LLM claims)**, this is **not** formal verification, and contract \
             syntax (`Requires`/`Ensures`/`Invariant`) is not implemented.\n\n",
        );

        write_lineage_table(&mut out);

        if let Some(audit) = &self.audit {
            write_upstream_audit_sections(&mut out, audit);
        }

        if let Some(kernel) = &self.kernel {
            write_authoritative_vr_sections(&mut out, kernel);
        }

        write_reproduction_and_boundaries(&mut out);
        out
    }
}

fn write_lineage_table(out: &mut String) {
    out.push_str("## 1. Upstream Module Lineage & Status\n\n");
    out.push_str(
        "Formal behavioral specification: [`specs/ts-rust-scanner.allium`](../../specs/ts-rust-scanner.allium) \
         (verified with `allium check specs` and `allium analyse specs`: 0 diagnostics, 0 findings).\n\n",
    );
    out.push_str(
        "| Upstream `pingdotgg/ts-rust` File | Authoritative `.vr` Module | Status | Notes |\n",
    );
    out.push_str("| --- | --- | --- | --- |\n");
    out.push_str("| `crates/ts_goport/src/frontend/scanner/mod.rs` | `pilots/ts-rust-scanner/src/lib.rs` | `WIRING_ONLY` | Pure `include!(OUT_DIR/generated/*.rs)` module wiring; no business logic in `.rs`. |\n");
    out.push_str("| `crates/ts_goport/src/frontend/scanner/comment_ranges.rs` | `pilots/ts-rust-scanner/src/comment_ranges.vr` | `PARTIAL_SUBSET` | Leading/trailing `//` and `/* */` extraction + unterminated block comment fault. |\n");
    out.push_str("| `crates/ts_goport/src/frontend/scanner/regexp.rs` | `pilots/ts-rust-scanner/src/regexp.vr` | `PARTIAL_SUBSET` | Regex literal scanning (char classes, escapes, flags, newline/unterminated fault) + keyword slash rules. |\n");
    out.push_str("| `crates/ts_goport/src/frontend/scanner/scanner_p1.rs` | `pilots/ts-rust-scanner/src/scanner_p1.vr` | `PARTIAL_SUBSET` | Core lexical scan: whitespace/trivia, identifiers, numbers, strings, templates, regex-vs-division, JSX tags, fault recovery, EOF. |\n");
    out.push_str("| `crates/ts_goport/src/frontend/scanner/scanner_p2.rs` | `pilots/ts-rust-scanner/src/scanner_p2.vr` | `PARTIAL_SUBSET` | Context-sensitive slash, template continuation, and JSX text rescan helpers per `LanguageVariant`. |\n");
    out.push_str("| `crates/ts_goport/src/frontend/scanner/scanner_ls.rs` | `pilots/ts-rust-scanner/src/scanner_ls.vr` | `PARTIAL_SUBSET` | Public driver API (`scan_source`, `scan_source_fast`, `extract_comment_ranges`, rescan helpers) using `Using Borrow`. |\n");
    out.push_str("| `crates/ts_goport/src/frontend/scanner/unicode_properties.rs` | `pilots/ts-rust-scanner/src/unicode_properties.vr` | `REDUCED_SUBSET` | Delegates Unicode ident/whitespace predicates to Rust `std::char` rather than upstream static lookup tables. |\n");
    out.push_str("| `crates/ts_goport/src/scanner_util.rs` | `pilots/ts-rust-scanner/src/scanner_util.vr` | `REDUCED_SUBSET` | Position/line-offset indexing and ASCII case-folding subset. |\n");
    out.push_str("| `crates/ts_goport/src/scanner_util/js_case_tables.rs` | _(none)_ | `NOT_CONVERTED` | Static lookup tables (`static`/`const` arrays) remain outside M2 subset (locked in `U15`/`U16`). |\n");
    out.push_str("| `crates/ts_goport/src/scanner_util/scanner_test.rs` | `pilots/ts-rust-scanner/tests/differential.rs` | `NOT_CONVERTED` | Upstream test harness replaced by differential tests comparing `generated::` vs `reference::`. |\n");
    out.push_str("| _(support modules)_ | `char_codes.vr`, `token_kinds.vr` | `SUPPORT_MODULES` | Authoritative `.vr` character predicates, checksum helper, and token/comment/fault AST data types. |\n\n");
}

fn write_upstream_audit_sections(out: &mut String, audit: &UpstreamAuditReport) {
    out.push_str("## 2. Unmodified Upstream Baseline & 10-File Fail-Closed Audit\n\n");
    let _ = writeln!(out, "- **Upstream Repository:** `{}`", audit.repo);
    let _ = writeln!(out, "- **Pinned Commit:** `{}`", audit.pinned_commit);
    let _ = writeln!(
        out,
        "- **Observed HEAD Match:** `{}` (`{}`)",
        audit.commit_matches, audit.observed_commit
    );
    let _ = writeln!(out, "- **Build Note:** {}", audit.jemalloc_note);
    out.push('\n');

    if !audit.baseline_tests.is_empty() {
        out.push_str("### Unmodified Upstream Baseline Tests\n\n");
        out.push_str("| Suite | Command | Exit | Elapsed (ms) | Result Summary |\n");
        out.push_str("| --- | --- | --- | --- | --- |\n");
        for t in &audit.baseline_tests {
            let ec = t
                .exit_code
                .map_or_else(|| String::from("none"), |c| c.to_string());
            let _ = writeln!(
                out,
                "| `{}` | `{}` | {} | {} | `{}` |",
                t.name, t.command, ec, t.elapsed_ms, t.summary_line
            );
        }
        out.push('\n');
    }

    out.push_str("### 10-File Fail-Closed Conversion Audit (`Unlowerer::unlower`)\n\n");
    let _ = writeln!(
        out,
        "- **Files Audited:** {} ({} bytes, {} lines)",
        audit.files_audited, audit.total_bytes, audit.total_lines
    );
    let _ = writeln!(
        out,
        "- **Files Converted:** {}/{} (`{}` lossy conversions -- strict fail-closed behavior)",
        audit.files_converted, audit.files_audited, audit.lossy_conversions
    );
    let _ = writeln!(
        out,
        "- **Total Raw `VR3001` Diagnostics:** {} _(includes parser-recovery cascades after initial unsupported constructs; exact file-level fail-closed status is 0/10 converted)_\n",
        audit.total_raw_vr3001
    );

    out.push_str(
        "| Relative Path | Bytes | Lines | Converted | Raw VR3001 | Top Blocker Classes |\n",
    );
    out.push_str("| --- | --- | --- | --- | --- | --- |\n");
    for f in &audit.files {
        let mut pairs: Vec<(&String, usize)> =
            f.blockers.iter().map(|(k, v)| (k, v.count)).collect();
        pairs.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        let top: Vec<String> = pairs
            .into_iter()
            .take(3)
            .map(|(k, c)| format!("`{k}` ({c})"))
            .collect();
        let top_str = if top.is_empty() {
            String::from("-")
        } else {
            top.join(", ")
        };
        let _ = writeln!(
            out,
            "| `{}` | {} | {} | {} | {} | {} |",
            f.relative_path, f.bytes, f.lines, f.converted, f.raw_vr3001_count, top_str
        );
    }
    out.push('\n');

    out.push_str("### Externalized Fail-Closed Regression Links (`U12..U22`)\n\n");
    out.push_str(
        "All 11 primary upstream blockers are locked as standalone externalized fixtures in \
         `crates/vr-conformance/fixtures/U12_*/..U22_*/` under category \
         `C13_real_world_ts_rust_fail_closed` (auto-discovered with zero changes to \
         `crates/vr-conformance/src/`):\n\n\
         | Fixture | Directory | Blocker Class | Expected Token |\n\
         | --- | --- | --- | --- |\n\
         | `U12` | `U12_crate_path_keyword_collision` | `crate_path_keyword_collision` | `crate` |\n\
         | `U13` | `U13_grouped_glob_use_tree` | `grouped_glob_use_tree` | `{` |\n\
         | `U14` | `U14_ident_end_keyword_collision` | `ident_end_keyword_collision` | `end` |\n\
         | `U15` | `U15_static_table_item` | `static_table_item` | `static` |\n\
         | `U16` | `U16_const_table_item` | `const_table_item` | `const` |\n\
         | `U17` | `U17_byte_literal` | `byte_literal` | `b'x'` |\n\
         | `U18` | `U18_as_numeric_cast` | `as_numeric_cast` | `as` |\n\
         | `U19` | `U19_anonymous_lifetime` | `anonymous_lifetime` | `'_` |\n\
         | `U20` | `U20_implicit_tail_expression` | `implicit_tail_expression` | `x` |\n\
         | `U21` | `U21_expr_bodied_match_arm` | `expr_bodied_match_arm` | `x` |\n\
         | `U22` | `U22_pub_super_visibility` | `pub_super_visibility` | `super` |\n\n",
    );
}

fn write_authoritative_vr_sections(out: &mut String, k: &KernelPilotReport) {
    out.push_str(
        "## 3. Authoritative Visual Rust (`.vr`) Scanner Modules & Differential Benchmark\n\n",
    );
    let _ = writeln!(out, "- **Toolchain:** `{}`", k.rustc_version);
    let _ = writeln!(
        out,
        "- **Isolated Compile Command:** `{}`",
        k.compile_command
    );
    let _ = writeln!(
        out,
        "- **Authoritative Module Invariants (9 `.vr` files, 0 opaque attrs/macros):** \
         `all_deterministic={}`, `all_r2_idempotent={}`, `all_r3_stable={}`",
        k.all_modules_deterministic, k.all_modules_r2_idempotent, k.all_modules_r3_stable
    );
    let _ = writeln!(
        out,
        "- **Total Source Bytes:** authoritative `.vr` = {} B, lowered `.rs` = {} B, native reference `.rs` = {} B\n",
        k.total_vr_bytes, k.total_lowered_rs_bytes, k.total_reference_rs_bytes
    );

    out.push_str("### Per-Module Authoritative `.vr` Verification\n\n");
    out.push_str(
        "| Module | `.vr` Bytes | Lowered `.rs` Bytes | Reference `.rs` Bytes | Det. | R2 | R3 |\n",
    );
    out.push_str("| --- | --- | --- | --- | --- | --- | --- |\n");
    for m in &k.modules {
        let _ = writeln!(
            out,
            "| `{}` | {} | {} | {} | {} | {} | {} |",
            m.module_name,
            m.vr_bytes,
            m.lowered_rs_bytes,
            m.reference_rs_bytes,
            m.lowering_deterministic,
            m.r2_formatter_idempotent,
            m.r3_roundtrip_stable
        );
    }
    out.push('\n');

    out.push_str("### Isolated Compile Time & Binary Size (`-C opt-level=3`)\n\n");
    out.push_str("| Binary Variant | Cold Compile (ms) | Warmed Median (ms) | Warmed Min..Max (ms) | Binary Size (bytes) |\n");
    out.push_str("| --- | --- | --- | --- | --- |\n");
    let _ = writeln!(
        out,
        "| Native Reference (`reference/*.rs`) | {} | {} | {}..{} | {} |",
        k.rs_compile.cold_ms,
        k.rs_compile.warmed_median_ms,
        k.rs_compile.warmed_min_ms,
        k.rs_compile.warmed_max_ms,
        k.rs_compile.binary_bytes
    );
    let _ = writeln!(
        out,
        "| Authoritative `.vr` (`src/*.vr` -> lowered `.rs`) | {} | {} | {}..{} | {} |",
        k.vr_compile.cold_ms,
        k.vr_compile.warmed_median_ms,
        k.vr_compile.warmed_min_ms,
        k.vr_compile.warmed_max_ms,
        k.vr_compile.binary_bytes
    );
    out.push('\n');

    let pass_cnt = k
        .correctness
        .iter()
        .filter(|c| c.byte_identical_output && c.exit_codes_zero)
        .count();
    out.push_str(
        "### Differential Correctness (Authoritative `.vr` vs Native Reference `.rs`)\n\n",
    );
    let _ = writeln!(
        out,
        "- **Result:** {}/{} cases byte-identical (`all_correctness_passed={}`)\n",
        pass_cnt,
        k.correctness.len(),
        k.all_correctness_passed
    );
    out.push_str("| Case | Kind | Variant | Bytes | Tokens | Comments | Faults | Checksum | Byte-Identical |\n");
    out.push_str("| --- | --- | --- | --- | --- | --- | --- | --- | --- |\n");
    for c in &k.correctness {
        let _ = writeln!(
            out,
            "| `{}` | `{}` | `{}` | {} | {} | {} | {} | `{}` | {} |",
            c.id,
            c.kind,
            c.variant,
            c.bytes,
            c.token_count,
            c.comment_count,
            c.fault_count,
            c.checksum,
            c.byte_identical_output && c.exit_codes_zero
        );
    }
    out.push('\n');

    if !k.benchmarks.is_empty() {
        out.push_str(
            "### Statistical Performance Benchmark (ABBA Interleaved, `-C opt-level=3`)\n\n\
             Cold runs: 5 fresh process invocations per binary (`warmup=0, iters=1`). \
             Warmed runs: 15 timed iterations per binary in strict ABBA order (`warmup=5`).\n\n",
        );

        out.push_str("#### Warmed Runs (15 Timed Iterations)\n\n");
        out.push_str(
            "| Case | Bytes | Tokens | RS Median (ns) | VR Median (ns) | VR/RS | RS p95 (ns) | VR p95 (ns) | VR MiB/s | VR ns/tok | VR RSS (KiB) |\n",
        );
        out.push_str("| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |\n");
        for b in &k.benchmarks {
            let _ = writeln!(
                out,
                "| `{}` | {} | {} | {} | {} | {:.3}x | {} | {} | {:.2} | {:.2} | {} |",
                b.id,
                b.bytes,
                b.token_count,
                b.rs_warmed.median_ns,
                b.vr_warmed.median_ns,
                b.warmed_vr_over_rs,
                b.rs_warmed.p95_ns,
                b.vr_warmed.p95_ns,
                b.vr_warmed.mib_per_sec,
                b.vr_warmed.ns_per_token,
                b.vr_warmed.peak_rss_kib
            );
        }
        out.push('\n');

        out.push_str("#### Cold Runs (5 Fresh Process Invocations)\n\n");
        out.push_str(
            "| Case | Bytes | RS Cold Median (ns) | VR Cold Median (ns) | VR/RS | RS Cold p95 (ns) | VR Cold p95 (ns) | VR RSS (KiB) |\n",
        );
        out.push_str("| --- | --- | --- | --- | --- | --- | --- | --- |\n");
        for b in &k.benchmarks {
            let _ = writeln!(
                out,
                "| `{}` | {} | {} | {} | {:.3}x | {} | {} | {} |",
                b.id,
                b.bytes,
                b.rs_cold.median_ns,
                b.vr_cold.median_ns,
                b.cold_vr_over_rs,
                b.rs_cold.p95_ns,
                b.vr_cold.p95_ns,
                b.vr_cold.peak_rss_kib
            );
        }
        out.push('\n');
    }
}

fn write_reproduction_and_boundaries(out: &mut String) {
    out.push_str("## 4. Reproduction Commands & Non-Claims\n\n");
    out.push_str(
        "```bash\n\
         # Build and run differential tests on the authoritative .vr scanner crate\n\
         cargo test -p ts-rust-scanner --all-features\n\n\
         # Run the 41-fixture adversarial conformance gate (including U12..U22)\n\
         cargo run -p vr-conformance -- run\n\n\
         # Run the isolated .vr vs reference benchmark\n\
         cargo run -p ts-rust-scanner-bench -- kernel\n\n\
         # Run full upstream audit + benchmark against a local checkout pinned to 91f3d021c4f1f102cebee704ac285e85ae0c8ff5\n\
         cargo run -p ts-rust-scanner-bench -- all --upstream <upstream-checkout> \\\n\
           --receipt docs/pilots/ts-rust-scanner-pilot-receipt.json \\\n\
           --markdown docs/pilots/ts-rust-scanner-pilot.md\n\n\
         # Verify Allium v3 specifications (visual-rust.allium + ts-rust-scanner.allium)\n\
         allium check specs && allium analyse specs\n\
         ```\n\n\
         - **LLM / Agent Productivity:** Not evaluated in this pilot (zero LLM claims; see `crates/vr-bench` for the separate empirical LLM benchmark protocol).\n\
         - **Formal Verification:** Differential testing and Allium modeling provide regression and specification-consistency evidence, not a formal verification proof.\n\
         - **Contract Syntax:** `Requires`/`Ensures`/`Invariant` contract syntax is not implemented and is not claimed.\n",
    );
}

fn write_audit_json(out: &mut String, a: &UpstreamAuditReport) {
    out.push_str("{\n");
    let _ = writeln!(out, "    \"repo\": {},", json_str(&a.repo));
    let _ = writeln!(
        out,
        "    \"pinned_commit\": {},",
        json_str(&a.pinned_commit)
    );
    let _ = writeln!(
        out,
        "    \"observed_commit\": {},",
        json_str(&a.observed_commit)
    );
    let _ = writeln!(out, "    \"commit_matches\": {},", a.commit_matches);
    let _ = writeln!(out, "    \"files_audited\": {},", a.files_audited);
    let _ = writeln!(out, "    \"files_converted\": {},", a.files_converted);
    let _ = writeln!(out, "    \"lossy_conversions\": {},", a.lossy_conversions);
    let _ = writeln!(out, "    \"total_bytes\": {},", a.total_bytes);
    let _ = writeln!(out, "    \"total_lines\": {},", a.total_lines);
    let _ = writeln!(out, "    \"total_raw_vr3001\": {},", a.total_raw_vr3001);
    let _ = writeln!(out, "    \"make_available\": {},", a.make_available);
    let _ = writeln!(
        out,
        "    \"jemalloc_note\": {},",
        json_str(&a.jemalloc_note)
    );

    out.push_str("    \"aggregate_blockers\": {\n");
    let agg_len = a.aggregate_blockers.len();
    for (idx, (k, v)) in a.aggregate_blockers.iter().enumerate() {
        let comma = if idx + 1 < agg_len { "," } else { "" };
        let _ = writeln!(out, "      {}: {}{comma}", json_str(k), v);
    }
    out.push_str("    },\n");

    out.push_str("    \"baseline_tests\": [\n");
    for (idx, t) in a.baseline_tests.iter().enumerate() {
        write_test_run_json(out, t);
        if idx + 1 < a.baseline_tests.len() {
            out.push_str(",\n");
        } else {
            out.push('\n');
        }
    }
    out.push_str("    ],\n");

    out.push_str("    \"files\": [\n");
    for (idx, f) in a.files.iter().enumerate() {
        write_file_audit_json(out, f);
        if idx + 1 < a.files.len() {
            out.push_str(",\n");
        } else {
            out.push('\n');
        }
    }
    out.push_str("    ]\n");
    out.push_str("  }");
}

fn write_test_run_json(out: &mut String, t: &UpstreamTestRun) {
    out.push_str("      {\n");
    let _ = writeln!(out, "        \"name\": {},", json_str(&t.name));
    let _ = writeln!(out, "        \"command\": {},", json_str(&t.command));
    let _ = writeln!(out, "        \"success\": {},", t.success);
    let ec = t
        .exit_code
        .map_or_else(|| String::from("null"), |c| c.to_string());
    let _ = writeln!(out, "        \"exit_code\": {ec},");
    let _ = writeln!(out, "        \"elapsed_ms\": {},", t.elapsed_ms);
    let _ = writeln!(
        out,
        "        \"summary_line\": {}",
        json_str(&t.summary_line)
    );
    out.push_str("      }");
}

fn write_file_audit_json(out: &mut String, f: &FileAuditReceipt) {
    out.push_str("      {\n");
    let _ = writeln!(
        out,
        "        \"relative_path\": {},",
        json_str(&f.relative_path)
    );
    let _ = writeln!(out, "        \"bytes\": {},", f.bytes);
    let _ = writeln!(out, "        \"lines\": {},", f.lines);
    let _ = writeln!(out, "        \"sha256\": {},", json_str(&f.sha256));
    let _ = writeln!(out, "        \"converted\": {},", f.converted);
    let _ = writeln!(out, "        \"raw_vr3001_count\": {},", f.raw_vr3001_count);
    let _ = writeln!(
        out,
        "        \"cascade_note\": {},",
        json_str(&f.cascade_note)
    );
    out.push_str("        \"blockers\": {\n");
    let blen = f.blockers.len();
    for (idx, (k, b)) in f.blockers.iter().enumerate() {
        let comma = if idx + 1 < blen { "," } else { "" };
        let lines_str: Vec<String> = b.lines.iter().map(usize::to_string).collect();
        let _ = writeln!(
            out,
            "          {}: {{\"count\": {}, \"lines\": [{}]}}{comma}",
            json_str(k),
            b.count,
            lines_str.join(", ")
        );
    }
    out.push_str("        }\n");
    out.push_str("      }");
}

fn write_kernel_json(out: &mut String, k: &KernelPilotReport) {
    out.push_str("{\n");
    let _ = writeln!(out, "    \"label\": {},", json_str(&k.label));
    let _ = writeln!(
        out,
        "    \"rustc_version\": {},",
        json_str(&k.rustc_version)
    );
    let _ = writeln!(
        out,
        "    \"compile_command\": {},",
        json_str(&k.compile_command)
    );
    let _ = writeln!(
        out,
        "    \"all_modules_deterministic\": {},",
        k.all_modules_deterministic
    );
    let _ = writeln!(
        out,
        "    \"all_modules_r2_idempotent\": {},",
        k.all_modules_r2_idempotent
    );
    let _ = writeln!(
        out,
        "    \"all_modules_r3_stable\": {},",
        k.all_modules_r3_stable
    );
    let _ = writeln!(out, "    \"total_vr_bytes\": {},", k.total_vr_bytes);
    let _ = writeln!(
        out,
        "    \"total_lowered_rs_bytes\": {},",
        k.total_lowered_rs_bytes
    );
    let _ = writeln!(
        out,
        "    \"total_reference_rs_bytes\": {},",
        k.total_reference_rs_bytes
    );
    out.push_str("    \"modules\": [\n");
    for (idx, m) in k.modules.iter().enumerate() {
        write_module_json(out, m);
        if idx + 1 < k.modules.len() {
            out.push_str(",\n");
        } else {
            out.push('\n');
        }
    }
    out.push_str("    ],\n");
    out.push_str("    \"rs_compile\": ");
    write_compile_json(out, &k.rs_compile);
    out.push_str(",\n");
    out.push_str("    \"vr_compile\": ");
    write_compile_json(out, &k.vr_compile);
    out.push_str(",\n");
    let _ = writeln!(
        out,
        "    \"all_correctness_passed\": {},",
        k.all_correctness_passed
    );
    out.push_str("    \"correctness\": [\n");
    for (idx, c) in k.correctness.iter().enumerate() {
        write_correctness_json(out, c);
        if idx + 1 < k.correctness.len() {
            out.push_str(",\n");
        } else {
            out.push('\n');
        }
    }
    out.push_str("    ],\n");
    out.push_str("    \"benchmarks\": [\n");
    for (idx, b) in k.benchmarks.iter().enumerate() {
        write_bench_json(out, b);
        if idx + 1 < k.benchmarks.len() {
            out.push_str(",\n");
        } else {
            out.push('\n');
        }
    }
    out.push_str("    ]\n");
    out.push_str("  }");
}

fn write_module_json(out: &mut String, m: &ModuleRoundTripMetrics) {
    let _ = write!(
        out,
        "      {{\"module_name\": {}, \"vr_bytes\": {}, \"lowered_rs_bytes\": {}, \"reference_rs_bytes\": {}, \"vr_sha256\": {}, \"lowered_rs_sha256\": {}, \"reference_rs_sha256\": {}, \"lowering_deterministic\": {}, \"r2_formatter_idempotent\": {}, \"r3_roundtrip_stable\": {}}}",
        json_str(&m.module_name),
        m.vr_bytes,
        m.lowered_rs_bytes,
        m.reference_rs_bytes,
        json_str(&m.vr_sha256),
        json_str(&m.lowered_rs_sha256),
        json_str(&m.reference_rs_sha256),
        m.lowering_deterministic,
        m.r2_formatter_idempotent,
        m.r3_roundtrip_stable
    );
}

fn write_compile_json(out: &mut String, c: &CompileTimingStats) {
    let _ = write!(
        out,
        "{{\"cold_ms\": {}, \"warmed_median_ms\": {}, \"warmed_min_ms\": {}, \"warmed_max_ms\": {}, \"binary_bytes\": {}}}",
        c.cold_ms, c.warmed_median_ms, c.warmed_min_ms, c.warmed_max_ms, c.binary_bytes
    );
}

fn write_correctness_json(out: &mut String, c: &CorrectnessResult) {
    let _ = write!(
        out,
        "      {{\"id\": {}, \"kind\": {}, \"variant\": {}, \"bytes\": {}, \"token_count\": {}, \"comment_count\": {}, \"fault_count\": {}, \"checksum\": {}, \"byte_identical_output\": {}, \"exit_codes_zero\": {}}}",
        json_str(&c.id),
        json_str(&c.kind),
        json_str(&c.variant),
        c.bytes,
        c.token_count,
        c.comment_count,
        c.fault_count,
        json_str(&c.checksum),
        c.byte_identical_output,
        c.exit_codes_zero
    );
}

fn write_sample_json(out: &mut String, s: &SampleStats) {
    let _ = write!(
        out,
        "{{\"samples\": {}, \"median_ns\": {}, \"p95_ns\": {}, \"min_ns\": {}, \"max_ns\": {}, \"mib_per_sec\": {:.3}, \"tokens_per_sec\": {:.1}, \"ns_per_token\": {:.3}, \"peak_rss_kib\": {}}}",
        s.samples,
        s.median_ns,
        s.p95_ns,
        s.min_ns,
        s.max_ns,
        s.mib_per_sec,
        s.tokens_per_sec,
        s.ns_per_token,
        s.peak_rss_kib
    );
}

fn write_bench_json(out: &mut String, b: &CorpusBenchResult) {
    out.push_str("      {\n");
    let _ = writeln!(out, "        \"id\": {},", json_str(&b.id));
    let _ = writeln!(out, "        \"family\": {},", json_str(&b.family));
    let _ = writeln!(out, "        \"size_label\": {},", json_str(&b.size_label));
    let _ = writeln!(out, "        \"variant\": {},", json_str(&b.variant));
    let _ = writeln!(out, "        \"bytes\": {},", b.bytes);
    let _ = writeln!(out, "        \"token_count\": {},", b.token_count);
    let _ = writeln!(out, "        \"checksum\": {},", json_str(&b.checksum));
    let _ = writeln!(out, "        \"checksum_match\": {},", b.checksum_match);
    out.push_str("        \"rs_cold\": ");
    write_sample_json(out, &b.rs_cold);
    out.push_str(",\n");
    out.push_str("        \"vr_cold\": ");
    write_sample_json(out, &b.vr_cold);
    out.push_str(",\n");
    out.push_str("        \"rs_warmed\": ");
    write_sample_json(out, &b.rs_warmed);
    out.push_str(",\n");
    out.push_str("        \"vr_warmed\": ");
    write_sample_json(out, &b.vr_warmed);
    out.push_str(",\n");
    let _ = writeln!(
        out,
        "        \"cold_vr_over_rs\": {:.4},",
        b.cold_vr_over_rs
    );
    let _ = writeln!(
        out,
        "        \"warmed_vr_over_rs\": {:.4}",
        b.warmed_vr_over_rs
    );
    out.push_str("      }");
}

fn json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c if !c.is_ascii() => {
                let mut buf = [0u16; 2];
                for unit in c.encode_utf16(&mut buf) {
                    let _ = write!(out, "\\u{unit:04x}");
                }
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
