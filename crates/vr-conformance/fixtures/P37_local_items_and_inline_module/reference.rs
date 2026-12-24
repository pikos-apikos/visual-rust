mod inner {
    pub enum Kind {
        Alpha,
        Beta,
    }

    pub fn label(k: Kind) -> &'static str {
        return match k {
            Kind::Alpha => "alpha",
            Kind::Beta => "beta",
        };
    }
}

fn main() {
    use inner::Kind as K;
    const OFFSET: usize = 4;
    static TAG: &'static str = "ok";
    let res = {
        const STEP: usize = 2;
        OFFSET + STEP
    };
    println!("{} {} {} {}", TAG, inner::label(K::Alpha), inner::label(K::Beta), res);
}
