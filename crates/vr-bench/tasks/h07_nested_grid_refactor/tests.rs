extern crate solution;

use solution::{find_first_target, Cell, Grid, GridError};

fn main() {
    let g = Grid {
        rows: 2,
        cols: 3,
        cells: vec![
            Cell::Trap, Cell::Wall, Cell::Target,
            Cell::Empty, Cell::Target, Cell::Trap,
        ],
    };
    // Row 0 stops at Wall so (0, 2) is unreachable; finds (1, 1) with 1 trap.
    assert_eq!(find_first_target(&g, 1), Ok(Some((1, 1))));
    // With trap_limit 0, the trap at (0, 0) fails immediately.
    assert_eq!(find_first_target(&g, 0), Err(GridError::TooManyTraps));

    let bad = Grid {
        rows: 2,
        cols: 2,
        cells: vec![Cell::Empty],
    };
    assert_eq!(find_first_target(&bad, 5), Err(GridError::BadDimensions));

    let none_grid = Grid {
        rows: 1,
        cols: 2,
        cells: vec![Cell::Wall, Cell::Target],
    };
    assert_eq!(find_first_target(&none_grid, 0), Ok(None));
}
