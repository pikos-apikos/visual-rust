/// Public scanner driver entrypoints (native Rust reference baseline).
use super::comment_ranges::extract_comments;
use super::scanner_p1::scan_tokens;
use super::scanner_p2::{rescan_jsx_text, rescan_slash_token, rescan_template_continuation};
use super::token_kinds::{CommentRange, LanguageVariant, ScanFault, ScanResult, TokenRecord};

pub fn scan_source(source: &str, variant: LanguageVariant) -> ScanResult {
    let chars: Vec<char> = source.chars().collect();
    scan_tokens(&chars, variant, true)
}

pub fn scan_source_fast(chars: &[char], variant: LanguageVariant) -> ScanResult {
    scan_tokens(chars, variant, false)
}

pub fn extract_comment_ranges(source: &str) -> (Vec<CommentRange>, Vec<ScanFault>) {
    let chars: Vec<char> = source.chars().collect();
    extract_comments(&chars)
}

pub fn rescan_slash(source: &str, start: usize) -> (TokenRecord, Option<ScanFault>) {
    let chars: Vec<char> = source.chars().collect();
    rescan_slash_token(&chars, start)
}

pub fn rescan_template(source: &str, start: usize) -> (TokenRecord, Option<ScanFault>) {
    let chars: Vec<char> = source.chars().collect();
    rescan_template_continuation(&chars, start)
}

pub fn rescan_jsx(source: &str, start: usize, variant: LanguageVariant) -> Option<TokenRecord> {
    let chars: Vec<char> = source.chars().collect();
    rescan_jsx_text(&chars, start, variant)
}
