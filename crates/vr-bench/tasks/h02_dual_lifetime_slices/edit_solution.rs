#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window<'a, 'b> {
    pub primary: &'a [i64],
    pub secondary: &'b [i64],
}

pub fn sum_window<'a, 'b>(w: &Window<'a, 'b>) -> (i64, i64) {
    let s1: i64 = w.primary.iter().copied().sum();
    let s2: i64 = w.secondary.iter().copied().sum();
    return (s1, s2);
}

pub fn choose_larger_sum<'a, 'b>(primary: &'a [i64], secondary: &'b [i64]) -> &'b [i64]
where
    'a: 'b,
{
    let s1: i64 = primary.iter().copied().sum();
    let s2: i64 = secondary.iter().copied().sum();
    if s1 >= s2 {
        return primary;
    } else {
        return secondary;
    }
}

pub fn choose_by_len<'a, 'b>(primary: &'a [i64], secondary: &'b [i64]) -> &'b [i64]
where
    'a: 'b,
{
    if primary.len() > secondary.len() {
        return primary;
    } else {
        return secondary;
    }
}

pub fn window_total(w: &Window<'_, '_>) -> i64 {
    let (s1, s2) = sum_window(w);
    return s1 + s2;
}
