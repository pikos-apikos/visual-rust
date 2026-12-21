Implement a multi-stage validation pipeline with structured error classification:

1. Define `(derive Debug/Clone/PartialEq/Eq) pub struct Entry`:
   - `pub label: Option<String>`
   - `pub raw: Option<String>`
2. Define `(derive Debug/Clone/PartialEq/Eq) pub enum PipelineError`:
   - `MissingLabel`
   - `MissingAmount`
   - `NotANumber`
   - `Negative(i64)`
   - `TooLarge(i64)`
3. Implement `pub fn extract_amounts(entries: &[Entry]) -> Result<Vec<(String, i64)>, PipelineError>`:
   - Process each entry in order, short-circuiting on the first error:
     a. Extract `label` from `entry.label`; if `None` or trimmed empty, return `Err(PipelineError::MissingLabel)`.
     b. Extract `raw` from `entry.raw`; if `None` or trimmed empty, return `Err(PipelineError::MissingAmount)`.
     c. Parse `raw.trim()` as `i64`; on parse error, return `Err(PipelineError::NotANumber)`.
     d. If parsed value `< 0`, return `Err(PipelineError::Negative(v))`.
     e. If parsed value `> 1_000_000`, return `Err(PipelineError::TooLarge(v))`.
     f. Push `(label.trim().to_string(), v)`.
4. Implement `pub fn error_label(err: &PipelineError) -> String`:
   - `MissingLabel` -> `"missing-label"`
   - `MissingAmount` -> `"missing-amount"`
   - `NotANumber` -> `"not-a-number"`
   - `Negative(v)` -> `format!("negative:{v}")`
   - `TooLarge(v)` -> `format!("too-large:{v}")`
