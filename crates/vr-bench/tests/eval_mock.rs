#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use vr_bench::{
    EXIT_OK, EvalArm, EvalOptions, EvalPhase, EvalReceipt, FailureBucket, PromptVersion,
    SuiteFilter, merge_receipts, run, run_eval,
};

fn mock_driver_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_vr-bench-mock-driver"))
}

fn opts_for(mode: &str, model_id: &str, arms: Vec<EvalArm>, max_repairs: usize) -> EvalOptions {
    EvalOptions {
        driver: mock_driver_bin(),
        driver_args: vec![
            String::from("--mode"),
            mode.to_string(),
            String::from("--model-id"),
            model_id.to_string(),
        ],
        arms,
        max_repairs,
        suite: SuiteFilter::PilotV01,
        prompt_version: PromptVersion::V01,
        model_id_override: None,
        task_ids: vec![String::from("gb_01_clamp_sum")],
        attempt_timeout_secs: 10,
        test_timeout_secs: 10,
    }
}

#[test]
fn mock_perfect_all_three_arms_and_merge_receipts_are_deterministic() {
    let r1 = run_eval(&opts_for(
        "perfect",
        "mock-model-a",
        vec![EvalArm::Rs, EvalArm::Vr0Shot, EvalArm::VrFewShot],
        3,
    ));
    assert!(r1.is_ok(), "run_eval failed: {r1:?}");
    let Ok(r1) = r1 else {
        return;
    };

    assert_eq!(r1.evaluations.len(), 6);
    for arm in ["rs", "vr-0shot", "vr-fewshot"] {
        let s = &r1.overall[arm];
        assert_eq!(s.init_total, 1);
        assert_eq!(s.init_compile_pass_at_0, 1);
        assert_eq!(s.init_pass_at_0, 1);
        assert_eq!(s.init_pass_within_k, 1);
        assert_eq!(s.edit_eligible, 1);
        assert_eq!(s.edit_pass_within_k, 1);
        assert_eq!(s.edit_regressed, 0);
        assert!(s.tokens.total_inference_tokens > 0);
        assert!(s.tokens.tokens_to_green.is_some_and(|v| v > 0));
    }

    let j1 = r1.to_json();
    assert!(j1.is_ascii());
    let parsed = EvalReceipt::from_json(&j1);
    assert!(parsed.is_ok(), "from_json failed: {parsed:?}");
    if let Ok(p) = parsed {
        assert_eq!(p.to_json(), j1);
    }

    let r2 = run_eval(&opts_for(
        "perfect",
        "mock-model-b",
        vec![EvalArm::Rs, EvalArm::Vr0Shot, EvalArm::VrFewShot],
        3,
    ));
    assert!(r2.is_ok());
    let Ok(r2) = r2 else {
        return;
    };

    let merged = merge_receipts(&[r2, r1]);
    assert!(merged.is_ok(), "merge failed: {merged:?}");
    if let Ok(m) = merged {
        assert_eq!(m.models, vec!["mock-model-a", "mock-model-b"]);
        assert_eq!(m.evaluations.len(), 12);
        assert_eq!(m.overall["rs"].init_total, 2);
        assert_eq!(m.by_model["mock-model-a"]["vr-0shot"].init_pass_at_0, 1);
        assert_eq!(
            m.by_model["mock-model-b"]["vr-fewshot"].edit_pass_within_k,
            1
        );
        let md = m.to_markdown();
        assert!(md.is_ascii());
        assert!(md.contains("mock-model-a"));
        assert!(md.contains("mock-model-b"));
    }
}

#[test]
fn mock_repair_attempt_2_uses_fresh_processes_and_mapped_vr_feedback() {
    let log_file =
        std::env::temp_dir().join(format!("vr_bench_mock_log_{}.txt", std::process::id()));
    let _ = fs::remove_file(&log_file);

    let opts = EvalOptions {
        driver: mock_driver_bin(),
        driver_args: vec![
            String::from("--mode"),
            String::from("repair-attempt-2"),
            String::from("--model-id"),
            String::from("mock-repair"),
            String::from("--log"),
            log_file.to_string_lossy().into_owned(),
        ],
        arms: vec![EvalArm::Vr0Shot],
        max_repairs: 3,
        suite: SuiteFilter::PilotV01,
        prompt_version: PromptVersion::V01,
        model_id_override: None,
        task_ids: vec![String::from("gb_01_clamp_sum")],
        attempt_timeout_secs: 10,
        test_timeout_secs: 10,
    };

    let res = run_eval(&opts);
    assert!(res.is_ok(), "run_eval failed: {res:?}");
    let Ok(rec) = res else {
        return;
    };

    let s = &rec.overall["vr-0shot"];
    assert_eq!(s.init_compile_pass_at_0, 0);
    assert_eq!(s.init_pass_within_k, 1);
    assert!((s.mean_repairs_passing_only - 2.0).abs() < 1e-6);

    let init_eval = &rec.evaluations[0];
    assert_eq!(init_eval.phase, EvalPhase::Init);
    assert_eq!(init_eval.attempts.len(), 3);
    let fb0 = init_eval.attempts[0].feedback.as_deref().unwrap_or("");
    assert!(
        fb0.contains("solution.vr:"),
        "expected mapped solution.vr span in feedback: {fb0}"
    );
    assert!(
        !fb0.contains("vr_bench_eval_"),
        "temp dir path leaked into feedback: {fb0}"
    );

    let log_content = fs::read_to_string(&log_file).unwrap_or_default();
    let _ = fs::remove_file(&log_file);
    let mut pids = BTreeSet::new();
    for line in log_content.lines() {
        if let Some(pid_part) = line.split_whitespace().next() {
            pids.insert(pid_part.to_string());
        }
    }
    assert!(
        pids.len() >= 3,
        "expected fresh process per attempt, saw pids: {pids:?}"
    );
}

#[test]
fn mock_always_fail_skips_chained_edit_and_excludes_from_edit_denominators() {
    let rec = run_eval(&opts_for("always-fail", "mock-fail", vec![EvalArm::Rs], 2));
    assert!(rec.is_ok());
    let Ok(rec) = rec else {
        return;
    };

    let s = &rec.overall["rs"];
    assert_eq!(s.init_total, 1);
    assert_eq!(s.init_pass_within_k, 0);
    assert_eq!(s.edit_eligible, 0);
    assert_eq!(s.edit_skipped, 1);
    assert!((s.mean_repairs_capped_overall - 2.0).abs() < 1e-6);

    let edit_cell = &rec.evaluations[1];
    assert_eq!(edit_cell.phase, EvalPhase::Edit);
    assert_eq!(edit_cell.status, "skipped_init_not_green");
    assert!(edit_cell.attempts.is_empty());
}

#[test]
fn mock_borrow_test_edit_regression_driver_bad_and_timeout_buckets() {
    // Borrow fail
    let r_borrow = run_eval(&opts_for(
        "borrow-fail",
        "mock-b",
        vec![EvalArm::Rs, EvalArm::Vr0Shot],
        0,
    ));
    assert!(r_borrow.is_ok());
    if let Ok(r) = r_borrow {
        assert_eq!(
            r.overall["rs"].failure_buckets[FailureBucket::RustcBorrowError.as_str()],
            1
        );
        assert_eq!(
            r.overall["vr-0shot"].failure_buckets[FailureBucket::RustcBorrowError.as_str()],
            1
        );
    }

    // Test fail
    let r_test = run_eval(&opts_for("test-fail", "mock-t", vec![EvalArm::Vr0Shot], 0));
    assert!(r_test.is_ok());
    if let Ok(r) = r_test {
        assert_eq!(r.overall["vr-0shot"].init_compile_pass_at_0, 1);
        assert_eq!(r.overall["vr-0shot"].init_pass_at_0, 0);
        assert_eq!(
            r.overall["vr-0shot"].failure_buckets[FailureBucket::TestAssertionFailure.as_str()],
            1
        );
    }

    // Edit regression
    let r_reg = run_eval(&opts_for("edit-regression", "mock-r", vec![EvalArm::Rs], 0));
    assert!(r_reg.is_ok());
    if let Ok(r) = r_reg {
        assert_eq!(r.overall["rs"].edit_eligible, 1);
        assert_eq!(r.overall["rs"].edit_regressed, 1);
        assert!((r.overall["rs"].regression_rate_after_edits_pct - 100.0).abs() < 1e-6);
        assert_eq!(
            r.evaluations[1].regression_basis.as_deref(),
            Some("initial_test_fail")
        );
    }

    // Driver bad JSON
    let r_bad = run_eval(&opts_for("driver-bad", "mock-d", vec![EvalArm::Rs], 0));
    assert!(r_bad.is_ok());
    if let Ok(r) = r_bad {
        assert_eq!(
            r.overall["rs"].failure_buckets[FailureBucket::DriverErrorOrTimeout.as_str()],
            1
        );
    }

    // Timeout
    let mut sleep_opts = opts_for("sleep", "mock-s", vec![EvalArm::Rs], 0);
    sleep_opts.attempt_timeout_secs = 1;
    let r_sleep = run_eval(&sleep_opts);
    assert!(r_sleep.is_ok());
    if let Ok(r) = r_sleep {
        assert_eq!(
            r.overall["rs"].failure_buckets[FailureBucket::DriverErrorOrTimeout.as_str()],
            1
        );
    }

    // Driver stderr leak MUST NOT enter persisted receipt
    let r_leak = run_eval(&opts_for("stderr-leak", "mock-l", vec![EvalArm::Rs], 0));
    assert!(r_leak.is_ok());
    if let Ok(r) = r_leak {
        let j = r.to_json();
        assert!(!j.contains("/tmp/"), "leaked /tmp/ in receipt: {j}");
        assert!(
            !j.contains("secret_driver"),
            "leaked secret_driver in receipt: {j}"
        );
        assert!(!j.contains("Traceback"), "leaked Traceback in receipt: {j}");
        assert!(j.contains("driver exited with non-zero status (code 1)"));
        assert_eq!(
            r.overall["rs"].failure_buckets[FailureBucket::DriverErrorOrTimeout.as_str()],
            1
        );
    }

    // Syntactically malformed JSON from driver fails closed with driver_error_or_timeout
    let r_mal = run_eval(&opts_for("malformed-json", "mock-m", vec![EvalArm::Rs], 0));
    assert!(r_mal.is_ok());
    if let Ok(r) = r_mal {
        assert_eq!(
            r.overall["rs"].failure_buckets[FailureBucket::DriverErrorOrTimeout.as_str()],
            1
        );
        assert_eq!(
            r.evaluations[0].attempts[0].feedback.as_deref(),
            Some("driver returned invalid JSON response")
        );
        assert_eq!(r.evaluations[0].attempts[0].input_tokens, None);
        assert_eq!(r.evaluations[0].attempts[0].output_tokens, None);
    }

    // Init -> Edit prompt chaining: winning init solution (with marker) MUST appear in edit prompt
    let r_chain = run_eval(&opts_for(
        "verify-edit-chain",
        "mock-c",
        vec![EvalArm::Rs, EvalArm::Vr0Shot],
        0,
    ));
    assert!(r_chain.is_ok());
    if let Ok(r) = r_chain {
        assert_eq!(r.overall["rs"].init_pass_at_0, 1);
        assert_eq!(r.overall["rs"].edit_pass_within_k, 1);
        assert_eq!(r.overall["vr-0shot"].init_pass_at_0, 1);
        assert_eq!(r.overall["vr-0shot"].edit_pass_within_k, 1);
    }
}

#[test]
fn cli_eval_subcommand_runs_offline_mock_driver_and_writes_receipt() {
    let rec_path =
        std::env::temp_dir().join(format!("vr_bench_cli_rec_{}.json", std::process::id()));
    let _ = fs::remove_file(&rec_path);

    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = run(
        [
            "eval",
            "--driver",
            &mock_driver_bin().to_string_lossy(),
            "--driver-arg",
            "--mode",
            "--driver-arg",
            "perfect",
            "--arms",
            "rs,vr-0shot",
            "--max-repairs",
            "1",
            "--tasks",
            "gb_01_clamp_sum",
            "--receipt",
            &rec_path.to_string_lossy(),
            "--json",
        ],
        &mut out,
        &mut err,
    );
    assert_eq!(code, EXIT_OK, "stderr: {}", String::from_utf8_lossy(&err));
    let saved = fs::read_to_string(&rec_path).unwrap_or_default();
    let _ = fs::remove_file(&rec_path);
    assert!(saved.is_ascii());
    assert!(EvalReceipt::from_json(&saved).is_ok());

    // Verify --suite hard-v0.2 --prompt-version v0.2 --model-id override
    let v02_path =
        std::env::temp_dir().join(format!("vr_bench_cli_v02_{}.json", std::process::id()));
    let _ = fs::remove_file(&v02_path);
    out.clear();
    err.clear();
    let code2 = run(
        [
            "eval",
            "--driver",
            &mock_driver_bin().to_string_lossy(),
            "--driver-arg",
            "--mode",
            "--driver-arg",
            "perfect",
            "--suite",
            "hard-v0.2",
            "--prompt-version",
            "v0.2",
            "--model-id",
            "mock-v02-override",
            "--arms",
            "rs,vr-0shot",
            "--max-repairs",
            "1",
            "--tasks",
            "h01_scope_reborrow_conflict",
            "--receipt",
            &v02_path.to_string_lossy(),
        ],
        &mut out,
        &mut err,
    );
    assert_eq!(
        code2,
        EXIT_OK,
        "v02 stderr: {}",
        String::from_utf8_lossy(&err)
    );
    let saved2 = fs::read_to_string(&v02_path).unwrap_or_default();
    let _ = fs::remove_file(&v02_path);
    assert!(saved2.is_ascii());
    let parsed2 = EvalReceipt::from_json(&saved2);
    assert!(parsed2.is_ok(), "v02 receipt invalid: {parsed2:?}");
    if let Ok(r) = parsed2 {
        assert_eq!(r.schema_version, 2);
        assert_eq!(r.suite, "hard-v0.2");
        assert_eq!(r.prompt_version, "v0.2");
        assert_eq!(r.models, vec!["mock-v02-override"]);
        assert_eq!(r.evaluations.len(), 4);
    }
}
