extern crate solution;

use solution::{run_steps, Light, LightMachine, Signal};

fn main() {
    let m = LightMachine {};
    assert_eq!(
        run_steps(&m, Light::Red, &[Signal::Tick, Signal::Tick]),
        Ok(Light::Yellow)
    );
    assert_eq!(
        run_steps(&m, Light::Yellow, &[Signal::Tick, Signal::Reset]),
        Ok(Light::Red)
    );
    assert_eq!(
        run_steps(&m, Light::Green, &[Signal::Fault, Signal::Reset]),
        Err(String::from("fault"))
    );
}
