pub fn clamp_sum(values: &[i64], low: i64, high: i64) -> i64 {
    let mut total: i64 = 0;
    for v in values {
        let mut cur: i64 = *v;
        if cur < low {
            cur = low;
        } else if cur > high {
            cur = high;
        }
        total += cur;
    }
    return total;
}

pub fn clamp_sum_positive(values: &[i64], high: i64) -> i64 {
    return clamp_sum(values, 0, high);
}
