pub fn largest<'a, T>(first: &'a T, second: &'a T) -> &'a T
where
    T: PartialOrd,
    T: 'a,
{
    if first >= second {
        return first;
    } else {
        return second;
    }
}
