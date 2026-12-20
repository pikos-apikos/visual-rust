    }
    pub fn read_all() -> i32 {
        inner::for_parent() + inner::for_scope() + inner::for_crate()
    }
}

fn main() {
    println!("{}", scope::read_all() + scope::inner::for_crate());
}
