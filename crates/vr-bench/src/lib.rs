#![forbid(unsafe_code)]

pub mod runner;
pub mod tasks;

use std::fs;
use std::io::Write;
use std::path::PathBuf;

pub use runner::{BaselineReport, BenchLang, ManifestoMetrics, TaskArmResult, run_baseline};
pub use tasks::{BenchTask, Category, TASKS, find_task};

pub const EXIT_OK: u8 = 0;
pub const EXIT_FAIL: u8 = 1;
pub const EXIT_USAGE: u8 = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BenchCommand {
    Baseline {
        json: bool,
        markdown: Option<PathBuf>,
    },
    List {
        json: bool,
    },
    Prompt {
        task_id: String,
        lang: BenchLang,
        edit: bool,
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
    baseline [--json] [--markdown <path>]
        Run all 10 paired tasks in .rs and .vr (compile, test, and R2/R3 round-trip)
    list [--json]
        List all curated benchmark tasks
    prompt --task <id> --lang rs|vr [--edit]
        Render a paired prompt for a specific task and language arm
    help
        Print this help message
"
}

/// Parses CLI arguments (excluding argv[0]).
///
/// # Errors
/// Returns an error message on invalid subcommands or missing required flags.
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
            let mut json = false;
            for arg in &items[1..] {
                if arg == "--json" {
                    json = true;
                } else {
                    return Err(format!("unexpected argument `{arg}`"));
                }
            }
            Ok(BenchCommand::List { json })
        }
        "baseline" => {
            let mut json = false;
            let mut markdown = None;
            let mut i = 1;
            while i < items.len() {
                match items[i].as_str() {
                    "--json" => {
                        json = true;
                        i += 1;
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
            Ok(BenchCommand::Baseline { json, markdown })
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
        other => Err(format!("unknown subcommand `{other}`")),
    }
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
        BenchCommand::List { json } => {
            if json {
                let mut arr = String::from("[");
                for (i, t) in TASKS.iter().enumerate() {
                    if i > 0 {
                        arr.push(',');
                    }
                    arr.push_str(&format!(
                        "{{\"id\":\"{}\",\"category\":\"{}\"}}",
                        t.id,
                        t.category.as_str()
                    ));
                }
                arr.push(']');
                let _ = writeln!(stdout, "{arr}");
            } else {
                for t in TASKS {
                    let _ = writeln!(stdout, "{}  [{}]", t.id, t.category.as_str());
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
        BenchCommand::Baseline { json, markdown } => {
            let report = run_baseline();
            if let Some(md_path) = markdown
                && let Err(e) = fs::write(&md_path, report.to_markdown())
            {
                let _ = writeln!(
                    stderr,
                    "error: failed to write markdown report `{}`: {e}",
                    md_path.display()
                );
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn baseline_passes_all_ten_paired_tasks_in_rs_and_vr() {
        let report = run_baseline();
        assert_eq!(report.total_tasks, 10);
        assert_eq!(report.results.len(), 20);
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
}
