use vr_spans::digest_bytes;

use crate::eval::{EvalArm, EvalPhase};
use crate::tasks::BenchTask;

pub const VR_GRAMMAR_CARD: &str = include_str!("../prompts/vr_grammar_card.md");
pub const RS_REMINDER: &str = include_str!("../prompts/rs_reminder.md");
pub const VR_FEWSHOT_EXAMPLES: &str = include_str!("../prompts/vr_fewshot_examples.md");

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptHashes {
    pub vr_grammar_card: String,
    pub rs_reminder: String,
    pub vr_fewshot_examples: String,
}

#[must_use]
pub fn prompt_hashes() -> PromptHashes {
    PromptHashes {
        vr_grammar_card: digest_bytes(VR_GRAMMAR_CARD.as_bytes()),
        rs_reminder: digest_bytes(RS_REMINDER.as_bytes()),
        vr_fewshot_examples: digest_bytes(VR_FEWSHOT_EXAMPLES.as_bytes()),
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
pub fn build_eval_prompt(
    arm: EvalArm,
    phase: EvalPhase,
    task: &BenchTask,
    init_source_for_edit: Option<&str>,
    attempt: usize,
    previous_code: Option<&str>,
    feedback: Option<&str>,
) -> BuiltPrompt {
    let reference_block = match arm {
        EvalArm::Rs => RS_REMINDER,
        EvalArm::Vr0Shot | EvalArm::VrFewShot => VR_GRAMMAR_CARD,
    };
    let grammar_card_overhead_est = char4_estimate(reference_block);

    let fewshot_block = match arm {
        EvalArm::VrFewShot => VR_FEWSHOT_EXAMPLES,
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
    fn prompt_artifacts_are_ascii_matched_and_strictly_disjoint_from_tasks() {
        assert!(VR_GRAMMAR_CARD.is_ascii());
        assert!(RS_REMINDER.is_ascii());
        assert!(VR_FEWSHOT_EXAMPLES.is_ascii());

        // Exact character-count parity between VR grammar card and RS reminder.
        assert_eq!(
            VR_GRAMMAR_CARD.chars().count(),
            RS_REMINDER.chars().count(),
            "vr_grammar_card.md and rs_reminder.md must have exact same char count"
        );

        // RS reminder must never mention `.vr` or `Visual Rust`.
        assert!(!RS_REMINDER.contains(".vr"));
        assert!(!RS_REMINDER.contains("Visual Rust"));

        let combined_prompts = format!("{VR_GRAMMAR_CARD}\n{RS_REMINDER}\n{VR_FEWSHOT_EXAMPLES}");
        let forbidden_symbols = [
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
        ];

        for task in TASKS {
            assert!(
                !combined_prompts.contains(task.id),
                "task id {} leaked into prompts",
                task.id
            );
            // Zero >=32-char shingles from task spec or edit_spec leak into prompts.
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
                            !combined_prompts.contains(shingle),
                            "32-char spec shingle `{shingle}` from {} leaked into prompts",
                            task.id
                        );
                    }
                    i += 8;
                }
            }
        }

        for sym in forbidden_symbols {
            assert!(
                !VR_FEWSHOT_EXAMPLES.contains(sym),
                "task symbol `{sym}` leaked into vr_fewshot_examples.md"
            );
        }
    }

    #[test]
    fn all_four_fewshot_examples_parse_and_lower_cleanly() {
        let mut blocks = Vec::new();
        let mut in_vr = false;
        let mut current = String::new();
        for line in VR_FEWSHOT_EXAMPLES.lines() {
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
        assert_eq!(blocks.len(), 4, "expected 4 .vr few-shot examples");
        for (idx, code) in blocks.iter().enumerate() {
            let parsed = vr_syntax::parse(code);
            assert!(
                parsed.diagnostics.is_empty(),
                "few-shot example {} failed to parse: {:?}",
                idx + 1,
                parsed.diagnostics
            );
            let lowered = Lowerer::new().lower_module(code, &parsed.module);
            assert!(
                lowered.is_ok(),
                "few-shot example {} failed to lower: {:?}",
                idx + 1,
                lowered
            );
        }
    }
}
