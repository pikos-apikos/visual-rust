extern crate solution;

use solution::{find_first_target, find_unique_target, Cell, Grid, GridError};

fn main() {
    let g1 = Grid {
        rows: 2,
        cols: 3,
        cells: vec![
            Cell::Empty, Cell::Target, Cell::Wall,
            Cell::Wall, Cell::Target, Cell::Empty,
        ],
    };
    // Second target is behind a wall on row 1, so only (0, 1) is reachable.
    assert_eq!(find_first_target(&g1, 0), Ok(Some((0, 1))));
    assert_eq!(find_unique_target(&g1, 0), Ok(Some((0, 1))));

    let g2 = Grid {
        rows: 2,
        cols: 2,
        cells: vec![
            Cell::Target, Cell::Empty,
            Cell::Empty, Cell::Target,
        ],
    };
    assert_eq!(find_unique_target(&g2, 0), Err(GridError::MultipleTargets));

    // Trap after first target still triggers TooManyTraps.
    let g3 = Grid {
        rows: 1,
        cols: 3,
        cells: vec![Cell::Target, Cell::Trap, Cell::Trap],
    };
    assert_eq!(find_unique_target(&g3, 1), Err(GridError::TooManyTraps));
}
