#![forbid(unsafe_code)]

pub mod fixtures;
pub mod oracle;
pub mod report;
pub mod runner;
pub mod sha256;

use std::fs;
use std::io::Write as _;
use std::path::PathBuf;

use crate::fixtures::FIXTURES;
use crate::oracle::evaluate_fixture;
use crate::report::ConformanceReport;
use crate::runner::rustc_version;

pub const EXIT_OK: i32 = 0;
pub const EXIT_FAILURE: i32 = 1;
pub const EXIT_USAGE: i32 = 2;

/// Runs all 30 adversarial differential conformance fixtures against local `rustc`.
///
/// # Errors
/// Returns an error if `rustc --version` cannot be invoked.
pub fn run_all_fixtures() -> Result<ConformanceReport, String> {
    let ver = rustc_version()?;
    let receipts = FIXTURES
        .iter()
        .map(|fixture| evaluate_fixture(fixture, &ver))
        .collect();
    Ok(ConformanceReport::from_receipts(ver, receipts))
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct RunArgs {
    json: bool,
    markdown_path: Option<PathBuf>,
}

fn parse_args(args: &[String]) -> Result<Option<RunArgs>, String> {
    if args.is_empty() {
        return Err(String::from("missing subcommand (expected `run`)"));
    }
    match args[0].as_str() {
        "-h" | "--help" | "help" => return Ok(None),
        "run" => {}
        other => return Err(format!("unknown subcommand `{other}` (expected `run`)")),
    }

    let mut json = false;
    let mut markdown_path: Option<PathBuf> = None;
    let mut idx = 1usize;
    while idx < args.len() {
        match args[idx].as_str() {
            "--json" => {
                json = true;
                idx += 1;
            }
            "--markdown" => {
                let Some(path) = args.get(idx + 1) else {
                    return Err(String::from("--markdown requires a file path argument"));
                };
                markdown_path = Some(PathBuf::from(path));
                idx += 2;
            }
            "-h" | "--help" => return Ok(None),
            flag => return Err(format!("unknown argument `{flag}`")),
        }
    }

    Ok(Some(RunArgs {
        json,
        markdown_path,
    }))
}

fn print_usage<W: std::io::Write>(mut out: W) {
    let _ = writeln!(
        out,
        "Usage: vr-conformance run [--json] [--markdown <path>]\n\n\
         Adversarial differential conformance gate for Visual Rust (.vr <-> .rs).\n\n\
         Options:\n  \
           --json              Emit deterministic JSON report to stdout\n  \
           --markdown <path>   Write pure-ASCII Markdown report to <path>\n  \
           -h, --help          Show this help message"
    );
}

/// CLI entrypoint returning structured exit code (`0` pass, `1` fail/error, `2` usage).
pub fn run_cli(args: &[String]) -> i32 {
    let parsed = match parse_args(args) {
        Ok(Some(run_args)) => run_args,
        Ok(None) => {
            print_usage(std::io::stdout());
            return EXIT_OK;
        }
        Err(msg) => {
            let mut stderr = std::io::stderr();
            let _ = writeln!(stderr, "error: {msg}");
            print_usage(&mut stderr);
            return EXIT_USAGE;
        }
    };

    let report = match run_all_fixtures() {
        Ok(rep) => rep,
        Err(err) => {
            let _ = writeln!(std::io::stderr(), "error: {err}");
            return EXIT_FAILURE;
        }
    };

    if let Some(md_path) = &parsed.markdown_path {
        if let Some(parent) = md_path.parent()
            && !parent.as_os_str().is_empty()
            && let Err(err) = fs::create_dir_all(parent)
        {
            let _ = writeln!(
                std::io::stderr(),
                "error: failed to create parent directory for {}: {err}",
                md_path.display()
            );
            return EXIT_FAILURE;
        }
        let md = report.to_markdown();
        if let Err(err) = fs::write(md_path, md) {
            let _ = writeln!(
                std::io::stderr(),
                "error: failed to write markdown report to {}: {err}",
                md_path.display()
            );
            return EXIT_FAILURE;
        }
    }

    if parsed.json {
        let _ = write!(std::io::stdout(), "{}", report.to_json());
    } else {
        let status = if report.all_passed { "PASS" } else { "FAIL" };
        let _ = writeln!(
            std::io::stdout(),
            "vr-conformance: {status} ({}/{} fixtures passed; positive={}, negative_compile={}, negative_unlower={})",
            report.passed_count(),
            report.fixture_count,
            report.positive_count,
            report.negative_compile_count,
            report.negative_unlower_count,
        );
        for r in &report.receipts {
            if !r.passed() {
                let detail = r.failure_detail.as_deref().unwrap_or("mismatch");
                let _ = writeln!(
                    std::io::stderr(),
                    "FAIL {} [{}]: expected={}, actual={} ({detail})",
                    r.fixture_id,
                    r.category,
                    r.expected_verdict,
                    r.actual_verdict,
                );
            }
        }
    }

    if report.all_passed {
        EXIT_OK
    } else {
        EXIT_FAILURE
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use vr_spans::{
        DiagnosticLevel, RustcDiagnostic, RustcSpan, SPAN_MAP_SCHEMA_VERSION, SegmentKind, SpanMap,
        SpanMapHeader, SpanSegment, map_rustc_diagnostic_for_file,
    };

    use crate::fixtures::{FIXTURES, FixtureKind};
    use crate::{EXIT_OK, EXIT_USAGE, run_all_fixtures, run_cli};

    #[test]
    fn fixture_taxonomy_counts_and_categories_match_contract() {
        assert_eq!(FIXTURES.len(), 30);

        let mut ids = HashSet::new();
        let mut categories = HashSet::new();
        let mut pos = 0usize;
        let mut neg_compile = 0usize;
        let mut neg_unlower = 0usize;

        for f in FIXTURES {
            assert!(ids.insert(f.id), "duplicate fixture id {}", f.id);
            categories.insert(f.category);
            match f.kind {
                FixtureKind::Positive { .. } => pos += 1,
                FixtureKind::NegativeCompile { .. } => neg_compile += 1,
                FixtureKind::NegativeUnlower { .. } => neg_unlower += 1,
            }
        }

        assert_eq!(pos, 11);
        assert_eq!(neg_compile, 8);
        assert_eq!(neg_unlower, 11);
        assert_eq!(categories.len(), 12);
    }

    #[test]
    fn utf8_fixtures_materialize_multibyte_characters_at_runtime() {
        let mut found_p09 = false;
        let mut found_n07 = false;
        for f in FIXTURES {
            if f.id == "P09"
                && let FixtureKind::Positive {
                    vr_source,
                    rs_source,
                    ..
                } = f.kind
            {
                assert!(!vr_source.is_ascii());
                assert!(!rs_source.is_ascii());
                assert!(vr_source.contains('\u{6F22}'));
                assert!(vr_source.contains('\u{1F600}'));
                found_p09 = true;
            }
            if f.id == "N07"
                && let FixtureKind::NegativeCompile {
                    vr_source,
                    rs_source,
                    ..
                } = f.kind
            {
                assert!(!vr_source.is_ascii());
                assert!(!rs_source.is_ascii());
                assert!(vr_source.contains('\u{00E9}'));
                found_n07 = true;
            }
        }
        assert!(found_p09);
        assert!(found_n07);
    }

    #[test]
    fn suggestion_retention_policy_keeps_copied_identical_and_drops_opaque_or_rewritten() {
        let vr = "Dim x = vlaue";
        let rs = "let x = vlaue;";
        let header = SpanMapHeader {
            schema_version: SPAN_MAP_SCHEMA_VERSION,
            source_digest: String::from("vr"),
            lowered_digest: String::from("rs"),
            source_len: vr.len(),
            rs_len: rs.len(),
        };

        // 1. Single identical Copied segment -> suggestion retained.
        let map_copied = SpanMap::new(
            header.clone(),
            vec![SpanSegment {
                gen_start: 8,
                gen_end: 13,
                orig_start: 8,
                orig_end: 13,
                kind: SegmentKind::Copied,
                anchor_start: 8,
            }],
        );
        assert!(map_copied.is_ok());
        let Ok(map_copied) = map_copied else {
            return;
        };

        let raw = RustcDiagnostic {
            level: DiagnosticLevel::Error,
            code: Some(String::from("E0425")),
            message: String::from("cannot find value `vlaue` in this scope"),
            spans: vec![RustcSpan {
                file_name: Some(String::from("gen.rs")),
                byte_start: 8,
                byte_end: 13,
                is_primary: true,
                label: Some(String::from("not found")),
                suggested_replacement: Some(String::from("value")),
                expansion: None,
            }],
            children: Vec::new(),
        };

        let mapped_copied =
            map_rustc_diagnostic_for_file(&raw, &map_copied, vr, rs, Some("gen.rs"));
        assert_eq!(
            mapped_copied.spans[0].suggestion.as_deref(),
            Some("value"),
            "single identical Copied segment must retain suggestion"
        );

        // 2. Opaque segment -> suggestion dropped and opaque note added.
        let map_opaque = SpanMap::new(
            header.clone(),
            vec![SpanSegment {
                gen_start: 8,
                gen_end: 13,
                orig_start: 8,
                orig_end: 13,
                kind: SegmentKind::Opaque,
                anchor_start: 8,
            }],
        );
        assert!(map_opaque.is_ok());
        let Ok(map_opaque) = map_opaque else {
            return;
        };
        let mapped_opaque =
            map_rustc_diagnostic_for_file(&raw, &map_opaque, vr, rs, Some("gen.rs"));
        assert!(mapped_opaque.spans[0].suggestion.is_none());
        assert!(!mapped_opaque.notes.is_empty());

        // 3. Rewritten segment -> suggestion dropped.
        let map_rewritten = SpanMap::new(
            header,
            vec![SpanSegment {
                gen_start: 8,
                gen_end: 13,
                orig_start: 8,
                orig_end: 13,
                kind: SegmentKind::Rewritten,
                anchor_start: 8,
            }],
        );
        assert!(map_rewritten.is_ok());
        let Ok(map_rewritten) = map_rewritten else {
            return;
        };
        let mapped_rewritten =
            map_rustc_diagnostic_for_file(&raw, &map_rewritten, vr, rs, Some("gen.rs"));
        assert!(mapped_rewritten.spans[0].suggestion.is_none());
    }

    #[test]
    fn cli_usage_and_help_exit_codes() {
        assert_eq!(run_cli(&[]), EXIT_USAGE);
        assert_eq!(run_cli(&[String::from("bogus")]), EXIT_USAGE);
        assert_eq!(run_cli(&[String::from("--help")]), EXIT_OK);
    }

    #[test]
    fn full_30_fixture_adversarial_conformance_gate_passes() {
        let report_res = run_all_fixtures();
        assert!(
            report_res.is_ok(),
            "run_all_fixtures failed: {report_res:?}"
        );
        let Ok(report) = report_res else {
            return;
        };

        for r in &report.receipts {
            assert!(
                r.passed(),
                "fixture {} [{}] failed: expected={}, actual={}, detail={:?}",
                r.fixture_id,
                r.category,
                r.expected_verdict,
                r.actual_verdict,
                r.failure_detail,
            );
            assert!(!r.span_evidence.temp_path_leak);
            assert!(!r.command.contains("vr_conf_"));
        }

        assert!(report.all_passed);
        assert_eq!(report.fixture_count, 30);
        assert_eq!(report.passed_count(), 30);

        let json1 = report.to_json();
        let json2 = report.to_json();
        assert_eq!(json1, json2);
        assert!(json1.is_ascii());
        assert!(!json1.contains("vr_conf_"));

        let md = report.to_markdown();
        assert!(md.is_ascii());
        assert!(md.contains("Scope Disclaimer"));
        assert!(!md.contains("vr_conf_"));
    }
}
