Implement higher-order pair mapping and stateful closure accumulators using `impl Fn` / `impl FnMut`:

1. Implement `pub fn map_pairs(pairs: &[(i32, i32)], mapper: impl Fn(i32) -> Result<i32, String>) -> Result<Vec<(i32, i32)>, String>`:
   - For each `(a, b)` in `pairs` in order, call `mapper(a)` then `mapper(b)`.
   - Short-circuit and return the first `Err(msg)` immediately.
   - Otherwise return `Ok(mapped_pairs)`.
2. Implement `pub fn make_weighted_accumulator(start: i64, weight: i64) -> impl FnMut(i64) -> i64`:
   - Return a stateful closure initialized with `total = start`.
   - On each call with `delta`, update `total = total + delta * weight` and return the new `total`.
