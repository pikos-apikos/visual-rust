use vr_spans::digest_bytes;

use crate::eval::{EvalArm, EvalPhase};
use crate::tasks::{BenchTask, SuiteFilter};

pub const VR_GRAMMAR_CARD: &str = include_str!("../prompts/vr_grammar_card.md");
pub const RS_REMINDER: &str = include_str!("../prompts/rs_reminder.md");
pub const VR_FEWSHOT_EXAMPLES: &str = include_str!("../prompts/vr_fewshot_examples.md");

pub const V02_VR_GRAMMAR_CARD: &str = include_str!("../prompts/v02/vr_grammar_card.md");
pub const V02_RS_REMINDER: &str = include_str!("../prompts/v02/rs_reminder.md");
pub const V02_VR_FEWSHOT_EXAMPLES: &str = include_str!("../prompts/v02/vr_fewshot_examples.md");

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PromptVersion {
    V01,
    V02,
}

impl PromptVersion {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::V01 => "v0.1",
            Self::V02 => "v0.2",
        }
    }

    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "v0.1" => Some(Self::V01),
            "v0.2" => Some(Self::V02),
            _ => None,
        }
    }

    #[must_use]
    pub const fn default_for_suite(suite: SuiteFilter) -> Self {
        match suite {
            SuiteFilter::PilotV01 => Self::V01,
            SuiteFilter::HardV02 | SuiteFilter::All => Self::V02,
        }
    }

    #[must_use]
    pub const fn vr_grammar_card(self) -> &'static str {
        match self {
            Self::V01 => VR_GRAMMAR_CARD,
            Self::V02 => V02_VR_GRAMMAR_CARD,
        }
    }

    #[must_use]
    pub const fn rs_reminder(self) -> &'static str {
        match self {
            Self::V01 => RS_REMINDER,
            Self::V02 => V02_RS_REMINDER,
        }
    }

    #[must_use]
    pub const fn vr_fewshot_examples(self) -> &'static str {
        match self {
            Self::V01 => VR_FEWSHOT_EXAMPLES,
            Self::V02 => V02_VR_FEWSHOT_EXAMPLES,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptHashes {
    pub vr_grammar_card: String,
    pub rs_reminder: String,
    pub vr_fewshot_examples: String,
}

#[must_use]
pub fn prompt_hashes() -> PromptHashes {
    prompt_hashes_for(PromptVersion::V01)
}

#[must_use]
pub fn prompt_hashes_for(version: PromptVersion) -> PromptHashes {
    PromptHashes {
        vr_grammar_card: digest_bytes(version.vr_grammar_card().as_bytes()),
        rs_reminder: digest_bytes(version.rs_reminder().as_bytes()),
        vr_fewshot_examples: digest_bytes(version.vr_fewshot_examples().as_bytes()),
    }
}

#[must_use]
pub const fn char4_estimate(s: &str) -> u64 {
    s.len().div_ceil(4) as u64
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuiltPrompt {
    pub full_prompt: String,
    pub grammar_card_overhead_est: u64,
    pub fewshot_overhead_est: u64,
    pub task_prompt_est: u64,
    pub repair_context_est: u64,
}

#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn build_eval_prompt(
    prompt_version: PromptVersion,
    arm: EvalArm,
    phase: EvalPhase,
    task: &BenchTask,
    init_source_for_edit: Option<&str>,
    attempt: usize,
    previous_code: Option<&str>,
    feedback: Option<&str>,
) -> BuiltPrompt {
    let reference_block = match arm {
        EvalArm::Rs => prompt_version.rs_reminder(),
        EvalArm::Vr0Shot | EvalArm::VrFewShot => prompt_version.vr_grammar_card(),
    };
    let grammar_card_overhead_est = char4_estimate(reference_block);

    let fewshot_block = match arm {
        EvalArm::VrFewShot => prompt_version.vr_fewshot_examples(),
        EvalArm::Rs | EvalArm::Vr0Shot => "",
    };
    let fewshot_overhead_est = if fewshot_block.is_empty() {
        0
    } else {
        char4_estimate(fewshot_block)
    };

    let lang_label = match arm {
        EvalArm::Rs => "Rust (.rs)",
        EvalArm::Vr0Shot | EvalArm::VrFewShot => "Visual Rust (.vr)",
    };
    let fence_tag = match arm {
        EvalArm::Rs => "rust",
        EvalArm::Vr0Shot | EvalArm::VrFewShot => "vr",
    };

    let mut task_section = String::new();
    task_section.push_str(&format!("# Task: {} ({lang_label})\n\n", task.id));
    match phase {
        EvalPhase::Init => {
            task_section.push_str("## Specification\n\n");
            task_section.push_str(task.spec);
            task_section.push_str("\n\nOutput ONLY the complete self-contained library code in a single fenced code block.\n");
        }
        EvalPhase::Edit => {
            task_section.push_str("## Existing Passing Implementation\n\n");
            task_section.push_str(&format!(
                "```{fence_tag}\n{}\n```\n\n",
                init_source_for_edit.unwrap_or("")
            ));
            task_section.push_str("## Edit Requirement\n\n");
            task_section.push_str(task.edit_spec);
            task_section.push_str("\n\nPreserve all existing public APIs and behavior required by the original specification while implementing the edit. Output ONLY the complete updated library code in a single fenced code block.\n");
        }
    }
    let task_prompt_est = char4_estimate(&task_section);

    let mut repair_section = String::new();
    if attempt > 0 {
        repair_section.push_str(&format!("\n## Repair Attempt {attempt}\n\n"));
        if let Some(prev) = previous_code {
            repair_section.push_str("### Previous Candidate\n\n");
            repair_section.push_str(&format!("```{fence_tag}\n{prev}\n```\n\n"));
        }
        if let Some(fb) = feedback {
            repair_section.push_str("### Compiler / Test Diagnostics\n\n");
            repair_section.push_str(&format!("```text\n{fb}\n```\n\n"));
        }
        repair_section.push_str("Fix every reported error and output ONLY the complete corrected library code in a single fenced code block.\n");
    }
    let repair_context_est = if repair_section.is_empty() {
        0
    } else {
        char4_estimate(&repair_section)
    };

    let mut full_prompt = String::new();
    full_prompt.push_str(reference_block);
    full_prompt.push('\n');
    if !fewshot_block.is_empty() {
        full_prompt.push_str(fewshot_block);
        full_prompt.push('\n');
    }
    full_prompt.push_str(&task_section);
    full_prompt.push_str(&repair_section);

    BuiltPrompt {
        full_prompt,
        grammar_card_overhead_est,
        fewshot_overhead_est,
        task_prompt_est,
        repair_context_est,
    }
}

#[cfg(test)]
mod tests {
    use vr_lower::Lowerer;

    use super::*;
    use crate::tasks::TASKS;

    #[test]
    fn v01_prompt_hashes_are_frozen() {
        let h = prompt_hashes_for(PromptVersion::V01);
        assert_eq!(h.vr_grammar_card, "fnv1a64:d2915af6cf24d6e3");
        assert_eq!(h.rs_reminder, "fnv1a64:2dc8cb42411b38ab");
        assert_eq!(h.vr_fewshot_examples, "fnv1a64:49e26894d63d577c");
    }

    #[test]
    fn prompt_artifacts_are_ascii_matched_and_strictly_disjoint_from_tasks() {
        let forbidden_symbols = [
            // Pilot v0.1 symbols
            "clamp_sum",
            "clamp_sum_positive",
            "Grade",
            "is_passing",
            "apply_entries",
            "net_balance",
            "append_and_len",
            "append_twice_len",
            "largest",
            "smallest",
            "Container",
            "sum_positive_squares",
            "sum_squares_above",
            "count_evens",
            "collect_evens",
            "sum_in_worker",
            "count_in_bounded_worker",
            "TransferError",
            "authorize_transfer",
            "collect_receipts",
            "count_receipts",
            // Hard v0.2 symbols
            "PatchError",
            "apply_deltas",
            "apply_deltas_clamped",
            "sum_window",
            "choose_larger_sum",
            "choose_by_len",
            "window_total",
            "MachineError",
            "run_ops",
            "map_pairs",
            "make_weighted_accumulator",
            "map_pairs_recover",
            "make_capped_accumulator",
            "LightMachine",
            "CounterMachine",
            "Reducer",
            "run_steps",
            "run_and_finish",
            "PipelineError",
            "extract_amounts",
            "error_label",
            "GridError",
            "find_first_target",
            "find_unique_target",
            "count_where",
            "map_into",
            "map_filter_into",
            "EvalError",
            "eval_all",
            "LedgerError",
            "window_total_exclusive",
        ];

        for version in [PromptVersion::V01, PromptVersion::V02] {
            let vr_card = version.vr_grammar_card();
            let rs_rem = version.rs_reminder();
            let fewshot = version.vr_fewshot_examples();

            assert!(vr_card.is_ascii());
            assert!(rs_rem.is_ascii());
            assert!(fewshot.is_ascii());

            assert_eq!(
                vr_card.chars().count(),
                rs_rem.chars().count(),
                "{} vr_grammar_card.md and rs_reminder.md must have exact same char count",
                version.as_str()
            );

            assert!(!rs_rem.contains(".vr"));
            assert!(!rs_rem.contains("Visual Rust"));

            if version == PromptVersion::V02 {
                let marker = "## Submission Checklist\n";
                let vr_chk = vr_card.split_once(marker).map(|(_, rest)| rest);
                let rs_chk = rs_rem.split_once(marker).map(|(_, rest)| rest);
                assert!(vr_chk.is_some(), "v0.2 vr_grammar_card missing checklist");
                assert_eq!(
                    vr_chk, rs_chk,
                    "v0.2 Submission Checklist must be byte-identical across .vr and .rs"
                );
            }

            let combined = format!("{vr_card}\n{rs_rem}\n{fewshot}");
            for task in TASKS {
                assert!(
                    !combined.contains(task.id),
                    "task id {} leaked into {} prompts",
                    task.id,
                    version.as_str()
                );
                for spec_text in [task.spec, task.edit_spec] {
                    let normalized: String = spec_text
                        .split_whitespace()
                        .collect::<Vec<&str>>()
                        .join(" ");
                    let bytes = normalized.as_bytes();
                    let mut i = 0usize;
                    while i + 32 <= bytes.len() {
                        if let Some(shingle) = normalized.get(i..i + 32) {
                            assert!(
                                !combined.contains(shingle),
                                "32-char spec shingle `{shingle}` from {} leaked into {} prompts",
                                task.id,
                                version.as_str()
                            );
                        }
                        i += 8;
                    }
                }
            }

            for sym in forbidden_symbols {
                assert!(
                    !fewshot.contains(sym),
                    "task symbol `{sym}` leaked into {} vr_fewshot_examples.md",
                    version.as_str()
                );
            }
        }
    }

    #[test]
    fn all_four_fewshot_examples_parse_and_lower_cleanly() {
        for version in [PromptVersion::V01, PromptVersion::V02] {
            let mut blocks = Vec::new();
            let mut in_vr = false;
            let mut current = String::new();
            for line in version.vr_fewshot_examples().lines() {
                if line.trim() == "```vr" {
                    in_vr = true;
                    current.clear();
                } else if in_vr && line.trim() == "```" {
                    in_vr = false;
                    blocks.push(current.clone());
                } else if in_vr {
                    current.push_str(line);
                    current.push('\n');
                }
            }
            assert_eq!(
                blocks.len(),
                4,
                "expected 4 .vr few-shot examples in {}",
                version.as_str()
            );
            for (idx, code) in blocks.iter().enumerate() {
                let parsed = vr_syntax::parse(code);
                assert!(
                    parsed.diagnostics.is_empty(),
                    "{} few-shot example {} failed to parse: {:?}",
                    version.as_str(),
                    idx + 1,
                    parsed.diagnostics
                );
                let lowered = Lowerer::new().lower_module(code, &parsed.module);
                assert!(
                    lowered.is_ok(),
                    "{} few-shot example {} failed to lower: {:?}",
                    version.as_str(),
                    idx + 1,
                    lowered
                );
            }
        }
    }
}
