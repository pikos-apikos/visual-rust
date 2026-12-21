Add duplicate-label detection to the pipeline while preserving all existing behavior:

- Add `PipelineError::DuplicateLabel(String)`.
- In `extract_amounts`: after verifying `label` is present and non-empty (and BEFORE checking `entry.raw`), check if the trimmed `label` was already seen earlier in `entries` (case-sensitive). If so, return `Err(PipelineError::DuplicateLabel(trimmed_label))`.
- Update `error_label` exhaustively so `PipelineError::DuplicateLabel(lbl)` returns `format!("duplicate-label:{lbl}")`.
