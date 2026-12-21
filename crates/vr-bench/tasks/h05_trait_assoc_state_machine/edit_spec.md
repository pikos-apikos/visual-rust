Extend `Reducer` with an `Output` associated type and `finish` method, add `CounterMachine`, and add `run_and_finish`:

1. Add `type Output;` and `fn finish(&self, state: &Self::State) -> Result<Self::Output, String>;` to `Reducer`.
2. In `impl Reducer for LightMachine`:
   - Set `type Output = String;`
   - `finish`: return `Ok(String::from("red"))`, `Ok(String::from("green"))`, or `Ok(String::from("yellow"))`.
3. Define `(derive Debug/Clone/Copy/PartialEq/Eq) pub struct CounterMachine {}` and implement `Reducer` for `CounterMachine` with `State = i64`, `Input = i64`, `Output = i64`:
   - `step`: return `Err(String::from("negative"))` if `state + *input < 0`, else `Ok(state + *input)`.
   - `finish`: return `Ok(*state)`.
4. Implement `pub fn run_and_finish<R>(reducer: &R, initial: R::State, inputs: &[R::Input]) -> Result<R::Output, String> where R: Reducer`:
   - Call `run_steps(reducer, initial, inputs)?` then `reducer.finish(&final_state)`.
