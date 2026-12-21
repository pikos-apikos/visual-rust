Implement dual-lifetime slice selection and summation:

1. Define `(derive Debug/Clone/Copy/PartialEq/Eq) pub struct Window<'a, 'b>` with public fields:
   - `pub primary: &'a [i64]`
   - `pub secondary: &'b [i64]`
2. Implement `pub fn sum_window<'a, 'b>(w: &Window<'a, 'b>) -> (i64, i64)`:
   - Return `(sum_primary, sum_secondary)` where each is the `i64` sum of its slice.
3. Implement `pub fn choose_larger_sum<'a, 'b>(primary: &'a [i64], secondary: &'b [i64]) -> &'b [i64] where 'a: 'b`:
   - Return `primary` if `sum(primary) >= sum(secondary)` (ties prefer `primary`), otherwise return `secondary`.
