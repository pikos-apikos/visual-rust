pub fn count_evens(values: &[i32]) -> usize {
    let mut count: usize = 0;
    values.iter().for_each(|x| {
        if *x % 2 == 0 {
            count += 1;
        }
    });
    return count;
}
