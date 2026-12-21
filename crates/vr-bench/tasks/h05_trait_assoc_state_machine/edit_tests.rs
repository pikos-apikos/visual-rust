extern crate solution;

use solution::{run_and_finish, run_steps, CounterMachine, Light, LightMachine, Signal};

fn main() {
    let lm = LightMachine {};
    assert_eq!(run_steps(&lm, Light::Red, &[Signal::Tick]), Ok(Light::Green));
    assert_eq!(
        run_and_finish(&lm, Light::Red, &[Signal::Tick, Signal::Tick]),
        Ok(String::from("yellow"))
    );

    let cm = CounterMachine {};
    assert_eq!(run_and_finish(&cm, 5, &[3, -2, 4]), Ok(10));
    assert_eq!(
        run_and_finish(&cm, 2, &[-5, 10]),
        Err(String::from("negative"))
    );
}
