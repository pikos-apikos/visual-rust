use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

use vr_conformance::sha256::sha256_hex;
use vr_lower::{UnlowerError, Unlowerer};
use vr_spans::LineIndex;

pub const PINNED_UPSTREAM_REPO: &str = "https://github.com/pingdotgg/ts-rust";
pub const PINNED_UPSTREAM_COMMIT: &str = "91f3d021c4f1f102cebee704ac285e85ae0c8ff5";

pub const UPSTREAM_SCANNER_FILES: &[&str] = &[
    "crates/ts_goport/src/frontend/scanner/comment_ranges.rs",
    "crates/ts_goport/src/frontend/scanner/mod.rs",
    "crates/ts_goport/src/frontend/scanner/regexp.rs",
    "crates/ts_goport/src/frontend/scanner/scanner_ls.rs",
    "crates/ts_goport/src/frontend/scanner/scanner_p1.rs",
    "crates/ts_goport/src/frontend/scanner/scanner_p2.rs",
    "crates/ts_goport/src/frontend/scanner/unicode_properties.rs",
    "crates/ts_goport/src/scanner_util.rs",
    "crates/ts_goport/src/scanner_util/js_case_tables.rs",
    "crates/ts_goport/src/scanner_util/scanner_test.rs",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockerSummary {
    pub count: usize,
    pub lines: Vec<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileAuditReceipt {
    pub relative_path: String,
    pub bytes: usize,
    pub lines: usize,
    pub sha256: String,
    pub converted: bool,
    pub raw_vr3001_count: usize,
    pub blockers: BTreeMap<String, BlockerSummary>,
    pub cascade_note: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpstreamTestRun {
    pub name: String,
    pub command: String,
    pub success: bool,
    pub exit_code: Option<i32>,
    pub elapsed_ms: u64,
    pub summary_line: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpstreamAuditReport {
    pub repo: String,
    pub pinned_commit: String,
    pub observed_commit: String,
    pub commit_matches: bool,
    pub files_audited: usize,
    pub files_converted: usize,
    pub lossy_conversions: usize,
    pub total_bytes: usize,
    pub total_lines: usize,
    pub total_raw_vr3001: usize,
    pub aggregate_blockers: BTreeMap<String, usize>,
    pub files: Vec<FileAuditReceipt>,
    pub make_available: bool,
    pub jemalloc_note: String,
    pub baseline_tests: Vec<UpstreamTestRun>,
}

/// Runs the fail-closed unlower audit against a local checkout of `pingdotgg/ts-rust`.
///
/// # Errors
/// Returns an error if the upstream checkout is missing, unreadable, or does not match
/// `PINNED_UPSTREAM_COMMIT`.
fn read_bounded_upstream_file(path: &Path) -> std::io::Result<String> {
    use std::io::Read;
    const MAX_UPSTREAM_FILE_BYTES: u64 = 16 * 1024 * 1024;
    let meta = fs::metadata(path)?;
    if !meta.file_type().is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "not a regular file",
        ));
    }
    if meta.len() > MAX_UPSTREAM_FILE_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "upstream file exceeds maximum allowed size (16 MiB)",
        ));
    }
    let file = fs::File::open(path)?;
    let mut buf = Vec::new();
    file.take(MAX_UPSTREAM_FILE_BYTES + 1)
        .read_to_end(&mut buf)?;
    if (buf.len() as u64) > MAX_UPSTREAM_FILE_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "upstream file exceeds maximum allowed size (16 MiB)",
        ));
    }
    String::from_utf8(buf).map_err(|_| {
        std::io::Error::new(std::io::ErrorKind::InvalidData, "file is not valid UTF-8")
    })
}

pub fn run_upstream_audit(
    upstream_dir: &Path,
    run_tests: bool,
) -> Result<UpstreamAuditReport, String> {
    let observed_commit = read_git_head(upstream_dir)?;
    let commit_matches = observed_commit == PINNED_UPSTREAM_COMMIT;
    if !commit_matches {
        return Err(format!(
            "upstream HEAD mismatch: expected {PINNED_UPSTREAM_COMMIT}, found {observed_commit}"
        ));
    }

    let unlowerer = Unlowerer::new();
    let mut files = Vec::with_capacity(UPSTREAM_SCANNER_FILES.len());
    let mut aggregate_blockers: BTreeMap<String, usize> = BTreeMap::new();
    let mut files_converted = 0usize;
    let mut total_bytes = 0usize;
    let mut total_lines = 0usize;
    let mut total_raw_vr3001 = 0usize;

    for rel in UPSTREAM_SCANNER_FILES {
        let full_path = upstream_dir.join(rel);
        let src = read_bounded_upstream_file(&full_path)
            .map_err(|e| format!("failed to read upstream file {rel}: {e}"))?;
        let bytes = src.len();
        let line_count = src.lines().count();
        let hash = sha256_hex(src.as_bytes());
        total_bytes += bytes;
        total_lines += line_count;

        let line_index = LineIndex::new(&src);
        let (converted, raw_vr3001_count, blockers) = match unlowerer.unlower(&src) {
            Ok(_) => {
                files_converted += 1;
                (true, 0usize, BTreeMap::new())
            }
            Err(UnlowerError { diagnostics }) => {
                let mut per_class: BTreeMap<String, (usize, BTreeSet<usize>)> = BTreeMap::new();
                let mut vr3001_count = 0usize;
                for diag in &diagnostics {
                    if diag.code.as_deref() == Some("VR3001") {
                        vr3001_count += 1;
                    }
                    let class = classify_blocker(&diag.message);
                    let line = diag
                        .spans
                        .iter()
                        .find(|s| s.is_primary)
                        .or_else(|| diag.spans.first())
                        .map_or(1, |sp| line_index.line_col(&src, sp.span.start).line);
                    let entry = per_class
                        .entry(class.to_string())
                        .or_insert_with(|| (0, BTreeSet::new()));
                    entry.0 += 1;
                    entry.1.insert(line);
                    *aggregate_blockers.entry(class.to_string()).or_insert(0) += 1;
                }
                let summaries = per_class
                    .into_iter()
                    .map(|(k, (count, line_set))| {
                        (
                            k,
                            BlockerSummary {
                                count,
                                lines: line_set.into_iter().collect(),
                            },
                        )
                    })
                    .collect();
                (false, vr3001_count, summaries)
            }
        };

        total_raw_vr3001 += raw_vr3001_count;
        files.push(FileAuditReceipt {
            relative_path: (*rel).to_string(),
            bytes,
            lines: line_count,
            sha256: hash,
            converted,
            raw_vr3001_count,
            blockers,
            cascade_note: String::from(
                "Counts include parser-recovery cascades after initial unsupported constructs; \
                 fail-closed status is exact (0 lossy conversions).",
            ),
        });
    }

    let make_available = Command::new("make")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success());

    let jemalloc_note = if make_available {
        String::from(
            "`make` is present; baseline tests still run with `--no-default-features` for \
             portable, reproducible execution without jemalloc build overhead.",
        )
    } else {
        String::from(
            "`make` is absent on this host; default `ts_goport` jemalloc feature requires `make`, \
             so unmodified upstream baseline tests run with `--no-default-features`.",
        )
    };

    let mut baseline_tests = Vec::new();
    if run_tests {
        baseline_tests.push(run_cargo_test(
            upstream_dir,
            "go_baselines_scanner_parser",
            &[
                "test",
                "-p",
                "ts_goport",
                "--no-default-features",
                "--test",
                "go_baselines",
                "units_emit::scanner_parser",
            ],
            "cargo test -p ts_goport --no-default-features --test go_baselines units_emit::scanner_parser",
        )?);
        baseline_tests.push(run_cargo_test(
            upstream_dir,
            "ts_goport_lib",
            &["test", "-p", "ts_goport", "--no-default-features", "--lib"],
            "cargo test -p ts_goport --no-default-features --lib",
        )?);
    }

    Ok(UpstreamAuditReport {
        repo: PINNED_UPSTREAM_REPO.to_string(),
        pinned_commit: PINNED_UPSTREAM_COMMIT.to_string(),
        observed_commit,
        commit_matches,
        files_audited: files.len(),
        files_converted,
        lossy_conversions: 0,
        total_bytes,
        total_lines,
        total_raw_vr3001,
        aggregate_blockers,
        files,
        make_available,
        jemalloc_note,
        baseline_tests,
    })
}

fn read_git_head(upstream_dir: &Path) -> Result<String, String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(upstream_dir)
        .arg("rev-parse")
        .arg("HEAD")
        .output()
        .map_err(|e| format!("failed to run git rev-parse HEAD in upstream checkout: {e}"))?;
    if !output.status.success() {
        return Err(String::from(
            "git rev-parse HEAD failed in upstream checkout",
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn run_cargo_test(
    upstream_dir: &Path,
    name: &str,
    args: &[&str],
    symbolic_cmd: &str,
) -> Result<UpstreamTestRun, String> {
    let start = Instant::now();
    let output = Command::new("cargo")
        .current_dir(upstream_dir)
        .args(args)
        .output()
        .map_err(|e| format!("failed to invoke cargo test ({name}): {e}"))?;
    let elapsed_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let summary_line = stdout
        .lines()
        .rev()
        .find(|line| line.starts_with("test result:"))
        .unwrap_or("no test result summary line")
        .trim()
        .to_string();

    Ok(UpstreamTestRun {
        name: name.to_string(),
        command: format!("(in <upstream-checkout>) {symbolic_cmd}"),
        success: output.status.success(),
        exit_code: output.status.code(),
        elapsed_ms,
        summary_line,
    })
}

/// Maps a `VR3001` diagnostic message to a standardized blocker class.
#[must_use]
pub fn classify_blocker(message: &str) -> &'static str {
    if message.contains("`crate`") && message.contains("collides with Visual Rust keyword") {
        "crate_path_keyword_collision"
    } else if message.contains("collides with Visual Rust keyword") {
        "ident_keyword_collision"
    } else if message.contains("grouped") || message.contains("glob `use`") {
        "grouped_glob_use_tree"
    } else if message.contains("`static`") {
        "static_table_item"
    } else if message.contains("`const`") && !message.contains("const generics") {
        "const_table_item"
    } else if message.contains("const generics") {
        "const_generics"
    } else if message.contains("byte") && message.contains("literal") {
        "byte_literal"
    } else if message.contains("`as` casts") {
        "as_numeric_cast"
    } else if message.contains("anonymous lifetime") {
        "anonymous_lifetime"
    } else if message.contains("tail expression") {
        "implicit_tail_expression"
    } else if message.contains("match arm") {
        "expr_bodied_match_arm"
    } else if message.contains("`pub(")
        || message.contains("pub(super)")
        || message.contains("visibility")
    {
        "pub_restricted_visibility"
    } else if message.contains("`mod`") {
        "unsupported_mod_item"
    } else if message.contains("`break`")
        || message.contains("`continue`")
        || message.contains("`loop`")
        || message.contains("`if let`")
    {
        "unsupported_control_flow"
    } else if message.contains("`unsafe`") || message.contains("raw pointer") {
        "unsafe_or_raw_pointer"
    } else {
        "other_unsupported_rust_or_cascade"
    }
}
