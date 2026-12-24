#![forbid(unsafe_code)]

use std::env;
use std::io;
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = Vec::new();
    for raw in env::args_os().skip(1) {
        match raw.into_string() {
            Ok(s) => args.push(s),
            Err(bad) => {
                eprintln!("error: non-UTF-8 CLI argument `{}`", bad.to_string_lossy());
                return ExitCode::from(2);
            }
        }
    }
    let mut stdout = io::stdout().lock();
    let mut stderr = io::stderr().lock();
    let code = vr_bench::run(args, &mut stdout, &mut stderr);
    ExitCode::from(code)
}
