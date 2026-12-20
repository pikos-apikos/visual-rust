pub(super) fn for_parent() -> i32 {
    return 10;
}

pub(in crate::scope) fn for_scope() -> i32 {
    return 20;
}

pub(crate) fn for_crate() -> i32 {
    return 30;
}
