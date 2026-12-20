mod root_helpers {
    pub fn base_value() -> i32 {
        10
    }
    pub mod child {
        pub fn local_delta() -> i32 {
            5
        }
        pub mod leaf {
