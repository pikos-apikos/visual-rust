Extend the dual-lifetime slice module while preserving `Window`, `sum_window`, and `choose_larger_sum`:

1. Implement `pub fn choose_by_len<'a, 'b>(primary: &'a [i64], secondary: &'b [i64]) -> &'b [i64] where 'a: 'b`:
   - Return `primary` if `primary.len() > secondary.len()`, otherwise return `secondary` (ties prefer `secondary`).
2. Implement `pub fn window_total(w: &Window<'_, '_>) -> i64`:
   - Return the combined `i64` sum of `w.primary` and `w.secondary`.
