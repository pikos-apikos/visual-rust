extern crate solution;

use solution::{error_label, extract_amounts, Entry, PipelineError};

fn main() {
    // Duplicate checked BEFORE missing raw!
    let dup = vec![
        Entry {
            label: Some(String::from("item")),
            raw: Some(String::from("10")),
        },
        Entry {
            label: Some(String::from(" item ")),
            raw: None,
        },
    ];
    assert_eq!(
        extract_amounts(&dup),
        Err(PipelineError::DuplicateLabel(String::from("item")))
    );
    assert_eq!(
        error_label(&PipelineError::DuplicateLabel(String::from("item"))),
        "duplicate-label:item"
    );

    // Case-sensitive: "Item" and "item" are distinct.
    let distinct = vec![
        Entry {
            label: Some(String::from("item")),
            raw: Some(String::from("10")),
        },
        Entry {
            label: Some(String::from("Item")),
            raw: Some(String::from("20")),
        },
    ];
    assert_eq!(
        extract_amounts(&distinct),
        Ok(vec![(String::from("item"), 10), (String::from("Item"), 20)])
    );
}
