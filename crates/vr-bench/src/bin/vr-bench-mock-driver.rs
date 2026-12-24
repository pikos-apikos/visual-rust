#![forbid(unsafe_code)]

use std::env;
use std::fs::OpenOptions;
use std::io::{self, Read, Write};
use std::process;
use std::thread;
use std::time::Duration;

use vr_bench::json::{JsonValue, json_escape, parse_json};
use vr_bench::tasks::find_task;

fn main() {
    let mut args = Vec::new();
    for raw in env::args_os().skip(1) {
        match raw.into_string() {
            Ok(s) => args.push(s),
            Err(bad) => {
                eprintln!("error: non-UTF-8 CLI argument `{}`", bad.to_string_lossy());
                process::exit(2);
            }
        }
    }
    let mut mode = String::from("perfect");
    let mut model_id = String::from("mock-model-v1");
    let mut log_path: Option<String> = None;
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--mode" => {
                if let Some(m) = args.get(i + 1) {
                    mode = m.clone();
                }
                i += 2;
            }
            "--model-id" => {
                if let Some(m) = args.get(i + 1) {
                    model_id = m.clone();
                }
                i += 2;
            }
            "--log" => {
                if let Some(p) = args.get(i + 1) {
                    log_path = Some(p.clone());
                }
                i += 2;
            }
            _ => {
                i += 1;
            }
        }
    }

    let mut stdin_buf = String::new();
    if io::stdin().read_to_string(&mut stdin_buf).is_err() {
        process::exit(1);
    }

    let req = match parse_json(stdin_buf.trim()) {
        Ok(v) => v,
        Err(e) => {
            let _ = writeln!(io::stderr(), "mock-driver invalid request: {e}");
            process::exit(1);
        }
    };
    let Some(obj) = req.as_object() else {
        process::exit(1);
    };

    let task_id = obj
        .get("task_id")
        .and_then(JsonValue::as_str)
        .unwrap_or("gb_01_clamp_sum");
    let phase = obj
        .get("phase")
        .and_then(JsonValue::as_str)
        .unwrap_or("init");
    let language = obj
        .get("language")
        .and_then(JsonValue::as_str)
        .unwrap_or("rs");
    let attempt = obj.get("attempt").and_then(JsonValue::as_u64).unwrap_or(0);
    let prompt = obj.get("prompt").and_then(JsonValue::as_str).unwrap_or("");
    let feedback = obj
        .get("feedback")
        .and_then(JsonValue::as_str)
        .unwrap_or("");

    if let Some(path) = log_path
        && let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path)
    {
        let _ = writeln!(
            f,
            "pid={} task={} phase={} lang={} attempt={} fb={}",
            process::id(),
            task_id,
            phase,
            language,
            attempt,
            feedback.replace('\n', " ")
        );
    }

    match mode.as_str() {
        "sleep" => {
            thread::sleep(Duration::from_secs(5));
            process::exit(0);
        }
        "driver-bad" => {
            let _ = writeln!(io::stdout(), "{{\"unexpected_key\": 123}}");
            return;
        }
        "malformed-json" => {
            let _ = writeln!(io::stdout(), "{{not valid json");
            return;
        }
        "stderr-leak" => {
            let _ = writeln!(
                io::stderr(),
                "Traceback (most recent call last):\n  File \"/tmp/secret_driver.py\", line 1"
            );
            process::exit(1);
        }
        _ => {}
    }

    let Some(task) = find_task(task_id) else {
        let _ = writeln!(io::stderr(), "unknown task {task_id}");
        process::exit(1);
    };

    let good_code = match (phase, language) {
        ("init", "rs") => task.solution_rs,
        ("init", _) => task.solution_vr,
        (_, "rs") => task.edit_solution_rs,
        (_, _) => task.edit_solution_vr,
    };

    let bad_type_code = if language == "rs" {
        "pub fn clamp_sum(values: &[i64], low: i64, high: i64) -> i64 { let x: i32 = \"bad\"; return low + high + values.len() as i64 + x as i64; }\n"
    } else {
        "Public Function clamp_sum(values: Borrow [i64], low: i64, high: i64) Returns i64\n    Dim x: i32 = \"bad\"\n    Return low + high\nEnd Function\n"
    };

    let borrow_fail_code = if language == "rs" {
        "pub fn clamp_sum(values: &[i64], low: i64, high: i64) -> i64 { let v = vec![1]; let a = &v; let b = &mut v; return a.len() as i64 + b.len() as i64 + values.len() as i64 + low + high; }\n"
    } else {
        "Public Function clamp_sum(values: Borrow [i64], low: i64, high: i64) Returns i64\n    Dim v: Vec Of i64 = vec![1]\n    Using Borrow Mutable m = v\n        m.push(low)\n    End Using\n    Return high\nEnd Function\n"
    };

    let test_fail_code = if language == "rs" {
        "pub fn clamp_sum(_values: &[i64], _low: i64, _high: i64) -> i64 { 0 }\n"
    } else {
        "Public Function clamp_sum(values: Borrow [i64], low: i64, high: i64) Returns i64\n    Dim _ = (values, low, high)\n    Return 0\nEnd Function\n"
    };

    let candidate_code = match mode.as_str() {
        "perfect" => format!(
            "```{}\n{good_code}```",
            if language == "rs" { "rust" } else { "vr" }
        ),
        "repair-attempt-2" => {
            if attempt < 2 {
                bad_type_code.to_string()
            } else {
                format!(
                    "```{}\n{good_code}```",
                    if language == "rs" { "rust" } else { "vr" }
                )
            }
        }
        "always-fail" => bad_type_code.to_string(),
        "borrow-fail" => borrow_fail_code.to_string(),
        "test-fail" => test_fail_code.to_string(),
        "edit-regression" => {
            if phase == "init" {
                good_code.to_string()
            } else {
                // Breaks initial tests in edit phase!
                test_fail_code.to_string()
            }
        }
        "verify-edit-chain" => {
            if phase == "init" {
                format!("// INIT_CHAIN_MARKER_42\n{good_code}")
            } else if prompt.contains("INIT_CHAIN_MARKER_42") {
                good_code.to_string()
            } else {
                let _ = writeln!(io::stderr(), "missing init chain marker in edit prompt");
                process::exit(1);
            }
        }
        _ => good_code.to_string(),
    };

    let in_toks = (prompt.len().div_ceil(4)) as u64;
    let out_toks = (candidate_code.len().div_ceil(4)) as u64;
    let resp = format!(
        "{{\"candidate_code\":{},\"model_id\":{},\"input_tokens\":{},\"output_tokens\":{},\"token_accounting_mode\":\"provider_exact\",\"latency_ms\":5}}",
        json_escape(&candidate_code),
        json_escape(&model_id),
        in_toks,
        out_toks,
    );
    let _ = writeln!(io::stdout(), "{resp}");
}
