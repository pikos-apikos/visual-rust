pub fn map_pairs(
    pairs: &[(i32, i32)],
    mapper: impl Fn(i32) -> Result<i32, String>,
) -> Result<Vec<(i32, i32)>, String> {
    let mut out: Vec<(i32, i32)> = Vec::with_capacity(pairs.len());
    for (a, b) in pairs.iter().copied() {
        let ma = mapper(a)?;
        let mb = mapper(b)?;
        out.push((ma, mb));
    }
    return Ok(out);
}

pub fn make_weighted_accumulator(start: i64, weight: i64) -> impl FnMut(i64) -> i64 {
    let mut total: i64 = start;
    return move |delta: i64| -> i64 {
        total += delta * weight;
        return total;
    };
}

pub fn map_pairs_recover(
    pairs: &[(i32, i32)],
    mapper: impl Fn(i32) -> Result<i32, String>,
    fallback: i32,
) -> Vec<(i32, i32)> {
    let mut out: Vec<(i32, i32)> = Vec::with_capacity(pairs.len());
    for (a, b) in pairs.iter().copied() {
        let ma = mapper(a).unwrap_or(fallback);
        let mb = mapper(b).unwrap_or(fallback);
        out.push((ma, mb));
    }
    return out;
}

pub fn make_capped_accumulator(start: i64, weight: i64, cap: i64) -> impl FnMut(i64) -> i64 {
    let limit: i64 = if cap < 0 { 0 } else { cap };
    let mut total: i64 = if start > limit { limit } else { start };
    return move |delta: i64| -> i64 {
        let next = total + delta * weight;
        if next > limit {
            total = limit;
        } else {
            total = next;
        }
        return total;
    };
}
