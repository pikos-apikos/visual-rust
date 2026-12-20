mod toolkit {
    pub mod math {
        pub fn add(a: i32, b: i32) -> i32 {
            a + b
        }
        pub fn mul(a: i32, b: i32) -> i32 {
            a * b
        }
    }
    pub mod prelude {
        pub fn unit_bonus() -> i32 {
            3
        }
    }
    pub mod runner {
