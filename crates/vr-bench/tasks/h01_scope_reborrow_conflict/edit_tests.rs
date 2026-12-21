extern crate solution;

use solution::{apply_deltas, apply_deltas_clamped, PatchError};

fn main() {
    // Original behavior still intact.
    let mut v1 = vec![1, 2];
    assert_eq!(apply_deltas(&mut v1, &[3, -2]), Ok((1, 4)));
    assert_eq!(v1, vec![4, 0]);

    // Clamped behavior.
    let mut v2 = vec![10, -5, 2, 0];
    let res = apply_deltas_clamped(&mut v2, &[-12, -3, 5, -1], 0);
    assert_eq!(res, Ok((1, 7, 3)));
    assert_eq!(v2, vec![0, 0, 7, 0]);

    // Atomic overflow check before mutation.
    let mut v3 = vec![5, i32::MIN];
    assert_eq!(apply_deltas_clamped(&mut v3, &[-10, -1], -100), Err(PatchError::Overflow));
    assert_eq!(v3, vec![5, i32::MIN]);

    // Length mismatch check.
    let mut v4 = vec![1];
    assert_eq!(apply_deltas_clamped(&mut v4, &[1, 2], 0), Err(PatchError::LengthMismatch));
    assert_eq!(v4, vec![1]);
}
