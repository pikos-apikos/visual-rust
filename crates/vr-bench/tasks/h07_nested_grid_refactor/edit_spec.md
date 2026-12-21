Add unique-target search while preserving `find_first_target`:

1. Add `GridError::MultipleTargets`.
2. Implement `pub fn find_unique_target(grid: &Grid, trap_limit: usize) -> Result<Option<(usize, usize)>, GridError>`:
   - Validate dimensions (`BadDimensions`) and scan every row with the same `Wall` row-stopping and `Trap` cumulative limit (`TooManyTraps`) rules as `find_first_target`.
   - Instead of returning on the first `Cell::Target`, record the first reachable `(r, c)` and continue scanning all remaining reachable cells.
   - If a second reachable `Cell::Target` is encountered, immediately return `Err(GridError::MultipleTargets)`.
   - Note: targets behind a `Cell::Wall` in the same row are NOT reachable and are ignored; traps encountered after the first target still count toward `trap_limit`.
   - Return `Ok(found)` at the end.
