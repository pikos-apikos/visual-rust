struct Guard {
    label: &'static str,
}

impl Drop for Guard {
    fn drop(&mut self) {
        println!("drop:{}", self.label);
    }
}

fn fail_step() -> Result<(), String> {
    return Err(String::from("boom"));
}

fn main() -> Result<(), String> {
    let outer = Guard { label: "outer" };
    let mut log: Vec<i32> = Vec::new();
    {
        let out = &mut log;
        let inner = Guard { label: "inner" };
        out.push(1);
        let _ = inner.label;
        fail_step()?;
    }
    let _ = outer.label;
    return Ok(());
}
