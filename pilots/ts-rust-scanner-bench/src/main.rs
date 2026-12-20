#![forbid(unsafe_code)]

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = ts_rust_scanner_bench::run_cli(&args);
    ExitCode::from(u8::try_from(code).unwrap_or(1))
}
