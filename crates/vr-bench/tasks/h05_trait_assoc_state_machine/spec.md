Implement a trait-based state machine reducer with associated types:

1. Define `(derive Debug/Clone/Copy/PartialEq/Eq) pub enum Signal { Tick, Reset, Fault }`.
2. Define `(derive Debug/Clone/Copy/PartialEq/Eq) pub enum Light { Red, Green, Yellow }`.
3. Define `(derive Debug/Clone/Copy/PartialEq/Eq) pub struct LightMachine {}`.
4. Define `pub trait Reducer`:
   - `type State;`
   - `type Input;`
   - `fn step(&self, state: Self::State, input: &Self::Input) -> Result<Self::State, String>;`
5. Implement `Reducer` for `LightMachine` with `State = Light` and `Input = Signal`:
   - `Signal::Tick`: `Red -> Green`, `Green -> Yellow`, `Yellow -> Red`.
   - `Signal::Reset`: any state -> `Red`.
   - `Signal::Fault`: return `Err(String::from("fault"))`.
6. Implement `pub fn run_steps<R>(reducer: &R, initial: R::State, inputs: &[R::Input]) -> Result<R::State, String> where R: Reducer`:
   - Fold `inputs` sequentially through `reducer.step(state, input)?` and return the final state.
