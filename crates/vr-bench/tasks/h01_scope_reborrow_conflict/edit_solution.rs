#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatchError {
    LengthMismatch,
    Overflow,
}

pub fn apply_deltas(values: &mut Vec<i32>, deltas: &[i32]) -> Result<(usize, i64), PatchError> {
    if values.len() != deltas.len() {
        return Err(PatchError::LengthMismatch);
    }
    let mut planned: Vec<i32> = Vec::with_capacity(values.len());
    for i in 0..values.len() {
        match values[i].checked_add(deltas[i]) {
            Some(v) => planned.push(v),
            None => return Err(PatchError::Overflow),
        }
    }
    {
        let target = &mut *values;
        for i in 0..planned.len() {
            target[i] = planned[i];
        }
    }
    let mut pos: usize = 0;
    let mut total: i64 = 0;
    {
        let view = &*values;
        for x in view.iter() {
            if *x > 0 {
                pos += 1;
            }
            total += *x as i64;
        }
    }
    return Ok((pos, total));
}

pub fn apply_deltas_clamped(
    values: &mut Vec<i32>,
    deltas: &[i32],
    floor: i32,
) -> Result<(usize, i64, usize), PatchError> {
    if values.len() != deltas.len() {
        return Err(PatchError::LengthMismatch);
    }
    let mut planned: Vec<i32> = Vec::with_capacity(values.len());
    let mut clamped: usize = 0;
    for i in 0..values.len() {
        match values[i].checked_add(deltas[i]) {
            Some(v) => {
                if v < floor {
                    planned.push(floor);
                    clamped += 1;
                } else {
                    planned.push(v);
                }
            }
            None => return Err(PatchError::Overflow),
        }
    }
    {
        let target = &mut *values;
        for i in 0..planned.len() {
            target[i] = planned[i];
        }
    }
    let mut pos: usize = 0;
    let mut total: i64 = 0;
    {
        let view = &*values;
        for x in view.iter() {
            if *x > 0 {
                pos += 1;
            }
            total += *x as i64;
        }
    }
    return Ok((pos, total, clamped));
}
