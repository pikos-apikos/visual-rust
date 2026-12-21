extern crate solution;

use solution::{apply_deltas, PatchError};

fn main() {
    let mut vals = vec![10, -5, 0, 3];
    let res = apply_deltas(&mut vals, &[5, 2, 1, -3]);
    assert_eq!(res, Ok((2, 13)));
    assert_eq!(vals, vec![15, -3, 1, 0]);

    // Length mismatch leaves values unchanged.
    let mut untouched = vec![1, 2];
    assert_eq!(apply_deltas(&mut untouched, &[1]), Err(PatchError::LengthMismatch));
    assert_eq!(untouched, vec![1, 2]);

    // Overflow on a later element leaves earlier elements unchanged (atomic pre-validation).
    let mut atomic = vec![10, i32::MAX];
    assert_eq!(apply_deltas(&mut atomic, &[5, 1]), Err(PatchError::Overflow));
    assert_eq!(atomic, vec![10, i32::MAX]);

    // Empty slices succeed with (0, 0).
    let mut empty: Vec<i32> = Vec::new();
    assert_eq!(apply_deltas(&mut empty, &[]), Ok((0, 0)));
}
