pub fn sum_positive_squares(values: &[i64]) -> i64 {
    let total: i64 = values
        .iter()
        .copied()
        .filter(|x| *x > 0)
        .map(|x| x * x)
        .sum();
    return total;
}

pub fn sum_squares_above(values: &[i64], threshold: i64) -> i64 {
    let total: i64 = values
        .iter()
        .copied()
        .filter(|x| *x > threshold)
        .map(|x| x * x)
        .sum();
    return total;
}
