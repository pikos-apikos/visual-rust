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

pub trait Reducer {
    type State;
    type Input;
    fn step(&self, state: Self::State, input: &Self::Input) -> Result<Self::State, String>;
}

impl Reducer for LightMachine {
    type State = Light;
    type Input = Signal;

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
