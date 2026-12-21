extern crate solution;

use solution::{error_label, extract_amounts, Entry, PipelineError};

fn main() {
    let entries = vec![
        Entry {
            label: Some(String::from("  alpha ")),
            raw: Some(String::from(" 42 ")),
        },
        Entry {
            label: Some(String::from("beta")),
            raw: Some(String::from("0")),
        },
    ];
    assert_eq!(
        extract_amounts(&entries),
        Ok(vec![(String::from("alpha"), 42), (String::from("beta"), 0)])
    );

    assert_eq!(
        extract_amounts(&[Entry { label: None, raw: Some(String::from("1")) }]),
        Err(PipelineError::MissingLabel)
    );
    assert_eq!(
        extract_amounts(&[Entry { label: Some(String::from("x")), raw: Some(String::from("  ")) }]),
        Err(PipelineError::MissingAmount)
    );
    assert_eq!(
        extract_amounts(&[Entry { label: Some(String::from("x")), raw: Some(String::from("abc")) }]),
        Err(PipelineError::NotANumber)
    );
    assert_eq!(
        extract_amounts(&[Entry { label: Some(String::from("x")), raw: Some(String::from("-7")) }]),
        Err(PipelineError::Negative(-7))
    );
    assert_eq!(
        extract_amounts(&[Entry { label: Some(String::from("x")), raw: Some(String::from("1000001")) }]),
        Err(PipelineError::TooLarge(1_000_001))
    );

    assert_eq!(error_label(&PipelineError::MissingLabel), "missing-label");
    assert_eq!(error_label(&PipelineError::MissingAmount), "missing-amount");
    assert_eq!(error_label(&PipelineError::NotANumber), "not-a-number");
    assert_eq!(error_label(&PipelineError::Negative(-3)), "negative:-3");
    assert_eq!(error_label(&PipelineError::TooLarge(2_000_000)), "too-large:2000000");
}
