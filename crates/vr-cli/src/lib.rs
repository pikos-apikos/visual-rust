#![forbid(unsafe_code)]

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use vr_lower::Unlowerer;
use vr_spans::{Diagnostic, SourceFile};
use vr_syntax::Lexer;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub const EXIT_OK: u8 = 0;
pub const EXIT_DIAGNOSTIC: u8 = 1;
pub const EXIT_USAGE: u8 = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Check { path: PathBuf },
    Build { path: PathBuf },
    EmitRs { path: PathBuf },
    FromRs { path: PathBuf },
    Fmt { path: PathBuf },
    Version,
    Help,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    MissingSubcommand,
    UnknownSubcommand(String),
    MissingPath(&'static str),
    UnexpectedArgument(String),
}

impl ParseError {
    #[must_use]
    pub fn message(&self) -> String {
        match self {
            Self::MissingSubcommand => {
                String::from("missing subcommand; run `vr --help` for usage")
            }
            Self::UnknownSubcommand(cmd) => {
                format!("unknown subcommand `{cmd}`; run `vr --help` for usage")
            }
            Self::MissingPath(cmd) => {
                format!("`vr {cmd}` requires a source file path")
            }
            Self::UnexpectedArgument(arg) => {
                format!("unexpected argument `{arg}`; run `vr --help` for usage")
            }
        }
    }
}

/// Parses CLI arguments (excluding argv[0]).
///
/// # Errors
/// Returns `ParseError` on missing/unknown subcommands or invalid argument counts.
pub fn parse_args<I, S>(args: I) -> Result<Command, ParseError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut iter = args.into_iter();
    let Some(first) = iter.next() else {
        return Err(ParseError::MissingSubcommand);
    };
    let sub = first.as_ref();

    match sub {
        "-h" | "--help" | "help" => Ok(Command::Help),
        "-V" | "--version" | "version" => {
            if let Some(extra) = iter.next() {
                return Err(ParseError::UnexpectedArgument(extra.as_ref().to_owned()));
            }
            Ok(Command::Version)
        }
        "check" => parse_path_cmd("check", iter).map(|path| Command::Check { path }),
        "build" => parse_path_cmd("build", iter).map(|path| Command::Build { path }),
        "emit-rs" => parse_path_cmd("emit-rs", iter).map(|path| Command::EmitRs { path }),
        "from-rs" => parse_path_cmd("from-rs", iter).map(|path| Command::FromRs { path }),
        "fmt" => parse_path_cmd("fmt", iter).map(|path| Command::Fmt { path }),
        other => Err(ParseError::UnknownSubcommand(other.to_owned())),
    }
}

fn parse_path_cmd<I, S>(name: &'static str, mut iter: I) -> Result<PathBuf, ParseError>
where
    I: Iterator<Item = S>,
    S: AsRef<str>,
{
    let Some(path) = iter.next() else {
        return Err(ParseError::MissingPath(name));
    };
    if let Some(extra) = iter.next() {
        return Err(ParseError::UnexpectedArgument(extra.as_ref().to_owned()));
    }
    Ok(PathBuf::from(path.as_ref()))
}

#[must_use]
pub fn usage_text() -> &'static str {
    "\
Visual Rust (.vr) toolchain

USAGE:
    vr <COMMAND> [ARGS]

COMMANDS:
    check <file.vr>      Lex and check a Visual Rust source file (M0 lexical check)
    build <file.vr>      Lower and compile a Visual Rust source file via rustc (M1 pending)
    emit-rs <file.vr>    Lower a Visual Rust file and emit generated Rust (M1 pending)
    from-rs <file.rs>    Unlower a supported Rust file to Visual Rust (M0 guard / M1 AST)
    fmt <file.vr>        Format a Visual Rust source file canonically (M1 pending)
    version              Print toolchain version
    help                 Print this help message

OPTIONS:
    -h, --help           Print help
    -V, --version        Print version
"
}

/// Runs the CLI with injected writers and returns a structured exit code.
pub fn run<I, S, WOut, WErr>(args: I, stdout: &mut WOut, stderr: &mut WErr) -> u8
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
    WOut: Write,
    WErr: Write,
{
    let cmd = match parse_args(args) {
        Ok(c) => c,
        Err(err) => {
            let _ = writeln!(stderr, "error: {}", err.message());
            return EXIT_USAGE;
        }
    };

    match cmd {
        Command::Help => {
            let _ = write!(stdout, "{}", usage_text());
            EXIT_OK
        }
        Command::Version => {
            let _ = writeln!(stdout, "vr {VERSION}");
            EXIT_OK
        }
        Command::Check { path } => run_check(&path, stdout, stderr),
        Command::FromRs { path } => run_from_rs(&path, stdout, stderr),
        Command::Build { path } => run_m1_pending("build", &path, stderr),
        Command::EmitRs { path } => run_m1_pending("emit-rs", &path, stderr),
        Command::Fmt { path } => run_m1_pending("fmt", &path, stderr),
    }
}

fn run_m1_pending<WErr: Write>(subcommand: &str, path: &Path, stderr: &mut WErr) -> u8 {
    let _ = writeln!(
        stderr,
        "{}: error[VR4001]: `vr {subcommand}` requires the full .vr parser/pipeline scheduled for Milestone 1",
        path.display()
    );
    EXIT_DIAGNOSTIC
}

fn run_check<WOut: Write, WErr: Write>(path: &Path, stdout: &mut WOut, stderr: &mut WErr) -> u8 {
    let source = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(err) => {
            let _ = writeln!(stderr, "error: failed to read `{}`: {err}", path.display());
            return EXIT_DIAGNOSTIC;
        }
    };

    let display_path = path.display().to_string();
    let file = SourceFile::new(display_path, source);
    let lexed = Lexer::new(&file.source).tokenize();

    if !lexed.diagnostics.is_empty() {
        for diag in &lexed.diagnostics {
            write_diagnostic(stderr, &file, diag);
        }
        return EXIT_DIAGNOSTIC;
    }

    let _ = writeln!(
        stdout,
        "ok: lexed {} tokens from {}",
        lexed.tokens.len(),
        file.path
    );
    EXIT_OK
}

fn run_from_rs<WOut: Write, WErr: Write>(path: &Path, stdout: &mut WOut, stderr: &mut WErr) -> u8 {
    let source = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(err) => {
            let _ = writeln!(stderr, "error: failed to read `{}`: {err}", path.display());
            return EXIT_DIAGNOSTIC;
        }
    };

    let file = SourceFile::new(path.display().to_string(), source);
    match Unlowerer::new().unlower(&file.source) {
        Ok(vr_source) => {
            let _ = write!(stdout, "{vr_source}");
            EXIT_OK
        }
        Err(err) => {
            for diag in &err.diagnostics {
                write_diagnostic(stderr, &file, diag);
            }
            EXIT_DIAGNOSTIC
        }
    }
}

fn write_diagnostic<W: Write>(out: &mut W, file: &SourceFile, diag: &Diagnostic) {
    let code_suffix = diag
        .code
        .as_deref()
        .map_or(String::new(), |c| format!("[{c}]"));
    if let Some(primary) = diag.spans.first() {
        let lc = file.line_col(primary.span.start);
        let _ = writeln!(
            out,
            "{}:{}:{}: error{code_suffix}: {}",
            file.path, lc.line, lc.col, diag.message
        );
    } else {
        let _ = writeln!(out, "{}: error{code_suffix}: {}", file.path, diag.message);
    }
    for note in &diag.notes {
        let _ = writeln!(out, "  note: {note}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io;

    struct TempFileGuard {
        path: PathBuf,
    }

    impl TempFileGuard {
        fn create(name: &str, contents: &str) -> io::Result<Self> {
            let path =
                std::env::temp_dir().join(format!("vr_cli_test_{}_{name}", std::process::id()));
            fs::write(&path, contents)?;
            Ok(Self { path })
        }

        fn path_str(&self) -> String {
            self.path.display().to_string()
        }
    }

    impl Drop for TempFileGuard {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.path);
        }
    }

    #[test]
    fn parses_all_supported_subcommands() {
        assert_eq!(parse_args(["--help"]), Ok(Command::Help));
        assert_eq!(parse_args(["-h"]), Ok(Command::Help));
        assert_eq!(parse_args(["version"]), Ok(Command::Version));
        assert_eq!(
            parse_args(["check", "main.vr"]),
            Ok(Command::Check {
                path: PathBuf::from("main.vr")
            })
        );
        assert_eq!(
            parse_args(["build", "main.vr"]),
            Ok(Command::Build {
                path: PathBuf::from("main.vr")
            })
        );
        assert_eq!(
            parse_args(["emit-rs", "main.vr"]),
            Ok(Command::EmitRs {
                path: PathBuf::from("main.vr")
            })
        );
        assert_eq!(
            parse_args(["from-rs", "main.rs"]),
            Ok(Command::FromRs {
                path: PathBuf::from("main.rs")
            })
        );
        assert_eq!(
            parse_args(["fmt", "main.vr"]),
            Ok(Command::Fmt {
                path: PathBuf::from("main.vr")
            })
        );
    }

    #[test]
    fn rejects_invalid_cli_arguments_with_usage_exit_code() {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = run(["unknown"], &mut out, &mut err);
        assert_eq!(code, EXIT_USAGE);
        assert!(String::from_utf8_lossy(&err).contains("unknown subcommand"));

        let mut err2 = Vec::new();
        let code2 = run(["check"], &mut out, &mut err2);
        assert_eq!(code2, EXIT_USAGE);
        assert!(String::from_utf8_lossy(&err2).contains("requires a source file path"));
    }

    #[test]
    fn prints_version_and_help_cleanly() {
        let mut out = Vec::new();
        let mut err = Vec::new();
        assert_eq!(run(["version"], &mut out, &mut err), EXIT_OK);
        assert_eq!(String::from_utf8_lossy(&out), format!("vr {VERSION}\n"));
        assert!(err.is_empty());

        out.clear();
        assert_eq!(run(["--help"], &mut out, &mut err), EXIT_OK);
        assert!(String::from_utf8_lossy(&out).contains("emit-rs"));
    }

    #[test]
    fn check_accepts_valid_vr_and_rejects_semicolon() -> io::Result<()> {
        let valid = TempFileGuard::create("valid.vr", "Sub main()\n    Dim x = 1\nEnd Sub\n")?;
        let mut out = Vec::new();
        let mut err = Vec::new();
        assert_eq!(
            run(["check", &valid.path_str()], &mut out, &mut err),
            EXIT_OK
        );
        assert!(String::from_utf8_lossy(&out).contains("ok: lexed"));
        assert!(err.is_empty());

        let invalid = TempFileGuard::create("semi.vr", "Dim x = 1;\n")?;
        out.clear();
        err.clear();
        assert_eq!(
            run(["check", &invalid.path_str()], &mut out, &mut err),
            EXIT_DIAGNOSTIC
        );
        assert!(String::from_utf8_lossy(&err).contains("VR0006"));
        Ok(())
    }

    #[test]
    fn m1_pending_commands_and_from_rs_return_diagnostic_exit_code() -> io::Result<()> {
        for sub in ["build", "emit-rs", "fmt"] {
            let mut out = Vec::new();
            let mut err = Vec::new();
            assert_eq!(run([sub, "sample.vr"], &mut out, &mut err), EXIT_DIAGNOSTIC);
            assert!(out.is_empty());
            assert!(String::from_utf8_lossy(&err).contains("VR4001"));
            assert!(String::from_utf8_lossy(&err).contains("Milestone 1"));
        }

        let rs_file = TempFileGuard::create("bad.rs", "fn main() { unsafe {} }\n")?;
        let mut out = Vec::new();
        let mut err = Vec::new();
        assert_eq!(
            run(["from-rs", &rs_file.path_str()], &mut out, &mut err),
            EXIT_DIAGNOSTIC
        );
        assert!(String::from_utf8_lossy(&err).contains("VR3001"));
        Ok(())
    }
}
