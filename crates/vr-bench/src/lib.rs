#![forbid(unsafe_code)]

pub mod eval;
pub mod json;
pub mod prompts;
pub mod runner;
pub mod tasks;

use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::PathBuf;

pub use eval::{
    DEFAULT_ATTEMPT_TIMEOUT_SECS, DEFAULT_MAX_REPAIRS, DEFAULT_TEST_TIMEOUT_SECS, EvalArm,
    EvalOptions, EvalPhase, EvalReceipt, FailureBucket, MAX_ALLOWED_REPAIRS, TokenAccountingMode,
    all_task_ids, merge_receipts, run_eval, strip_outer_code_fence,
};
pub use prompts::PromptVersion;
pub use runner::{
    BaselineReport, BenchLang, ManifestoMetrics, TaskArmResult, run_baseline,
    run_baseline_for_suite,
};
pub use tasks::{
    BenchTask, Category, SuiteFilter, TASKS, TaskSuite, find_task, task_ids_for_suite,
    tasks_for_suite,
};

pub const EXIT_OK: u8 = 0;
pub const EXIT_FAIL: u8 = 1;
pub const EXIT_USAGE: u8 = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BenchCommand {
    Baseline {
        suite: SuiteFilter,
        json: bool,
        markdown: Option<PathBuf>,
    },
    List {
        suite: SuiteFilter,
        json: bool,
    },
    Prompt {
        task_id: String,
        lang: BenchLang,
        edit: bool,
    },
    Eval {
        options: EvalOptions,
        json: bool,
        markdown: Option<PathBuf>,
        receipt: Option<PathBuf>,
    },
    MergeReceipts {
        inputs: Vec<PathBuf>,
        output: PathBuf,
        markdown: Option<PathBuf>,
        json: bool,
    },
    Help,
}

#[must_use]
pub fn usage_text() -> &'static str {
    "\
Visual Rust (.vr) empirical benchmark harness

USAGE:
    vr-bench <COMMAND> [OPTIONS]

COMMANDS:
    baseline [--suite pilot-v0.1|hard-v0.2|all] [--json] [--markdown <path>]
        Run paired tasks in .rs and .vr (compile, test, and R2/R3 round-trip)
    list [--suite pilot-v0.1|hard-v0.2|all] [--json]
        List curated benchmark tasks
    prompt --task <id> --lang rs|vr [--edit]
        Render a paired prompt for a specific task and language arm
    eval --driver <cmd> [--driver-arg <arg>]... [--suite pilot-v0.1|hard-v0.2|all]
         [--prompt-version v0.1|v0.2] [--model-id <name>] [--arms rs,vr-0shot,vr-fewshot]
         [--max-repairs 3] [--tasks id1,id2,...] [--json] [--markdown <path>] [--receipt <path>]
        Run live or mock-driver empirical LLM evaluation across arms, repairs, and chained edits
    merge-receipts --input <a.json> --input <b.json> --output <combined.json> [--markdown <path>] [--json]
        Merge per-model eval receipts deterministically and recompute combined summaries
    help
        Print this help message
"
}

/// Parses CLI arguments (excluding argv[0]).
///
/// # Errors
/// Returns an error message on invalid subcommands or missing/duplicate flags.
pub fn parse_args<I, S>(args: I) -> Result<BenchCommand, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let items: Vec<String> = args.into_iter().map(|s| s.as_ref().to_owned()).collect();
    let Some(first) = items.first() else {
        return Err(String::from("missing subcommand; run `vr-bench --help`"));
    };

    match first.as_str() {
        "-h" | "--help" | "help" => Ok(BenchCommand::Help),
        "list" => {
            let mut suite = SuiteFilter::All;
            let mut suite_set = false;
            let mut json = false;
            let mut i = 1;
            while i < items.len() {
                match items[i].as_str() {
                    "--json" => {
                        json = true;
                        i += 1;
                    }
                    "--suite" => {
                        if suite_set {
                            return Err(String::from("duplicate `--suite` flag"));
                        }
                        let raw = items.get(i + 1).ok_or_else(|| {
                            String::from("`--suite` requires `pilot-v0.1`, `hard-v0.2`, or `all`")
                        })?;
                        suite = SuiteFilter::parse(raw).ok_or_else(|| {
                            format!("unknown --suite `{raw}` (expected `pilot-v0.1`, `hard-v0.2`, or `all`)")
                        })?;
                        suite_set = true;
                        i += 2;
                    }
                    other => return Err(format!("unexpected argument `{other}`")),
                }
            }
            Ok(BenchCommand::List { suite, json })
        }
        "baseline" => {
            let mut suite = SuiteFilter::All;
            let mut suite_set = false;
            let mut json = false;
            let mut markdown = None;
            let mut i = 1;
            while i < items.len() {
                match items[i].as_str() {
                    "--json" => {
                        json = true;
                        i += 1;
                    }
                    "--suite" => {
                        if suite_set {
                            return Err(String::from("duplicate `--suite` flag"));
                        }
                        let raw = items.get(i + 1).ok_or_else(|| {
                            String::from("`--suite` requires `pilot-v0.1`, `hard-v0.2`, or `all`")
                        })?;
                        suite = SuiteFilter::parse(raw).ok_or_else(|| {
                            format!("unknown --suite `{raw}` (expected `pilot-v0.1`, `hard-v0.2`, or `all`)")
                        })?;
                        suite_set = true;
                        i += 2;
                    }
                    "--markdown" => {
                        let p = items
                            .get(i + 1)
                            .ok_or_else(|| String::from("`--markdown` requires a path"))?;
                        markdown = Some(PathBuf::from(p));
                        i += 2;
                    }
                    other => return Err(format!("unexpected argument `{other}`")),
                }
            }
            Ok(BenchCommand::Baseline {
                suite,
                json,
                markdown,
            })
        }
        "prompt" => {
            let mut task_id = None;
            let mut lang = None;
            let mut edit = false;
            let mut i = 1;
            while i < items.len() {
                match items[i].as_str() {
                    "--task" => {
                        let t = items
                            .get(i + 1)
                            .ok_or_else(|| String::from("`--task` requires an id"))?;
                        task_id = Some(t.clone());
                        i += 2;
                    }
                    "--lang" => {
                        let l = items
                            .get(i + 1)
                            .ok_or_else(|| String::from("`--lang` requires `rs` or `vr`"))?;
                        lang = match l.as_str() {
                            "rs" => Some(BenchLang::Rs),
                            "vr" => Some(BenchLang::Vr),
                            other => {
                                return Err(format!(
                                    "invalid --lang `{other}`; expected `rs` or `vr`"
                                ));
                            }
                        };
                        i += 2;
                    }
                    "--edit" => {
                        edit = true;
                        i += 1;
                    }
                    other => return Err(format!("unexpected argument `{other}`")),
                }
            }
            Ok(BenchCommand::Prompt {
                task_id: task_id.ok_or_else(|| String::from("missing required `--task <id>`"))?,
                lang: lang.ok_or_else(|| String::from("missing required `--lang rs|vr`"))?,
                edit,
            })
        }
        "eval" => parse_eval_args(&items[1..]),
        "merge-receipts" => parse_merge_args(&items[1..]),
        other => Err(format!("unknown subcommand `{other}`")),
    }
}

fn parse_eval_args(args: &[String]) -> Result<BenchCommand, String> {
    let mut driver: Option<PathBuf> = None;
    let mut driver_args: Vec<String> = Vec::new();
    let mut suite: Option<SuiteFilter> = None;
    let mut prompt_version: Option<PromptVersion> = None;
    let mut model_id_override: Option<String> = None;
    let mut arms: Option<Vec<EvalArm>> = None;
    let mut max_repairs: Option<usize> = None;
    let mut task_ids: Option<Vec<String>> = None;
    let mut json = false;
    let mut markdown: Option<PathBuf> = None;
    let mut receipt: Option<PathBuf> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--driver" => {
                if driver.is_some() {
                    return Err(String::from("duplicate `--driver` flag"));
                }
                let p = args
                    .get(i + 1)
                    .ok_or_else(|| String::from("`--driver` requires a command path"))?;
                driver = Some(PathBuf::from(p));
                i += 2;
            }
            "--suite" => {
                if suite.is_some() {
                    return Err(String::from("duplicate `--suite` flag"));
                }
                let raw = args.get(i + 1).ok_or_else(|| {
                    String::from("`--suite` requires `pilot-v0.1`, `hard-v0.2`, or `all`")
                })?;
                let parsed = SuiteFilter::parse(raw).ok_or_else(|| {
                    format!(
                        "unknown --suite `{raw}` (expected `pilot-v0.1`, `hard-v0.2`, or `all`)"
                    )
                })?;
                suite = Some(parsed);
                i += 2;
            }
            "--prompt-version" => {
                if prompt_version.is_some() {
                    return Err(String::from("duplicate `--prompt-version` flag"));
                }
                let raw = args
                    .get(i + 1)
                    .ok_or_else(|| String::from("`--prompt-version` requires `v0.1` or `v0.2`"))?;
                let parsed = PromptVersion::parse(raw).ok_or_else(|| {
                    format!("unknown --prompt-version `{raw}` (expected `v0.1` or `v0.2`)")
                })?;
                prompt_version = Some(parsed);
                i += 2;
            }
            "--model-id" => {
                if model_id_override.is_some() {
                    return Err(String::from("duplicate `--model-id` flag"));
                }
                let m = args
                    .get(i + 1)
                    .ok_or_else(|| String::from("`--model-id` requires a non-empty name"))?;
                if m.trim().is_empty() {
                    return Err(String::from("`--model-id` must not be empty"));
                }
                model_id_override = Some(m.clone());
                i += 2;
            }
            "--driver-arg" => {
                let a = args
                    .get(i + 1)
                    .ok_or_else(|| String::from("`--driver-arg` requires an argument"))?;
                driver_args.push(a.clone());
                i += 2;
            }
            "--arms" => {
                if arms.is_some() {
                    return Err(String::from("duplicate `--arms` flag"));
                }
                let raw = args
                    .get(i + 1)
                    .ok_or_else(|| String::from("`--arms` requires comma-separated arm names"))?;
                let mut parsed = Vec::new();
                let mut seen = BTreeSet::new();
                for tok in raw.split(',') {
                    let trimmed = tok.trim();
                    let arm = EvalArm::parse(trimmed).ok_or_else(|| {
                        format!(
                            "unknown arm `{trimmed}` (expected `rs`, `vr-0shot`, or `vr-fewshot`)"
                        )
                    })?;
                    if !seen.insert(arm) {
                        return Err(format!("duplicate arm `{trimmed}`"));
                    }
                    parsed.push(arm);
                }
                if parsed.is_empty() {
                    return Err(String::from("`--arms` must specify at least one arm"));
                }
                arms = Some(parsed);
                i += 2;
            }
            "--max-repairs" => {
                if max_repairs.is_some() {
                    return Err(String::from("duplicate `--max-repairs` flag"));
                }
                let raw = args
                    .get(i + 1)
                    .ok_or_else(|| String::from("`--max-repairs` requires an integer 0..=16"))?;
                let k: usize = raw
                    .parse()
                    .map_err(|_| format!("invalid `--max-repairs` value `{raw}`"))?;
                if k > MAX_ALLOWED_REPAIRS {
                    return Err(format!(
                        "`--max-repairs` must be in 0..={MAX_ALLOWED_REPAIRS}, got {k}"
                    ));
                }
                max_repairs = Some(k);
                i += 2;
            }
            "--tasks" => {
                if task_ids.is_some() {
                    return Err(String::from("duplicate `--tasks` flag"));
                }
                let raw = args
                    .get(i + 1)
                    .ok_or_else(|| String::from("`--tasks` requires comma-separated task IDs"))?;
                let mut parsed = Vec::new();
                let mut seen = BTreeSet::new();
                for tok in raw.split(',') {
                    let id = tok.trim();
                    if find_task(id).is_none() {
                        return Err(format!("unknown task `{id}`"));
                    }
                    if !seen.insert(id.to_string()) {
                        return Err(format!("duplicate task `{id}`"));
                    }
                    parsed.push(id.to_string());
                }
                if parsed.is_empty() {
                    return Err(String::from("`--tasks` must specify at least one task"));
                }
                task_ids = Some(parsed);
                i += 2;
            }
            "--json" => {
                if json {
                    return Err(String::from("duplicate `--json` flag"));
                }
                json = true;
                i += 1;
            }
            "--markdown" => {
                if markdown.is_some() {
                    return Err(String::from("duplicate `--markdown` flag"));
                }
                let p = args
                    .get(i + 1)
                    .ok_or_else(|| String::from("`--markdown` requires a path"))?;
                markdown = Some(PathBuf::from(p));
                i += 2;
            }
            "--receipt" => {
                if receipt.is_some() {
                    return Err(String::from("duplicate `--receipt` flag"));
                }
                let p = args
                    .get(i + 1)
                    .ok_or_else(|| String::from("`--receipt` requires a path"))?;
                receipt = Some(PathBuf::from(p));
                i += 2;
            }
            other => return Err(format!("unexpected argument `{other}`")),
        }
    }

    let driver = driver.ok_or_else(|| String::from("missing required `--driver <cmd>`"))?;
    let resolved_suite = suite.unwrap_or(SuiteFilter::All);
    let resolved_prompt_version =
        prompt_version.unwrap_or_else(|| PromptVersion::default_for_suite(resolved_suite));
    let resolved_tasks = match task_ids {
        Some(ids) => ids,
        None => task_ids_for_suite(resolved_suite),
    };
    Ok(BenchCommand::Eval {
        options: EvalOptions {
            driver,
            driver_args,
            arms: arms.unwrap_or_else(|| EvalArm::all_default().to_vec()),
            max_repairs: max_repairs.unwrap_or(DEFAULT_MAX_REPAIRS),
            suite: resolved_suite,
            prompt_version: resolved_prompt_version,
            model_id_override,
            task_ids: resolved_tasks,
            attempt_timeout_secs: DEFAULT_ATTEMPT_TIMEOUT_SECS,
            test_timeout_secs: DEFAULT_TEST_TIMEOUT_SECS,
        },
        json,
        markdown,
        receipt,
    })
}

fn parse_merge_args(args: &[String]) -> Result<BenchCommand, String> {
    let mut inputs: Vec<PathBuf> = Vec::new();
    let mut output: Option<PathBuf> = None;
    let mut markdown: Option<PathBuf> = None;
    let mut json = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--input" => {
                let p = args
                    .get(i + 1)
                    .ok_or_else(|| String::from("`--input` requires a path"))?;
                inputs.push(PathBuf::from(p));
                i += 2;
            }
            "--output" => {
                if output.is_some() {
                    return Err(String::from("duplicate `--output` flag"));
                }
                let p = args
                    .get(i + 1)
                    .ok_or_else(|| String::from("`--output` requires a path"))?;
                output = Some(PathBuf::from(p));
                i += 2;
            }
            "--markdown" => {
                if markdown.is_some() {
                    return Err(String::from("duplicate `--markdown` flag"));
                }
                let p = args
                    .get(i + 1)
                    .ok_or_else(|| String::from("`--markdown` requires a path"))?;
                markdown = Some(PathBuf::from(p));
                i += 2;
            }
            "--json" => {
                if json {
                    return Err(String::from("duplicate `--json` flag"));
                }
                json = true;
                i += 1;
            }
            other => return Err(format!("unexpected argument `{other}`")),
        }
    }

    if inputs.is_empty() {
        return Err(String::from(
            "`merge-receipts` requires at least one `--input <path>`",
        ));
    }
    let output = output.ok_or_else(|| String::from("missing required `--output <path>`"))?;
    Ok(BenchCommand::MergeReceipts {
        inputs,
        output,
        markdown,
        json,
    })
}

fn read_bounded_json_file(path: &std::path::Path) -> std::io::Result<String> {
    use std::io::Read;
    const MAX_RECEIPT_BYTES: u64 = 64 * 1024 * 1024;
    let meta = fs::metadata(path)?;
    if !meta.file_type().is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "not a regular file",
        ));
    }
    if meta.len() > MAX_RECEIPT_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "receipt exceeds maximum size (64 MiB)",
        ));
    }
    let file = fs::File::open(path)?;
    let mut buf = Vec::new();
    file.take(MAX_RECEIPT_BYTES + 1).read_to_end(&mut buf)?;
    if (buf.len() as u64) > MAX_RECEIPT_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "receipt exceeds maximum size (64 MiB)",
        ));
    }
    String::from_utf8(buf).map_err(|_| {
        std::io::Error::new(std::io::ErrorKind::InvalidData, "file is not valid UTF-8")
    })
}

fn write_file_creating_parents(path: &PathBuf, content: &str) -> Result<(), String> {
    if let Ok(meta) = fs::symlink_metadata(path)
        && meta.file_type().is_symlink()
    {
        return Err(format!(
            "refusing to overwrite symlink `{}`",
            path.display()
        ));
    }
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create directory `{}`: {e}", parent.display()))?;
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
        let tmp = parent.join(format!(".vr_bench_tmp_{pid}_{nanos}_{attempt}"));
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
        {
            Ok(mut f) => {
                if let Err(e) = f.write_all(content.as_bytes()).and_then(|()| f.sync_all()) {
                    let _ = fs::remove_file(&tmp);
                    return Err(format!("failed to write `{}`: {e}", path.display()));
                }
                drop(f);
                if let Err(e) = fs::rename(&tmp, path) {
                    let _ = fs::remove_file(&tmp);
                    return Err(format!("failed to rename into `{}`: {e}", path.display()));
                }
                return Ok(());
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                return Err(format!(
                    "failed to create temp file for `{}`: {e}",
                    path.display()
                ));
            }
        }
    }
    Err(format!(
        "failed to allocate temp file for `{}`",
        path.display()
    ))
}

pub fn run<I, S, WOut, WErr>(args: I, stdout: &mut WOut, stderr: &mut WErr) -> u8
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
    WOut: Write,
    WErr: Write,
{
    let cmd = match parse_args(args) {
        Ok(c) => c,
        Err(msg) => {
            let _ = writeln!(stderr, "error: {msg}");
            return EXIT_USAGE;
        }
    };

    match cmd {
        BenchCommand::Help => {
            let _ = write!(stdout, "{}", usage_text());
            EXIT_OK
        }
        BenchCommand::List { suite, json } => {
            let selected = tasks_for_suite(suite);
            if json {
                let mut arr = String::from("[");
                for (i, t) in selected.iter().enumerate() {
                    if i > 0 {
                        arr.push(',');
                    }
                    arr.push_str(&format!(
                        "{{\"id\":\"{}\",\"suite\":\"{}\",\"category\":\"{}\"}}",
                        t.id,
                        t.suite.as_str(),
                        t.category.as_str()
                    ));
                }
                arr.push(']');
                let _ = writeln!(stdout, "{arr}");
            } else {
                for t in selected {
                    let _ = writeln!(
                        stdout,
                        "{}  [{}]  ({})",
                        t.id,
                        t.category.as_str(),
                        t.suite.as_str()
                    );
                }
            }
            EXIT_OK
        }
        BenchCommand::Prompt {
            task_id,
            lang,
            edit,
        } => {
            let Some(task) = find_task(&task_id) else {
                let _ = writeln!(stderr, "error: unknown task `{task_id}`");
                return EXIT_FAIL;
            };
            let lang_name = match lang {
                BenchLang::Rs => "Rust (.rs)",
                BenchLang::Vr => "Visual Rust (.vr)",
            };
            let _ = writeln!(stdout, "# Task: {} ({lang_name})\n", task.id);
            if edit {
                let _ = writeln!(stdout, "## Existing Implementation\n");
                let existing = match lang {
                    BenchLang::Rs => task.solution_rs,
                    BenchLang::Vr => task.solution_vr,
                };
                let _ = writeln!(stdout, "```text\n{existing}```\n");
                let _ = writeln!(stdout, "## Edit Requirement\n\n{}", task.edit_spec);
            } else {
                let _ = writeln!(stdout, "## Specification\n\n{}", task.spec);
            }
            EXIT_OK
        }
        BenchCommand::Baseline {
            suite,
            json,
            markdown,
        } => {
            let report = run_baseline_for_suite(suite);
            if let Some(md_path) = markdown
                && let Err(e) = write_file_creating_parents(&md_path, &report.to_markdown())
            {
                let _ = writeln!(stderr, "error: {e}");
                return EXIT_FAIL;
            }
            if json {
                let _ = writeln!(stdout, "{}", report.to_json());
            } else {
                let _ = write!(stdout, "{}", report.to_markdown());
            }
            if report.all_passed() {
                EXIT_OK
            } else {
                EXIT_FAIL
            }
        }
        BenchCommand::Eval {
            options,
            json,
            markdown,
            receipt,
        } => {
            let report = match run_eval(&options) {
                Ok(r) => r,
                Err(e) => {
                    let _ = writeln!(stderr, "error: {e}");
                    return EXIT_FAIL;
                }
            };
            let rendered_json = report.to_json();
            let rendered_md = report.to_markdown();
            if let Some(rec_path) = receipt
                && let Err(e) = write_file_creating_parents(&rec_path, &rendered_json)
            {
                let _ = writeln!(stderr, "error: {e}");
                return EXIT_FAIL;
            }
            if let Some(md_path) = markdown
                && let Err(e) = write_file_creating_parents(&md_path, &rendered_md)
            {
                let _ = writeln!(stderr, "error: {e}");
                return EXIT_FAIL;
            }
            if json {
                let _ = write!(stdout, "{rendered_json}");
            } else {
                let _ = write!(stdout, "{rendered_md}");
            }
            EXIT_OK
        }
        BenchCommand::MergeReceipts {
            inputs,
            output,
            markdown,
            json,
        } => {
            let mut loaded = Vec::with_capacity(inputs.len());
            for p in &inputs {
                let raw = match read_bounded_json_file(p) {
                    Ok(s) => s,
                    Err(e) => {
                        let _ = writeln!(stderr, "error: failed to read `{}`: {e}", p.display());
                        return EXIT_FAIL;
                    }
                };
                match EvalReceipt::from_json(&raw) {
                    Ok(r) => loaded.push(r),
                    Err(e) => {
                        let _ = writeln!(stderr, "error: invalid receipt `{}`: {e}", p.display());
                        return EXIT_FAIL;
                    }
                }
            }
            let merged = match merge_receipts(&loaded) {
                Ok(m) => m,
                Err(e) => {
                    let _ = writeln!(stderr, "error: {e}");
                    return EXIT_FAIL;
                }
            };
            let rendered_json = merged.to_json();
            if let Err(e) = write_file_creating_parents(&output, &rendered_json) {
                let _ = writeln!(stderr, "error: {e}");
                return EXIT_FAIL;
            }
            if let Some(md_path) = markdown
                && let Err(e) = write_file_creating_parents(&md_path, &merged.to_markdown())
            {
                let _ = writeln!(stderr, "error: {e}");
                return EXIT_FAIL;
            }
            if json {
                let _ = write!(stdout, "{rendered_json}");
            } else {
                let _ = write!(stdout, "{}", merged.to_markdown());
            }
            EXIT_OK
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn baseline_passes_all_twenty_paired_tasks_in_rs_and_vr() {
        let report = run_baseline();
        assert_eq!(report.total_tasks, 20);
        assert_eq!(report.results.len(), 40);
        for r in &report.results {
            assert!(
                r.initial_compiled
                    && r.initial_passed
                    && r.edit_compiled
                    && r.edit_passed
                    && r.round_trip_ok,
                "task {} ({}) failed: {:?}",
                r.task_id,
                r.lang.as_str(),
                r.error
            );
        }
        assert!(report.all_passed());
    }

    #[test]
    fn list_and_prompt_subcommands_work() {
        let mut out = Vec::new();
        let mut err = Vec::new();
        assert_eq!(run(["list", "--json"], &mut out, &mut err), EXIT_OK);
        assert!(err.is_empty());
        assert!(String::from_utf8_lossy(&out).contains("gb_01_clamp_sum"));

        out.clear();
        assert_eq!(
            run(
                [
                    "prompt",
                    "--task",
                    "ac_01_channel_worker",
                    "--lang",
                    "vr",
                    "--edit"
                ],
                &mut out,
                &mut err
            ),
            EXIT_OK
        );
        assert!(String::from_utf8_lossy(&out).contains("Visual Rust (.vr)"));
        assert!(String::from_utf8_lossy(&out).contains("Channel(4)"));
    }

    #[test]
    fn cli_eval_and_merge_usage_validation_rejects_bad_flags() {
        for bad in [
            vec!["eval"],
            vec!["eval", "--driver", "x", "--arms", "bogus"],
            vec!["eval", "--driver", "x", "--arms", "rs,rs"],
            vec!["eval", "--driver", "x", "--max-repairs", "17"],
            vec!["eval", "--driver", "x", "--tasks", "no_such_task"],
            vec![
                "eval",
                "--driver",
                "x",
                "--tasks",
                "gb_01_clamp_sum,gb_01_clamp_sum",
            ],
            vec!["eval", "--driver", "x", "--driver", "y"],
            vec!["merge-receipts", "--output", "out.json"],
        ] {
            let mut out = Vec::new();
            let mut err = Vec::new();
            assert_eq!(
                run(bad.clone(), &mut out, &mut err),
                EXIT_USAGE,
                "expected EXIT_USAGE for {bad:?}"
            );
        }
    }

    #[test]
    fn strip_outer_code_fence_handles_rust_vr_and_plain() {
        let (s1, f1) = strip_outer_code_fence("```vr\r\nDim x = 1\r\n```\n");
        assert!(f1);
        assert_eq!(s1, "Dim x = 1\n");

        let (s2, f2) = strip_outer_code_fence("fn a() {}\n");
        assert!(!f2);
        assert_eq!(s2, "fn a() {}\n");
    }
}
