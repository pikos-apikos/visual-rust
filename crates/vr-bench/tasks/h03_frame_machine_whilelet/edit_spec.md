Add two new opcodes to `Op` while preserving all existing behavior:

- Add `Op::Sub`: pop `rhs`, then pop `lhs` (returning `MachineError::StackUnderflow` if fewer than 2 items), push `lhs.checked_sub(rhs)` (returning `MachineError::Overflow` on overflow), increment `executed`.
- Add `Op::Dup`: duplicate the top value of `stack` (returning `MachineError::StackUnderflow` if `stack` is empty), increment `executed`.
