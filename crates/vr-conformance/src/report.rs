use std::collections::BTreeSet;
use std::fmt::Write as _;

use crate::fixtures::{Fixture, FixtureKind};
use crate::oracle::{FixtureReceipt, MappedSpanEvidence, SpanEvidence};

pub const REPORT_SCHEMA_VERSION: u32 = 1;

/// Aggregate adversarial differential conformance report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConformanceReport {
    pub schema_version: u32,
    pub rustc_version: String,
    pub fixture_count: usize,
    pub positive_count: usize,
    pub negative_compile_count: usize,
    pub negative_unlower_count: usize,
    pub all_passed: bool,
    pub receipts: Vec<FixtureReceipt>,
}

impl ConformanceReport {
    #[must_use]
    pub fn from_receipts(
        rustc_version: String,
        fixtures: &[Fixture],
        receipts: Vec<FixtureReceipt>,
    ) -> Self {
        let mut positive_count = 0usize;
        let mut negative_compile_count = 0usize;
        let mut negative_unlower_count = 0usize;
        for f in fixtures {
            match f.kind {
                FixtureKind::Positive { .. } => positive_count += 1,
                FixtureKind::NegativeCompile { .. } => negative_compile_count += 1,
                FixtureKind::NegativeUnlower { .. } => negative_unlower_count += 1,
            }
        }
        let all_passed = !receipts.is_empty() && receipts.iter().all(FixtureReceipt::passed);
        Self {
            schema_version: REPORT_SCHEMA_VERSION,
            rustc_version,
            fixture_count: receipts.len(),
            positive_count,
            negative_compile_count,
            negative_unlower_count,
            all_passed,
            receipts,
        }
    }

    #[must_use]
    pub fn passed_count(&self) -> usize {
        self.receipts.iter().filter(|r| r.passed()).count()
    }

    /// Serializes the report as a single deterministic JSON object with fixed key order.
    #[must_use]
    pub fn to_json(&self) -> String {
        let mut out = String::with_capacity(8192);
        out.push_str("{\n");
        let _ = writeln!(out, "  \"schema_version\": {},", self.schema_version);
        let _ = writeln!(
            out,
            "  \"rustc_version\": {},",
            json_str(&self.rustc_version)
        );
        let _ = writeln!(out, "  \"fixture_count\": {},", self.fixture_count);
        let _ = writeln!(out, "  \"positive_count\": {},", self.positive_count);
        let _ = writeln!(
            out,
            "  \"negative_compile_count\": {},",
            self.negative_compile_count
        );
        let _ = writeln!(
            out,
            "  \"negative_unlower_count\": {},",
            self.negative_unlower_count
        );
        let _ = writeln!(out, "  \"all_passed\": {},", self.all_passed);
        out.push_str("  \"receipts\": [\n");
        for (idx, r) in self.receipts.iter().enumerate() {
            write_receipt_json(&mut out, r);
            if idx + 1 < self.receipts.len() {
                out.push_str(",\n");
            } else {
                out.push('\n');
            }
        }
        out.push_str("  ]\n");
        out.push_str("}\n");
        out
    }

    /// Renders a pure-ASCII Markdown summary with explicit scope disclaimers.
    #[must_use]
    pub fn to_markdown(&self) -> String {
        let mut out = String::with_capacity(4096);
        out.push_str("# Visual Rust Adversarial Differential Conformance Report\n\n");
        let categories: BTreeSet<&str> =
            self.receipts.iter().map(|r| r.category.as_str()).collect();
        let _ = writeln!(
            out,
            "> **Scope Disclaimer:** This report provides adversarial differential regression \
             evidence over {} curated paired `.vr`/`.rs` fixtures across {} language-surface \
             categories. It is **not** a formal verification proof, **not** an LLM benchmark \
             (see `vr-bench` for empirical model benchmarks), and makes no claims regarding \
             unimplemented contract syntax (`Requires`/`Ensures`/`Invariant`).\n",
            self.fixture_count,
            categories.len(),
        );

        let status_label = if self.all_passed { "PASS" } else { "FAIL" };
        let _ = writeln!(out, "- **Status:** {status_label}");
        let _ = writeln!(out, "- **Toolchain:** `{}`", self.rustc_version);
        let _ = writeln!(
            out,
            "- **Summary:** {}/{} passed (positive: {}, negative compile-reject: {}, fail-closed unlower: {})\n",
            self.passed_count(),
            self.fixture_count,
            self.positive_count,
            self.negative_compile_count,
            self.negative_unlower_count,
        );

        out.push_str(
            "| Fixture | Category | Expected Verdict | Actual Verdict | Trace Match | Code / Span |\n",
        );
        out.push_str("| --- | --- | --- | --- | --- | --- |\n");

        for r in &self.receipts {
            let code_cell = match (&r.span_evidence.expected_code, &r.span_evidence.mapped_span) {
                (Some(code), Some(sp)) => {
                    format!("{code} @ {}:{}", sp.start_line, sp.start_col)
                }
                (Some(code), None) => code.clone(),
                (None, _) => match r.span_evidence.exit_code {
                    Some(ec) => format!("exit={ec}"),
                    None => String::from("-"),
                },
            };
            let _ = writeln!(
                out,
                "| {} | `{}` | `{}` | `{}` | {} | {} |",
                r.fixture_id,
                r.category,
                r.expected_verdict,
                r.actual_verdict,
                r.trace_match,
                code_cell,
            );
        }

        let failures: Vec<&FixtureReceipt> = self.receipts.iter().filter(|r| !r.passed()).collect();
        if !failures.is_empty() {
            out.push_str("\n## Failures\n\n");
            for f in failures {
                let detail = f
                    .failure_detail
                    .as_deref()
                    .unwrap_or("no additional detail");
                let _ = writeln!(out, "- **{}** (`{}`): {}", f.fixture_id, f.category, detail);
            }
        }

        out
    }
}

fn write_receipt_json(out: &mut String, r: &FixtureReceipt) {
    out.push_str("    {\n");
    let _ = writeln!(out, "      \"fixture_id\": {},", json_str(&r.fixture_id));
    let _ = writeln!(out, "      \"category\": {},", json_str(&r.category));
    let _ = writeln!(
        out,
        "      \"expected_verdict\": {},",
        json_str(&r.expected_verdict)
    );
    let _ = writeln!(
        out,
        "      \"actual_verdict\": {},",
        json_str(&r.actual_verdict)
    );
    let _ = writeln!(out, "      \"rs_sha256\": {},", json_str(&r.rs_sha256));
    let _ = writeln!(
        out,
        "      \"vr_sha256\": {},",
        json_opt_str(r.vr_sha256.as_deref())
    );
    let _ = writeln!(
        out,
        "      \"rustc_version\": {},",
        json_str(&r.rustc_version)
    );
    let _ = writeln!(out, "      \"command\": {},", json_str(&r.command));
    let _ = writeln!(out, "      \"trace_match\": {},", r.trace_match);
    out.push_str("      \"span_evidence\": ");
    write_span_evidence_json(out, &r.span_evidence);
    out.push('\n');
    out.push_str("    }");
}

fn write_span_evidence_json(out: &mut String, ev: &SpanEvidence) {
    out.push_str("{\n");
    let _ = writeln!(
        out,
        "        \"expected_code\": {},",
        json_opt_str(ev.expected_code.as_deref())
    );
    out.push_str("        \"observed_codes\": [");
    for (idx, code) in ev.observed_codes.iter().enumerate() {
        if idx > 0 {
            out.push_str(", ");
        }
        out.push_str(&json_str(code));
    }
    out.push_str("],\n");
    let _ = writeln!(
        out,
        "        \"error_class\": {},",
        json_str(&ev.error_class)
    );
    out.push_str("        \"mapped_span\": ");
    match &ev.mapped_span {
        Some(sp) => write_mapped_span_json(out, sp),
        None => out.push_str("null"),
    }
    out.push_str(",\n");
    let _ = writeln!(
        out,
        "        \"mapped_span_in_bounds\": {},",
        ev.mapped_span_in_bounds
    );
    let _ = writeln!(
        out,
        "        \"expected_line\": {},",
        json_opt_usize(ev.expected_line)
    );
    let _ = writeln!(
        out,
        "        \"expected_col\": {},",
        json_opt_usize(ev.expected_col)
    );
    let _ = writeln!(
        out,
        "        \"span_matches_expected\": {},",
        ev.span_matches_expected
    );
    let _ = writeln!(
        out,
        "        \"macro_expansion_note\": {},",
        ev.macro_expansion_note
    );
    let _ = writeln!(out, "        \"opaque_segment\": {},", ev.opaque_segment);
    let _ = writeln!(
        out,
        "        \"suggestion_retained\": {},",
        ev.suggestion_retained
    );
    let _ = writeln!(out, "        \"temp_path_leak\": {},", ev.temp_path_leak);
    let _ = writeln!(
        out,
        "        \"lowering_deterministic\": {},",
        json_opt_bool(ev.lowering_deterministic)
    );
    let _ = writeln!(
        out,
        "        \"formatter_idempotent\": {},",
        json_opt_bool(ev.formatter_idempotent)
    );
    let _ = writeln!(
        out,
        "        \"roundtrip_stable\": {},",
        json_opt_bool(ev.roundtrip_stable)
    );
    let _ = writeln!(
        out,
        "        \"reverse_unlower_supported\": {},",
        json_opt_bool(ev.reverse_unlower_supported)
    );
    let _ = writeln!(
        out,
        "        \"stdout_sha256\": {},",
        json_opt_str(ev.stdout_sha256.as_deref())
    );
    let _ = writeln!(
        out,
        "        \"stderr_sha256\": {},",
        json_opt_str(ev.stderr_sha256.as_deref())
    );
    let _ = writeln!(out, "        \"exit_code\": {}", json_opt_i32(ev.exit_code));
    out.push_str("      }");
}

fn write_mapped_span_json(out: &mut String, sp: &MappedSpanEvidence) {
    let _ = write!(
        out,
        "{{\"byte_start\": {}, \"byte_end\": {}, \"start_line\": {}, \"start_col\": {}, \"end_line\": {}, \"end_col\": {}}}",
        sp.byte_start, sp.byte_end, sp.start_line, sp.start_col, sp.end_line, sp.end_col
    );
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

fn json_opt_str(opt: Option<&str>) -> String {
    match opt {
        Some(s) => json_str(s),
        None => String::from("null"),
    }
}

fn json_opt_bool(opt: Option<bool>) -> String {
    match opt {
        Some(true) => String::from("true"),
        Some(false) => String::from("false"),
        None => String::from("null"),
    }
}

fn json_opt_usize(opt: Option<usize>) -> String {
    match opt {
        Some(v) => v.to_string(),
        None => String::from("null"),
    }
}

fn json_opt_i32(opt: Option<i32>) -> String {
    match opt {
        Some(v) => v.to_string(),
        None => String::from("null"),
    }
}
