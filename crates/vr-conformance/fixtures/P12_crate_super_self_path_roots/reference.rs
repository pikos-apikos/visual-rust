use crate::root_helpers::base_value;
use super::local_delta;

fn bonus() -> i32 {
    return 7;
}

pub fn compute() -> i32 {
    return base_value() + local_delta() + self::bonus();
}
