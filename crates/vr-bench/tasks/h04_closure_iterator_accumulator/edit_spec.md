Add error-recovering mapping and a capped accumulator while preserving `map_pairs` and `make_weighted_accumulator`:

1. Implement `pub fn map_pairs_recover(pairs: &[(i32, i32)], mapper: impl Fn(i32) -> Result<i32, String>, fallback: i32) -> Vec<(i32, i32)>`:
   - For each `(a, b)` in `pairs`, replace any `Err(_)` from `mapper(a)` or `mapper(b)` with `fallback` and return the full `Vec<(i32, i32)>`.
2. Implement `pub fn make_capped_accumulator(start: i64, weight: i64, cap: i64) -> impl FnMut(i64) -> i64`:
   - Let `limit = if cap < 0 { 0 } else { cap }`.
   - Initialize `total = if start > limit { limit } else { start }`.
   - On each call with `delta`, compute `next = total + delta * weight`; if `next > limit`, set `total = limit`, else `total = next`; return `total`.
