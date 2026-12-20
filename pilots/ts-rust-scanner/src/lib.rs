#![forbid(unsafe_code)]

//! Authoritative Visual Rust (`.vr`) TypeScript scanner modules compiled directly
//! via `build.rs` into `$OUT_DIR/generated/*.rs`.

pub mod generated {
    pub mod char_codes {
        include!(concat!(env!("OUT_DIR"), "/generated/char_codes.rs"));
    }
    pub mod comment_ranges {
        include!(concat!(env!("OUT_DIR"), "/generated/comment_ranges.rs"));
    }
    pub mod regexp {
        include!(concat!(env!("OUT_DIR"), "/generated/regexp.rs"));
    }
    pub mod scanner_ls {
        include!(concat!(env!("OUT_DIR"), "/generated/scanner_ls.rs"));
    }
    pub mod scanner_p1 {
        include!(concat!(env!("OUT_DIR"), "/generated/scanner_p1.rs"));
    }
    pub mod scanner_p2 {
        include!(concat!(env!("OUT_DIR"), "/generated/scanner_p2.rs"));
    }
    pub mod scanner_util {
        include!(concat!(env!("OUT_DIR"), "/generated/scanner_util.rs"));
    }
    pub mod token_kinds {
        include!(concat!(env!("OUT_DIR"), "/generated/token_kinds.rs"));
    }
    pub mod unicode_properties {
        include!(concat!(env!("OUT_DIR"), "/generated/unicode_properties.rs"));
    }
}

#[cfg(feature = "reference-baseline")]
#[path = "../reference"]
pub mod reference {
    pub mod char_codes;
    pub mod comment_ranges;
    pub mod regexp;
    pub mod scanner_ls;
    pub mod scanner_p1;
    pub mod scanner_p2;
    pub mod scanner_util;
    pub mod token_kinds;
    pub mod unicode_properties;
}
