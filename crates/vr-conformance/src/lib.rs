#![forbid(unsafe_code)]

pub mod fixtures;
pub mod oracle;
pub mod report;
pub mod runner;
pub mod sha256;

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use crate::fixtures::{default_fixtures_dir, load_fixtures_from_dir};
use crate::oracle::evaluate_fixture;
use crate::report::ConformanceReport;
use crate::runner::rustc_version;

pub const EXIT_OK: i32 = 0;
pub const EXIT_FAILURE: i32 = 1;
pub const EXIT_USAGE: i32 = 2;

/// Runs all auto-discovered conformance fixtures from the default fixtures directory.
///
/// # Errors
/// Returns an error if fixture discovery fails or `rustc --version` cannot be invoked.
pub fn run_all_fixtures() -> Result<ConformanceReport, String> {
    run_fixtures_in_dir(&default_fixtures_dir())
}

/// Runs all auto-discovered conformance fixtures from `fixtures_dir`.
///
/// # Errors
/// Returns an error if fixture discovery fails or `rustc --version` cannot be invoked.
pub fn run_fixtures_in_dir(fixtures_dir: &Path) -> Result<ConformanceReport, String> {
    let loaded = load_fixtures_from_dir(fixtures_dir)?;
    let ver = rustc_version()?;
    let receipts = loaded
        .iter()
        .map(|fixture| evaluate_fixture(fixture, &ver))
        .collect();
    Ok(ConformanceReport::from_receipts(ver, &loaded, receipts))
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct RunArgs {
    fixtures_dir: Option<PathBuf>,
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

    let mut fixtures_dir: Option<PathBuf> = None;
    let mut json = false;
    let mut markdown_path: Option<PathBuf> = None;
    let mut idx = 1usize;
    while idx < args.len() {
        match args[idx].as_str() {
            "--fixtures-dir" => {
                let Some(path) = args.get(idx + 1) else {
                    return Err(String::from("--fixtures-dir requires a directory path"));
                };
                fixtures_dir = Some(PathBuf::from(path));
                idx += 2;
            }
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
        fixtures_dir,
        json,
        markdown_path,
    }))
}

fn atomic_write_report(path: &Path, content: &[u8]) -> std::io::Result<()> {
    if let Ok(meta) = fs::symlink_metadata(path)
        && meta.file_type().is_symlink()
    {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "refusing to overwrite symlink",
        ));
    }
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let pid = std::process::id();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    for attempt in 0u64..64 {
        let tmp = parent.join(format!(".vr_conf_tmp_{pid}_{nanos}_{attempt}"));
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
        {
            Ok(mut f) => {
                if let Err(err) = f.write_all(content).and_then(|()| f.sync_all()) {
                    let _ = fs::remove_file(&tmp);
                    return Err(err);
                }
                drop(f);
                if let Err(err) = fs::rename(&tmp, path) {
                    let _ = fs::remove_file(&tmp);
                    return Err(err);
                }
                return Ok(());
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "failed to allocate unique temp file",
    ))
}

fn print_usage<W: std::io::Write>(mut out: W) {
    let _ = writeln!(
        out,
        "Usage: vr-conformance run [--fixtures-dir <dir>] [--json] [--markdown <path>]\n\n\
         Adversarial differential conformance gate for Visual Rust (.vr <-> .rs).\n\n\
         Options:\n  \
           --fixtures-dir <dir>  Load fixtures from <dir> instead of default fixtures/\n  \
           --json                Emit deterministic JSON report to stdout\n  \
           --markdown <path>     Write pure-ASCII Markdown report to <path>\n  \
           -h, --help            Show this help message"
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

    let target_dir = parsed.fixtures_dir.unwrap_or_else(default_fixtures_dir);
    let report = match run_fixtures_in_dir(&target_dir) {
        Ok(rep) => rep,
        Err(err) => {
            let _ = writeln!(std::io::stderr(), "error: {err}");
            return EXIT_FAILURE;
        }
    };

    if let Some(md_path) = &parsed.markdown_path {
        let md = report.to_markdown();
        if let Err(err) = atomic_write_report(md_path, md.as_bytes()) {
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
    use std::collections::BTreeSet;
    use std::fs;
    use std::path::Path;

    use vr_spans::{
        DiagnosticLevel, RustcDiagnostic, RustcSpan, SPAN_MAP_SCHEMA_VERSION, SegmentKind, SpanMap,
        SpanMapHeader, SpanSegment, map_rustc_diagnostic_for_file,
    };

    use crate::fixtures::{FixtureKind, default_fixtures_dir, load_fixtures_from_dir};
    use crate::runner::TempWorkspace;
    use crate::{EXIT_OK, EXIT_USAGE, run_all_fixtures, run_cli, run_fixtures_in_dir};

    #[test]
    fn fixture_taxonomy_counts_and_categories_match_contract() {
        let loaded_res = load_fixtures_from_dir(&default_fixtures_dir());
        assert!(loaded_res.is_ok(), "discovery failed: {loaded_res:?}");
        let Ok(loaded) = loaded_res else {
            return;
        };

        assert!(loaded.len() >= 30);

        let mut ids = BTreeSet::new();
        let mut categories = BTreeSet::new();
        let mut pos = 0usize;
        let mut neg_compile = 0usize;
        let mut neg_unlower = 0usize;

        for f in &loaded {
            assert!(ids.insert(f.id.as_str()), "duplicate fixture id {}", f.id);
            categories.insert(f.category.as_str());
            match f.kind {
                FixtureKind::Positive { .. } => pos += 1,
                FixtureKind::NegativeCompile { .. } => neg_compile += 1,
                FixtureKind::NegativeUnlower { .. } => neg_unlower += 1,
            }
        }

        assert!(pos >= 11);
        assert!(neg_compile >= 8);
        assert!(neg_unlower >= 11);
        assert!(neg_compile + neg_unlower >= 15);
        assert!(categories.len() >= 12);
    }

    #[test]
    fn disk_c08_fixtures_contain_real_utf8_and_non_c08_and_src_are_ascii() {
        let dir = default_fixtures_dir();
        let loaded_res = load_fixtures_from_dir(&dir);
        assert!(loaded_res.is_ok(), "discovery failed: {loaded_res:?}");
        let Ok(loaded) = loaded_res else {
            return;
        };

        let mut c08_count = 0usize;
        for f in &loaded {
            let fdir = dir.join(&f.dir_name);
            let exp_bytes = fs::read(fdir.join("expected.json")).unwrap_or_default();
            assert!(
                exp_bytes.is_ascii(),
                "expected.json in {} must be pure ASCII",
                f.dir_name
            );

            let is_c08 = f.category == "C08_utf8_multibyte_spans";
            if is_c08 {
                c08_count += 1;
                let vr_bytes = fs::read(fdir.join("source.vr")).unwrap_or_default();
                let rs_bytes = fs::read(fdir.join("reference.rs")).unwrap_or_default();
                assert!(
                    !vr_bytes.is_ascii(),
                    "C08 fixture {} source.vr must contain real multibyte UTF-8 on disk",
                    f.dir_name
                );
                assert!(
                    !rs_bytes.is_ascii(),
                    "C08 fixture {} reference.rs must contain real multibyte UTF-8 on disk",
                    f.dir_name
                );
            } else {
                let rs_bytes = fs::read(fdir.join("reference.rs")).unwrap_or_default();
                assert!(
                    rs_bytes.is_ascii(),
                    "non-C08 fixture {} reference.rs must be pure ASCII",
                    f.dir_name
                );
                let vr_path = fdir.join("source.vr");
                if vr_path.exists() {
                    let vr_bytes = fs::read(&vr_path).unwrap_or_default();
                    assert!(
                        vr_bytes.is_ascii(),
                        "non-C08 fixture {} source.vr must be pure ASCII",
                        f.dir_name
                    );
                }
            }
        }
        assert!(c08_count >= 2);

        // Verify all Rust source files in vr-conformance/src are pure ASCII.
        let src_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        if let Ok(entries) = fs::read_dir(&src_dir) {
            for entry in entries.flatten() {
                if entry.path().extension().and_then(|e| e.to_str()) == Some("rs") {
                    let bytes = fs::read(entry.path()).unwrap_or_default();
                    assert!(
                        bytes.is_ascii(),
                        "source file {} must be pure ASCII",
                        entry.path().display()
                    );
                }
            }
        }
    }

    #[test]
    fn auto_discovers_synthetic_fixture_in_custom_fixtures_dir_without_code_changes() {
        let ws_res = TempWorkspace::new("vr_conf_autodiscover");
        assert!(ws_res.is_ok());
        let Ok(ws) = ws_res else {
            return;
        };

        let synth = ws.path().join("P99_synthetic_addition");
        assert!(fs::create_dir_all(&synth).is_ok());
        assert!(
            fs::write(
                synth.join("source.vr"),
                "Sub main()\n    Dim total: i32 = 20 + 22\n    println!(\"{}\", total)\nEnd Sub\n",
            )
            .is_ok()
        );
        assert!(
            fs::write(
                synth.join("reference.rs"),
                "fn main() {\n    let total: i32 = 20 + 22;\n    println!(\"{}\", total);\n}\n",
            )
            .is_ok()
        );
        assert!(
            fs::write(
                synth.join("expected.json"),
                "{\n  \"id\": \"P99\",\n  \"category\": \"C99_synthetic_autodiscovery\",\n  \"description\": \"Synthetic auto-discovered fixture\",\n  \"kind\": \"positive\",\n  \"expected_verdict\": \"compile_run_match\",\n  \"expected_exit_code\": 0\n}\n",
            )
            .is_ok()
        );

        let report_res = run_fixtures_in_dir(ws.path());
        assert!(
            report_res.is_ok(),
            "custom fixtures-dir run failed: {report_res:?}"
        );
        let Ok(report) = report_res else {
            return;
        };
        assert!(report.all_passed);
        assert_eq!(report.fixture_count, 1);
        assert_eq!(report.receipts[0].fixture_id, "P99");
        assert_eq!(report.receipts[0].category, "C99_synthetic_autodiscovery");
        assert!(report.receipts[0].passed());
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
    fn fail_closed_loader_rejects_malformed_manifests_and_invalid_layouts() {
        // 1. Missing expected.json
        if let Ok(ws) = TempWorkspace::new("vr_conf_neg_missing_json") {
            let d = ws.path().join("P01_missing");
            assert!(fs::create_dir_all(&d).is_ok());
            assert!(fs::write(d.join("reference.rs"), "fn main() {}\n").is_ok());
            assert!(load_fixtures_from_dir(ws.path()).is_err());
        }

        // 2. Missing reference.rs
        if let Ok(ws) = TempWorkspace::new("vr_conf_neg_missing_rs") {
            let d = ws.path().join("P01_missing_rs");
            assert!(fs::create_dir_all(&d).is_ok());
            assert!(fs::write(d.join("source.vr"), "Sub main()\nEnd Sub\n").is_ok());
            assert!(
                fs::write(
                    d.join("expected.json"),
                    "{\"id\":\"P01\",\"category\":\"C01\",\"description\":\"d\",\"kind\":\"positive\",\"expected_verdict\":\"compile_run_match\",\"expected_exit_code\":0}\n",
                )
                .is_ok()
            );
            assert!(load_fixtures_from_dir(ws.path()).is_err());
        }

        // 3. Missing source.vr on positive fixture
        if let Ok(ws) = TempWorkspace::new("vr_conf_neg_missing_vr") {
            let d = ws.path().join("P01_missing_vr");
            assert!(fs::create_dir_all(&d).is_ok());
            assert!(fs::write(d.join("reference.rs"), "fn main() {}\n").is_ok());
            assert!(
                fs::write(
                    d.join("expected.json"),
                    "{\"id\":\"P01\",\"category\":\"C01\",\"description\":\"d\",\"kind\":\"positive\",\"expected_verdict\":\"compile_run_match\",\"expected_exit_code\":0}\n",
                )
                .is_ok()
            );
            assert!(load_fixtures_from_dir(ws.path()).is_err());
        }

        // 4. Malformed JSON and over-deep JSON nesting
        if let Ok(ws) = TempWorkspace::new("vr_conf_neg_bad_json") {
            let d = ws.path().join("U01_bad");
            assert!(fs::create_dir_all(&d).is_ok());
            assert!(fs::write(d.join("reference.rs"), "unsafe fn f() {}\n").is_ok());
            assert!(fs::write(d.join("expected.json"), "{ not valid json").is_ok());
            assert!(load_fixtures_from_dir(ws.path()).is_err());

            let deep = format!("{}{}", "[".repeat(80), "]".repeat(80));
            assert!(fs::write(d.join("expected.json"), deep).is_ok());
            assert!(load_fixtures_from_dir(ws.path()).is_err());
        }

        // 5. Duplicate fixture IDs
        if let Ok(ws) = TempWorkspace::new("vr_conf_neg_dup_id") {
            for name in ["U01_a", "U01_b"] {
                let d = ws.path().join(name);
                assert!(fs::create_dir_all(&d).is_ok());
                assert!(fs::write(d.join("reference.rs"), "unsafe fn f() {}\n").is_ok());
                assert!(
                    fs::write(
                        d.join("expected.json"),
                        "{\"id\":\"U01\",\"category\":\"C11\",\"description\":\"d\",\"kind\":\"negative_unlower\",\"expected_verdict\":\"fail_closed_unlower\",\"expected_code\":\"VR3001\",\"expected_token\":\"unsafe\",\"error_class\":\"unsupported_unsafe\"}\n",
                    )
                    .is_ok()
                );
            }
            assert!(load_fixtures_from_dir(ws.path()).is_err());
        }

        // 6. Unexpected source.vr on negative_unlower
        if let Ok(ws) = TempWorkspace::new("vr_conf_neg_unexpected_vr") {
            let d = ws.path().join("U01_extra_vr");
            assert!(fs::create_dir_all(&d).is_ok());
            assert!(fs::write(d.join("reference.rs"), "unsafe fn f() {}\n").is_ok());
            assert!(fs::write(d.join("source.vr"), "Sub main()\nEnd Sub\n").is_ok());
            assert!(
                fs::write(
                    d.join("expected.json"),
                    "{\"id\":\"U01\",\"category\":\"C11\",\"description\":\"d\",\"kind\":\"negative_unlower\",\"expected_verdict\":\"fail_closed_unlower\",\"expected_code\":\"VR3001\",\"expected_token\":\"unsafe\",\"error_class\":\"unsupported_unsafe\"}\n",
                )
                .is_ok()
            );
            assert!(load_fixtures_from_dir(ws.path()).is_err());
        }

        // 7. Non-ASCII expected.json
        if let Ok(ws) = TempWorkspace::new("vr_conf_neg_non_ascii_json") {
            let d = ws.path().join("U01_non_ascii");
            assert!(fs::create_dir_all(&d).is_ok());
            assert!(fs::write(d.join("reference.rs"), "unsafe fn f() {}\n").is_ok());
            assert!(
                fs::write(
                    d.join("expected.json"),
                    "{\"id\":\"U01\",\"category\":\"C11\",\"description\":\"caf\u{00E9}\",\"kind\":\"negative_unlower\",\"expected_verdict\":\"fail_closed_unlower\",\"expected_code\":\"VR3001\",\"expected_token\":\"unsafe\",\"error_class\":\"unsupported_unsafe\"}\n",
                )
                .is_ok()
            );
            assert!(load_fixtures_from_dir(ws.path()).is_err());
        }

        // 8. Invalid/mismatched expected_verdict and empty required string
        if let Ok(ws) = TempWorkspace::new("vr_conf_neg_bad_verdict") {
            let d = ws.path().join("U01_bad_verdict");
            assert!(fs::create_dir_all(&d).is_ok());
            assert!(fs::write(d.join("reference.rs"), "unsafe fn f() {}\n").is_ok());
            assert!(
                fs::write(
                    d.join("expected.json"),
                    "{\"id\":\"U01\",\"category\":\"C11\",\"description\":\"d\",\"kind\":\"negative_unlower\",\"expected_verdict\":\"bogus_verdict\",\"expected_code\":\"VR3001\",\"expected_token\":\"unsafe\",\"error_class\":\"unsupported_unsafe\"}\n",
                )
                .is_ok()
            );
            assert!(load_fixtures_from_dir(ws.path()).is_err());

            assert!(
                fs::write(
                    d.join("expected.json"),
                    "{\"id\":\"\",\"category\":\"C11\",\"description\":\"d\",\"kind\":\"negative_unlower\",\"expected_verdict\":\"fail_closed_unlower\",\"expected_code\":\"VR3001\",\"expected_token\":\"unsafe\",\"error_class\":\"unsupported_unsafe\"}\n",
                )
                .is_ok()
            );
            assert!(load_fixtures_from_dir(ws.path()).is_err());

            // prefix.rs on non-positive fixture must fail closed.
            assert!(
                fs::write(
                    d.join("expected.json"),
                    "{\"id\":\"U01\",\"category\":\"C11\",\"description\":\"d\",\"kind\":\"negative_unlower\",\"expected_verdict\":\"fail_closed_unlower\",\"expected_code\":\"VR3001\",\"expected_token\":\"unsafe\",\"error_class\":\"unsupported_unsafe\"}\n",
                )
                .is_ok()
            );
            assert!(fs::write(d.join("prefix.rs"), "mod m {\n").is_ok());
            assert!(load_fixtures_from_dir(ws.path()).is_err());
        }
    }

    #[test]
    fn full_default_corpus_adversarial_conformance_gate_passes() {
        let loaded_res = load_fixtures_from_dir(&default_fixtures_dir());
        assert!(loaded_res.is_ok(), "discovery failed: {loaded_res:?}");
        let Ok(loaded) = loaded_res else {
            return;
        };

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
        assert!(report.fixture_count >= 30);
        assert_eq!(report.fixture_count, loaded.len());
        assert_eq!(report.passed_count(), loaded.len());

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
