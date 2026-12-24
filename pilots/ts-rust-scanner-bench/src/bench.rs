use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use vr_conformance::runner::{TempWorkspace, rustc_version};
use vr_conformance::sha256::sha256_hex;
use vr_lower::{Formatter, LowerOutput, Lowerer, Unlowerer};
use vr_syntax::{Lexer, Parser};

use crate::corpus::{correctness_snippets, generate_corpus_cases};

pub const CMD_COMPILE_OPT3: &str =
    "rustc -C opt-level=3 --edition 2021 --crate-type bin -o <out> <src>";
const BINARY_TIMEOUT: Duration = Duration::from_secs(30);
const COMPILE_WARMED_RUNS: usize = 5;
const COLD_RUNS: usize = 5;

pub const SCANNER_MODULES: &[&str] = &[
    "char_codes",
    "comment_ranges",
    "regexp",
    "scanner_ls",
    "scanner_p1",
    "scanner_p2",
    "scanner_util",
    "token_kinds",
    "unicode_properties",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleRoundTripMetrics {
    pub module_name: String,
    pub vr_bytes: usize,
    pub lowered_rs_bytes: usize,
    pub reference_rs_bytes: usize,
    pub vr_sha256: String,
    pub lowered_rs_sha256: String,
    pub reference_rs_sha256: String,
    pub lowering_deterministic: bool,
    pub r2_formatter_idempotent: bool,
    pub r3_roundtrip_stable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompileTimingStats {
    pub cold_ms: u64,
    pub warmed_median_ms: u64,
    pub warmed_min_ms: u64,
    pub warmed_max_ms: u64,
    pub binary_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CorrectnessResult {
    pub id: String,
    pub kind: String,
    pub variant: String,
    pub bytes: usize,
    pub token_count: usize,
    pub comment_count: usize,
    pub fault_count: usize,
    pub checksum: String,
    pub byte_identical_output: bool,
    pub exit_codes_zero: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SampleStats {
    pub samples: usize,
    pub median_ns: u64,
    pub p95_ns: u64,
    pub min_ns: u64,
    pub max_ns: u64,
    pub mib_per_sec: f64,
    pub tokens_per_sec: f64,
    pub ns_per_token: f64,
    pub peak_rss_kib: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CorpusBenchResult {
    pub id: String,
    pub family: String,
    pub size_label: String,
    pub variant: String,
    pub bytes: usize,
    pub token_count: usize,
    pub checksum: String,
    pub checksum_match: bool,
    pub rs_cold: SampleStats,
    pub vr_cold: SampleStats,
    pub rs_warmed: SampleStats,
    pub vr_warmed: SampleStats,
    pub cold_vr_over_rs: f64,
    pub warmed_vr_over_rs: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct KernelPilotReport {
    pub label: String,
    pub rustc_version: String,
    pub compile_command: String,
    pub modules: Vec<ModuleRoundTripMetrics>,
    pub all_modules_deterministic: bool,
    pub all_modules_r2_idempotent: bool,
    pub all_modules_r3_stable: bool,
    pub total_vr_bytes: usize,
    pub total_lowered_rs_bytes: usize,
    pub total_reference_rs_bytes: usize,
    pub rs_compile: CompileTimingStats,
    pub vr_compile: CompileTimingStats,
    pub correctness: Vec<CorrectnessResult>,
    pub all_correctness_passed: bool,
    pub benchmarks: Vec<CorpusBenchResult>,
}

/// Returns the path to `pilots/ts-rust-scanner` relative to `CARGO_MANIFEST_DIR`.
#[must_use]
pub fn scanner_crate_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("ts-rust-scanner")
}

pub type LoweredModulesResult =
    Result<(Vec<ModuleRoundTripMetrics>, Vec<(String, String)>), String>;

/// Verifies R2/R3/determinism across all 9 authoritative `.vr` modules on disk and returns
/// per-module metrics plus lowered `.rs` sources.
///
/// # Errors
/// Returns an error if any `.vr` or reference `.rs` file cannot be read or lowered.
pub fn lower_and_verify_authoritative_modules() -> LoweredModulesResult {
    let crate_dir = scanner_crate_dir();
    let src_dir = crate_dir.join("src");
    let ref_dir = crate_dir.join("reference");
    let formatter = Formatter::new();
    let unlowerer = Unlowerer::new();

    let mut metrics = Vec::with_capacity(SCANNER_MODULES.len());
    let mut lowered_pairs = Vec::with_capacity(SCANNER_MODULES.len());

    for &name in SCANNER_MODULES {
        let vr_path = src_dir.join(format!("{name}.vr"));
        let ref_path = ref_dir.join(format!("{name}.rs"));
        let vr_src = fs::read_to_string(&vr_path)
            .map_err(|e| format!("failed to read authoritative {name}.vr: {e}"))?;
        let ref_src = fs::read_to_string(&ref_path)
            .map_err(|e| format!("failed to read reference {name}.rs: {e}"))?;

        let (ast1, lowered1) = parse_and_lower(&vr_src)?;
        let (_, lowered2) = parse_and_lower(&vr_src)?;
        let lowering_deterministic =
            lowered1.rs_source == lowered2.rs_source && lowered1.span_map == lowered2.span_map;

        let fmt1 = formatter.format_module(&ast1);
        let r2_formatter_idempotent = match parse_and_lower(&fmt1) {
            Ok((fmt_ast, fmt_lowered)) => {
                let fmt2 = formatter.format_module(&fmt_ast);
                fmt1 == fmt2 && fmt_lowered.rs_source == lowered1.rs_source
            }
            Err(_) => false,
        };

        let r3_roundtrip_stable = match unlowerer.unlower(&lowered1.rs_source) {
            Ok(vr2) => match parse_and_lower(&vr2) {
                Ok((_, re_lowered)) => re_lowered.rs_source == lowered1.rs_source,
                Err(_) => false,
            },
            Err(_) => false,
        };

        metrics.push(ModuleRoundTripMetrics {
            module_name: name.to_string(),
            vr_bytes: vr_src.len(),
            lowered_rs_bytes: lowered1.rs_source.len(),
            reference_rs_bytes: ref_src.len(),
            vr_sha256: sha256_hex(vr_src.as_bytes()),
            lowered_rs_sha256: sha256_hex(lowered1.rs_source.as_bytes()),
            reference_rs_sha256: sha256_hex(ref_src.as_bytes()),
            lowering_deterministic,
            r2_formatter_idempotent,
            r3_roundtrip_stable,
        });
        lowered_pairs.push((name.to_string(), lowered1.rs_source));
    }

    Ok((metrics, lowered_pairs))
}

/// Runs the isolated generated-`.vr` vs native-`reference` compilation, 23-case differential
/// correctness, and optional 15-case ABBA cold/warmed benchmark suite.
///
/// # Errors
/// Returns an error if lowering, compiling, or running either binary fails.
pub fn run_kernel_pilot(include_benchmarks: bool) -> Result<KernelPilotReport, String> {
    let rustc_ver = rustc_version()?;
    let (modules, lowered_pairs) = lower_and_verify_authoritative_modules()?;

    let all_modules_deterministic = modules.iter().all(|m| m.lowering_deterministic);
    let all_modules_r2_idempotent = modules.iter().all(|m| m.r2_formatter_idempotent);
    let all_modules_r3_stable = modules.iter().all(|m| m.r3_roundtrip_stable);
    let total_vr_bytes: usize = modules.iter().map(|m| m.vr_bytes).sum();
    let total_lowered_rs_bytes: usize = modules.iter().map(|m| m.lowered_rs_bytes).sum();
    let total_reference_rs_bytes: usize = modules.iter().map(|m| m.reference_rs_bytes).sum();

    let driver_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("driver")
        .join("main.rs");
    let driver_src = fs::read_to_string(&driver_path)
        .map_err(|e| format!("failed to read driver/main.rs: {e}"))?;

    let workspace = TempWorkspace::new("vr_pilot_ts")?;
    let gen_dir = workspace.path().join("gen_bin_src");
    let ref_dir = workspace.path().join("ref_bin_src");
    fs::create_dir_all(&gen_dir).map_err(|e| format!("failed to create gen_bin_src dir: {e}"))?;
    fs::create_dir_all(&ref_dir).map_err(|e| format!("failed to create ref_bin_src dir: {e}"))?;

    for (name, rs_code) in &lowered_pairs {
        fs::write(gen_dir.join(format!("{name}.rs")), rs_code)
            .map_err(|e| format!("failed to write lowered {name}.rs: {e}"))?;
    }
    fs::write(gen_dir.join("main.rs"), &driver_src)
        .map_err(|e| format!("failed to write gen driver main.rs: {e}"))?;

    let ref_src_root = scanner_crate_dir().join("reference");
    for &name in SCANNER_MODULES {
        let content = fs::read_to_string(ref_src_root.join(format!("{name}.rs")))
            .map_err(|e| format!("failed to read reference {name}.rs: {e}"))?;
        fs::write(ref_dir.join(format!("{name}.rs")), content)
            .map_err(|e| format!("failed to write ref {name}.rs: {e}"))?;
    }
    fs::write(ref_dir.join("main.rs"), &driver_src)
        .map_err(|e| format!("failed to write ref driver main.rs: {e}"))?;

    let rs_bin_path = workspace.path().join(bin_name("scanner_reference"));
    let vr_bin_path = workspace.path().join(bin_name("scanner_generated"));

    let rs_compile = measure_compile(&ref_dir.join("main.rs"), &rs_bin_path)?;
    let vr_compile = measure_compile(&gen_dir.join("main.rs"), &vr_bin_path)?;

    let snippets = correctness_snippets();
    let corpus = generate_corpus_cases();

    // Verify complete in-process field-by-field parity (all tokens, all comments, all faults)
    // of the Cargo `build.rs -> OUT_DIR` crate (`ts-rust-scanner`) across ALL 23 cases
    // (all 8 snippets + all 15 corpus cases: 5 families x 1KiB/100KiB/1MiB).
    for snip in &snippets {
        verify_in_process_full_parity(snip.id, &snip.content, snip.jsx)?;
    }
    for case in &corpus {
        verify_in_process_full_parity(&case.id, &case.content, case.jsx)?;
    }

    let mut correctness = Vec::with_capacity(snippets.len() + corpus.len());

    for snip in &snippets {
        let input_path = workspace.path().join(format!("snip_{}.ts", snip.id));
        fs::write(&input_path, &snip.content)
            .map_err(|e| format!("failed to write snippet {}: {e}", snip.id))?;
        let variant = if snip.jsx { "jsx" } else { "std" };
        let res = check_differential(
            &rs_bin_path,
            &vr_bin_path,
            &input_path,
            snip.id,
            "snippet",
            variant,
            snip.content.len(),
        )?;
        correctness.push(res);
    }

    for case in &corpus {
        let input_path = workspace.path().join(format!("corpus_{}.ts", case.id));
        fs::write(&input_path, &case.content)
            .map_err(|e| format!("failed to write corpus {}: {e}", case.id))?;
        let variant = if case.jsx { "jsx" } else { "std" };
        let res = check_differential(
            &rs_bin_path,
            &vr_bin_path,
            &input_path,
            &case.id,
            "corpus",
            variant,
            case.content.len(),
        )?;
        correctness.push(res);
    }

    let all_correctness_passed = correctness
        .iter()
        .all(|c| c.byte_identical_output && c.exit_codes_zero);

    let mut benchmarks = Vec::new();
    if include_benchmarks {
        for case in &corpus {
            let input_path = workspace.path().join(format!("corpus_{}.ts", case.id));
            let variant = if case.jsx { "jsx" } else { "std" };
            let bench_res = bench_corpus_case(
                &rs_bin_path,
                &vr_bin_path,
                &input_path,
                &case.id,
                case.family,
                case.size_label,
                variant,
                case.content.len(),
            )?;
            benchmarks.push(bench_res);
        }
    }

    Ok(KernelPilotReport {
        label: String::from(
            "Authoritative Visual Rust (.vr) TypeScript Scanner vs Native Rust Reference",
        ),
        rustc_version: rustc_ver,
        compile_command: CMD_COMPILE_OPT3.to_string(),
        modules,
        all_modules_deterministic,
        all_modules_r2_idempotent,
        all_modules_r3_stable,
        total_vr_bytes,
        total_lowered_rs_bytes,
        total_reference_rs_bytes,
        rs_compile,
        vr_compile,
        correctness,
        all_correctness_passed,
        benchmarks,
    })
}

fn verify_in_process_full_parity(case_id: &str, content: &str, jsx: bool) -> Result<(), String> {
    let g_var = if jsx {
        ts_rust_scanner::generated::token_kinds::LanguageVariant::Jsx
    } else {
        ts_rust_scanner::generated::token_kinds::LanguageVariant::Standard
    };
    let r_var = if jsx {
        ts_rust_scanner::reference::token_kinds::LanguageVariant::Jsx
    } else {
        ts_rust_scanner::reference::token_kinds::LanguageVariant::Standard
    };

    let g = ts_rust_scanner::generated::scanner_ls::scan_source(content, g_var);
    let r = ts_rust_scanner::reference::scanner_ls::scan_source(content, r_var);

    if g.token_count != r.token_count
        || g.comment_count != r.comment_count
        || g.fault_count != r.fault_count
        || g.checksum != r.checksum
        || g.tokens.len() != r.tokens.len()
        || g.comments.len() != r.comments.len()
        || g.faults.len() != r.faults.len()
    {
        return Err(format!(
            "in-process full parity summary mismatch on case {case_id}"
        ));
    }

    for (idx, (gt, rt)) in g.tokens.iter().zip(r.tokens.iter()).enumerate() {
        if gt.kind.code() != rt.kind.code()
            || gt.start != rt.start
            || gt.stop != rt.stop
            || gt.has_error != rt.has_error
            || gt.unterminated != rt.unterminated
        {
            return Err(format!(
                "in-process token mismatch on case {case_id} at index {idx}"
            ));
        }
    }

    for (idx, (gc, rc)) in g.comments.iter().zip(r.comments.iter()).enumerate() {
        if gc.kind.code() != rc.kind.code()
            || gc.attachment.code() != rc.attachment.code()
            || gc.start != rc.start
            || gc.stop != rc.stop
            || gc.unterminated != rc.unterminated
        {
            return Err(format!(
                "in-process comment mismatch on case {case_id} at index {idx}"
            ));
        }
    }

    for (idx, (gf, rf)) in g.faults.iter().zip(r.faults.iter()).enumerate() {
        if gf.kind.code() != rf.kind.code() || gf.start != rf.start || gf.stop != rf.stop {
            return Err(format!(
                "in-process fault mismatch on case {case_id} at index {idx}"
            ));
        }
    }

    Ok(())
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

fn bin_name(stem: &str) -> String {
    if cfg!(windows) {
        format!("{stem}.exe")
    } else {
        stem.to_string()
    }
}

fn compile_once_opt3(src_path: &Path, bin_path: &Path) -> Result<u64, String> {
    let start = Instant::now();
    let output = Command::new("rustc")
        .arg("-C")
        .arg("opt-level=3")
        .arg("--edition")
        .arg("2021")
        .arg("--crate-type")
        .arg("bin")
        .arg("-o")
        .arg(bin_path)
        .arg(src_path)
        .output()
        .map_err(|e| format!("failed to execute rustc: {e}"))?;
    let elapsed_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("rustc -C opt-level=3 failed: {stderr}"));
    }
    Ok(elapsed_ms)
}

fn measure_compile(src_path: &Path, bin_path: &Path) -> Result<CompileTimingStats, String> {
    let cold_ms = compile_once_opt3(src_path, bin_path)?;
    let mut warmed = Vec::with_capacity(COMPILE_WARMED_RUNS);
    for _ in 0..COMPILE_WARMED_RUNS {
        warmed.push(compile_once_opt3(src_path, bin_path)?);
    }
    warmed.sort_unstable();
    let warmed_min_ms = warmed.first().copied().unwrap_or(0);
    let warmed_max_ms = warmed.last().copied().unwrap_or(0);
    let warmed_median_ms = median_u64(&warmed);
    let binary_bytes = fs::metadata(bin_path)
        .map_err(|e| format!("failed to stat compiled binary: {e}"))?
        .len();
    Ok(CompileTimingStats {
        cold_ms,
        warmed_median_ms,
        warmed_min_ms,
        warmed_max_ms,
        binary_bytes,
    })
}

struct ExecOutput {
    exit_code: Option<i32>,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

fn run_binary_with_args(
    bin_path: &Path,
    args: &[&str],
    timeout: Duration,
) -> Result<ExecOutput, String> {
    let mut child = Command::new(bin_path)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("failed to spawn scanner binary: {e}"))?;

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    const MAX_CHILD_PIPE_BYTES: u64 = 16 * 1024 * 1024;
    let stdout_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(pipe) = stdout_pipe {
            let _ = pipe.take(MAX_CHILD_PIPE_BYTES).read_to_end(&mut buf);
        }
        buf
    });
    let stderr_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(pipe) = stderr_pipe {
            let _ = pipe.take(MAX_CHILD_PIPE_BYTES).read_to_end(&mut buf);
        }
        buf
    });

    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Some(st),
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = stdout_handle.join();
                    let _ = stderr_handle.join();
                    return Err(String::from("scanner binary timed out"));
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(err) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_handle.join();
                let _ = stderr_handle.join();
                return Err(format!("failed waiting on scanner binary: {err}"));
            }
        }
    };

    let stdout = stdout_handle.join().unwrap_or_default();
    let stderr = stderr_handle.join().unwrap_or_default();

    Ok(ExecOutput {
        exit_code: status.and_then(|s| s.code()),
        stdout,
        stderr,
    })
}

fn check_differential(
    rs_bin: &Path,
    vr_bin: &Path,
    input_path: &Path,
    id: &str,
    kind: &str,
    variant: &str,
    bytes: usize,
) -> Result<CorrectnessResult, String> {
    let input_str = input_path.to_string_lossy();
    let rs_out = run_binary_with_args(rs_bin, &["--check", &input_str, variant], BINARY_TIMEOUT)?;
    let vr_out = run_binary_with_args(vr_bin, &["--check", &input_str, variant], BINARY_TIMEOUT)?;

    let exit_codes_zero = rs_out.exit_code == Some(0) && vr_out.exit_code == Some(0);
    let byte_identical_output = rs_out.stdout == vr_out.stdout && rs_out.stderr == vr_out.stderr;

    let first_line = String::from_utf8_lossy(&rs_out.stdout)
        .lines()
        .next()
        .unwrap_or("")
        .to_string();
    let (token_count, comment_count, fault_count, checksum) = parse_summary_line(&first_line);

    Ok(CorrectnessResult {
        id: id.to_string(),
        kind: kind.to_string(),
        variant: variant.to_string(),
        bytes,
        token_count,
        comment_count,
        fault_count,
        checksum,
        byte_identical_output,
        exit_codes_zero,
    })
}

struct ParsedBenchRun {
    ns_samples: Vec<u64>,
    token_count: usize,
    checksum: String,
    peak_rss_kib: u64,
}

fn run_bench_invocation(
    bin: &Path,
    input_str: &str,
    variant: &str,
    warmup: usize,
    iters: usize,
) -> Result<ParsedBenchRun, String> {
    let w_str = warmup.to_string();
    let i_str = iters.to_string();
    let out = run_binary_with_args(
        bin,
        &["--bench", input_str, variant, &w_str, &i_str],
        BINARY_TIMEOUT,
    )?;
    if out.exit_code != Some(0) {
        return Err(format!(
            "benchmark binary exited with {:?}: {}",
            out.exit_code,
            String::from_utf8_lossy(&out.stderr)
        ));
    }

    let text = String::from_utf8_lossy(&out.stdout);
    let mut ns_samples = Vec::with_capacity(iters);
    let mut token_count = 0usize;
    let mut checksum = String::new();
    let mut peak_rss_kib = 0u64;

    for line in text.lines() {
        if line.starts_with("iter=") {
            for part in line.split_whitespace() {
                if let Some(v) = part.strip_prefix("ns=") {
                    if let Ok(ns) = v.parse::<u64>() {
                        ns_samples.push(ns);
                    }
                } else if let Some(v) = part.strip_prefix("tokens=") {
                    if let Ok(t) = v.parse::<usize>() {
                        token_count = t;
                    }
                } else if let Some(v) = part.strip_prefix("checksum=") {
                    checksum = v.to_string();
                }
            }
        } else if line.starts_with("rss_kib=") {
            for part in line.split_whitespace() {
                if let Some(v) = part.strip_prefix("rss_kib=")
                    && let Ok(r) = v.parse::<u64>()
                {
                    peak_rss_kib = r;
                }
            }
        }
    }

    if ns_samples.len() != iters {
        return Err(format!(
            "expected {iters} benchmark samples, got {}",
            ns_samples.len()
        ));
    }

    Ok(ParsedBenchRun {
        ns_samples,
        token_count,
        checksum,
        peak_rss_kib,
    })
}

#[allow(clippy::too_many_arguments)]
fn bench_corpus_case(
    rs_bin: &Path,
    vr_bin: &Path,
    input_path: &Path,
    id: &str,
    family: &str,
    size_label: &str,
    variant: &str,
    bytes: usize,
) -> Result<CorpusBenchResult, String> {
    let input_str = input_path.to_string_lossy();

    let mut rs_cold_ns = Vec::with_capacity(COLD_RUNS);
    let mut vr_cold_ns = Vec::with_capacity(COLD_RUNS);
    let mut rs_cold_rss = 0u64;
    let mut vr_cold_rss = 0u64;
    let mut rs_checksum = String::new();
    let mut vr_checksum = String::new();
    let mut token_count = 0usize;

    for round in 0..COLD_RUNS {
        if round % 2 == 0 {
            let a = run_bench_invocation(rs_bin, &input_str, variant, 0, 1)?;
            let b = run_bench_invocation(vr_bin, &input_str, variant, 0, 1)?;
            rs_cold_ns.extend_from_slice(&a.ns_samples);
            vr_cold_ns.extend_from_slice(&b.ns_samples);
            rs_cold_rss = rs_cold_rss.max(a.peak_rss_kib);
            vr_cold_rss = vr_cold_rss.max(b.peak_rss_kib);
            token_count = a.token_count;
            rs_checksum = a.checksum;
            vr_checksum = b.checksum;
        } else {
            let b = run_bench_invocation(vr_bin, &input_str, variant, 0, 1)?;
            let a = run_bench_invocation(rs_bin, &input_str, variant, 0, 1)?;
            vr_cold_ns.extend_from_slice(&b.ns_samples);
            rs_cold_ns.extend_from_slice(&a.ns_samples);
            vr_cold_rss = vr_cold_rss.max(b.peak_rss_kib);
            rs_cold_rss = rs_cold_rss.max(a.peak_rss_kib);
            token_count = a.token_count;
            rs_checksum = a.checksum;
            vr_checksum = b.checksum;
        }
    }

    let a1 = run_bench_invocation(rs_bin, &input_str, variant, 5, 8)?;
    let b1 = run_bench_invocation(vr_bin, &input_str, variant, 5, 8)?;
    let b2 = run_bench_invocation(vr_bin, &input_str, variant, 5, 7)?;
    let a2 = run_bench_invocation(rs_bin, &input_str, variant, 5, 7)?;

    let mut rs_warm_ns = Vec::with_capacity(15);
    rs_warm_ns.extend_from_slice(&a1.ns_samples);
    rs_warm_ns.extend_from_slice(&a2.ns_samples);

    let mut vr_warm_ns = Vec::with_capacity(15);
    vr_warm_ns.extend_from_slice(&b1.ns_samples);
    vr_warm_ns.extend_from_slice(&b2.ns_samples);

    let rs_warm_rss = a1.peak_rss_kib.max(a2.peak_rss_kib);
    let vr_warm_rss = b1.peak_rss_kib.max(b2.peak_rss_kib);

    let checksum_match = !rs_checksum.is_empty()
        && rs_checksum == vr_checksum
        && rs_checksum == a1.checksum
        && rs_checksum == b1.checksum
        && rs_checksum == a2.checksum
        && rs_checksum == b2.checksum;

    let rs_cold = compute_stats(&mut rs_cold_ns, bytes, token_count, rs_cold_rss);
    let vr_cold = compute_stats(&mut vr_cold_ns, bytes, token_count, vr_cold_rss);
    let rs_warmed = compute_stats(&mut rs_warm_ns, bytes, token_count, rs_warm_rss);
    let vr_warmed = compute_stats(&mut vr_warm_ns, bytes, token_count, vr_warm_rss);

    let cold_vr_over_rs = ratio_f64(vr_cold.median_ns, rs_cold.median_ns);
    let warmed_vr_over_rs = ratio_f64(vr_warmed.median_ns, rs_warmed.median_ns);

    Ok(CorpusBenchResult {
        id: id.to_string(),
        family: family.to_string(),
        size_label: size_label.to_string(),
        variant: variant.to_string(),
        bytes,
        token_count,
        checksum: rs_checksum,
        checksum_match,
        rs_cold,
        vr_cold,
        rs_warmed,
        vr_warmed,
        cold_vr_over_rs,
        warmed_vr_over_rs,
    })
}

fn parse_summary_line(line: &str) -> (usize, usize, usize, String) {
    let mut tokens = 0usize;
    let mut comments = 0usize;
    let mut faults = 0usize;
    let mut checksum = String::new();
    for part in line.split_whitespace() {
        if let Some(v) = part.strip_prefix("tokens=") {
            tokens = v.parse().unwrap_or(0);
        } else if let Some(v) = part.strip_prefix("comments=") {
            comments = v.parse().unwrap_or(0);
        } else if let Some(v) = part.strip_prefix("faults=") {
            faults = v.parse().unwrap_or(0);
        } else if let Some(v) = part.strip_prefix("checksum=") {
            checksum = v.to_string();
        }
    }
    (tokens, comments, faults, checksum)
}

fn compute_stats(
    samples: &mut [u64],
    bytes: usize,
    token_count: usize,
    peak_rss_kib: u64,
) -> SampleStats {
    samples.sort_unstable();
    let n = samples.len();
    let min_ns = samples.first().copied().unwrap_or(0);
    let max_ns = samples.last().copied().unwrap_or(0);
    let median_ns = median_u64(samples);
    let p95_ns = nearest_rank_percentile(samples, 95);

    let secs = (median_ns.max(1) as f64) / 1_000_000_000.0;
    let mib = (bytes as f64) / 1_048_576.0;
    let mib_per_sec = mib / secs;
    let tokens_per_sec = (token_count as f64) / secs;
    let ns_per_token = if token_count > 0 {
        (median_ns as f64) / (token_count as f64)
    } else {
        0.0
    };

    SampleStats {
        samples: n,
        median_ns,
        p95_ns,
        min_ns,
        max_ns,
        mib_per_sec,
        tokens_per_sec,
        ns_per_token,
        peak_rss_kib,
    }
}

fn median_u64(sorted: &[u64]) -> u64 {
    let n = sorted.len();
    if n == 0 {
        return 0;
    }
    if n % 2 == 1 {
        sorted[n / 2]
    } else {
        let a = sorted[n / 2 - 1];
        let b = sorted[n / 2];
        a / 2 + b / 2 + (a % 2 + b % 2) / 2
    }
}

fn nearest_rank_percentile(sorted: &[u64], pct: usize) -> u64 {
    let n = sorted.len();
    if n == 0 {
        return 0;
    }
    let rank = (pct.saturating_mul(n)).div_ceil(100);
    let idx = rank.saturating_sub(1).min(n - 1);
    sorted[idx]
}

fn ratio_f64(num: u64, den: u64) -> f64 {
    if den == 0 {
        0.0
    } else {
        (num as f64) / (den as f64)
    }
}
