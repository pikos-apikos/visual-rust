use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub label: Option<String>,
    pub raw: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PipelineError {
    MissingLabel,
    MissingAmount,
    NotANumber,
    Negative(i64),
    TooLarge(i64),
    DuplicateLabel(String),
}

pub fn extract_amounts(entries: &[Entry]) -> Result<Vec<(String, i64)>, PipelineError> {
    let mut out: Vec<(String, i64)> = Vec::with_capacity(entries.len());
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for entry in entries.iter() {
        let lbl = match &entry.label {
            Some(s) => {
                let t = s.trim();
                if t.is_empty() {
                    return Err(PipelineError::MissingLabel);
                }
                t.to_string()
            }
            None => return Err(PipelineError::MissingLabel),
        };
        if !seen.insert(lbl.clone()) {
            return Err(PipelineError::DuplicateLabel(lbl));
        }
        let raw_str = match &entry.raw {
            Some(s) => {
                let t = s.trim();
                if t.is_empty() {
                    return Err(PipelineError::MissingAmount);
                }
                t
            }
            None => return Err(PipelineError::MissingAmount),
        };
        let val = match raw_str.parse::<i64>() {
            Ok(v) => v,
            Err(_) => return Err(PipelineError::NotANumber),
        };
        if val < 0 {
            return Err(PipelineError::Negative(val));
        }
        if val > 1_000_000 {
            return Err(PipelineError::TooLarge(val));
        }
        out.push((lbl, val));
    }
    return Ok(out);
}

pub fn error_label(err: &PipelineError) -> String {
    match err {
        PipelineError::MissingLabel => return String::from("missing-label"),
        PipelineError::MissingAmount => return String::from("missing-amount"),
        PipelineError::NotANumber => return String::from("not-a-number"),
        PipelineError::Negative(v) => return format!("negative:{}", v),
        PipelineError::TooLarge(v) => return format!("too-large:{}", v),
        PipelineError::DuplicateLabel(lbl) => return format!("duplicate-label:{}", lbl),
    }
}
