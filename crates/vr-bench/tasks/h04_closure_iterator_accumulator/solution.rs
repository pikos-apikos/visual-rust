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
