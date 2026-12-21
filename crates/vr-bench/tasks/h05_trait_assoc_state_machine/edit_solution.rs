#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signal {
    Tick,
    Reset,
    Fault,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Light {
    Red,
    Green,
    Yellow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LightMachine {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CounterMachine {}

pub trait Reducer {
    type State;
    type Input;
    type Output;
    fn step(&self, state: Self::State, input: &Self::Input) -> Result<Self::State, String>;
    fn finish(&self, state: &Self::State) -> Result<Self::Output, String>;
}

impl Reducer for LightMachine {
    type State = Light;
    type Input = Signal;
    type Output = String;

    fn step(&self, state: Self::State, input: &Self::Input) -> Result<Self::State, String> {
        match *input {
            Signal::Tick => match state {
                Light::Red => return Ok(Light::Green),
                Light::Green => return Ok(Light::Yellow),
                Light::Yellow => return Ok(Light::Red),
            },
            Signal::Reset => return Ok(Light::Red),
            Signal::Fault => return Err(String::from("fault")),
        }
    }

    fn finish(&self, state: &Self::State) -> Result<Self::Output, String> {
        match *state {
            Light::Red => return Ok(String::from("red")),
            Light::Green => return Ok(String::from("green")),
            Light::Yellow => return Ok(String::from("yellow")),
        }
    }
}

impl Reducer for CounterMachine {
    type State = i64;
    type Input = i64;
    type Output = i64;

    fn step(&self, state: Self::State, input: &Self::Input) -> Result<Self::State, String> {
        let next = state + *input;
        if next < 0 {
            return Err(String::from("negative"));
        }
        return Ok(next);
    }

    fn finish(&self, state: &Self::State) -> Result<Self::Output, String> {
        return Ok(*state);
    }
}

pub fn run_steps<R>(
    reducer: &R,
    initial: R::State,
    inputs: &[R::Input],
) -> Result<R::State, String>
where
    R: Reducer,
{
    let mut current = initial;
    for inp in inputs.iter() {
        current = reducer.step(current, inp)?;
    }
    return Ok(current);
}

pub fn run_and_finish<R>(
    reducer: &R,
    initial: R::State,
    inputs: &[R::Input],
) -> Result<R::Output, String>
where
    R: Reducer,
{
    let final_state = run_steps(reducer, initial, inputs)?;
    return reducer.finish(&final_state);
}
