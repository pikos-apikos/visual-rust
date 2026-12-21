Implement a stack-based opcode interpreter driven by a pending queue and `while let` / `While Let` loop:

1. Define `(derive Debug/Clone/Copy/PartialEq/Eq) pub enum Op`:
   - `Push(i32)`
   - `Pop`
   - `Add`
   - `Mul`
   - `Invalid(i32)`
2. Define `(derive Debug/Clone/Copy/PartialEq/Eq) pub enum MachineError`:
   - `StackUnderflow`
   - `Overflow`
3. Define `(derive Debug/Clone/PartialEq/Eq) pub struct Outcome`:
   - `pub stack: Vec<i32>`
   - `pub invalid_codes: Vec<i32>`
   - `pub executed: usize`
4. Implement `pub fn run_ops(ops: &[Op]) -> Result<Outcome, MachineError>`:
   - Execute `ops` in order (e.g., load reversed into a pending `Vec<Op>` and process with `while let Some(op) = pending.pop()`).
   - `Push(v)`: push `v` onto `stack`, increment `executed`.
   - `Pop`: pop top of `stack` (or return `Err(MachineError::StackUnderflow)`), increment `executed`.
   - `Add`: pop `rhs`, then pop `lhs` (returning `StackUnderflow` if fewer than 2 items), push `lhs.checked_add(rhs)` (returning `Overflow` on overflow), increment `executed`.
   - `Mul`: pop `rhs`, then pop `lhs` (returning `StackUnderflow` if fewer than 2 items), push `lhs.checked_mul(rhs)` (returning `Overflow` on overflow), increment `executed`.
   - `Invalid(code)`: record `code` in `invalid_codes` WITHOUT incrementing `executed` and continue processing remaining ops.
   - Return `Ok(Outcome { stack, invalid_codes, executed })`.
