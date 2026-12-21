use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, DirBuilder};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use vr_lower::Lowerer;
use vr_spans::{
    Diagnostic, DiagnosticLevel, LineIndex, map_rustc_diagnostic_for_file,
    parse_rustc_json_diagnostics,
};
use vr_syntax::{Lexer, Parser};

use crate::json::{JsonValue, json_escape, parse_json};
use crate::prompts::{PromptHashes, PromptVersion, build_eval_prompt, prompt_hashes_for};
use crate::tasks::{BenchTask, SuiteFilter, TASKS, find_task};

pub const EVAL_SCHEMA_VERSION: u32 = 2;
pub const DEFAULT_MAX_REPAIRS: usize = 3;
pub const MAX_ALLOWED_REPAIRS: usize = 16;
pub const DEFAULT_ATTEMPT_TIMEOUT_SECS: u64 = 120;
pub const DEFAULT_TEST_TIMEOUT_SECS: u64 = 15;
const MAX_PIPE_CAPTURE_BYTES: usize = 4 * 1024 * 1024;

static EVAL_SEQ: AtomicU64 = AtomicU64::new(0);

/// Sorted Rust borrow-checker / lifetime error codes for deterministic binary search.
pub const BORROW_CODES: &[&str] = &[
    "E0106", "E0382", "E0495", "E0499", "E0502", "E0503", "E0505", "E0506", "E0507", "E0515",
    "E0596", "E0597", "E0621", "E0623", "E0716",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum EvalArm {
    Rs,
    Vr0Shot,
    VrFewShot,
}

impl EvalArm {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Rs => "rs",
            Self::Vr0Shot => "vr-0shot",
            Self::VrFewShot => "vr-fewshot",
        }
    }

    #[must_use]
    pub const fn language_str(self) -> &'static str {
        match self {
            Self::Rs => "rs",
            Self::Vr0Shot | Self::VrFewShot => "vr",
        }
    }

    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "rs" => Some(Self::Rs),
            "vr-0shot" => Some(Self::Vr0Shot),
            "vr-fewshot" => Some(Self::VrFewShot),
            _ => None,
        }
    }

    #[must_use]
    pub const fn all_default() -> [Self; 3] {
        [Self::Rs, Self::Vr0Shot, Self::VrFewShot]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum EvalPhase {
    Init,
    Edit,
}

impl EvalPhase {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Init => "init",
            Self::Edit => "edit",
        }
    }

    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "init" => Some(Self::Init),
            "edit" => Some(Self::Edit),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TokenAccountingMode {
    ProviderExact,
    Char4Estimate,
    Unavailable,
}

impl TokenAccountingMode {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ProviderExact => "provider_exact",
            Self::Char4Estimate => "char4_estimate",
            Self::Unavailable => "unavailable",
        }
    }

    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "provider_exact" => Some(Self::ProviderExact),
            "char4_estimate" => Some(Self::Char4Estimate),
            "unavailable" => Some(Self::Unavailable),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum FailureBucket {
    VrLexError,
    VrParseError,
    VrLowerError,
    RustcSyntaxOrTypeError,
    RustcBorrowError,
    TestAssertionFailure,
    DriverErrorOrTimeout,
}

impl FailureBucket {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::VrLexError => "vr_lex_error",
            Self::VrParseError => "vr_parse_error",
            Self::VrLowerError => "vr_lower_error",
            Self::RustcSyntaxOrTypeError => "rustc_syntax_or_type_error",
            Self::RustcBorrowError => "rustc_borrow_error",
            Self::TestAssertionFailure => "test_assertion_failure",
            Self::DriverErrorOrTimeout => "driver_error_or_timeout",
        }
    }

    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "vr_lex_error" => Some(Self::VrLexError),
            "vr_parse_error" => Some(Self::VrParseError),
            "vr_lower_error" => Some(Self::VrLowerError),
            "rustc_syntax_or_type_error" => Some(Self::RustcSyntaxOrTypeError),
            "rustc_borrow_error" => Some(Self::RustcBorrowError),
            "test_assertion_failure" => Some(Self::TestAssertionFailure),
            "driver_error_or_timeout" => Some(Self::DriverErrorOrTimeout),
            _ => None,
        }
    }

    #[must_use]
    pub const fn all() -> [Self; 7] {
        [
            Self::VrLexError,
            Self::VrParseError,
            Self::VrLowerError,
            Self::RustcSyntaxOrTypeError,
            Self::RustcBorrowError,
            Self::TestAssertionFailure,
            Self::DriverErrorOrTimeout,
        ]
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvalOptions {
    pub driver: PathBuf,
    pub driver_args: Vec<String>,
    pub arms: Vec<EvalArm>,
    pub max_repairs: usize,
    pub suite: SuiteFilter,
    pub prompt_version: PromptVersion,
    pub model_id_override: Option<String>,
    pub task_ids: Vec<String>,
    pub attempt_timeout_secs: u64,
    pub test_timeout_secs: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttemptRecord {
    pub attempt: usize,
    pub raw_candidate: String,
    pub candidate_code: String,
    pub fence_stripped: bool,
    pub compile_pass: bool,
    pub initial_tests_pass: bool,
    pub edit_tests_pass: Option<bool>,
    pub passed: bool,
    pub failure_bucket: Option<FailureBucket>,
    pub error_codes: Vec<String>,
    pub feedback: Option<String>,
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub token_accounting_mode: TokenAccountingMode,
    pub grammar_card_overhead_est: u64,
    pub fewshot_overhead_est: u64,
    pub task_prompt_est: u64,
    pub repair_context_est: u64,
    pub latency_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CellEvaluation {
    pub model_id: String,
    pub task_id: String,
    pub category: String,
    pub arm: EvalArm,
    pub phase: EvalPhase,
    pub status: String,
    pub passed: bool,
    pub repairs_used: usize,
    pub regressed: Option<bool>,
    pub regression_basis: Option<String>,
    pub attempts: Vec<AttemptRecord>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TokenBreakdown {
    pub grammar_card_overhead_est: u64,
    pub fewshot_overhead_est: u64,
    pub task_prompt_est: u64,
    pub repair_context_est: u64,
    pub initial_input: u64,
    pub repair_input: u64,
    pub generation: u64,
    pub total_inference_tokens: u64,
    pub tokens_to_green: Option<u64>,
    pub accounted_attempts: usize,
    pub total_attempts: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ArmSummary {
    pub init_total: usize,
    pub init_compile_pass_at_0: usize,
    pub init_pass_at_0: usize,
    pub init_pass_within_k: usize,
    pub edit_eligible: usize,
    pub edit_skipped: usize,
    pub edit_pass_within_k: usize,
    pub edit_regressed: usize,
    pub first_pass_compilation_pct: f64,
    pub first_pass_conformance_pct: f64,
    pub init_pass_within_k_pct: f64,
    pub mean_repairs_passing_only: f64,
    pub mean_repairs_capped_overall: f64,
    pub regression_rate_after_edits_pct: f64,
    pub cross_agent_maintainability_pct: f64,
    pub tokens: TokenBreakdown,
    pub token_accounting_mode_counts: BTreeMap<String, usize>,
    pub failure_buckets: BTreeMap<String, usize>,
    pub by_category: BTreeMap<String, CategoryArmSummary>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CategoryArmSummary {
    pub init_total: usize,
    pub init_compile_pass_at_0: usize,
    pub init_pass_at_0: usize,
    pub init_pass_within_k: usize,
    pub edit_eligible: usize,
    pub edit_pass_within_k: usize,
    pub edit_regressed: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EvalReceipt {
    pub schema_version: u32,
    pub suite: String,
    pub prompt_version: String,
    pub rustc_version: String,
    pub max_repairs: usize,
    pub arms: Vec<EvalArm>,
    pub task_ids: Vec<String>,
    pub prompt_hashes: PromptHashes,
    pub models: Vec<String>,
    pub evaluations: Vec<CellEvaluation>,
    pub overall: BTreeMap<String, ArmSummary>,
    pub by_model: BTreeMap<String, BTreeMap<String, ArmSummary>>,
}

/// Deterministically strips an outer markdown code fence (e.g. ```` ```rust ... ``` ```` or ```` ```vr ... ``` ````)
/// and normalizes CRLF to LF.
#[must_use]
pub fn strip_outer_code_fence(raw: &str) -> (String, bool) {
    let normalized = raw.replace("\r\n", "\n");
    let trimmed = normalized.trim();
    if !trimmed.starts_with("```") {
        return (normalized, false);
    }
    let Some(first_nl) = trimmed.find('\n') else {
        return (normalized, false);
    };
    let rest = &trimmed[first_nl + 1..];
    if let Some(stripped) = rest.strip_suffix("```") {
        let interior = stripped.strip_suffix('\n').unwrap_or(stripped);
        let mut out = interior.to_string();
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        return (out, true);
    }
    // Also handle closing fence on its own line followed by trailing whitespace.
    let lines: Vec<&str> = rest.lines().collect();
    if let Some(close_idx) = lines.iter().rposition(|l| l.trim() == "```") {
        let mut out = lines[..close_idx].join("\n");
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        return (out, true);
    }
    (normalized, false)
}

/// Runs the full empirical LLM evaluation matrix according to `opts`.
///
/// # Errors
/// Returns an error if `rustc --version` cannot be invoked or an unknown task ID is requested.
pub fn run_eval(opts: &EvalOptions) -> Result<EvalReceipt, String> {
    let rustc_ver = detect_rustc_version()?;
    let mut selected_tasks: Vec<&'static BenchTask> = Vec::with_capacity(opts.task_ids.len());
    for id in &opts.task_ids {
        let task = find_task(id).ok_or_else(|| format!("unknown task `{id}`"))?;
        if !opts.suite.matches(task.suite) {
            return Err(format!(
                "task `{id}` belongs to suite `{}` which does not match requested `--suite {}`",
                task.suite.as_str(),
                opts.suite.as_str()
            ));
        }
        selected_tasks.push(task);
    }

    let mut evaluations = Vec::with_capacity(selected_tasks.len() * opts.arms.len() * 2);

    for task in &selected_tasks {
        for &arm in &opts.arms {
            let (init_cell, passing_init_code) = run_cell(opts, task, arm, EvalPhase::Init, None);
            let model_id = init_cell.model_id.clone();
            let init_passed = init_cell.passed;
            evaluations.push(init_cell);

            if init_passed && let Some(init_src) = passing_init_code {
                let (edit_cell, _) = run_cell(opts, task, arm, EvalPhase::Edit, Some(&init_src));
                evaluations.push(edit_cell);
            } else {
                evaluations.push(CellEvaluation {
                    model_id,
                    task_id: task.id.to_string(),
                    category: task.category.as_str().to_string(),
                    arm,
                    phase: EvalPhase::Edit,
                    status: String::from("skipped_init_not_green"),
                    passed: false,
                    repairs_used: 0,
                    regressed: None,
                    regression_basis: None,
                    attempts: Vec::new(),
                });
            }
        }
    }

    Ok(build_receipt(
        EVAL_SCHEMA_VERSION,
        opts.suite.as_str().to_string(),
        opts.prompt_version.as_str().to_string(),
        rustc_ver,
        opts.max_repairs,
        opts.arms.clone(),
        opts.task_ids.clone(),
        prompt_hashes_for(opts.prompt_version),
        evaluations,
    ))
}

fn run_cell(
    opts: &EvalOptions,
    task: &BenchTask,
    arm: EvalArm,
    phase: EvalPhase,
    init_source_for_edit: Option<&str>,
) -> (CellEvaluation, Option<String>) {
    let mut attempts = Vec::new();
    let mut previous_code: Option<String> = None;
    let mut previous_feedback: Option<String> = None;
    let mut observed_model_id = opts
        .model_id_override
        .clone()
        .unwrap_or_else(|| String::from("unknown"));
    let mut passing_code: Option<String> = None;

    for attempt in 0..=opts.max_repairs {
        let built = build_eval_prompt(
            opts.prompt_version,
            arm,
            phase,
            task,
            init_source_for_edit,
            attempt,
            previous_code.as_deref(),
            previous_feedback.as_deref(),
        );
        let req_json = build_driver_request_json(
            task,
            phase,
            arm,
            attempt,
            opts.max_repairs,
            &built.full_prompt,
            previous_code.as_deref(),
            previous_feedback.as_deref(),
        );

        let started = Instant::now();
        let driver_res = invoke_driver(
            &opts.driver,
            &opts.driver_args,
            &req_json,
            Duration::from_secs(opts.attempt_timeout_secs),
        );
        let wall_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);

        match driver_res {
            Err(driver_err) => {
                let rec = AttemptRecord {
                    attempt,
                    raw_candidate: String::new(),
                    candidate_code: String::new(),
                    fence_stripped: false,
                    compile_pass: false,
                    initial_tests_pass: false,
                    edit_tests_pass: if phase == EvalPhase::Edit {
                        Some(false)
                    } else {
                        None
                    },
                    passed: false,
                    failure_bucket: Some(FailureBucket::DriverErrorOrTimeout),
                    error_codes: Vec::new(),
                    feedback: Some(driver_err.clone()),
                    input_tokens: None,
                    output_tokens: None,
                    token_accounting_mode: TokenAccountingMode::Unavailable,
                    grammar_card_overhead_est: built.grammar_card_overhead_est,
                    fewshot_overhead_est: built.fewshot_overhead_est,
                    task_prompt_est: built.task_prompt_est,
                    repair_context_est: built.repair_context_est,
                    latency_ms: wall_ms,
                };
                if previous_feedback.is_none() {
                    previous_feedback = Some(driver_err);
                }
                attempts.push(rec);
            }
            Ok(resp) => {
                if opts.model_id_override.is_none() {
                    observed_model_id = resp.model_id;
                }
                let (stripped, fence_stripped) = strip_outer_code_fence(&resp.candidate_code);
                let eval_out = evaluate_candidate(
                    arm,
                    phase,
                    task,
                    &stripped,
                    Duration::from_secs(opts.test_timeout_secs),
                );
                let rec = AttemptRecord {
                    attempt,
                    raw_candidate: resp.candidate_code,
                    candidate_code: stripped.clone(),
                    fence_stripped,
                    compile_pass: eval_out.compile_pass,
                    initial_tests_pass: eval_out.initial_tests_pass,
                    edit_tests_pass: eval_out.edit_tests_pass,
                    passed: eval_out.passed,
                    failure_bucket: eval_out.failure_bucket,
                    error_codes: eval_out.error_codes,
                    feedback: eval_out.feedback.clone(),
                    input_tokens: resp.input_tokens,
                    output_tokens: resp.output_tokens,
                    token_accounting_mode: resp.token_accounting_mode,
                    grammar_card_overhead_est: built.grammar_card_overhead_est,
                    fewshot_overhead_est: built.fewshot_overhead_est,
                    task_prompt_est: built.task_prompt_est,
                    repair_context_est: built.repair_context_est,
                    latency_ms: resp.latency_ms,
                };
                let passed = rec.passed;
                previous_code = Some(stripped.clone());
                previous_feedback = eval_out.feedback;
                attempts.push(rec);
                if passed {
                    passing_code = Some(stripped);
                    break;
                }
            }
        }
    }

    let passed = passing_code.is_some();
    let repairs_used = if passed {
        attempts.len().saturating_sub(1)
    } else {
        opts.max_repairs
    };

    let (regressed, regression_basis) = if phase == EvalPhase::Edit {
        if let Some(final_att) = attempts.last() {
            if final_att.compile_pass && final_att.initial_tests_pass {
                (Some(false), Some(String::from("preserved")))
            } else if final_att.failure_bucket == Some(FailureBucket::DriverErrorOrTimeout) {
                (Some(true), Some(String::from("driver_error")))
            } else if !final_att.compile_pass {
                (Some(true), Some(String::from("compile_fail")))
            } else {
                (Some(true), Some(String::from("initial_test_fail")))
            }
        } else {
            (Some(true), Some(String::from("driver_error")))
        }
    } else {
        (None, None)
    };

    let status = if passed {
        String::from("passed")
    } else {
        String::from("failed")
    };

    (
        CellEvaluation {
            model_id: observed_model_id,
            task_id: task.id.to_string(),
            category: task.category.as_str().to_string(),
            arm,
            phase,
            status,
            passed,
            repairs_used,
            regressed,
            regression_basis,
            attempts,
        },
        passing_code,
    )
}

#[derive(Debug)]
struct DriverResponse {
    candidate_code: String,
    model_id: String,
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    token_accounting_mode: TokenAccountingMode,
    latency_ms: u64,
}

#[allow(clippy::too_many_arguments)]
fn build_driver_request_json(
    task: &BenchTask,
    phase: EvalPhase,
    arm: EvalArm,
    attempt: usize,
    max_repairs: usize,
    prompt: &str,
    previous_code: Option<&str>,
    feedback: Option<&str>,
) -> String {
    let prev_val = previous_code.map_or_else(|| String::from("null"), json_escape);
    let fb_val = feedback.map_or_else(|| String::from("null"), json_escape);
    format!(
        "{{\"schema_version\":{},\"task_id\":{},\"category\":{},\"phase\":{},\"arm\":{},\"language\":{},\"attempt\":{},\"max_repairs\":{},\"prompt\":{},\"previous_code\":{prev_val},\"feedback\":{fb_val}}}\n",
        EVAL_SCHEMA_VERSION,
        json_escape(task.id),
        json_escape(task.category.as_str()),
        json_escape(phase.as_str()),
        json_escape(arm.as_str()),
        json_escape(arm.language_str()),
        attempt,
        max_repairs,
        json_escape(prompt),
    )
}

fn read_bounded_to_eof<R: Read>(mut reader: R, max_bytes: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        match reader.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                if out.len() < max_bytes {
                    let take = n.min(max_bytes - out.len());
                    out.extend_from_slice(&chunk[..take]);
                }
            }
        }
    }
    out
}

fn invoke_driver(
    driver: &Path,
    driver_args: &[String],
    request_line: &str,
    timeout: Duration,
) -> Result<DriverResponse, String> {
    let mut child = Command::new(driver)
        .args(driver_args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| String::from("failed to spawn driver process"))?;

    let stdout_pipe = child
        .stdout
        .take()
        .ok_or_else(|| String::from("failed to capture driver stdout"))?;
    let stderr_pipe = child
        .stderr
        .take()
        .ok_or_else(|| String::from("failed to capture driver stderr"))?;

    let out_handle =
        thread::spawn(move || read_bounded_to_eof(stdout_pipe, MAX_PIPE_CAPTURE_BYTES));
    let err_handle =
        thread::spawn(move || read_bounded_to_eof(stderr_pipe, MAX_PIPE_CAPTURE_BYTES));

    let req_bytes = request_line.as_bytes().to_vec();
    let in_handle = child.stdin.take().map(|mut stdin| {
        thread::spawn(move || {
            let _ = stdin.write_all(&req_bytes);
            let _ = stdin.flush();
        })
    });

    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    if let Some(h) = in_handle {
                        let _ = h.join();
                    }
                    let _ = out_handle.join();
                    let _ = err_handle.join();
                    return Err(format!("driver timed out after {}s", timeout.as_secs()));
                }
                thread::sleep(Duration::from_millis(10));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                if let Some(h) = in_handle {
                    let _ = h.join();
                }
                let _ = out_handle.join();
                let _ = err_handle.join();
                return Err(String::from("driver process wait failed"));
            }
        }
    };

    if let Some(h) = in_handle {
        let _ = h.join();
    }
    let stdout_bytes = out_handle.join().unwrap_or_default();
    let _stderr_bytes = err_handle.join().unwrap_or_default();

    if !status.success() {
        let msg = match status.code() {
            Some(code) => format!("driver exited with non-zero status (code {code})"),
            None => String::from("driver terminated by signal"),
        };
        return Err(msg);
    }

    let stdout_str = String::from_utf8(stdout_bytes)
        .map_err(|_| String::from("driver returned non-UTF-8 response"))?;
    parse_driver_response(stdout_str.trim())
        .map_err(|_| String::from("driver returned invalid JSON response"))
}

fn parse_driver_response(raw: &str) -> Result<DriverResponse, String> {
    let val = parse_json(raw).map_err(|e| format!("invalid driver response JSON: {e}"))?;
    let obj = val
        .as_object()
        .ok_or_else(|| String::from("driver response must be a JSON object"))?;

    let allowed: BTreeSet<&str> = [
        "candidate_code",
        "model_id",
        "input_tokens",
        "output_tokens",
        "token_accounting_mode",
        "latency_ms",
    ]
    .into_iter()
    .collect();

    for key in obj.keys() {
        if !allowed.contains(key.as_str()) {
            return Err(format!("unknown key `{key}` in driver response"));
        }
    }
    for req in &allowed {
        if !obj.contains_key(*req) {
            return Err(format!("missing required key `{req}` in driver response"));
        }
    }

    let candidate_code = obj
        .get("candidate_code")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| String::from("`candidate_code` must be a string"))?
        .to_string();
    let model_id = obj
        .get("model_id")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| String::from("`model_id` must be a string"))?
        .trim()
        .to_string();
    if model_id.is_empty() {
        return Err(String::from("`model_id` must not be empty"));
    }

    let input_tokens =
        match obj.get("input_tokens") {
            Some(JsonValue::Null) => None,
            Some(v) => Some(v.as_u64().ok_or_else(|| {
                String::from("`input_tokens` must be non-negative integer or null")
            })?),
            None => None,
        };
    let output_tokens =
        match obj.get("output_tokens") {
            Some(JsonValue::Null) => None,
            Some(v) => Some(v.as_u64().ok_or_else(|| {
                String::from("`output_tokens` must be non-negative integer or null")
            })?),
            None => None,
        };

    let mode_str = obj
        .get("token_accounting_mode")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| String::from("`token_accounting_mode` must be a string"))?;
    let token_accounting_mode = TokenAccountingMode::parse(mode_str)
        .ok_or_else(|| format!("invalid `token_accounting_mode` `{mode_str}`"))?;

    match token_accounting_mode {
        TokenAccountingMode::ProviderExact | TokenAccountingMode::Char4Estimate => {
            if input_tokens.is_none() || output_tokens.is_none() {
                return Err(format!(
                    "`token_accounting_mode` `{mode_str}` requires non-null input_tokens and output_tokens"
                ));
            }
        }
        TokenAccountingMode::Unavailable => {
            if input_tokens.is_some() || output_tokens.is_some() {
                return Err(String::from(
                    "`token_accounting_mode` `unavailable` requires null input_tokens and output_tokens",
                ));
            }
        }
    }

    let latency_ms = obj
        .get("latency_ms")
        .and_then(JsonValue::as_u64)
        .ok_or_else(|| String::from("`latency_ms` must be a non-negative integer"))?;

    Ok(DriverResponse {
        candidate_code,
        model_id,
        input_tokens,
        output_tokens,
        token_accounting_mode,
        latency_ms,
    })
}

struct CandidateOutcome {
    compile_pass: bool,
    initial_tests_pass: bool,
    edit_tests_pass: Option<bool>,
    passed: bool,
    failure_bucket: Option<FailureBucket>,
    error_codes: Vec<String>,
    feedback: Option<String>,
}

fn evaluate_candidate(
    arm: EvalArm,
    phase: EvalPhase,
    task: &BenchTask,
    candidate_code: &str,
    test_timeout: Duration,
) -> CandidateOutcome {
    let edit_default = if phase == EvalPhase::Edit {
        Some(false)
    } else {
        None
    };

    let (rs_source, vr_context) = match arm {
        EvalArm::Rs => (candidate_code.to_string(), None),
        EvalArm::Vr0Shot | EvalArm::VrFewShot => {
            let lexed = Lexer::new(candidate_code).tokenize();
            if !lexed.diagnostics.is_empty() {
                let (codes, fb) = format_vr_diagnostics(candidate_code, &lexed.diagnostics);
                return CandidateOutcome {
                    compile_pass: false,
                    initial_tests_pass: false,
                    edit_tests_pass: edit_default,
                    passed: false,
                    failure_bucket: Some(FailureBucket::VrLexError),
                    error_codes: codes,
                    feedback: Some(fb),
                };
            }
            let parsed = Parser::new(candidate_code, lexed.tokens).parse_module();
            if !parsed.diagnostics.is_empty() {
                let (codes, fb) = format_vr_diagnostics(candidate_code, &parsed.diagnostics);
                return CandidateOutcome {
                    compile_pass: false,
                    initial_tests_pass: false,
                    edit_tests_pass: edit_default,
                    passed: false,
                    failure_bucket: Some(FailureBucket::VrParseError),
                    error_codes: codes,
                    feedback: Some(fb),
                };
            }
            let lowered = match Lowerer::new().lower_module(candidate_code, &parsed.module) {
                Ok(out) => out,
                Err(err) => {
                    let (codes, fb) = format_vr_diagnostics(candidate_code, &err.diagnostics);
                    return CandidateOutcome {
                        compile_pass: false,
                        initial_tests_pass: false,
                        edit_tests_pass: edit_default,
                        passed: false,
                        failure_bucket: Some(FailureBucket::VrLowerError),
                        error_codes: codes,
                        feedback: Some(fb),
                    };
                }
            };
            let rs = lowered.rs_source.clone();
            (rs, Some(lowered))
        }
    };

    let temp = match EvalTempDir::new("vr_bench_eval") {
        Ok(t) => t,
        Err(e) => {
            return CandidateOutcome {
                compile_pass: false,
                initial_tests_pass: false,
                edit_tests_pass: edit_default,
                passed: false,
                failure_bucket: Some(FailureBucket::DriverErrorOrTimeout),
                error_codes: Vec::new(),
                feedback: Some(e),
            };
        }
    };

    let sol_path = temp.path().join("solution.rs");
    let rlib_path = temp.path().join("libsolution.rlib");
    if let Err(e) = fs::write(&sol_path, &rs_source) {
        return CandidateOutcome {
            compile_pass: false,
            initial_tests_pass: false,
            edit_tests_pass: edit_default,
            passed: false,
            failure_bucket: Some(FailureBucket::DriverErrorOrTimeout),
            error_codes: Vec::new(),
            feedback: Some(format!("failed to write solution.rs: {e}")),
        };
    }

    let comp = match Command::new("rustc")
        .arg("--crate-type")
        .arg("lib")
        .arg("--edition")
        .arg("2021")
        .arg("--crate-name")
        .arg("solution")
        .arg("--error-format=json")
        .arg("-o")
        .arg(&rlib_path)
        .arg(&sol_path)
        .output()
    {
        Ok(o) => o,
        Err(e) => {
            return CandidateOutcome {
                compile_pass: false,
                initial_tests_pass: false,
                edit_tests_pass: edit_default,
                passed: false,
                failure_bucket: Some(FailureBucket::DriverErrorOrTimeout),
                error_codes: Vec::new(),
                feedback: Some(format!("failed to invoke rustc: {e}")),
            };
        }
    };

    let temp_dir_str = temp.path().to_string_lossy().into_owned();
    let sol_path_str = sol_path.to_string_lossy().into_owned();

    if !comp.status.success() {
        let stderr_str = String::from_utf8_lossy(&comp.stderr);
        let raw_diags = parse_rustc_json_diagnostics(&stderr_str);
        let mut codes: Vec<String> = Vec::new();
        let mut rendered = String::new();

        if let Some(lowered) = &vr_context {
            let line_idx = LineIndex::new(candidate_code);
            for rd in &raw_diags {
                if rd.level != DiagnosticLevel::Error {
                    continue;
                }
                if let Some(c) = &rd.code
                    && !codes.contains(c)
                {
                    codes.push(c.clone());
                }
                let mapped = map_rustc_diagnostic_for_file(
                    rd,
                    &lowered.span_map,
                    candidate_code,
                    &lowered.rs_source,
                    Some(&sol_path_str),
                );
                let code_prefix = mapped
                    .code
                    .as_deref()
                    .map_or_else(String::new, |c| format!("[{c}] "));
                let loc = mapped.spans.first().map_or_else(
                    || String::from("solution.vr:1:1"),
                    |sp| {
                        let lc = line_idx.line_col(candidate_code, sp.span.start);
                        format!("solution.vr:{}:{}", lc.line, lc.col)
                    },
                );
                rendered.push_str(&format!(
                    "{loc}: error {code_prefix}{}\n",
                    sanitize_paths(&mapped.message, &temp_dir_str, "solution.vr")
                ));
                for sp in &mapped.spans {
                    if let Some(lbl) = &sp.label {
                        let lc = line_idx.line_col(candidate_code, sp.span.start);
                        rendered.push_str(&format!(
                            "  --> solution.vr:{}:{}: {}\n",
                            lc.line,
                            lc.col,
                            sanitize_paths(lbl, &temp_dir_str, "solution.vr")
                        ));
                    }
                }
                for note in &mapped.notes {
                    rendered.push_str(&format!(
                        "  note: {}\n",
                        sanitize_paths(note, &temp_dir_str, "solution.vr")
                    ));
                }
            }
        } else {
            let line_idx = LineIndex::new(&rs_source);
            for rd in &raw_diags {
                if rd.level != DiagnosticLevel::Error {
                    continue;
                }
                if let Some(c) = &rd.code
                    && !codes.contains(c)
                {
                    codes.push(c.clone());
                }
                let code_prefix = rd
                    .code
                    .as_deref()
                    .map_or_else(String::new, |c| format!("[{c}] "));
                let loc = rd.spans.first().map_or_else(
                    || String::from("solution.rs:1:1"),
                    |sp| {
                        let lc = line_idx.line_col(&rs_source, sp.byte_start);
                        format!("solution.rs:{}:{}", lc.line, lc.col)
                    },
                );
                rendered.push_str(&format!(
                    "{loc}: error {code_prefix}{}\n",
                    sanitize_paths(&rd.message, &temp_dir_str, "solution.rs")
                ));
            }
        }

        if rendered.is_empty() {
            let fallback_name = if vr_context.is_some() {
                "solution.vr"
            } else {
                "solution.rs"
            };
            rendered = sanitize_paths(&stderr_str, &temp_dir_str, fallback_name);
        }

        let is_borrow = codes
            .iter()
            .any(|c| BORROW_CODES.binary_search(&c.as_str()).is_ok());
        let bucket = if is_borrow {
            FailureBucket::RustcBorrowError
        } else {
            FailureBucket::RustcSyntaxOrTypeError
        };

        return CandidateOutcome {
            compile_pass: false,
            initial_tests_pass: false,
            edit_tests_pass: edit_default,
            passed: false,
            failure_bucket: Some(bucket),
            error_codes: codes,
            feedback: Some(rendered.trim().to_string()),
        };
    }

    // Compile & run initial tests.rs.
    let (init_ok, init_err_codes, init_fb, init_is_compile_err) = run_test_suite(
        temp.path(),
        &rlib_path,
        "tests.rs",
        "test_init_bin",
        task.tests_rs,
        &temp_dir_str,
        test_timeout,
    );

    if phase == EvalPhase::Init {
        if init_ok {
            return CandidateOutcome {
                compile_pass: true,
                initial_tests_pass: true,
                edit_tests_pass: None,
                passed: true,
                failure_bucket: None,
                error_codes: Vec::new(),
                feedback: None,
            };
        }
        let bucket = if init_is_compile_err {
            if init_err_codes
                .iter()
                .any(|c| BORROW_CODES.binary_search(&c.as_str()).is_ok())
            {
                FailureBucket::RustcBorrowError
            } else {
                FailureBucket::RustcSyntaxOrTypeError
            }
        } else {
            FailureBucket::TestAssertionFailure
        };
        return CandidateOutcome {
            compile_pass: true,
            initial_tests_pass: false,
            edit_tests_pass: None,
            passed: false,
            failure_bucket: Some(bucket),
            error_codes: init_err_codes,
            feedback: init_fb,
        };
    }

    // Edit phase: run BOTH tests.rs AND edit_tests.rs!
    let (edit_ok, edit_err_codes, edit_fb, edit_is_compile_err) = run_test_suite(
        temp.path(),
        &rlib_path,
        "edit_tests.rs",
        "test_edit_bin",
        task.edit_tests_rs,
        &temp_dir_str,
        test_timeout,
    );

    if init_ok && edit_ok {
        return CandidateOutcome {
            compile_pass: true,
            initial_tests_pass: true,
            edit_tests_pass: Some(true),
            passed: true,
            failure_bucket: None,
            error_codes: Vec::new(),
            feedback: None,
        };
    }

    let mut combined_codes = init_err_codes;
    for c in edit_err_codes {
        if !combined_codes.contains(&c) {
            combined_codes.push(c);
        }
    }
    let mut combined_fb = String::new();
    if let Some(fb) = init_fb {
        combined_fb.push_str("[initial tests]\n");
        combined_fb.push_str(&fb);
        combined_fb.push('\n');
    }
    if let Some(fb) = edit_fb {
        combined_fb.push_str("[edit tests]\n");
        combined_fb.push_str(&fb);
    }
    let is_compile = (!init_ok && init_is_compile_err) || (!edit_ok && edit_is_compile_err);
    let bucket = if is_compile {
        if combined_codes
            .iter()
            .any(|c| BORROW_CODES.binary_search(&c.as_str()).is_ok())
        {
            FailureBucket::RustcBorrowError
        } else {
            FailureBucket::RustcSyntaxOrTypeError
        }
    } else {
        FailureBucket::TestAssertionFailure
    };

    CandidateOutcome {
        compile_pass: true,
        initial_tests_pass: init_ok,
        edit_tests_pass: Some(edit_ok),
        passed: false,
        failure_bucket: Some(bucket),
        error_codes: combined_codes,
        feedback: Some(combined_fb.trim().to_string()),
    }
}

fn run_test_suite(
    dir: &Path,
    rlib_path: &Path,
    file_name: &str,
    bin_name: &str,
    tests_src: &str,
    temp_dir_str: &str,
    timeout: Duration,
) -> (bool, Vec<String>, Option<String>, bool) {
    let test_src_path = dir.join(file_name);
    let test_bin_path = dir.join(bin_name);
    if let Err(e) = fs::write(&test_src_path, tests_src) {
        return (
            false,
            Vec::new(),
            Some(format!("failed to write {file_name}: {e}")),
            false,
        );
    }

    let comp = match Command::new("rustc")
        .arg("--edition")
        .arg("2021")
        .arg("--test")
        .arg("--error-format=json")
        .arg("--extern")
        .arg(format!("solution={}", rlib_path.display()))
        .arg("-o")
        .arg(&test_bin_path)
        .arg(&test_src_path)
        .output()
    {
        Ok(o) => o,
        Err(e) => {
            return (
                false,
                Vec::new(),
                Some(format!("failed to invoke rustc for {file_name}: {e}")),
                true,
            );
        }
    };

    if !comp.status.success() {
        let stderr = String::from_utf8_lossy(&comp.stderr);
        let raw_diags = parse_rustc_json_diagnostics(&stderr);
        let mut codes = Vec::new();
        let mut msg = String::new();
        for rd in &raw_diags {
            if rd.level != DiagnosticLevel::Error {
                continue;
            }
            if let Some(c) = &rd.code
                && !codes.contains(c)
            {
                codes.push(c.clone());
            }
            let cp = rd
                .code
                .as_deref()
                .map_or_else(String::new, |c| format!("[{c}] "));
            msg.push_str(&format!(
                "{file_name}: error {cp}{}\n",
                sanitize_paths(&rd.message, temp_dir_str, file_name)
            ));
        }
        if msg.is_empty() {
            msg = sanitize_paths(&stderr, temp_dir_str, file_name);
        }
        return (false, codes, Some(msg.trim().to_string()), true);
    }

    let mut child = match Command::new(&test_bin_path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            return (
                false,
                Vec::new(),
                Some(format!("failed to run {file_name}: {e}")),
                false,
            );
        }
    };

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let out_h = thread::spawn(move || -> Vec<u8> {
        stdout_pipe.map_or_else(Vec::new, |r| read_bounded_to_eof(r, MAX_PIPE_CAPTURE_BYTES))
    });
    let err_h = thread::spawn(move || -> Vec<u8> {
        stderr_pipe.map_or_else(Vec::new, |r| read_bounded_to_eof(r, MAX_PIPE_CAPTURE_BYTES))
    });

    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = out_h.join();
                    let _ = err_h.join();
                    return (
                        false,
                        Vec::new(),
                        Some(format!(
                            "{file_name} timed out after {}s",
                            timeout.as_secs()
                        )),
                        false,
                    );
                }
                thread::sleep(Duration::from_millis(10));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = out_h.join();
                let _ = err_h.join();
                return (
                    false,
                    Vec::new(),
                    Some(format!("{file_name} wait failed: {e}")),
                    false,
                );
            }
        }
    };

    let out_bytes = out_h.join().unwrap_or_default();
    let err_bytes = err_h.join().unwrap_or_default();
    if status.success() {
        (true, Vec::new(), None, false)
    } else {
        let mut fb = String::new();
        let out_s = String::from_utf8_lossy(&out_bytes);
        let err_s = String::from_utf8_lossy(&err_bytes);
        if !out_s.trim().is_empty() {
            fb.push_str(out_s.trim());
        }
        if !err_s.trim().is_empty() {
            if !fb.is_empty() {
                fb.push('\n');
            }
            fb.push_str(err_s.trim());
        }
        if fb.is_empty() {
            fb = format!("{file_name} exited with status {status}");
        }
        let clean = sanitize_paths(&fb, temp_dir_str, file_name);
        (false, Vec::new(), Some(clean), false)
    }
}

fn format_vr_diagnostics(source: &str, diags: &[Diagnostic]) -> (Vec<String>, String) {
    let idx = LineIndex::new(source);
    let mut codes = Vec::new();
    let mut out = String::new();
    for d in diags {
        if let Some(c) = &d.code
            && !codes.contains(c)
        {
            codes.push(c.clone());
        }
        let cp = d
            .code
            .as_deref()
            .map_or_else(String::new, |c| format!("[{c}] "));
        let loc = d.spans.first().map_or_else(
            || String::from("solution.vr:1:1"),
            |sp| {
                let lc = idx.line_col(source, sp.span.start);
                format!("solution.vr:{}:{}", lc.line, lc.col)
            },
        );
        out.push_str(&format!("{loc}: error {cp}{}\n", d.message));
    }
    (codes, out.trim().to_string())
}

fn sanitize_paths(text: &str, temp_dir: &str, replacement_name: &str) -> String {
    let with_slash = format!("{temp_dir}/");
    text.replace(&with_slash, "")
        .replace(temp_dir, replacement_name)
}

fn detect_rustc_version() -> Result<String, String> {
    let out = Command::new("rustc")
        .arg("--version")
        .output()
        .map_err(|e| format!("failed to run `rustc --version`: {e}"))?;
    if !out.status.success() {
        return Err(String::from("`rustc --version` exited non-zero"));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

struct EvalTempDir {
    path: PathBuf,
}

impl EvalTempDir {
    fn new(prefix: &str) -> Result<Self, String> {
        let base = std::env::temp_dir();
        let pid = std::process::id();
        for _ in 0..64 {
            let seq = EVAL_SEQ.fetch_add(1, Ordering::Relaxed);
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.subsec_nanos());
            let dir = base.join(format!("{prefix}_{pid}_{seq}_{nanos}"));
            let mut builder = DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            match builder.create(&dir) {
                Ok(()) => return Ok(Self { path: dir }),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(format!("failed to create temp dir: {e}")),
            }
        }
        Err(String::from("exhausted temp dir creation attempts"))
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for EvalTempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

// =============================================================================
// Aggregation, Merging, JSON Serialization & Markdown Reporting
// =============================================================================

#[allow(clippy::too_many_arguments)]
fn build_receipt(
    schema_version: u32,
    suite: String,
    prompt_version: String,
    rustc_version: String,
    max_repairs: usize,
    arms: Vec<EvalArm>,
    task_ids: Vec<String>,
    prompt_hashes: PromptHashes,
    mut evaluations: Vec<CellEvaluation>,
) -> EvalReceipt {
    let task_order: BTreeMap<&str, usize> = task_ids
        .iter()
        .enumerate()
        .map(|(i, id)| (id.as_str(), i))
        .collect();
    let arm_order: BTreeMap<EvalArm, usize> =
        arms.iter().enumerate().map(|(i, &a)| (a, i)).collect();

    evaluations.sort_by(|a, b| {
        a.model_id
            .cmp(&b.model_id)
            .then_with(|| {
                task_order
                    .get(a.task_id.as_str())
                    .cmp(&task_order.get(b.task_id.as_str()))
            })
            .then_with(|| arm_order.get(&a.arm).cmp(&arm_order.get(&b.arm)))
            .then_with(|| a.phase.cmp(&b.phase))
    });

    let mut model_set: BTreeSet<String> = BTreeSet::new();
    for ev in &evaluations {
        model_set.insert(ev.model_id.clone());
    }
    let models: Vec<String> = model_set.into_iter().collect();

    let mut overall = BTreeMap::new();
    for &arm in &arms {
        let slice: Vec<&CellEvaluation> = evaluations.iter().filter(|e| e.arm == arm).collect();
        overall.insert(arm.as_str().to_string(), aggregate_arm(&slice, max_repairs));
    }

    let mut by_model = BTreeMap::new();
    for model in &models {
        let mut arm_map = BTreeMap::new();
        for &arm in &arms {
            let slice: Vec<&CellEvaluation> = evaluations
                .iter()
                .filter(|e| e.model_id == *model && e.arm == arm)
                .collect();
            arm_map.insert(arm.as_str().to_string(), aggregate_arm(&slice, max_repairs));
        }
        by_model.insert(model.clone(), arm_map);
    }

    EvalReceipt {
        schema_version,
        suite,
        prompt_version,
        rustc_version,
        max_repairs,
        arms,
        task_ids,
        prompt_hashes,
        models,
        evaluations,
        overall,
        by_model,
    }
}

fn pct(num: usize, den: usize) -> f64 {
    if den == 0 {
        0.0
    } else {
        (num as f64) * 100.0 / (den as f64)
    }
}

fn aggregate_arm(evals: &[&CellEvaluation], max_repairs: usize) -> ArmSummary {
    let mut init_total = 0usize;
    let mut init_compile_pass_at_0 = 0usize;
    let mut init_pass_at_0 = 0usize;
    let mut init_pass_within_k = 0usize;
    let mut edit_eligible = 0usize;
    let mut edit_skipped = 0usize;
    let mut edit_pass_within_k = 0usize;
    let mut edit_regressed = 0usize;

    let mut repairs_passing_sum = 0usize;
    let mut repairs_capped_sum = 0usize;

    let mut tokens = TokenBreakdown::default();
    let mut mode_counts: BTreeMap<String, usize> = BTreeMap::new();
    mode_counts.insert(TokenAccountingMode::ProviderExact.as_str().to_string(), 0);
    mode_counts.insert(TokenAccountingMode::Char4Estimate.as_str().to_string(), 0);
    mode_counts.insert(TokenAccountingMode::Unavailable.as_str().to_string(), 0);

    let mut failure_buckets: BTreeMap<String, usize> = BTreeMap::new();
    for b in FailureBucket::all() {
        failure_buckets.insert(b.as_str().to_string(), 0);
    }

    let mut by_category: BTreeMap<String, CategoryArmSummary> = BTreeMap::new();
    let mut green_tokens_sum = 0u64;
    let mut green_has_unavailable = false;

    for ev in evals {
        let cat = by_category.entry(ev.category.clone()).or_default();
        match ev.phase {
            EvalPhase::Init => {
                init_total += 1;
                cat.init_total += 1;
                if let Some(first) = ev.attempts.first() {
                    if first.compile_pass {
                        init_compile_pass_at_0 += 1;
                        cat.init_compile_pass_at_0 += 1;
                    }
                    if first.passed {
                        init_pass_at_0 += 1;
                        cat.init_pass_at_0 += 1;
                    }
                }
                if ev.passed {
                    init_pass_within_k += 1;
                    cat.init_pass_within_k += 1;
                    repairs_passing_sum += ev.repairs_used;
                    repairs_capped_sum += ev.repairs_used;
                } else {
                    repairs_capped_sum += max_repairs;
                }
            }
            EvalPhase::Edit => {
                if ev.status == "skipped_init_not_green" {
                    edit_skipped += 1;
                } else {
                    edit_eligible += 1;
                    cat.edit_eligible += 1;
                    if ev.passed {
                        edit_pass_within_k += 1;
                        cat.edit_pass_within_k += 1;
                    }
                    if ev.regressed == Some(true) {
                        edit_regressed += 1;
                        cat.edit_regressed += 1;
                    }
                }
            }
        }

        let mut cell_tokens = 0u64;
        let mut cell_has_unavailable = false;
        for att in &ev.attempts {
            tokens.total_attempts += 1;
            let att_accounted = att.token_accounting_mode != TokenAccountingMode::Unavailable
                && att.input_tokens.is_some()
                && att.output_tokens.is_some();
            if att_accounted {
                tokens.accounted_attempts += 1;
            } else {
                cell_has_unavailable = true;
            }
            tokens.grammar_card_overhead_est = tokens
                .grammar_card_overhead_est
                .saturating_add(att.grammar_card_overhead_est);
            tokens.fewshot_overhead_est = tokens
                .fewshot_overhead_est
                .saturating_add(att.fewshot_overhead_est);
            tokens.task_prompt_est = tokens.task_prompt_est.saturating_add(att.task_prompt_est);
            tokens.repair_context_est = tokens
                .repair_context_est
                .saturating_add(att.repair_context_est);

            let inp = att.input_tokens.unwrap_or(0);
            let out = att.output_tokens.unwrap_or(0);
            if att.attempt == 0 {
                tokens.initial_input = tokens.initial_input.saturating_add(inp);
            } else {
                tokens.repair_input = tokens.repair_input.saturating_add(inp);
            }
            tokens.generation = tokens.generation.saturating_add(out);
            let att_total = inp.saturating_add(out);
            tokens.total_inference_tokens = tokens.total_inference_tokens.saturating_add(att_total);
            cell_tokens = cell_tokens.saturating_add(att_total);

            if let Some(cnt) = mode_counts.get_mut(att.token_accounting_mode.as_str()) {
                *cnt += 1;
            }
            if let Some(bucket) = att.failure_bucket
                && let Some(cnt) = failure_buckets.get_mut(bucket.as_str())
            {
                *cnt += 1;
            }
        }
        if ev.passed {
            if cell_has_unavailable {
                green_has_unavailable = true;
            } else {
                green_tokens_sum = green_tokens_sum.saturating_add(cell_tokens);
            }
        }
    }
    tokens.tokens_to_green = if green_has_unavailable {
        None
    } else {
        Some(green_tokens_sum)
    };

    let mean_repairs_passing_only = if init_pass_within_k == 0 {
        0.0
    } else {
        (repairs_passing_sum as f64) / (init_pass_within_k as f64)
    };
    let mean_repairs_capped_overall = if init_total == 0 {
        0.0
    } else {
        (repairs_capped_sum as f64) / (init_total as f64)
    };

    ArmSummary {
        init_total,
        init_compile_pass_at_0,
        init_pass_at_0,
        init_pass_within_k,
        edit_eligible,
        edit_skipped,
        edit_pass_within_k,
        edit_regressed,
        first_pass_compilation_pct: pct(init_compile_pass_at_0, init_total),
        first_pass_conformance_pct: pct(init_pass_at_0, init_total),
        init_pass_within_k_pct: pct(init_pass_within_k, init_total),
        mean_repairs_passing_only,
        mean_repairs_capped_overall,
        regression_rate_after_edits_pct: pct(edit_regressed, edit_eligible),
        cross_agent_maintainability_pct: pct(edit_pass_within_k, edit_eligible),
        tokens,
        token_accounting_mode_counts: mode_counts,
        failure_buckets,
        by_category,
    }
}

/// Deterministically merges one or more `EvalReceipt` objects after verifying
/// matching schema, `rustc_version`, `max_repairs`, `arms`, `task_ids`, `prompt_hashes`,
/// and unique `(model_id, task_id, arm, phase)` evaluation cells.
///
/// # Errors
/// Returns an error if no receipts are supplied, any configuration disagrees, or
/// duplicate `(model_id, task_id, arm, phase)` cells are detected.
pub fn merge_receipts(receipts: &[EvalReceipt]) -> Result<EvalReceipt, String> {
    let Some(first) = receipts.first() else {
        return Err(String::from(
            "merge-receipts requires at least one input receipt",
        ));
    };
    for (idx, r) in receipts.iter().enumerate().skip(1) {
        if r.schema_version != first.schema_version {
            return Err(format!("receipt {idx} schema_version mismatch"));
        }
        if r.suite != first.suite {
            return Err(format!("receipt {idx} suite mismatch"));
        }
        if r.prompt_version != first.prompt_version {
            return Err(format!("receipt {idx} prompt_version mismatch"));
        }
        if r.rustc_version != first.rustc_version {
            return Err(format!("receipt {idx} rustc_version mismatch"));
        }
        if r.max_repairs != first.max_repairs {
            return Err(format!("receipt {idx} max_repairs mismatch"));
        }
        if r.arms != first.arms {
            return Err(format!("receipt {idx} arms mismatch"));
        }
        if r.task_ids != first.task_ids {
            return Err(format!("receipt {idx} task_ids mismatch"));
        }
        if r.prompt_hashes != first.prompt_hashes {
            return Err(format!("receipt {idx} prompt_hashes mismatch"));
        }
    }

    let mut seen_cells: BTreeSet<(String, String, EvalArm, EvalPhase)> = BTreeSet::new();
    let mut combined_evals = Vec::new();
    for r in receipts {
        for ev in &r.evaluations {
            let key = (ev.model_id.clone(), ev.task_id.clone(), ev.arm, ev.phase);
            if !seen_cells.insert(key) {
                return Err(format!(
                    "duplicate evaluation cell ({}, {}, {}, {})",
                    ev.model_id,
                    ev.task_id,
                    ev.arm.as_str(),
                    ev.phase.as_str()
                ));
            }
            combined_evals.push(ev.clone());
        }
    }

    Ok(build_receipt(
        first.schema_version,
        first.suite.clone(),
        first.prompt_version.clone(),
        first.rustc_version.clone(),
        first.max_repairs,
        first.arms.clone(),
        first.task_ids.clone(),
        first.prompt_hashes.clone(),
        combined_evals,
    ))
}

impl EvalReceipt {
    #[must_use]
    pub fn to_json(&self) -> String {
        let mut out = String::new();
        out.push_str("{\n");
        out.push_str(&format!("  \"schema_version\": {},\n", self.schema_version));
        if self.schema_version >= 2 {
            out.push_str(&format!("  \"suite\": {},\n", json_escape(&self.suite)));
            out.push_str(&format!(
                "  \"prompt_version\": {},\n",
                json_escape(&self.prompt_version)
            ));
        }
        out.push_str(&format!(
            "  \"rustc_version\": {},\n",
            json_escape(&self.rustc_version)
        ));
        out.push_str(&format!("  \"max_repairs\": {},\n", self.max_repairs));

        out.push_str("  \"arms\": [");
        for (i, arm) in self.arms.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            out.push_str(&json_escape(arm.as_str()));
        }
        out.push_str("],\n");

        out.push_str("  \"task_ids\": [");
        for (i, id) in self.task_ids.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            out.push_str(&json_escape(id));
        }
        out.push_str("],\n");

        out.push_str(&format!(
            "  \"prompt_hashes\": {{\"vr_grammar_card\": {}, \"rs_reminder\": {}, \"vr_fewshot_examples\": {}}},\n",
            json_escape(&self.prompt_hashes.vr_grammar_card),
            json_escape(&self.prompt_hashes.rs_reminder),
            json_escape(&self.prompt_hashes.vr_fewshot_examples),
        ));

        out.push_str("  \"models\": [");
        for (i, m) in self.models.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            out.push_str(&json_escape(m));
        }
        out.push_str("],\n");

        out.push_str("  \"overall\": {\n");
        for (i, (arm, sum)) in self.overall.iter().enumerate() {
            if i > 0 {
                out.push_str(",\n");
            }
            out.push_str(&format!(
                "    {}: {}",
                json_escape(arm),
                arm_summary_to_json(sum)
            ));
        }
        out.push_str("\n  },\n");

        out.push_str("  \"by_model\": {\n");
        for (mi, (model, arm_map)) in self.by_model.iter().enumerate() {
            if mi > 0 {
                out.push_str(",\n");
            }
            out.push_str(&format!("    {}: {{\n", json_escape(model)));
            for (ai, (arm, sum)) in arm_map.iter().enumerate() {
                if ai > 0 {
                    out.push_str(",\n");
                }
                out.push_str(&format!(
                    "      {}: {}",
                    json_escape(arm),
                    arm_summary_to_json(sum)
                ));
            }
            out.push_str("\n    }");
        }
        out.push_str("\n  },\n");

        out.push_str("  \"evaluations\": [\n");
        for (i, ev) in self.evaluations.iter().enumerate() {
            if i > 0 {
                out.push_str(",\n");
            }
            out.push_str("    ");
            out.push_str(&cell_to_json(ev));
        }
        out.push_str("\n  ]\n}\n");
        out
    }

    /// Parses a serialized `EvalReceipt` JSON document and recomputes deterministic summaries.
    ///
    /// # Errors
    /// Returns an error string if the JSON is malformed or missing required fields.
    pub fn from_json(raw: &str) -> Result<Self, String> {
        let root = parse_json(raw)?;
        let obj = root
            .as_object()
            .ok_or_else(|| String::from("receipt root must be a JSON object"))?;

        let schema_version = obj
            .get("schema_version")
            .and_then(JsonValue::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .ok_or_else(|| String::from("missing or invalid schema_version"))?;
        if schema_version != 1 && schema_version != EVAL_SCHEMA_VERSION {
            return Err(format!("unsupported schema_version `{schema_version}`"));
        }

        let suite = match obj.get("suite").and_then(JsonValue::as_str) {
            Some(s) => s.to_string(),
            None if schema_version == 1 => String::from("pilot-v0.1"),
            None => return Err(String::from("missing suite")),
        };
        let prompt_version = match obj.get("prompt_version").and_then(JsonValue::as_str) {
            Some(s) => s.to_string(),
            None if schema_version == 1 => String::from("v0.1"),
            None => return Err(String::from("missing prompt_version")),
        };

        let rustc_version = obj
            .get("rustc_version")
            .and_then(JsonValue::as_str)
            .ok_or_else(|| String::from("missing rustc_version"))?
            .to_string();
        let max_repairs = obj
            .get("max_repairs")
            .and_then(JsonValue::as_u64)
            .and_then(|v| usize::try_from(v).ok())
            .ok_or_else(|| String::from("missing max_repairs"))?;

        let arms_arr = obj
            .get("arms")
            .and_then(JsonValue::as_array)
            .ok_or_else(|| String::from("missing arms array"))?;
        let mut arms = Vec::with_capacity(arms_arr.len());
        for v in arms_arr {
            let s = v
                .as_str()
                .ok_or_else(|| String::from("arm must be string"))?;
            arms.push(EvalArm::parse(s).ok_or_else(|| format!("unknown arm `{s}`"))?);
        }

        let tasks_arr = obj
            .get("task_ids")
            .and_then(JsonValue::as_array)
            .ok_or_else(|| String::from("missing task_ids array"))?;
        let mut task_ids = Vec::with_capacity(tasks_arr.len());
        for v in tasks_arr {
            let s = v
                .as_str()
                .ok_or_else(|| String::from("task_id must be string"))?;
            task_ids.push(s.to_string());
        }

        let ph_obj = obj
            .get("prompt_hashes")
            .and_then(JsonValue::as_object)
            .ok_or_else(|| String::from("missing prompt_hashes object"))?;
        let hashes = PromptHashes {
            vr_grammar_card: ph_obj
                .get("vr_grammar_card")
                .and_then(JsonValue::as_str)
                .ok_or_else(|| String::from("missing prompt_hashes.vr_grammar_card"))?
                .to_string(),
            rs_reminder: ph_obj
                .get("rs_reminder")
                .and_then(JsonValue::as_str)
                .ok_or_else(|| String::from("missing prompt_hashes.rs_reminder"))?
                .to_string(),
            vr_fewshot_examples: ph_obj
                .get("vr_fewshot_examples")
                .and_then(JsonValue::as_str)
                .ok_or_else(|| String::from("missing prompt_hashes.vr_fewshot_examples"))?
                .to_string(),
        };

        let evals_arr = obj
            .get("evaluations")
            .and_then(JsonValue::as_array)
            .ok_or_else(|| String::from("missing evaluations array"))?;
        let mut evaluations = Vec::with_capacity(evals_arr.len());
        for v in evals_arr {
            evaluations.push(cell_from_json(v)?);
        }

        Ok(build_receipt(
            schema_version,
            suite,
            prompt_version,
            rustc_version,
            max_repairs,
            arms,
            task_ids,
            hashes,
            evaluations,
        ))
    }

    #[must_use]
    pub fn to_markdown(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "# Visual Rust Empirical LLM Benchmark Report ({}, prompts {})\n\n",
            self.suite, self.prompt_version
        ));
        out.push_str(&format!(
            "- **Suite / Prompts:** `{}` / `{}` (schema v{})\n- **Toolchain:** `{}`\n- **Tasks:** {} ({} planned cells across {} model(s) x {} arm(s) x 2 phases)\n- **Max Repairs (K):** {}\n- **Prompt Hashes:** `vr_grammar_card={}`, `rs_reminder={}`, `vr_fewshot_examples={}`\n\n",
            self.suite,
            self.prompt_version,
            self.schema_version,
            self.rustc_version,
            self.task_ids.len(),
            self.evaluations.len(),
            self.models.len(),
            self.arms.len(),
            self.max_repairs,
            self.prompt_hashes.vr_grammar_card,
            self.prompt_hashes.rs_reminder,
            self.prompt_hashes.vr_fewshot_examples,
        ));

        out.push_str("## Combined Overall Summary (All Models)\n\n");
        write_arm_table(&mut out, &self.arms, &self.overall);

        for model in &self.models {
            if let Some(arm_map) = self.by_model.get(model) {
                out.push_str(&format!("\n## Model: `{model}`\n\n"));
                write_arm_table(&mut out, &self.arms, arm_map);
            }
        }

        out.push_str("\n## Failure Taxonomy (All Attempts)\n\n");
        out.push_str("| Failure Bucket |");
        for arm in &self.arms {
            out.push_str(&format!(" `{}` |", arm.as_str()));
        }
        out.push_str("\n| --- |");
        for _ in &self.arms {
            out.push_str(" --- |");
        }
        out.push('\n');
        for bucket in FailureBucket::all() {
            out.push_str(&format!("| `{}` |", bucket.as_str()));
            for arm in &self.arms {
                let cnt = self
                    .overall
                    .get(arm.as_str())
                    .and_then(|s| s.failure_buckets.get(bucket.as_str()))
                    .copied()
                    .unwrap_or(0);
                out.push_str(&format!(" {cnt} |"));
            }
            out.push('\n');
        }

        out.push_str("\n## Structural Token Breakdown (All Attempts)\n\n");
        out.push_str("| Arm | Initial Input | Repair Input | Generation | Total Tokens | Tokens to Green | Grammar/Reminder Est | Few-Shot Est | Task Prompt Est | Repair Context Est |\n");
        out.push_str("| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |\n");
        for arm in &self.arms {
            if let Some(s) = self.overall.get(arm.as_str()) {
                let t = &s.tokens;
                let ttg = match t.tokens_to_green {
                    Some(v) => v.to_string(),
                    None => format!(
                        "N/A ({}/{} accounted)",
                        t.accounted_attempts, t.total_attempts
                    ),
                };
                out.push_str(&format!(
                    "| `{}` | {} | {} | {} | {} | {} | {} | {} | {} | {} |\n",
                    arm.as_str(),
                    t.initial_input,
                    t.repair_input,
                    t.generation,
                    t.total_inference_tokens,
                    ttg,
                    t.grammar_card_overhead_est,
                    t.fewshot_overhead_est,
                    t.task_prompt_est,
                    t.repair_context_est,
                ));
            }
        }

        out
    }
}

fn write_arm_table(out: &mut String, arms: &[EvalArm], map: &BTreeMap<String, ArmSummary>) {
    out.push_str("| Arm | 1st-Pass Compile | 1st-Pass Conform | Init Pass@K | Mean Repairs (Pass / Capped) | Edit Pass@K | Post-Edit Regression | Total Tokens |\n");
    out.push_str("| --- | --- | --- | --- | --- | --- | --- | --- |\n");
    for arm in arms {
        if let Some(s) = map.get(arm.as_str()) {
            out.push_str(&format!(
                "| `{}` | {}/{} ({:.1}%) | {}/{} ({:.1}%) | {}/{} ({:.1}%) | {:.2} / {:.2} | {}/{} ({:.1}%) | {}/{} ({:.1}%) | {} |\n",
                arm.as_str(),
                s.init_compile_pass_at_0,
                s.init_total,
                s.first_pass_compilation_pct,
                s.init_pass_at_0,
                s.init_total,
                s.first_pass_conformance_pct,
                s.init_pass_within_k,
                s.init_total,
                s.init_pass_within_k_pct,
                s.mean_repairs_passing_only,
                s.mean_repairs_capped_overall,
                s.edit_pass_within_k,
                s.edit_eligible,
                s.cross_agent_maintainability_pct,
                s.edit_regressed,
                s.edit_eligible,
                s.regression_rate_after_edits_pct,
                s.tokens.total_inference_tokens,
            ));
        }
    }
}

fn arm_summary_to_json(s: &ArmSummary) -> String {
    let mut modes = String::from("{");
    for (i, (k, v)) in s.token_accounting_mode_counts.iter().enumerate() {
        if i > 0 {
            modes.push_str(", ");
        }
        modes.push_str(&format!("{}: {v}", json_escape(k)));
    }
    modes.push('}');

    let mut buckets = String::from("{");
    for (i, (k, v)) in s.failure_buckets.iter().enumerate() {
        if i > 0 {
            buckets.push_str(", ");
        }
        buckets.push_str(&format!("{}: {v}", json_escape(k)));
    }
    buckets.push('}');

    let mut cats = String::from("{");
    for (i, (k, c)) in s.by_category.iter().enumerate() {
        if i > 0 {
            cats.push_str(", ");
        }
        cats.push_str(&format!(
            "{}: {{\"init_total\": {}, \"init_compile_pass_at_0\": {}, \"init_pass_at_0\": {}, \"init_pass_within_k\": {}, \"edit_eligible\": {}, \"edit_pass_within_k\": {}, \"edit_regressed\": {}}}",
            json_escape(k),
            c.init_total,
            c.init_compile_pass_at_0,
            c.init_pass_at_0,
            c.init_pass_within_k,
            c.edit_eligible,
            c.edit_pass_within_k,
            c.edit_regressed,
        ));
    }
    cats.push('}');

    let t = &s.tokens;
    let ttg_json = t
        .tokens_to_green
        .map_or_else(|| String::from("null"), |v| v.to_string());
    format!(
        "{{\"init_total\": {}, \"init_compile_pass_at_0\": {}, \"init_pass_at_0\": {}, \"init_pass_within_k\": {}, \"edit_eligible\": {}, \"edit_skipped\": {}, \"edit_pass_within_k\": {}, \"edit_regressed\": {}, \"first_pass_compilation_pct\": {:.2}, \"first_pass_conformance_pct\": {:.2}, \"init_pass_within_k_pct\": {:.2}, \"mean_repairs_passing_only\": {:.3}, \"mean_repairs_capped_overall\": {:.3}, \"regression_rate_after_edits_pct\": {:.2}, \"cross_agent_maintainability_pct\": {:.2}, \"tokens\": {{\"grammar_card_overhead_est\": {}, \"fewshot_overhead_est\": {}, \"task_prompt_est\": {}, \"repair_context_est\": {}, \"initial_input\": {}, \"repair_input\": {}, \"generation\": {}, \"total_inference_tokens\": {}, \"tokens_to_green\": {ttg_json}, \"accounted_attempts\": {}, \"total_attempts\": {}}}, \"token_accounting_mode_counts\": {modes}, \"failure_buckets\": {buckets}, \"by_category\": {cats}}}",
        s.init_total,
        s.init_compile_pass_at_0,
        s.init_pass_at_0,
        s.init_pass_within_k,
        s.edit_eligible,
        s.edit_skipped,
        s.edit_pass_within_k,
        s.edit_regressed,
        s.first_pass_compilation_pct,
        s.first_pass_conformance_pct,
        s.init_pass_within_k_pct,
        s.mean_repairs_passing_only,
        s.mean_repairs_capped_overall,
        s.regression_rate_after_edits_pct,
        s.cross_agent_maintainability_pct,
        t.grammar_card_overhead_est,
        t.fewshot_overhead_est,
        t.task_prompt_est,
        t.repair_context_est,
        t.initial_input,
        t.repair_input,
        t.generation,
        t.total_inference_tokens,
        t.accounted_attempts,
        t.total_attempts,
    )
}

fn cell_to_json(ev: &CellEvaluation) -> String {
    let reg = ev
        .regressed
        .map_or_else(|| String::from("null"), |b| b.to_string());
    let basis = ev
        .regression_basis
        .as_deref()
        .map_or_else(|| String::from("null"), json_escape);

    let mut atts = String::from("[");
    for (i, a) in ev.attempts.iter().enumerate() {
        if i > 0 {
            atts.push_str(", ");
        }
        let edit_ok = a
            .edit_tests_pass
            .map_or_else(|| String::from("null"), |b| b.to_string());
        let fb_bucket = a
            .failure_bucket
            .map_or_else(|| String::from("null"), |b| json_escape(b.as_str()));
        let fb = a
            .feedback
            .as_deref()
            .map_or_else(|| String::from("null"), json_escape);
        let inp = a
            .input_tokens
            .map_or_else(|| String::from("null"), |n| n.to_string());
        let out_t = a
            .output_tokens
            .map_or_else(|| String::from("null"), |n| n.to_string());
        let mut codes = String::from("[");
        for (ci, c) in a.error_codes.iter().enumerate() {
            if ci > 0 {
                codes.push_str(", ");
            }
            codes.push_str(&json_escape(c));
        }
        codes.push(']');

        atts.push_str(&format!(
            "{{\"attempt\": {}, \"raw_candidate\": {}, \"candidate_code\": {}, \"fence_stripped\": {}, \"compile_pass\": {}, \"initial_tests_pass\": {}, \"edit_tests_pass\": {edit_ok}, \"passed\": {}, \"failure_bucket\": {fb_bucket}, \"error_codes\": {codes}, \"feedback\": {fb}, \"input_tokens\": {inp}, \"output_tokens\": {out_t}, \"token_accounting_mode\": {}, \"grammar_card_overhead_est\": {}, \"fewshot_overhead_est\": {}, \"task_prompt_est\": {}, \"repair_context_est\": {}, \"latency_ms\": {}}}",
            a.attempt,
            json_escape(&a.raw_candidate),
            json_escape(&a.candidate_code),
            a.fence_stripped,
            a.compile_pass,
            a.initial_tests_pass,
            a.passed,
            json_escape(a.token_accounting_mode.as_str()),
            a.grammar_card_overhead_est,
            a.fewshot_overhead_est,
            a.task_prompt_est,
            a.repair_context_est,
            a.latency_ms,
        ));
    }
    atts.push(']');

    format!(
        "{{\"model_id\": {}, \"task_id\": {}, \"category\": {}, \"arm\": {}, \"phase\": {}, \"status\": {}, \"passed\": {}, \"repairs_used\": {}, \"regressed\": {reg}, \"regression_basis\": {basis}, \"attempts\": {atts}}}",
        json_escape(&ev.model_id),
        json_escape(&ev.task_id),
        json_escape(&ev.category),
        json_escape(ev.arm.as_str()),
        json_escape(ev.phase.as_str()),
        json_escape(&ev.status),
        ev.passed,
        ev.repairs_used,
    )
}

fn cell_from_json(val: &JsonValue) -> Result<CellEvaluation, String> {
    let obj = val
        .as_object()
        .ok_or_else(|| String::from("evaluation entry must be object"))?;
    let model_id = obj
        .get("model_id")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| String::from("missing evaluation.model_id"))?
        .to_string();
    let task_id = obj
        .get("task_id")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| String::from("missing evaluation.task_id"))?
        .to_string();
    let category = obj
        .get("category")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| String::from("missing evaluation.category"))?
        .to_string();
    let arm_s = obj
        .get("arm")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| String::from("missing evaluation.arm"))?;
    let arm = EvalArm::parse(arm_s).ok_or_else(|| format!("unknown arm `{arm_s}`"))?;
    let phase_s = obj
        .get("phase")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| String::from("missing evaluation.phase"))?;
    let phase = EvalPhase::parse(phase_s).ok_or_else(|| format!("unknown phase `{phase_s}`"))?;
    let status = obj
        .get("status")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| String::from("missing evaluation.status"))?
        .to_string();
    let passed = obj
        .get("passed")
        .and_then(JsonValue::as_bool)
        .ok_or_else(|| String::from("missing evaluation.passed"))?;
    let repairs_used = obj
        .get("repairs_used")
        .and_then(JsonValue::as_u64)
        .and_then(|n| usize::try_from(n).ok())
        .ok_or_else(|| String::from("missing evaluation.repairs_used"))?;
    let regressed = match obj.get("regressed") {
        Some(JsonValue::Null) | None => None,
        Some(v) => Some(
            v.as_bool()
                .ok_or_else(|| String::from("invalid regressed"))?,
        ),
    };
    let regression_basis = match obj.get("regression_basis") {
        Some(JsonValue::Null) | None => None,
        Some(v) => Some(
            v.as_str()
                .ok_or_else(|| String::from("invalid regression_basis"))?
                .to_string(),
        ),
    };

    let atts_arr = obj
        .get("attempts")
        .and_then(JsonValue::as_array)
        .ok_or_else(|| String::from("missing evaluation.attempts"))?;
    let mut attempts = Vec::with_capacity(atts_arr.len());
    for av in atts_arr {
        let ao = av
            .as_object()
            .ok_or_else(|| String::from("attempt must be object"))?;
        let attempt = ao
            .get("attempt")
            .and_then(JsonValue::as_u64)
            .and_then(|n| usize::try_from(n).ok())
            .ok_or_else(|| String::from("missing attempt.attempt"))?;
        let raw_candidate = ao
            .get("raw_candidate")
            .and_then(JsonValue::as_str)
            .ok_or_else(|| String::from("missing attempt.raw_candidate"))?
            .to_string();
        let candidate_code = ao
            .get("candidate_code")
            .and_then(JsonValue::as_str)
            .ok_or_else(|| String::from("missing attempt.candidate_code"))?
            .to_string();
        let fence_stripped = ao
            .get("fence_stripped")
            .and_then(JsonValue::as_bool)
            .ok_or_else(|| String::from("missing attempt.fence_stripped"))?;
        let compile_pass = ao
            .get("compile_pass")
            .and_then(JsonValue::as_bool)
            .ok_or_else(|| String::from("missing attempt.compile_pass"))?;
        let initial_tests_pass = ao
            .get("initial_tests_pass")
            .and_then(JsonValue::as_bool)
            .ok_or_else(|| String::from("missing attempt.initial_tests_pass"))?;
        let edit_tests_pass = match ao.get("edit_tests_pass") {
            Some(JsonValue::Null) | None => None,
            Some(v) => Some(
                v.as_bool()
                    .ok_or_else(|| String::from("invalid edit_tests_pass"))?,
            ),
        };
        let att_passed = ao
            .get("passed")
            .and_then(JsonValue::as_bool)
            .ok_or_else(|| String::from("missing attempt.passed"))?;
        let failure_bucket = match ao.get("failure_bucket") {
            Some(JsonValue::Null) | None => None,
            Some(v) => {
                let bs = v
                    .as_str()
                    .ok_or_else(|| String::from("invalid failure_bucket"))?;
                Some(
                    FailureBucket::parse(bs)
                        .ok_or_else(|| format!("unknown failure_bucket `{bs}`"))?,
                )
            }
        };
        let mut error_codes = Vec::new();
        if let Some(arr) = ao.get("error_codes").and_then(JsonValue::as_array) {
            for cv in arr {
                if let Some(cs) = cv.as_str() {
                    error_codes.push(cs.to_string());
                }
            }
        }
        let feedback = match ao.get("feedback") {
            Some(JsonValue::Null) | None => None,
            Some(v) => Some(
                v.as_str()
                    .ok_or_else(|| String::from("invalid feedback"))?
                    .to_string(),
            ),
        };
        let input_tokens = match ao.get("input_tokens") {
            Some(JsonValue::Null) | None => None,
            Some(v) => Some(
                v.as_u64()
                    .ok_or_else(|| String::from("invalid input_tokens"))?,
            ),
        };
        let output_tokens = match ao.get("output_tokens") {
            Some(JsonValue::Null) | None => None,
            Some(v) => Some(
                v.as_u64()
                    .ok_or_else(|| String::from("invalid output_tokens"))?,
            ),
        };
        let mode_s = ao
            .get("token_accounting_mode")
            .and_then(JsonValue::as_str)
            .ok_or_else(|| String::from("missing attempt.token_accounting_mode"))?;
        let token_accounting_mode = TokenAccountingMode::parse(mode_s)
            .ok_or_else(|| format!("unknown token_accounting_mode `{mode_s}`"))?;
        match token_accounting_mode {
            TokenAccountingMode::ProviderExact | TokenAccountingMode::Char4Estimate => {
                if input_tokens.is_none() || output_tokens.is_none() {
                    return Err(format!(
                        "token_accounting_mode `{mode_s}` requires non-null input_tokens and output_tokens"
                    ));
                }
            }
            TokenAccountingMode::Unavailable => {
                if input_tokens.is_some() || output_tokens.is_some() {
                    return Err(String::from(
                        "token_accounting_mode `unavailable` requires null input_tokens and output_tokens",
                    ));
                }
            }
        }
        let grammar_card_overhead_est = ao
            .get("grammar_card_overhead_est")
            .and_then(JsonValue::as_u64)
            .unwrap_or(0);
        let fewshot_overhead_est = ao
            .get("fewshot_overhead_est")
            .and_then(JsonValue::as_u64)
            .unwrap_or(0);
        let task_prompt_est = ao
            .get("task_prompt_est")
            .and_then(JsonValue::as_u64)
            .unwrap_or(0);
        let repair_context_est = ao
            .get("repair_context_est")
            .and_then(JsonValue::as_u64)
            .unwrap_or(0);
        let latency_ms = ao
            .get("latency_ms")
            .and_then(JsonValue::as_u64)
            .unwrap_or(0);

        attempts.push(AttemptRecord {
            attempt,
            raw_candidate,
            candidate_code,
            fence_stripped,
            compile_pass,
            initial_tests_pass,
            edit_tests_pass,
            passed: att_passed,
            failure_bucket,
            error_codes,
            feedback,
            input_tokens,
            output_tokens,
            token_accounting_mode,
            grammar_card_overhead_est,
            fewshot_overhead_est,
            task_prompt_est,
            repair_context_est,
            latency_ms,
        });
    }

    Ok(CellEvaluation {
        model_id,
        task_id,
        category,
        arm,
        phase,
        status,
        passed,
        repairs_used,
        regressed,
        regression_basis,
        attempts,
    })
}

/// Returns all canonical task IDs in `TASKS` order.
#[must_use]
pub fn all_task_ids() -> Vec<String> {
    TASKS.iter().map(|t| t.id.to_string()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn minimal_receipt(model: &str, rustc_ver: &str) -> EvalReceipt {
        let cell = CellEvaluation {
            model_id: model.to_string(),
            task_id: String::from("gb_01_clamp_sum"),
            category: String::from("greenfield_basics"),
            arm: EvalArm::Rs,
            phase: EvalPhase::Init,
            status: String::from("passed"),
            passed: true,
            repairs_used: 0,
            regressed: None,
            regression_basis: None,
            attempts: vec![AttemptRecord {
                attempt: 0,
                raw_candidate: String::new(),
                candidate_code: String::new(),
                fence_stripped: false,
                compile_pass: true,
                initial_tests_pass: true,
                edit_tests_pass: None,
                passed: true,
                failure_bucket: None,
                error_codes: Vec::new(),
                feedback: None,
                input_tokens: Some(10),
                output_tokens: Some(5),
                token_accounting_mode: TokenAccountingMode::ProviderExact,
                grammar_card_overhead_est: 1,
                fewshot_overhead_est: 0,
                task_prompt_est: 1,
                repair_context_est: 0,
                latency_ms: 1,
            }],
        };
        build_receipt(
            EVAL_SCHEMA_VERSION,
            String::from("pilot-v0.1"),
            String::from("v0.1"),
            rustc_ver.to_string(),
            3,
            vec![EvalArm::Rs],
            vec![String::from("gb_01_clamp_sum")],
            prompt_hashes_for(PromptVersion::V01),
            vec![cell],
        )
    }

    #[test]
    fn merge_receipts_rejects_duplicate_cells_and_mismatched_metadata() {
        let r1 = minimal_receipt("model-a", "rustc 1.100.1");
        let r1_dup = minimal_receipt("model-a", "rustc 1.100.1");
        let dup_res = merge_receipts(&[r1.clone(), r1_dup]);
        assert!(dup_res.is_err());
        if let Err(msg) = dup_res {
            assert!(msg.contains("duplicate evaluation cell"));
        }

        let r2_diff_rustc = minimal_receipt("model-b", "rustc 1.99.0");
        let ver_res = merge_receipts(&[r1.clone(), r2_diff_rustc]);
        assert!(ver_res.is_err());
        if let Err(msg) = ver_res {
            assert!(msg.contains("rustc_version mismatch"));
        }

        let mut r2_diff_suite = minimal_receipt("model-b", "rustc 1.100.1");
        r2_diff_suite.suite = String::from("hard-v0.2");
        assert!(merge_receipts(&[r1.clone(), r2_diff_suite]).is_err());

        let mut r2_diff_pv = minimal_receipt("model-b", "rustc 1.100.1");
        r2_diff_pv.prompt_version = String::from("v0.2");
        assert!(merge_receipts(&[r1, r2_diff_pv]).is_err());
    }

    #[test]
    fn from_json_reads_legacy_v1_and_tracks_unavailable_tokens_to_green() {
        let legacy_path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/benchmarks/pilot-llm-eval-v0.1.json"
        );
        let raw_v1 = fs::read_to_string(legacy_path);
        assert!(raw_v1.is_ok(), "failed to read v0.1 receipt: {raw_v1:?}");
        if let Ok(raw) = raw_v1 {
            let parsed = EvalReceipt::from_json(&raw);
            assert!(parsed.is_ok(), "v1 receipt failed to parse: {parsed:?}");
            if let Ok(r) = parsed {
                assert_eq!(r.schema_version, 1);
                assert_eq!(r.suite, "pilot-v0.1");
                assert_eq!(r.prompt_version, "v0.1");
                assert_eq!(r.evaluations.len(), 120);
            }
        }

        let mut r = minimal_receipt("model-a", "rustc 1.100.1");
        r.evaluations[0].attempts[0].input_tokens = None;
        r.evaluations[0].attempts[0].output_tokens = None;
        r.evaluations[0].attempts[0].token_accounting_mode = TokenAccountingMode::Unavailable;
        let rebuilt = build_receipt(
            EVAL_SCHEMA_VERSION,
            r.suite,
            r.prompt_version,
            r.rustc_version,
            r.max_repairs,
            r.arms,
            r.task_ids,
            r.prompt_hashes,
            r.evaluations,
        );
        let rs_sum = rebuilt.overall.get("rs");
        assert!(rs_sum.is_some());
        if let Some(s) = rs_sum {
            assert_eq!(s.tokens.tokens_to_green, None);
            assert_eq!(s.tokens.accounted_attempts, 0);
            assert_eq!(s.tokens.total_attempts, 1);
        }
        assert!(rebuilt.to_markdown().contains("N/A (0/1 accounted)"));
    }

    #[test]
    fn from_json_enforces_token_accounting_mode_invariants() {
        let r = minimal_receipt("model-a", "rustc 1.100.1");
        let bad_unavail = r.to_json().replace("\"provider_exact\"", "\"unavailable\"");
        assert!(EvalReceipt::from_json(&bad_unavail).is_err());

        let bad_exact = r
            .to_json()
            .replace("\"input_tokens\": 10", "\"input_tokens\": null");
        assert!(EvalReceipt::from_json(&bad_exact).is_err());
    }

    #[test]
    fn run_eval_rejects_task_ids_outside_requested_suite() {
        let opts = EvalOptions {
            driver: PathBuf::from("true"),
            driver_args: Vec::new(),
            suite: SuiteFilter::HardV02,
            prompt_version: PromptVersion::V02,
            model_id_override: None,
            arms: vec![EvalArm::Rs],
            max_repairs: 0,
            task_ids: vec![String::from("ac_01_channel_worker")],
            attempt_timeout_secs: 5,
            test_timeout_secs: 5,
        };
        let err = run_eval(&opts).err();
        assert!(err.is_some());
        if let Some(msg) = err {
            assert!(
                msg.contains("does not match requested `--suite hard-v0.2`"),
                "unexpected error: {msg}"
            );
        }
    }
}
