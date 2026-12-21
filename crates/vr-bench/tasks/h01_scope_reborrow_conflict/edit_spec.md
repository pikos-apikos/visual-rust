Add a clamped variant while preserving `PatchError` and `apply_deltas`:

- Implement `pub fn apply_deltas_clamped(values: &mut Vec<i32>, deltas: &[i32], floor: i32) -> Result<(usize, i64, usize), PatchError>`:
  - If `values.len() != deltas.len()`, return `Err(PatchError::LengthMismatch)` without mutating `values`.
  - Pre-validate every `values[i].checked_add(deltas[i])`; if any overflows `i32`, return `Err(PatchError::Overflow)` leaving `values` completely unchanged.
  - Otherwise apply each delta; if the resulting value is `< floor`, clamp it to `floor` and increment `clamped_count`.
  - After mutation, read `values` immutably and return `Ok((positive_count, sum, clamped_count))` where `positive_count` is the count of elements `> 0`, `sum` is the `i64` sum of all elements, and `clamped_count` is the number of elements that were clamped to `floor`.
