Implement a 2D grid scanner with row-wise wall stopping and trap limits:

1. Define `(derive Debug/Clone/Copy/PartialEq/Eq) pub enum Cell { Empty, Trap, Target, Wall }`.
2. Define `(derive Debug/Clone/PartialEq/Eq) pub struct Grid`:
   - `pub rows: usize`
   - `pub cols: usize`
   - `pub cells: Vec<Cell>`
3. Define `(derive Debug/Clone/Copy/PartialEq/Eq) pub enum GridError { BadDimensions, TooManyTraps }`.
4. Implement `pub fn find_first_target(grid: &Grid, trap_limit: usize) -> Result<Option<(usize, usize)>, GridError>`:
   - Check `grid.rows.checked_mul(grid.cols) == Some(grid.cells.len())`; if not, return `Err(GridError::BadDimensions)`.
   - Scan rows `r` from `0..grid.rows` and columns `c` from `0..grid.cols` (index `r * grid.cols + c`):
     - `Cell::Wall`: stop scanning the remainder of the current row and advance to the next row.
     - `Cell::Trap`: increment a cumulative `traps` counter across rows; if `traps > trap_limit`, immediately return `Err(GridError::TooManyTraps)`.
     - `Cell::Target`: immediately return `Ok(Some((r, c)))`.
     - `Cell::Empty`: continue to the next column.
   - If no reachable target is found, return `Ok(None)`.
