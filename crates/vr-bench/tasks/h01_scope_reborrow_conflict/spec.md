Implement an atomic in-place delta application utility with clean borrow scoping:

1. Define `(derive Debug/Clone/Copy/PartialEq/Eq) pub enum PatchError` with variants:
   - `LengthMismatch`
   - `Overflow`
2. Implement `pub fn apply_deltas(values: &mut Vec<i32>, deltas: &[i32]) -> Result<(usize, i64), PatchError>`:
   - If `values.len() != deltas.len()`, return `Err(PatchError::LengthMismatch)` without mutating `values`.
   - Validate EVERY element `values[i].checked_add(deltas[i])` BEFORE mutating `values`. If any addition overflows `i32`, return `Err(PatchError::Overflow)` leaving `values` completely unchanged.
   - Apply all deltas in-place to `values` (using a scoped mutable borrow so the mutable borrow ends cleanly).
   - After mutation, read `values` immutably and return `Ok((positive_count, sum))` where `positive_count` is the count of elements strictly greater than `0` and `sum` is the `i64` sum of all elements in `values`.
