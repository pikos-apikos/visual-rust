#[derive(Debug, PartialEq, Eq)]
pub enum Grade {
    Pass,
    Fail,
}

pub fn classify(score: u32) -> Grade {
    if score >= 60 {
        return Grade::Pass;
    } else {
        return Grade::Fail;
    }
}

pub fn is_passing(g: Grade) -> bool {
    match g {
        Grade::Pass => {
            return true;
        }
        Grade::Fail => {
            return false;
        }
    }
}
