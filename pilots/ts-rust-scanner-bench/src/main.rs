#![forbid(unsafe_code)]

use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = Vec::new();
    for raw in std::env::args_os().skip(1) {
        match raw.into_string() {
            Ok(s) => args.push(s),
            Err(bad) => {
                eprintln!("error: non-UTF-8 CLI argument `{}`", bad.to_string_lossy());
                return ExitCode::from(2);
            }
        }
    }
    let code = ts_rust_scanner_bench::run_cli(&args);
    ExitCode::from(u8::try_from(code).unwrap_or(1))
}
