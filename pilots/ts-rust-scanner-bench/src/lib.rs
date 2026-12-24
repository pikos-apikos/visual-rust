#![forbid(unsafe_code)]

pub mod audit;
pub mod bench;
pub mod corpus;
pub mod report;

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use crate::audit::run_upstream_audit;
use crate::bench::run_kernel_pilot;
use crate::report::{PILOT_SCHEMA_VERSION, PilotReport};

pub const EXIT_OK: i32 = 0;
pub const EXIT_FAILURE: i32 = 1;
pub const EXIT_USAGE: i32 = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Command {
    Help,
    Audit {
        upstream: PathBuf,
        json: bool,
        tests: bool,
    },
    Kernel {
        json: bool,
        markdown: Option<PathBuf>,
        receipt: Option<PathBuf>,
    },
    All {
        upstream: PathBuf,
        receipt: PathBuf,
        markdown: PathBuf,
    },
}

fn parse_args(args: &[String]) -> Result<Command, String> {
    if args.is_empty() {
        return Err(String::from(
            "missing subcommand (expected `audit`, `kernel`, or `all`)",
        ));
    }
    match args[0].as_str() {
        "-h" | "--help" | "help" => Ok(Command::Help),
        "audit" => parse_audit_args(&args[1..]),
        "kernel" => parse_kernel_args(&args[1..]),
        "all" => parse_all_args(&args[1..]),
        other => Err(format!(
            "unknown subcommand `{other}` (expected `audit`, `kernel`, or `all`)"
        )),
    }
}

fn parse_audit_args(args: &[String]) -> Result<Command, String> {
    let mut upstream: Option<PathBuf> = None;
    let mut json = false;
    let mut tests = false;
    let mut idx = 0usize;
    while idx < args.len() {
        match args[idx].as_str() {
            "--upstream" => {
                let Some(dir) = args.get(idx + 1) else {
                    return Err(String::from("--upstream requires a directory path"));
                };
                upstream = Some(PathBuf::from(dir));
                idx += 2;
            }
            "--json" => {
                json = true;
                idx += 1;
            }
            "--tests" => {
                tests = true;
                idx += 1;
            }
            "-h" | "--help" => return Ok(Command::Help),
            flag => return Err(format!("unknown argument `{flag}` for `audit`")),
        }
    }
    let Some(upstream) = upstream else {
        return Err(String::from("`audit` requires `--upstream <dir>`"));
    };
    Ok(Command::Audit {
        upstream,
        json,
        tests,
    })
}

fn parse_kernel_args(args: &[String]) -> Result<Command, String> {
    let mut json = false;
    let mut markdown: Option<PathBuf> = None;
    let mut receipt: Option<PathBuf> = None;
    let mut idx = 0usize;
    while idx < args.len() {
        match args[idx].as_str() {
            "--json" => {
                json = true;
                idx += 1;
            }
            "--markdown" => {
                let Some(path) = args.get(idx + 1) else {
                    return Err(String::from("--markdown requires a file path"));
                };
                markdown = Some(PathBuf::from(path));
                idx += 2;
            }
            "--receipt" => {
                let Some(path) = args.get(idx + 1) else {
                    return Err(String::from("--receipt requires a file path"));
                };
                receipt = Some(PathBuf::from(path));
                idx += 2;
            }
            "-h" | "--help" => return Ok(Command::Help),
            flag => return Err(format!("unknown argument `{flag}` for `kernel`")),
        }
    }
    Ok(Command::Kernel {
        json,
        markdown,
        receipt,
    })
}

fn parse_all_args(args: &[String]) -> Result<Command, String> {
    let mut upstream: Option<PathBuf> = None;
    let mut receipt: Option<PathBuf> = None;
    let mut markdown: Option<PathBuf> = None;
    let mut idx = 0usize;
    while idx < args.len() {
        match args[idx].as_str() {
            "--upstream" => {
                let Some(dir) = args.get(idx + 1) else {
                    return Err(String::from("--upstream requires a directory path"));
                };
                upstream = Some(PathBuf::from(dir));
                idx += 2;
            }
            "--receipt" => {
                let Some(path) = args.get(idx + 1) else {
                    return Err(String::from("--receipt requires a file path"));
                };
                receipt = Some(PathBuf::from(path));
                idx += 2;
            }
            "--markdown" => {
                let Some(path) = args.get(idx + 1) else {
                    return Err(String::from("--markdown requires a file path"));
                };
                markdown = Some(PathBuf::from(path));
                idx += 2;
            }
            "-h" | "--help" => return Ok(Command::Help),
            flag => return Err(format!("unknown argument `{flag}` for `all`")),
        }
    }
    let Some(upstream) = upstream else {
        return Err(String::from("`all` requires `--upstream <dir>`"));
    };
    let Some(receipt) = receipt else {
        return Err(String::from("`all` requires `--receipt <json>`"));
    };
    let Some(markdown) = markdown else {
        return Err(String::from("`all` requires `--markdown <md>`"));
    };
    Ok(Command::All {
        upstream,
        receipt,
        markdown,
    })
}

fn print_usage<W: std::io::Write>(mut out: W) {
    let _ = writeln!(
        out,
        "Usage:\n  \
           vr-pilot-ts audit --upstream <dir> [--json] [--tests]\n  \
           vr-pilot-ts kernel [--json] [--markdown <path>] [--receipt <path>]\n  \
           vr-pilot-ts all --upstream <dir> --receipt <json> --markdown <md>\n\n\
         Authoritative Visual Rust (.vr) TypeScript scanner pilot audit & benchmark runner."
    );
}

fn write_output_file(path: &Path, content: &str) -> Result<(), String> {
    if let Ok(meta) = fs::symlink_metadata(path)
        && meta.file_type().is_symlink()
    {
        return Err(format!("refusing to overwrite symlink {}", path.display()));
    }
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create directory for {}: {e}", path.display()))?;
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    let pid = std::process::id();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    for attempt in 0u64..64 {
        let tmp = parent.join(format!(".vr_pilot_tmp_{pid}_{nanos}_{attempt}"));
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
        {
            Ok(mut f) => {
                if let Err(e) = f.write_all(content.as_bytes()).and_then(|()| f.sync_all()) {
                    let _ = fs::remove_file(&tmp);
                    return Err(format!("failed to write {}: {e}", path.display()));
                }
                drop(f);
                if let Err(e) = fs::rename(&tmp, path) {
                    let _ = fs::remove_file(&tmp);
                    return Err(format!("failed to rename into {}: {e}", path.display()));
                }
                return Ok(());
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                return Err(format!(
                    "failed to create temp file for {}: {e}",
                    path.display()
                ));
            }
        }
    }
    Err(format!(
        "failed to allocate temp file for {}",
        path.display()
    ))
}

/// CLI entrypoint returning structured exit code (`0` ok, `1` error/fail, `2` usage).
pub fn run_cli(args: &[String]) -> i32 {
    let cmd = match parse_args(args) {
        Ok(c) => c,
        Err(msg) => {
            let mut stderr = std::io::stderr();
            let _ = writeln!(stderr, "error: {msg}");
            print_usage(&mut stderr);
            return EXIT_USAGE;
        }
    };

    match cmd {
        Command::Help => {
            print_usage(std::io::stdout());
            EXIT_OK
        }
        Command::Audit {
            upstream,
            json,
            tests,
        } => match run_upstream_audit(&upstream, tests) {
            Ok(audit) => {
                let report = PilotReport {
                    schema_version: PILOT_SCHEMA_VERSION,
                    audit: Some(audit.clone()),
                    kernel: None,
                };
                if json {
                    let _ = write!(std::io::stdout(), "{}", report.to_json());
                } else {
                    let _ = writeln!(
                        std::io::stdout(),
                        "vr-pilot-ts audit: {}/{} files converted (0 lossy), {} raw VR3001 diagnostics across {} lines",
                        audit.files_converted,
                        audit.files_audited,
                        audit.total_raw_vr3001,
                        audit.total_lines,
                    );
                }
                EXIT_OK
            }
            Err(err) => {
                let _ = writeln!(std::io::stderr(), "error: {err}");
                EXIT_FAILURE
            }
        },
        Command::Kernel {
            json,
            markdown,
            receipt,
        } => match run_kernel_pilot(true) {
            Ok(kernel) => {
                let ok = kernel.all_correctness_passed
                    && kernel.all_modules_deterministic
                    && kernel.all_modules_r2_idempotent
                    && kernel.all_modules_r3_stable
                    && kernel.benchmarks.iter().all(|b| b.checksum_match);
                let report = PilotReport {
                    schema_version: PILOT_SCHEMA_VERSION,
                    audit: None,
                    kernel: Some(kernel.clone()),
                };
                if let Some(ref p) = receipt
                    && let Err(err) = write_output_file(p, &report.to_json())
                {
                    let _ = writeln!(std::io::stderr(), "error: {err}");
                    return EXIT_FAILURE;
                }
                if let Some(ref p) = markdown
                    && let Err(err) = write_output_file(p, &report.to_markdown())
                {
                    let _ = writeln!(std::io::stderr(), "error: {err}");
                    return EXIT_FAILURE;
                }
                if json {
                    let _ = write!(std::io::stdout(), "{}", report.to_json());
                } else {
                    let _ = writeln!(
                        std::io::stdout(),
                        "vr-pilot-ts kernel: modules={}/9 R2={} R3={} correctness={}/{} benchmarks={}",
                        kernel.modules.len(),
                        kernel.all_modules_r2_idempotent,
                        kernel.all_modules_r3_stable,
                        kernel
                            .correctness
                            .iter()
                            .filter(|c| c.byte_identical_output && c.exit_codes_zero)
                            .count(),
                        kernel.correctness.len(),
                        kernel.benchmarks.len(),
                    );
                }
                if ok { EXIT_OK } else { EXIT_FAILURE }
            }
            Err(err) => {
                let _ = writeln!(std::io::stderr(), "error: {err}");
                EXIT_FAILURE
            }
        },
        Command::All {
            upstream,
            receipt,
            markdown,
        } => {
            let audit = match run_upstream_audit(&upstream, true) {
                Ok(a) => a,
                Err(err) => {
                    let _ = writeln!(std::io::stderr(), "error: {err}");
                    return EXIT_FAILURE;
                }
            };
            let kernel = match run_kernel_pilot(true) {
                Ok(k) => k,
                Err(err) => {
                    let _ = writeln!(std::io::stderr(), "error: {err}");
                    return EXIT_FAILURE;
                }
            };
            let ok = audit.commit_matches
                && kernel.all_correctness_passed
                && kernel.all_modules_deterministic
                && kernel.all_modules_r2_idempotent
                && kernel.all_modules_r3_stable
                && kernel.benchmarks.iter().all(|b| b.checksum_match);
            let report = PilotReport {
                schema_version: PILOT_SCHEMA_VERSION,
                audit: Some(audit.clone()),
                kernel: Some(kernel.clone()),
            };
            if let Err(err) = write_output_file(&receipt, &report.to_json()) {
                let _ = writeln!(std::io::stderr(), "error: {err}");
                return EXIT_FAILURE;
            }
            if let Err(err) = write_output_file(&markdown, &report.to_markdown()) {
                let _ = writeln!(std::io::stderr(), "error: {err}");
                return EXIT_FAILURE;
            }
            let _ = writeln!(
                std::io::stdout(),
                "vr-pilot-ts all: audit={}/{} converted ({} VR3001), tests={}/{} pass, modules={}/9 R2/R3, kernel={}/{} byte-identical, benches={}",
                audit.files_converted,
                audit.files_audited,
                audit.total_raw_vr3001,
                audit.baseline_tests.iter().filter(|t| t.success).count(),
                audit.baseline_tests.len(),
                kernel.modules.len(),
                kernel
                    .correctness
                    .iter()
                    .filter(|c| c.byte_identical_output && c.exit_codes_zero)
                    .count(),
                kernel.correctness.len(),
                kernel.benchmarks.len(),
            );
            if ok { EXIT_OK } else { EXIT_FAILURE }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::bench::{lower_and_verify_authoritative_modules, run_kernel_pilot};
    use crate::corpus::{correctness_snippets, generate_corpus_cases};
    use crate::report::{PILOT_SCHEMA_VERSION, PilotReport};
    use crate::{EXIT_OK, EXIT_USAGE, run_cli};

    #[test]
    fn corpus_generation_is_deterministic_and_hits_exact_byte_sizes() {
        let c1 = generate_corpus_cases();
        let c2 = generate_corpus_cases();
        assert_eq!(c1.len(), 15);
        assert_eq!(c1, c2);

        let mut saw_utf8_corpus = false;
        for case in &c1 {
            assert_eq!(case.content.len(), case.target_bytes);
            if case.family == "unicode" {
                assert!(!case.content.is_ascii());
                saw_utf8_corpus = true;
            }
        }
        assert!(saw_utf8_corpus);

        let snips = correctness_snippets();
        assert_eq!(snips.len(), 8);
        assert!(
            snips
                .iter()
                .any(|s| s.id == "unicode_idents" && !s.content.is_ascii())
        );
    }

    #[test]
    fn all_nine_authoritative_vr_modules_satisfy_determinism_r2_and_r3() {
        let res = lower_and_verify_authoritative_modules();
        assert!(res.is_ok(), "module verification failed: {res:?}");
        let Ok((modules, _)) = res else {
            return;
        };
        assert_eq!(modules.len(), 9);
        for m in &modules {
            assert!(
                m.lowering_deterministic,
                "{} not deterministic",
                m.module_name
            );
            assert!(m.r2_formatter_idempotent, "{} failed R2", m.module_name);
            assert!(m.r3_roundtrip_stable, "{} failed R3", m.module_name);
        }
    }

    #[test]
    fn isolated_vr_and_reference_binaries_match_on_all_23_correctness_cases() {
        let res = run_kernel_pilot(false);
        assert!(res.is_ok(), "kernel pilot failed: {res:?}");
        let Ok(kernel) = res else {
            return;
        };
        assert!(kernel.all_correctness_passed);
        assert_eq!(kernel.correctness.len(), 23);
        for c in &kernel.correctness {
            assert!(c.byte_identical_output, "case {} diverged", c.id);
            assert!(c.exit_codes_zero, "case {} non-zero exit", c.id);
            assert!(c.token_count > 0, "case {} zero tokens", c.id);
        }

        let report = PilotReport {
            schema_version: PILOT_SCHEMA_VERSION,
            audit: None,
            kernel: Some(kernel),
        };
        let json = report.to_json();
        let md = report.to_markdown();
        assert!(json.is_ascii());
        assert!(md.is_ascii());
        assert!(!json.contains("vr_pilot_ts_"));
        assert!(!md.contains("vr_pilot_ts_"));
    }

    #[test]
    fn cli_usage_and_help_exit_codes() {
        assert_eq!(run_cli(&[]), EXIT_USAGE);
        assert_eq!(run_cli(&[String::from("bogus")]), EXIT_USAGE);
        assert_eq!(run_cli(&[String::from("audit")]), EXIT_USAGE);
        assert_eq!(run_cli(&[String::from("--help")]), EXIT_OK);
    }
}
