use vr_lower::{Formatter, LowerOutput, Lowerer, Unlowerer};
use vr_spans::{
    Diagnostic, DiagnosticLevel, LineIndex, RustcDiagnostic, SegmentKind, Span,
    map_rustc_diagnostic_for_file, parse_rustc_json_diagnostics,
};
use vr_syntax::{Lexer, Parser};

use crate::fixtures::{Fixture, FixtureKind};
use crate::runner::{
    CMD_COMPILE_BIN, CMD_COMPILE_LIB, CMD_UNLOWER, DEFAULT_RUN_TIMEOUT, TempWorkspace, compile_bin,
    compile_lib_metadata, run_binary,
};
use crate::sha256::sha256_hex;

pub const VERDICT_POSITIVE_PASS: &str = "compile_run_match";
pub const VERDICT_NEGATIVE_COMPILE_PASS: &str = "compile_reject_match";
pub const VERDICT_NEGATIVE_UNLOWER_PASS: &str = "fail_closed_unlower";

/// Exact mapped `.vr` (or `.rs` for unlower) byte and 1-based line:col span.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MappedSpanEvidence {
    pub byte_start: usize,
    pub byte_end: usize,
    pub start_line: usize,
    pub start_col: usize,
    pub end_line: usize,
    pub end_col: usize,
}

/// Structured evidence attached to every conformance fixture receipt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpanEvidence {
    pub expected_code: Option<String>,
    pub observed_codes: Vec<String>,
    pub error_class: String,
    pub mapped_span: Option<MappedSpanEvidence>,
    pub mapped_span_in_bounds: bool,
    pub expected_line: Option<usize>,
    pub expected_col: Option<usize>,
    pub span_matches_expected: bool,
    pub macro_expansion_note: bool,
    pub opaque_segment: bool,
    pub suggestion_retained: bool,
    pub temp_path_leak: bool,
    pub lowering_deterministic: Option<bool>,
    pub formatter_idempotent: Option<bool>,
    pub roundtrip_stable: Option<bool>,
    pub reverse_unlower_supported: Option<bool>,
    pub stdout_sha256: Option<String>,
    pub stderr_sha256: Option<String>,
    pub exit_code: Option<i32>,
}

/// Per-fixture deterministic conformance receipt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixtureReceipt {
    pub fixture_id: String,
    pub category: String,
    pub expected_verdict: String,
    pub actual_verdict: String,
    pub rs_sha256: String,
    pub vr_sha256: Option<String>,
    pub rustc_version: String,
    pub command: String,
    pub trace_match: bool,
    pub span_evidence: SpanEvidence,
    pub failure_detail: Option<String>,
}

impl FixtureReceipt {
    #[must_use]
    pub fn passed(&self) -> bool {
        self.actual_verdict == self.expected_verdict && self.trace_match
    }
}

/// Evaluates a single fixture against the differential conformance oracle.
#[must_use]
pub fn evaluate_fixture(fixture: &Fixture, rustc_ver: &str) -> FixtureReceipt {
    match &fixture.kind {
        FixtureKind::Positive {
            vr_source,
            rs_source,
            prefix_rs,
            suffix_rs,
            expected_verdict,
            expected_exit_code,
        } => evaluate_positive(
            fixture,
            vr_source,
            rs_source,
            prefix_rs.as_deref(),
            suffix_rs.as_deref(),
            expected_verdict,
            *expected_exit_code,
            rustc_ver,
        ),
        FixtureKind::NegativeCompile {
            vr_source,
            rs_source,
            expected_verdict,
            expected_code,
            allow_codeless_error,
            codeless_error_tag,
            error_class,
            expected_line,
            expected_col,
            expected_anchor,
            expect_macro_note,
            expect_opaque_segment,
            expect_suggestion_suppressed,
        } => evaluate_negative_compile(
            fixture,
            vr_source,
            rs_source,
            expected_verdict,
            expected_code,
            allow_codeless_error.as_deref(),
            codeless_error_tag.as_deref(),
            error_class,
            *expected_line,
            *expected_col,
            expected_anchor,
            *expect_macro_note,
            *expect_opaque_segment,
            *expect_suggestion_suppressed,
            rustc_ver,
        ),
        FixtureKind::NegativeUnlower {
            rs_source,
            expected_verdict,
            expected_code,
            expected_token,
            error_class,
        } => evaluate_negative_unlower(
            fixture,
            rs_source,
            expected_verdict,
            expected_code,
            expected_token,
            error_class,
            rustc_ver,
        ),
    }
}

fn parse_and_lower(vr_source: &str) -> Result<(vr_syntax::AstModule, LowerOutput), String> {
    let lexed = Lexer::new(vr_source).tokenize();
    if !lexed.diagnostics.is_empty() {
        let msgs: Vec<String> = lexed
            .diagnostics
            .iter()
            .map(|d| d.message.clone())
            .collect();
        return Err(format!("lex diagnostics: {}", msgs.join("; ")));
    }
    let parsed = Parser::new(vr_source, lexed.tokens).parse_module();
    if !parsed.diagnostics.is_empty() {
        let msgs: Vec<String> = parsed
            .diagnostics
            .iter()
            .map(|d| d.message.clone())
            .collect();
        return Err(format!("parse diagnostics: {}", msgs.join("; ")));
    }
    let lowered = Lowerer::new()
        .lower_module(vr_source, &parsed.module)
        .map_err(|e| {
            let msgs: Vec<String> = e.diagnostics.iter().map(|d| d.message.clone()).collect();
            format!("lower error: {}", msgs.join("; "))
        })?;
    Ok((parsed.module, lowered))
}

#[allow(clippy::too_many_arguments)]
fn evaluate_positive(
    fixture: &Fixture,
    vr_source: &str,
    rs_source: &str,
    prefix_rs: Option<&str>,
    suffix_rs: Option<&str>,
    expected_verdict: &str,
    expected_exit_code: i32,
    rustc_ver: &str,
) -> FixtureReceipt {
    let rs_hash = sha256_hex(rs_source.as_bytes());
    let vr_hash = sha256_hex(vr_source.as_bytes());

    let mut evidence = SpanEvidence {
        expected_code: None,
        observed_codes: Vec::new(),
        error_class: String::from("none"),
        mapped_span: None,
        mapped_span_in_bounds: true,
        expected_line: None,
        expected_col: None,
        span_matches_expected: true,
        macro_expansion_note: false,
        opaque_segment: false,
        suggestion_retained: false,
        temp_path_leak: false,
        lowering_deterministic: Some(false),
        formatter_idempotent: Some(false),
        roundtrip_stable: Some(false),
        reverse_unlower_supported: Some(false),
        stdout_sha256: None,
        stderr_sha256: None,
        exit_code: None,
    };

    let (ast1, lowered1) = match parse_and_lower(vr_source) {
        Ok(pair) => pair,
        Err(detail) => {
            return FixtureReceipt {
                fixture_id: fixture.id.to_string(),
                category: fixture.category.clone(),
                expected_verdict: VERDICT_POSITIVE_PASS.to_string(),
                actual_verdict: String::from("vr_pipeline_error"),
                rs_sha256: rs_hash,
                vr_sha256: Some(vr_hash),
                rustc_version: rustc_ver.to_string(),
                command: CMD_COMPILE_BIN.to_string(),
                trace_match: false,
                span_evidence: evidence,
                failure_detail: Some(detail),
            };
        }
    };

    // 1. Deterministic lowering check.
    let lowering_deterministic = match parse_and_lower(vr_source) {
        Ok((_, lowered2)) => {
            lowered1.rs_source == lowered2.rs_source && lowered1.span_map == lowered2.span_map
        }
        Err(_) => false,
    };
    evidence.lowering_deterministic = Some(lowering_deterministic);

    // 2. Formatter R2a + R2b check.
    let formatter = Formatter::new();
    let unlowerer = Unlowerer::new();
    let formatted1 = formatter.format_module(&ast1);
    let formatter_idempotent = match parse_and_lower(&formatted1) {
        Ok((fmt_ast, fmt_lowered)) => {
            let formatted2 = formatter.format_module(&fmt_ast);
            formatted1 == formatted2 && fmt_lowered.rs_source == lowered1.rs_source
        }
        Err(_) => false,
    };
    evidence.formatter_idempotent = Some(formatter_idempotent);

    // 3. Round-trip R3a check: lower(parse(unlower(lower(parse(v))))) == lower(parse(v)).
    let roundtrip_stable = match unlowerer.unlower(&lowered1.rs_source) {
        Ok(unlowered_vr) => match parse_and_lower(&unlowered_vr) {
            Ok((_, re_lowered)) => re_lowered.rs_source == lowered1.rs_source,
            Err(_) => false,
        },
        Err(_) => false,
    };
    evidence.roundtrip_stable = Some(roundtrip_stable);

    // 4. Reverse unlower check on native .rs fixture.
    let reverse_unlower_supported = match unlowerer.unlower(rs_source) {
        Ok(rev_vr) => parse_and_lower(&rev_vr).is_ok(),
        Err(_) => false,
    };
    evidence.reverse_unlower_supported = Some(reverse_unlower_supported);

    // 5. Compile and run both native .rs and lowered .vr binaries with -D warnings.
    let workspace = match TempWorkspace::new("vr_conf_pos") {
        Ok(ws) => ws,
        Err(detail) => {
            return FixtureReceipt {
                fixture_id: fixture.id.to_string(),
                category: fixture.category.clone(),
                expected_verdict: VERDICT_POSITIVE_PASS.to_string(),
                actual_verdict: String::from("workspace_error"),
                rs_sha256: rs_hash,
                vr_sha256: Some(vr_hash),
                rustc_version: rustc_ver.to_string(),
                command: CMD_COMPILE_BIN.to_string(),
                trace_match: false,
                span_evidence: evidence,
                failure_detail: Some(detail),
            };
        }
    };

    let wrapped_rs = format!(
        "{}{}{}",
        prefix_rs.unwrap_or(""),
        rs_source,
        suffix_rs.unwrap_or("")
    );
    let wrapped_vr = format!(
        "{}{}{}",
        prefix_rs.unwrap_or(""),
        lowered1.rs_source,
        suffix_rs.unwrap_or("")
    );

    let rs_compile = match compile_bin(&workspace, "native_rs", &wrapped_rs) {
        Ok(out) => out,
        Err(detail) => {
            return positive_failure(
                fixture,
                rs_hash,
                vr_hash,
                rustc_ver,
                "rustc_invoke_error",
                evidence,
                detail,
            );
        }
    };
    if !rs_compile.success {
        let codes = collect_rustc_error_codes(&rs_compile.stderr);
        evidence.observed_codes = codes;
        return positive_failure(
            fixture,
            rs_hash,
            vr_hash,
            rustc_ver,
            "native_rs_compile_error",
            evidence,
            sanitize_temp_paths(&rs_compile.stderr, &rs_compile.temp_dir_str),
        );
    }

    let vr_compile = match compile_bin(&workspace, "lowered_vr", &wrapped_vr) {
        Ok(out) => out,
        Err(detail) => {
            return positive_failure(
                fixture,
                rs_hash,
                vr_hash,
                rustc_ver,
                "rustc_invoke_error",
                evidence,
                detail,
            );
        }
    };
    if !vr_compile.success {
        let codes = collect_rustc_error_codes(&vr_compile.stderr);
        evidence.observed_codes = codes;
        return positive_failure(
            fixture,
            rs_hash,
            vr_hash,
            rustc_ver,
            "lowered_vr_compile_error",
            evidence,
            sanitize_temp_paths(&vr_compile.stderr, &vr_compile.temp_dir_str),
        );
    }

    let (rs_bin, vr_bin) = match (
        rs_compile.bin_path.as_deref(),
        vr_compile.bin_path.as_deref(),
    ) {
        (Some(a), Some(b)) => (a, b),
        _ => {
            return positive_failure(
                fixture,
                rs_hash,
                vr_hash,
                rustc_ver,
                "missing_binary",
                evidence,
                String::from("compiled binary path missing"),
            );
        }
    };

    let rs_run = match run_binary(rs_bin, DEFAULT_RUN_TIMEOUT) {
        Ok(run) => run,
        Err(detail) => {
            return positive_failure(
                fixture,
                rs_hash,
                vr_hash,
                rustc_ver,
                "native_rs_run_error",
                evidence,
                detail,
            );
        }
    };
    let vr_run = match run_binary(vr_bin, DEFAULT_RUN_TIMEOUT) {
        Ok(run) => run,
        Err(detail) => {
            return positive_failure(
                fixture,
                rs_hash,
                vr_hash,
                rustc_ver,
                "lowered_vr_run_error",
                evidence,
                detail,
            );
        }
    };

    if rs_run.timed_out || vr_run.timed_out {
        return positive_failure(
            fixture,
            rs_hash,
            vr_hash,
            rustc_ver,
            "execution_timeout",
            evidence,
            String::from("compiled fixture binary timed out"),
        );
    }

    let stdout_hash = sha256_hex(&vr_run.stdout);
    let stderr_hash = sha256_hex(&vr_run.stderr);
    evidence.stdout_sha256 = Some(stdout_hash);
    evidence.stderr_sha256 = Some(stderr_hash);
    evidence.exit_code = vr_run.exit_code;

    let runtime_match = rs_run.exit_code == Some(expected_exit_code)
        && vr_run.exit_code == Some(expected_exit_code)
        && rs_run.stdout == vr_run.stdout
        && rs_run.stderr == vr_run.stderr;

    let all_invariants = runtime_match
        && lowering_deterministic
        && formatter_idempotent
        && roundtrip_stable
        && reverse_unlower_supported;

    let failure_detail = if all_invariants {
        None
    } else {
        let mut reasons = Vec::new();
        if !runtime_match {
            reasons.push(format!(
                "runtime mismatch: rs_exit={:?} vr_exit={:?} expected_exit={} stdout_eq={} stderr_eq={}",
                rs_run.exit_code,
                vr_run.exit_code,
                expected_exit_code,
                rs_run.stdout == vr_run.stdout,
                rs_run.stderr == vr_run.stderr,
            ));
        }
        if !lowering_deterministic {
            reasons.push(String::from("lowering_deterministic=false"));
        }
        if !formatter_idempotent {
            reasons.push(String::from("formatter_idempotent=false"));
        }
        if !roundtrip_stable {
            reasons.push(String::from("roundtrip_stable=false"));
        }
        if !reverse_unlower_supported {
            reasons.push(String::from("reverse_unlower_supported=false"));
        }
        Some(reasons.join("; "))
    };

    FixtureReceipt {
        fixture_id: fixture.id.clone(),
        category: fixture.category.clone(),
        expected_verdict: expected_verdict.to_string(),
        actual_verdict: if all_invariants {
            VERDICT_POSITIVE_PASS.to_string()
        } else {
            String::from("compile_run_mismatch")
        },
        rs_sha256: rs_hash,
        vr_sha256: Some(vr_hash),
        rustc_version: rustc_ver.to_string(),
        command: CMD_COMPILE_BIN.to_string(),
        trace_match: all_invariants,
        span_evidence: evidence,
        failure_detail,
    }
}

fn positive_failure(
    fixture: &Fixture,
    rs_hash: String,
    vr_hash: String,
    rustc_ver: &str,
    verdict: &str,
    evidence: SpanEvidence,
    detail: String,
) -> FixtureReceipt {
    FixtureReceipt {
        fixture_id: fixture.id.to_string(),
        category: fixture.category.clone(),
        expected_verdict: VERDICT_POSITIVE_PASS.to_string(),
        actual_verdict: verdict.to_string(),
        rs_sha256: rs_hash,
        vr_sha256: Some(vr_hash),
        rustc_version: rustc_ver.to_string(),
        command: CMD_COMPILE_BIN.to_string(),
        trace_match: false,
        span_evidence: evidence,
        failure_detail: Some(detail),
    }
}

#[allow(clippy::too_many_arguments)]
fn evaluate_negative_compile(
    fixture: &Fixture,
    vr_source: &str,
    rs_source: &str,
    expected_verdict: &str,
    expected_code: &str,
    allow_codeless_error: Option<&str>,
    codeless_error_tag: Option<&str>,
    error_class: &str,
    expected_line: usize,
    expected_col: Option<usize>,
    expected_anchor: &str,
    expect_macro_note: bool,
    expect_opaque_segment: bool,
    expect_suggestion_suppressed: bool,
    rustc_ver: &str,
) -> FixtureReceipt {
    let rs_hash = sha256_hex(rs_source.as_bytes());
    let vr_hash = sha256_hex(vr_source.as_bytes());

    let mut evidence = SpanEvidence {
        expected_code: Some(expected_code.to_string()),
        observed_codes: Vec::new(),
        error_class: error_class.to_string(),
        mapped_span: None,
        mapped_span_in_bounds: false,
        expected_line: Some(expected_line),
        expected_col,
        span_matches_expected: false,
        macro_expansion_note: false,
        opaque_segment: false,
        suggestion_retained: false,
        temp_path_leak: false,
        lowering_deterministic: None,
        formatter_idempotent: None,
        roundtrip_stable: None,
        reverse_unlower_supported: None,
        stdout_sha256: None,
        stderr_sha256: None,
        exit_code: None,
    };

    let (_, lowered) = match parse_and_lower(vr_source) {
        Ok(pair) => pair,
        Err(detail) => {
            return FixtureReceipt {
                fixture_id: fixture.id.to_string(),
                category: fixture.category.clone(),
                expected_verdict: VERDICT_NEGATIVE_COMPILE_PASS.to_string(),
                actual_verdict: String::from("vr_pipeline_error"),
                rs_sha256: rs_hash,
                vr_sha256: Some(vr_hash),
                rustc_version: rustc_ver.to_string(),
                command: CMD_COMPILE_LIB.to_string(),
                trace_match: false,
                span_evidence: evidence,
                failure_detail: Some(detail),
            };
        }
    };

    let workspace = match TempWorkspace::new("vr_conf_neg") {
        Ok(ws) => ws,
        Err(detail) => {
            return FixtureReceipt {
                fixture_id: fixture.id.to_string(),
                category: fixture.category.clone(),
                expected_verdict: VERDICT_NEGATIVE_COMPILE_PASS.to_string(),
                actual_verdict: String::from("workspace_error"),
                rs_sha256: rs_hash,
                vr_sha256: Some(vr_hash),
                rustc_version: rustc_ver.to_string(),
                command: CMD_COMPILE_LIB.to_string(),
                trace_match: false,
                span_evidence: evidence,
                failure_detail: Some(detail),
            };
        }
    };

    let rs_compile = match compile_lib_metadata(&workspace, "native_neg", rs_source) {
        Ok(out) => out,
        Err(detail) => {
            return negative_compile_failure(
                fixture,
                rs_hash,
                vr_hash,
                rustc_ver,
                "rustc_invoke_error",
                evidence,
                detail,
            );
        }
    };
    let vr_compile = match compile_lib_metadata(&workspace, "lowered_neg", &lowered.rs_source) {
        Ok(out) => out,
        Err(detail) => {
            return negative_compile_failure(
                fixture,
                rs_hash,
                vr_hash,
                rustc_ver,
                "rustc_invoke_error",
                evidence,
                detail,
            );
        }
    };

    // Zero false acceptance: both native .rs and lowered .vr MUST fail to compile.
    if rs_compile.success || vr_compile.success {
        return negative_compile_failure(
            fixture,
            rs_hash,
            vr_hash,
            rustc_ver,
            "false_accept",
            evidence,
            format!(
                "false acceptance: rs_success={} vr_success={}",
                rs_compile.success, vr_compile.success
            ),
        );
    }

    let rs_diags = parse_rustc_json_diagnostics(&rs_compile.stderr);
    let vr_diags = parse_rustc_json_diagnostics(&vr_compile.stderr);

    let rs_has_code = rs_diags
        .iter()
        .any(|d| diag_matches_expected(d, expected_code, allow_codeless_error));

    let vr_codes = collect_diag_codes(&vr_diags, allow_codeless_error, codeless_error_tag);
    evidence.observed_codes = vr_codes;
    evidence.exit_code = vr_compile.exit_code;

    let matched_raw = vr_diags
        .iter()
        .find(|d| diag_matches_expected(d, expected_code, allow_codeless_error));

    let Some(raw_diag) = matched_raw else {
        let detail = format!(
            "expected code {expected_code} not observed in lowered .vr diagnostics: {:?}",
            evidence.observed_codes
        );
        return negative_compile_failure(
            fixture,
            rs_hash,
            vr_hash,
            rustc_ver,
            "missing_expected_code",
            evidence,
            detail,
        );
    };

    let rs_path_str = vr_compile.rs_path.display().to_string();
    let mapped = map_rustc_diagnostic_for_file(
        raw_diag,
        &lowered.span_map,
        vr_source,
        &lowered.rs_source,
        Some(&rs_path_str),
    );

    let temp_leak = diagnostic_leaks_temp_path(&mapped, &vr_compile.temp_dir_str, &rs_path_str);
    evidence.temp_path_leak = temp_leak;

    let macro_note = mapped
        .notes
        .iter()
        .any(|n| n.contains("macro") || n.contains("opaque"));
    evidence.macro_expansion_note = macro_note;

    let opaque_hit = raw_diag.spans.iter().any(|sp| {
        let mut target = sp;
        while let Some(exp) = target.expansion.as_deref() {
            target = exp.call_site.as_ref();
        }
        let proj = lowered
            .span_map
            .rs_to_vr(Span::new(target.byte_start, target.byte_end));
        proj.from_opaque || proj.kind == SegmentKind::Opaque
    });
    evidence.opaque_segment = opaque_hit;

    let suggestion_retained = mapped.spans.iter().any(|s| s.suggestion.is_some());
    evidence.suggestion_retained = suggestion_retained;

    let line_index = LineIndex::new(vr_source);
    let primary_span = mapped
        .spans
        .iter()
        .find(|s| s.is_primary)
        .or_else(|| mapped.spans.first());

    let mut span_in_bounds = false;
    let mut span_matches = false;

    if let Some(primary) = primary_span {
        let s = primary.span;
        span_in_bounds = s.start <= s.end && s.end <= vr_source.len();
        if span_in_bounds {
            let start_pos = line_index.line_col(vr_source, s.start);
            let end_pos = line_index.line_col(vr_source, s.end);
            evidence.mapped_span = Some(MappedSpanEvidence {
                byte_start: s.start,
                byte_end: s.end,
                start_line: start_pos.line,
                start_col: start_pos.col,
                end_line: end_pos.line,
                end_col: end_pos.col,
            });

            let line_ok = start_pos.line == expected_line;
            let col_ok = expected_col.is_none_or(|c| start_pos.col == c);
            let slice = vr_source.get(s.start..s.end).unwrap_or("");
            let anchor_ok = if expect_opaque_segment {
                slice.contains(expected_anchor) || slice == expected_anchor
            } else {
                slice.contains(expected_anchor)
                    || expected_anchor.contains(slice)
                    || line_contains(vr_source, expected_line, expected_anchor)
            };
            span_matches = line_ok && col_ok && anchor_ok;
        }
    }

    evidence.mapped_span_in_bounds = span_in_bounds;
    evidence.span_matches_expected = span_matches;

    let macro_policy_ok = (!expect_macro_note || macro_note)
        && (!expect_opaque_segment || opaque_hit)
        && (!expect_suggestion_suppressed || !suggestion_retained);

    let passed = rs_has_code && span_in_bounds && span_matches && !temp_leak && macro_policy_ok;

    let failure_detail = if passed {
        None
    } else {
        let mut reasons = Vec::new();
        if !rs_has_code {
            reasons.push(format!(
                "native .rs did not emit expected code {expected_code}"
            ));
        }
        if !span_in_bounds {
            reasons.push(String::from("mapped .vr span out of bounds or missing"));
        }
        if !span_matches {
            reasons.push(format!(
                "mapped span {:?} did not match expected line={} col={:?} anchor={:?}",
                evidence.mapped_span, expected_line, expected_col, expected_anchor
            ));
        }
        if temp_leak {
            reasons.push(String::from("temporary path leaked into mapped diagnostic"));
        }
        if !macro_policy_ok {
            reasons.push(format!(
                "macro/opaque policy failed: macro_note={macro_note} opaque_hit={opaque_hit} suggestion_retained={suggestion_retained}"
            ));
        }
        Some(reasons.join("; "))
    };

    FixtureReceipt {
        fixture_id: fixture.id.clone(),
        category: fixture.category.clone(),
        expected_verdict: expected_verdict.to_string(),
        actual_verdict: if passed {
            VERDICT_NEGATIVE_COMPILE_PASS.to_string()
        } else {
            String::from("compile_reject_mismatch")
        },
        rs_sha256: rs_hash,
        vr_sha256: Some(vr_hash),
        rustc_version: rustc_ver.to_string(),
        command: CMD_COMPILE_LIB.to_string(),
        trace_match: passed,
        span_evidence: evidence,
        failure_detail,
    }
}

fn negative_compile_failure(
    fixture: &Fixture,
    rs_hash: String,
    vr_hash: String,
    rustc_ver: &str,
    verdict: &str,
    evidence: SpanEvidence,
    detail: String,
) -> FixtureReceipt {
    FixtureReceipt {
        fixture_id: fixture.id.to_string(),
        category: fixture.category.clone(),
        expected_verdict: VERDICT_NEGATIVE_COMPILE_PASS.to_string(),
        actual_verdict: verdict.to_string(),
        rs_sha256: rs_hash,
        vr_sha256: Some(vr_hash),
        rustc_version: rustc_ver.to_string(),
        command: CMD_COMPILE_LIB.to_string(),
        trace_match: false,
        span_evidence: evidence,
        failure_detail: Some(detail),
    }
}

fn evaluate_negative_unlower(
    fixture: &Fixture,
    rs_source: &str,
    expected_verdict: &str,
    expected_code: &str,
    expected_token: &str,
    error_class: &str,
    rustc_ver: &str,
) -> FixtureReceipt {
    let rs_hash = sha256_hex(rs_source.as_bytes());

    let mut evidence = SpanEvidence {
        expected_code: Some(expected_code.to_string()),
        observed_codes: Vec::new(),
        error_class: error_class.to_string(),
        mapped_span: None,
        mapped_span_in_bounds: false,
        expected_line: None,
        expected_col: None,
        span_matches_expected: false,
        macro_expansion_note: false,
        opaque_segment: false,
        suggestion_retained: false,
        temp_path_leak: false,
        lowering_deterministic: None,
        formatter_idempotent: None,
        roundtrip_stable: None,
        reverse_unlower_supported: Some(false),
        stdout_sha256: None,
        stderr_sha256: None,
        exit_code: None,
    };

    let unlowerer = Unlowerer::new();
    let ast_res = unlowerer.unlower_to_ast(rs_source);
    let str_res = unlowerer.unlower(rs_source);

    let (ast_err, str_err) = match (ast_res, str_res) {
        (Err(e1), Err(e2)) => (e1, e2),
        (Ok(_), _) | (_, Ok(_)) => {
            return FixtureReceipt {
                fixture_id: fixture.id.to_string(),
                category: fixture.category.clone(),
                expected_verdict: VERDICT_NEGATIVE_UNLOWER_PASS.to_string(),
                actual_verdict: String::from("false_accept_unlower"),
                rs_sha256: rs_hash,
                vr_sha256: None,
                rustc_version: rustc_ver.to_string(),
                command: CMD_UNLOWER.to_string(),
                trace_match: false,
                span_evidence: evidence,
                failure_detail: Some(String::from(
                    "unlowerer falsely accepted unsupported Rust construct",
                )),
            };
        }
    };

    let ast_diag = ast_err.diagnostics.first();
    let str_diag = str_err.diagnostics.first();
    let ast_code = ast_diag.and_then(|d| d.code.clone()).unwrap_or_default();
    let str_code = str_diag.and_then(|d| d.code.clone()).unwrap_or_default();
    if !str_code.is_empty() {
        evidence.observed_codes.push(str_code.clone());
    }

    let line_index = LineIndex::new(rs_source);
    let primary_span = str_diag.and_then(|d| {
        d.spans
            .iter()
            .find(|s| s.is_primary)
            .or_else(|| d.spans.first())
    });

    let mut span_in_bounds = false;
    let mut token_match = false;
    if let Some(primary) = primary_span {
        let s = primary.span;
        span_in_bounds = s.start <= s.end && s.end <= rs_source.len();
        if span_in_bounds {
            let start_pos = line_index.line_col(rs_source, s.start);
            let end_pos = line_index.line_col(rs_source, s.end);
            evidence.mapped_span = Some(MappedSpanEvidence {
                byte_start: s.start,
                byte_end: s.end,
                start_line: start_pos.line,
                start_col: start_pos.col,
                end_line: end_pos.line,
                end_col: end_pos.col,
            });
            token_match = rs_source.get(s.start..s.end) == Some(expected_token);
        }
    }

    evidence.mapped_span_in_bounds = span_in_bounds;
    evidence.span_matches_expected = token_match;

    let codes_match = ast_code == expected_code && str_code == expected_code;
    let passed = codes_match && span_in_bounds && token_match;

    let failure_detail = if passed {
        None
    } else {
        let actual_slice = primary_span
            .and_then(|p| rs_source.get(p.span.start..p.span.end))
            .unwrap_or("<out-of-bounds>");
        Some(format!(
            "unlower mismatch: ast_code={ast_code} str_code={str_code} expected_token={expected_token:?} actual_slice={actual_slice:?}"
        ))
    };

    FixtureReceipt {
        fixture_id: fixture.id.clone(),
        category: fixture.category.clone(),
        expected_verdict: expected_verdict.to_string(),
        actual_verdict: if passed {
            VERDICT_NEGATIVE_UNLOWER_PASS.to_string()
        } else {
            String::from("unlower_mismatch")
        },
        rs_sha256: rs_hash,
        vr_sha256: None,
        rustc_version: rustc_ver.to_string(),
        command: CMD_UNLOWER.to_string(),
        trace_match: passed,
        span_evidence: evidence,
        failure_detail,
    }
}

fn collect_rustc_error_codes(stderr: &str) -> Vec<String> {
    let diags = parse_rustc_json_diagnostics(stderr);
    collect_diag_codes(&diags, None, None)
}

fn diag_matches_expected(
    diag: &RustcDiagnostic,
    expected_code: &str,
    allow_codeless_error: Option<&str>,
) -> bool {
    if diag.code.as_deref() == Some(expected_code) {
        return true;
    }
    if let Some(substr) = allow_codeless_error
        && diag.level == DiagnosticLevel::Error
        && diag.message.contains(substr)
    {
        return true;
    }
    false
}

fn collect_diag_codes(
    diags: &[RustcDiagnostic],
    allow_codeless_error: Option<&str>,
    codeless_error_tag: Option<&str>,
) -> Vec<String> {
    let mut out = Vec::new();
    for diag in diags {
        if let Some(code) = &diag.code {
            if !out.contains(code) {
                out.push(code.clone());
            }
        } else if let Some(substr) = allow_codeless_error
            && diag.level == DiagnosticLevel::Error
            && diag.message.contains(substr)
        {
            let tag = codeless_error_tag.unwrap_or("codeless_error").to_string();
            if !out.contains(&tag) {
                out.push(tag);
            }
        }
    }
    out
}

fn diagnostic_leaks_temp_path(diag: &Diagnostic, temp_dir: &str, rs_path: &str) -> bool {
    let leaks = |s: &str| {
        (!temp_dir.is_empty() && s.contains(temp_dir))
            || (!rs_path.is_empty() && s.contains(rs_path))
    };

    if leaks(&diag.message) {
        return true;
    }
    for sp in &diag.spans {
        if let Some(label) = &sp.label
            && leaks(label)
        {
            return true;
        }
        if let Some(sug) = &sp.suggestion
            && leaks(sug)
        {
            return true;
        }
    }
    for note in &diag.notes {
        if leaks(note) {
            return true;
        }
    }
    false
}

fn sanitize_temp_paths(text: &str, temp_dir: &str) -> String {
    if temp_dir.is_empty() {
        text.to_string()
    } else {
        text.replace(temp_dir, "<temp>")
    }
}

fn line_contains(source: &str, one_based_line: usize, needle: &str) -> bool {
    if one_based_line == 0 {
        return false;
    }
    source
        .lines()
        .nth(one_based_line - 1)
        .is_some_and(|line| line.contains(needle))
}
