use std::fs::{self, DirBuilder};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use vr_lower::{Formatter, Lowerer, Unlowerer};

use crate::tasks::{BenchTask, SuiteFilter, tasks_for_suite};

static BENCH_SEQ: AtomicU64 = AtomicU64::new(0);
const TEST_EXEC_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BenchLang {
    Rs,
    Vr,
}

impl BenchLang {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Rs => "rs",
            Self::Vr => "vr",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskArmResult {
    pub task_id: String,
    pub category: String,
    pub lang: BenchLang,
    pub initial_compiled: bool,
    pub initial_passed: bool,
    pub edit_compiled: bool,
    pub edit_passed: bool,
    pub round_trip_ok: bool,
    pub error: Option<String>,
}

/// The 6 empirical manifesto metrics aggregated per language arm.
#[derive(Debug, Clone, PartialEq)]
pub struct ManifestoMetrics {
    pub first_pass_compilation: f64,
    pub first_pass_conformance: f64,
    pub compiler_repair_iterations: f64,
    pub total_inference_tokens: u64,
    pub regression_rate_after_edits: f64,
    pub cross_agent_maintainability: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BaselineReport {
    pub total_tasks: usize,
    pub rs_metrics: ManifestoMetrics,
    pub vr_metrics: ManifestoMetrics,
    pub results: Vec<TaskArmResult>,
}

impl BaselineReport {
    #[must_use]
    pub fn all_passed(&self) -> bool {
        self.results.iter().all(|r| {
            r.initial_compiled
                && r.initial_passed
                && r.edit_compiled
                && r.edit_passed
                && r.round_trip_ok
        })
    }

    #[must_use]
    pub fn to_json(&self) -> String {
        let mut results_json = String::from("[");
        for (i, r) in self.results.iter().enumerate() {
            if i > 0 {
                results_json.push(',');
            }
            let err_val = r
                .error
                .as_deref()
                .map_or_else(|| String::from("null"), json_escape);
            results_json.push_str(&format!(
                "{{\"task_id\":{},\"category\":{},\"lang\":{},\"initial_compiled\":{},\"initial_passed\":{},\"edit_compiled\":{},\"edit_passed\":{},\"round_trip_ok\":{},\"error\":{err_val}}}",
                json_escape(&r.task_id),
                json_escape(&r.category),
                json_escape(r.lang.as_str()),
                r.initial_compiled,
                r.initial_passed,
                r.edit_compiled,
                r.edit_passed,
                r.round_trip_ok,
            ));
        }
        results_json.push(']');

        format!(
            "{{\"schema_version\":1,\"total_tasks\":{},\"all_passed\":{},\"rs_metrics\":{},\"vr_metrics\":{},\"results\":{results_json}}}",
            self.total_tasks,
            self.all_passed(),
            metrics_to_json(&self.rs_metrics),
            metrics_to_json(&self.vr_metrics),
        )
    }

    #[must_use]
    pub fn to_markdown(&self) -> String {
        let mut out = String::new();
        out.push_str("# Visual Rust Empirical Benchmark Baseline Report\n\n");
        out.push_str(&format!(
            "- Tasks evaluated: {} (5 categories x 2 tasks)\n- Overall status: {}\n\n",
            self.total_tasks,
            if self.all_passed() { "PASS" } else { "FAIL" }
        ));
        out.push_str("## Manifesto Metrics Summary\n\n");
        out.push_str("| Metric | Rust (`.rs`) | Visual Rust (`.vr`) |\n");
        out.push_str("|--------|--------------|---------------------|\n");
        out.push_str(&format!(
            "| `first_pass_compilation` | {:.3} | {:.3} |\n",
            self.rs_metrics.first_pass_compilation, self.vr_metrics.first_pass_compilation
        ));
        out.push_str(&format!(
            "| `first_pass_conformance` | {:.3} | {:.3} |\n",
            self.rs_metrics.first_pass_conformance, self.vr_metrics.first_pass_conformance
        ));
        out.push_str(&format!(
            "| `compiler_repair_iterations` | {:.3} | {:.3} |\n",
            self.rs_metrics.compiler_repair_iterations, self.vr_metrics.compiler_repair_iterations
        ));
        out.push_str(&format!(
            "| `total_inference_tokens` | {} | {} |\n",
            self.rs_metrics.total_inference_tokens, self.vr_metrics.total_inference_tokens
        ));
        out.push_str(&format!(
            "| `regression_rate_after_edits` | {:.3} | {:.3} |\n",
            self.rs_metrics.regression_rate_after_edits,
            self.vr_metrics.regression_rate_after_edits
        ));
        out.push_str(&format!(
            "| `cross_agent_maintainability` | {:.3} | {:.3} |\n\n",
            self.rs_metrics.cross_agent_maintainability,
            self.vr_metrics.cross_agent_maintainability
        ));

        out.push_str("## Per-Task Results\n\n");
        out.push_str("| Task | Category | Lang | Init Compile | Init Test | Edit Compile | Edit Test | Round-Trip |\n");
        out.push_str("|------|----------|------|--------------|-----------|--------------|-----------|------------|\n");
        for r in &self.results {
            out.push_str(&format!(
                "| `{}` | `{}` | `{}` | {} | {} | {} | {} | {} |\n",
                r.task_id,
                r.category,
                r.lang.as_str(),
                bool_badge(r.initial_compiled),
                bool_badge(r.initial_passed),
                bool_badge(r.edit_compiled),
                bool_badge(r.edit_passed),
                bool_badge(r.round_trip_ok),
            ));
        }
        out
    }
}

const fn bool_badge(ok: bool) -> &'static str {
    if ok { "PASS" } else { "FAIL" }
}

fn metrics_to_json(m: &ManifestoMetrics) -> String {
    format!(
        "{{\"first_pass_compilation\":{:.4},\"first_pass_conformance\":{:.4},\"compiler_repair_iterations\":{:.4},\"total_inference_tokens\":{},\"regression_rate_after_edits\":{:.4},\"cross_agent_maintainability\":{:.4}}}",
        m.first_pass_compilation,
        m.first_pass_conformance,
        m.compiler_repair_iterations,
        m.total_inference_tokens,
        m.regression_rate_after_edits,
        m.cross_agent_maintainability,
    )
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Runs the deterministic reference baseline across all tasks in `suite` in both `.rs` and `.vr`.
#[must_use]
pub fn run_baseline_for_suite(suite: SuiteFilter) -> BaselineReport {
    let selected = tasks_for_suite(suite);
    let mut results = Vec::with_capacity(selected.len() * 2);
    for task in &selected {
        results.push(evaluate_task_arm(task, BenchLang::Rs));
        results.push(evaluate_task_arm(task, BenchLang::Vr));
    }
    let rs_metrics = compute_metrics(&results, BenchLang::Rs);
    let vr_metrics = compute_metrics(&results, BenchLang::Vr);
    BaselineReport {
        total_tasks: selected.len(),
        rs_metrics,
        vr_metrics,
        results,
    }
}

/// Runs the deterministic reference baseline across all curated tasks in both `.rs` and `.vr`.
#[must_use]
pub fn run_baseline() -> BaselineReport {
    run_baseline_for_suite(SuiteFilter::All)
}

fn compute_metrics(results: &[TaskArmResult], lang: BenchLang) -> ManifestoMetrics {
    let arm: Vec<&TaskArmResult> = results.iter().filter(|r| r.lang == lang).collect();
    if arm.is_empty() {
        return ManifestoMetrics {
            first_pass_compilation: 0.0,
            first_pass_conformance: 0.0,
            compiler_repair_iterations: 0.0,
            total_inference_tokens: 0,
            regression_rate_after_edits: 0.0,
            cross_agent_maintainability: 0.0,
        };
    }
    let total = arm.len() as f64;
    let init_comp = arm.iter().filter(|r| r.initial_compiled).count() as f64;
    let init_pass = arm.iter().filter(|r| r.initial_passed).count() as f64;
    let edit_pass = arm.iter().filter(|r| r.edit_passed).count() as f64;
    let regressions = arm
        .iter()
        .filter(|r| r.initial_passed && !r.edit_passed)
        .count() as f64;

    ManifestoMetrics {
        first_pass_compilation: init_comp / total,
        first_pass_conformance: init_pass / total,
        compiler_repair_iterations: 0.0,
        total_inference_tokens: 0,
        regression_rate_after_edits: if init_pass > 0.0 {
            regressions / init_pass
        } else {
            0.0
        },
        cross_agent_maintainability: edit_pass / total,
    }
}

fn evaluate_task_arm(task: &BenchTask, lang: BenchLang) -> TaskArmResult {
    let (init_rs, edit_rs, round_trip_ok, rt_err) = match lang {
        BenchLang::Rs => (
            Ok(task.solution_rs.to_owned()),
            Ok(task.edit_solution_rs.to_owned()),
            true,
            None,
        ),
        BenchLang::Vr => {
            let init = lower_and_check_round_trip(task.solution_vr);
            let edit = lower_and_check_round_trip(task.edit_solution_vr);
            match (init, edit) {
                (Ok((rs1, rt1)), Ok((rs2, rt2))) => (Ok(rs1), Ok(rs2), rt1 && rt2, None),
                (Err(e), _) | (_, Err(e)) => (Err(e.clone()), Err(e.clone()), false, Some(e)),
            }
        }
    };

    let (initial_compiled, initial_passed, err1) = match init_rs {
        Ok(rs) => compile_and_test_solution(&rs, task.tests_rs),
        Err(e) => (false, false, Some(e)),
    };
    let (edit_compiled, edit_passed, err2) = match edit_rs {
        Ok(rs) => compile_and_test_solution(&rs, task.edit_tests_rs),
        Err(e) => (false, false, Some(e)),
    };

    TaskArmResult {
        task_id: task.id.to_owned(),
        category: task.category.as_str().to_owned(),
        lang,
        initial_compiled,
        initial_passed,
        edit_compiled,
        edit_passed,
        round_trip_ok,
        error: rt_err.or(err1).or(err2),
    }
}

fn lower_and_check_round_trip(vr_source: &str) -> Result<(String, bool), String> {
    let parsed = vr_syntax::parse(vr_source);
    if !parsed.diagnostics.is_empty() {
        return Err(format!("vr parse failed: {:?}", parsed.diagnostics));
    }
    let lowered = Lowerer::new()
        .lower_module(vr_source, &parsed.module)
        .map_err(|e| format!("vr lower failed: {:?}", e.diagnostics))?;

    // R2: formatter idempotence
    let fmt1 = Formatter::new().format_module(&parsed.module);
    let parsed_fmt1 = vr_syntax::parse(&fmt1);
    if !parsed_fmt1.diagnostics.is_empty() {
        return Ok((lowered.rs_source, false));
    }
    let fmt2 = Formatter::new().format_module(&parsed_fmt1.module);
    let r2_ok = fmt1 == fmt2;

    // R3: unlower -> parse -> lower == lowered
    let r3_ok = match Unlowerer::new().unlower(&lowered.rs_source) {
        Ok(unlowered) => {
            let reparsed = vr_syntax::parse(&unlowered);
            if reparsed.diagnostics.is_empty() {
                Lowerer::new()
                    .lower_module(&unlowered, &reparsed.module)
                    .is_ok_and(|re| re.rs_source == lowered.rs_source)
            } else {
                false
            }
        }
        Err(_) => false,
    };

    Ok((lowered.rs_source, r2_ok && r3_ok))
}

struct TempBenchDir {
    dir: PathBuf,
}

impl TempBenchDir {
    fn create() -> std::io::Result<Self> {
        let pid = std::process::id();
        let base = std::env::temp_dir();
        for _ in 0..64 {
            let seq = BENCH_SEQ.fetch_add(1, Ordering::Relaxed);
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos());
            let dir = base.join(format!("vr_bench_{pid}_{seq}_{nanos}"));
            let mut builder = DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            match builder.create(&dir) {
                Ok(()) => return Ok(Self { dir }),
                Err(err) if err.kind() == ErrorKind::AlreadyExists => continue,
                Err(err) => return Err(err),
            }
        }
        Err(std::io::Error::new(
            ErrorKind::AlreadyExists,
            "failed to allocate unique temp bench directory",
        ))
    }

    fn path(&self) -> &Path {
        &self.dir
    }
}

impl Drop for TempBenchDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn compile_and_test_solution(solution_rs: &str, tests_rs: &str) -> (bool, bool, Option<String>) {
    let temp = match TempBenchDir::create() {
        Ok(t) => t,
        Err(e) => return (false, false, Some(format!("temp dir failed: {e}"))),
    };
    let sol_path = temp.path().join("solution.rs");
    let rlib_path = temp.path().join("libsolution.rlib");
    let tests_path = temp.path().join("tests.rs");
    let test_bin = temp.path().join("test_runner");

    if let Err(e) = fs::write(&sol_path, solution_rs) {
        return (false, false, Some(format!("write solution failed: {e}")));
    }
    if let Err(e) = fs::write(&tests_path, tests_rs) {
        return (false, false, Some(format!("write tests failed: {e}")));
    }

    let comp_sol = match Command::new("rustc")
        .arg("--crate-type")
        .arg("lib")
        .arg("--edition")
        .arg("2024")
        .arg("--crate-name")
        .arg("solution")
        .arg("-D")
        .arg("warnings")
        .arg("-o")
        .arg(&rlib_path)
        .arg(&sol_path)
        .output()
    {
        Ok(o) => o,
        Err(e) => return (false, false, Some(format!("rustc solution failed: {e}"))),
    };
    if !comp_sol.status.success() {
        return (
            false,
            false,
            Some(String::from_utf8_lossy(&comp_sol.stderr).into_owned()),
        );
    }

    let comp_tests = match Command::new("rustc")
        .arg("--edition")
        .arg("2024")
        .arg("--test")
        .arg("--extern")
        .arg(format!("solution={}", rlib_path.display()))
        .arg("-o")
        .arg(&test_bin)
        .arg(&tests_path)
        .output()
    {
        Ok(o) => o,
        Err(e) => return (true, false, Some(format!("rustc tests failed: {e}"))),
    };
    if !comp_tests.status.success() {
        return (
            true,
            false,
            Some(String::from_utf8_lossy(&comp_tests.stderr).into_owned()),
        );
    }

    // Execute compiled test binary with bounded timeout.
    let mut child = match Command::new(&test_bin)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => return (true, false, Some(format!("spawn test runner failed: {e}"))),
    };

    let deadline = Instant::now() + TEST_EXEC_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if status.success() {
                    return (true, true, None);
                }
                return (
                    true,
                    false,
                    Some(format!("test runner exited with status {status}")),
                );
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return (true, false, Some(String::from("test runner timed out")));
                }
                thread::sleep(Duration::from_millis(10));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return (true, false, Some(format!("wait failed: {e}")));
            }
        }
    }
}
