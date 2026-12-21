#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cell {
    Empty,
    Trap,
    Target,
    Wall,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grid {
    pub rows: usize,
    pub cols: usize,
    pub cells: Vec<Cell>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GridError {
    BadDimensions,
    TooManyTraps,
    MultipleTargets,
}

pub fn find_first_target(
    grid: &Grid,
    trap_limit: usize,
) -> Result<Option<(usize, usize)>, GridError> {
    match grid.rows.checked_mul(grid.cols) {
        Some(expected) => {
            if expected != grid.cells.len() {
                return Err(GridError::BadDimensions);
            }
        }
        None => return Err(GridError::BadDimensions),
    }

    let mut traps: usize = 0;
    for r in 0..grid.rows {
        let mut c: usize = 0;
        let mut row_open = true;
        while c < grid.cols && row_open {
            let cell = grid.cells[r * grid.cols + c];
            match cell {
                Cell::Wall => {
                    row_open = false;
                }
                Cell::Trap => {
                    traps += 1;
                    if traps > trap_limit {
                        return Err(GridError::TooManyTraps);
                    }
                }
                Cell::Target => {
                    return Ok(Some((r, c)));
                }
                Cell::Empty => {}
            }
            c += 1;
        }
    }
    return Ok(None);
}

pub fn find_unique_target(
    grid: &Grid,
    trap_limit: usize,
) -> Result<Option<(usize, usize)>, GridError> {
    match grid.rows.checked_mul(grid.cols) {
        Some(expected) => {
            if expected != grid.cells.len() {
                return Err(GridError::BadDimensions);
            }
        }
        None => return Err(GridError::BadDimensions),
    }

    let mut traps: usize = 0;
    let mut found: Option<(usize, usize)> = None;
    for r in 0..grid.rows {
        let mut c: usize = 0;
        let mut row_open = true;
        while c < grid.cols && row_open {
            let cell = grid.cells[r * grid.cols + c];
            match cell {
                Cell::Wall => {
                    row_open = false;
                }
                Cell::Trap => {
                    traps += 1;
                    if traps > trap_limit {
                        return Err(GridError::TooManyTraps);
                    }
                }
                Cell::Target => {
                    if found.is_some() {
                        return Err(GridError::MultipleTargets);
                    }
                    found = Some((r, c));
                }
                Cell::Empty => {}
            }
            c += 1;
        }
    }
    return Ok(found);
}
