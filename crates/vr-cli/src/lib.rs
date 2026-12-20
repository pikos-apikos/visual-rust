#![forbid(unsafe_code)]

use std::fs::{self, DirBuilder};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::Command as ProcessCommand;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use vr_lower::{LowerOutput, Lowerer, Unlowerer};
use vr_spans::{
    Diagnostic, DiagnosticLevel, SourceFile, map_rustc_diagnostic_for_file,
    parse_rustc_json_diagnostics,
};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub const EXIT_OK: u8 = 0;
pub const EXIT_DIAGNOSTIC: u8 = 1;
pub const EXIT_USAGE: u8 = 2;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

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
    check <file.vr>      Parse, lower, and type/borrow-check via rustc with .vr span mapping
    emit-rs <file.vr>    Parse and lower a Visual Rust file to Rust on stdout
    build <file.vr>      Compile a Visual Rust crate artifact (pending)
    from-rs <file.rs>    Unlower a supported Rust file to Visual Rust (M0 guard / full AST pending)
    fmt <file.vr>        Format a Visual Rust source file canonically (pending)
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
        Command::EmitRs { path } => run_emit_rs(&path, stdout, stderr),
        Command::FromRs { path } => run_from_rs(&path, stdout, stderr),
        Command::Build { path } => run_pending("build", &path, stderr),
        Command::Fmt { path } => run_pending("fmt", &path, stderr),
    }
}

fn run_pending<WErr: Write>(subcommand: &str, path: &Path, stderr: &mut WErr) -> u8 {
    let _ = writeln!(
        stderr,
        "{}: error[VR4001]: `vr {subcommand}` is not yet enabled in this milestone",
        path.display()
    );
    EXIT_DIAGNOSTIC
}

struct TempDirGuard {
    dir: PathBuf,
}

impl TempDirGuard {
    fn create() -> std::io::Result<Self> {
        let pid = std::process::id();
        let base = std::env::temp_dir();
        for _ in 0..64 {
            let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos());
            let dir = base.join(format!("vr_check_{pid}_{seq}_{nanos}"));
            let mut builder = DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            match builder.create(&dir) {
                Ok(()) => return Ok(Self { dir }),
                Err(err) if err.kind() == ErrorKind::AlreadyExists => continue,
                Err(err) => return Err(err),
            }
        }
        Err(std::io::Error::new(
            ErrorKind::AlreadyExists,
            "failed to allocate unique temp directory",
        ))
    }

    fn path(&self) -> &Path {
        &self.dir
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn read_and_lower<WErr: Write>(
    path: &Path,
    stderr: &mut WErr,
) -> Option<(SourceFile, LowerOutput)> {
    let source = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(err) => {
            let _ = writeln!(stderr, "error: failed to read `{}`: {err}", path.display());
            return None;
        }
    };

    let file = SourceFile::new(path.display().to_string(), source);
    let parsed = vr_syntax::parse(&file.source);
    if !parsed.diagnostics.is_empty() {
        for diag in &parsed.diagnostics {
            write_diagnostic(stderr, &file, diag);
        }
        return None;
    }

    match Lowerer::new().lower_module(&file.source, &parsed.module) {
        Ok(lowered) => Some((file, lowered)),
        Err(err) => {
            for diag in &err.diagnostics {
                write_diagnostic(stderr, &file, diag);
            }
            None
        }
    }
}

fn run_emit_rs<WOut: Write, WErr: Write>(path: &Path, stdout: &mut WOut, stderr: &mut WErr) -> u8 {
    let Some((_file, lowered)) = read_and_lower(path, stderr) else {
        return EXIT_DIAGNOSTIC;
    };
    let _ = write!(stdout, "{}", lowered.rs_source);
    EXIT_OK
}

fn run_check<WOut: Write, WErr: Write>(path: &Path, stdout: &mut WOut, stderr: &mut WErr) -> u8 {
    let Some((file, lowered)) = read_and_lower(path, stderr) else {
        return EXIT_DIAGNOSTIC;
    };

    let temp_dir = match TempDirGuard::create() {
        Ok(d) => d,
        Err(err) => {
            let _ = writeln!(stderr, "error: failed to create temp directory: {err}");
            return EXIT_DIAGNOSTIC;
        }
    };

    let rs_path = temp_dir.path().join("module.rs");
    let rmeta_path = temp_dir.path().join("libvr_check.rmeta");
    if let Err(err) = fs::write(&rs_path, &lowered.rs_source) {
        let _ = writeln!(stderr, "error: failed to write lowered Rust: {err}");
        return EXIT_DIAGNOSTIC;
    }

    let output = match ProcessCommand::new("rustc")
        .arg("--crate-type")
        .arg("lib")
        .arg("--edition")
        .arg("2021")
        .arg("--error-format=json")
        .arg("--emit=metadata")
        .arg("-o")
        .arg(&rmeta_path)
        .arg(&rs_path)
        .output()
    {
        Ok(out) => out,
        Err(err) => {
            let _ = writeln!(stderr, "error: failed to invoke rustc: {err}");
            return EXIT_DIAGNOSTIC;
        }
    };

    let raw_stderr = String::from_utf8_lossy(&output.stderr);
    let rs_path_str = rs_path.display().to_string();
    let rustc_diags = parse_rustc_json_diagnostics(&raw_stderr);
    for rdiag in &rustc_diags {
        let mut mapped = map_rustc_diagnostic_for_file(
            rdiag,
            &lowered.span_map,
            &file.source,
            &lowered.rs_source,
            Some(&rs_path_str),
        );
        sanitize_temp_path(&mut mapped, &rs_path_str, &file.path);
        write_diagnostic(stderr, &file, &mapped);
    }

    if output.status.success() {
        let _ = writeln!(stdout, "ok: checked {}", file.path);
        EXIT_OK
    } else {
        if rustc_diags.is_empty() {
            let _ = writeln!(
                stderr,
                "{}: error: rustc exited with status {}",
                file.path, output.status
            );
        }
        EXIT_DIAGNOSTIC
    }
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

fn sanitize_temp_path(diag: &mut Diagnostic, temp_path: &str, vr_path: &str) {
    if temp_path.is_empty() {
        return;
    }
    if diag.message.contains(temp_path) {
        diag.message = diag.message.replace(temp_path, vr_path);
    }
    for sp in &mut diag.spans {
        if let Some(label) = &mut sp.label
            && label.contains(temp_path)
        {
            *label = label.replace(temp_path, vr_path);
        }
    }
    for note in &mut diag.notes {
        if note.contains(temp_path) {
            *note = note.replace(temp_path, vr_path);
        }
    }
}

fn write_diagnostic<W: Write>(out: &mut W, file: &SourceFile, diag: &Diagnostic) {
    let level_str = match diag.level {
        DiagnosticLevel::Error => "error",
        DiagnosticLevel::Warning => "warning",
        DiagnosticLevel::Note => "note",
        DiagnosticLevel::Help => "help",
    };
    let code_suffix = diag
        .code
        .as_deref()
        .map_or(String::new(), |c| format!("[{c}]"));

    let primary = diag
        .spans
        .iter()
        .find(|s| s.is_primary)
        .or_else(|| diag.spans.first());

    if let Some(p) = primary {
        let lc = file.line_col(p.span.start);
        let _ = writeln!(
            out,
            "{}:{}:{}: {level_str}{code_suffix}: {}",
            file.path, lc.line, lc.col, diag.message
        );
        if let Some(label) = &p.label {
            let _ = writeln!(out, "  label: {label}");
        }
    } else {
        let _ = writeln!(
            out,
            "{}: {level_str}{code_suffix}: {}",
            file.path, diag.message
        );
    }

    for secondary in diag.spans.iter().filter(|s| !s.is_primary) {
        let lc = file.line_col(secondary.span.start);
        if let Some(label) = &secondary.label {
            let _ = writeln!(
                out,
                "  note ({}:{}:{}): {label}",
                file.path, lc.line, lc.col
            );
        }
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
            let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir()
                .join(format!("vr_cli_test_{}_{seq}_{name}", std::process::id()));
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
    fn emit_rs_and_check_succeed_on_valid_vr_via_real_rustc() -> io::Result<()> {
        let src = "\
Public Function add(a: i32, b: i32) Returns i32
    Return a + b
End Function
";
        let valid = TempFileGuard::create("valid.vr", src)?;
        let mut out = Vec::new();
        let mut err = Vec::new();

        assert_eq!(
            run(["emit-rs", &valid.path_str()], &mut out, &mut err),
            EXIT_OK
        );
        let emitted = String::from_utf8_lossy(&out);
        assert!(emitted.contains("pub fn add(a: i32, b: i32) -> i32"));
        assert!(err.is_empty());

        out.clear();
        assert_eq!(
            run(["check", &valid.path_str()], &mut out, &mut err),
            EXIT_OK
        );
        assert!(String::from_utf8_lossy(&out).contains("ok: checked"));
        assert!(err.is_empty());
        Ok(())
    }

    #[test]
    fn check_rejects_semicolon_and_maps_using_borrow_and_try_errors_to_vr_lines() -> io::Result<()>
    {
        // 1. Forbidden semicolon -> VR0006
        let semi = TempFileGuard::create("semi.vr", "Sub f()\n    Dim x = 1;\nEnd Sub\n")?;
        let mut out = Vec::new();
        let mut err = Vec::new();
        assert_eq!(
            run(["check", &semi.path_str()], &mut out, &mut err),
            EXIT_DIAGNOSTIC
        );
        assert!(String::from_utf8_lossy(&err).contains("VR0006"));
        assert!(String::from_utf8_lossy(&err).contains(":2:"));

        // 2. Borrow error inside Using Borrow Mutable on immutable binding -> E0596 mapped to exact target `v` (line 3, col 30)
        // Line 3: "    Using Borrow Mutable m = v" -> 'v' is at 1-based col 30
        let borrow_err = TempFileGuard::create(
            "borrow_err.vr",
            "Public Sub bad()\n    Dim v: Vec Of i32 = Vec::new()\n    Using Borrow Mutable m = v\n        m.push(1)\n    End Using\nEnd Sub\n",
        )?;
        out.clear();
        err.clear();
        assert_eq!(
            run(["check", &borrow_err.path_str()], &mut out, &mut err),
            EXIT_DIAGNOSTIC
        );
        let err_str = String::from_utf8_lossy(&err);
        assert!(err_str.contains("E0596"), "expected E0596, got: {err_str}");
        assert!(
            err_str.contains(":3:30:"),
            "expected exact target col 3:30, got: {err_str}"
        );
        assert!(
            !err_str.contains("module.rs"),
            "must not leak temp path: {err_str}"
        );

        // 3. Wrong `?` in non-Result Function -> E0277 mapped to exact `?` (line 2, col 14)
        // Line 2: "    Dim v = x?" -> '?' is at 1-based col 14
        let try_err = TempFileGuard::create(
            "try_err.vr",
            "Public Function bad_try(x: Result Of i32, i32) Returns i32\n    Dim v = x?\n    Return v\nEnd Function\n",
        )?;
        out.clear();
        err.clear();
        assert_eq!(
            run(["check", &try_err.path_str()], &mut out, &mut err),
            EXIT_DIAGNOSTIC
        );
        let try_str = String::from_utf8_lossy(&err);
        assert!(try_str.contains("E0277"), "expected E0277, got: {try_str}");
        assert!(
            try_str.contains(":2:14:"),
            "expected exact `?` col 2:14, got: {try_str}"
        );
        assert!(
            !try_str.contains("module.rs"),
            "must not leak temp path: {try_str}"
        );

        // 4. `.await` on non-Future `i32` -> E0277 mapped to exact `.await` / `await` col (NOT `x` at col 13)
        // Line 2: "    Dim y = x.await" -> 'x' is col 13, '.' is col 14, 'await' is col 15
        let await_err = TempFileGuard::create(
            "await_err.vr",
            "Async Function bad(x: i32) Returns i32\n    Dim y = x.await\n    Return y\nEnd Function\n",
        )?;
        out.clear();
        err.clear();
        assert_eq!(
            run(["check", &await_err.path_str()], &mut out, &mut err),
            EXIT_DIAGNOSTIC
        );
        let await_str = String::from_utf8_lossy(&err);
        assert!(
            await_str.contains("E0277"),
            "expected E0277, got: {await_str}"
        );
        assert!(
            await_str.contains(":2:14:") || await_str.contains(":2:15:"),
            "expected exact `.await`/`await` col 2:14 or 2:15 (not `x` at 2:13), got: {await_str}"
        );
        assert!(
            !await_str.contains("module.rs"),
            "must not leak temp path: {await_str}"
        );
        Ok(())
    }

    #[test]
    fn pending_commands_and_from_rs_return_diagnostic_exit_code() -> io::Result<()> {
        for sub in ["build", "fmt"] {
            let mut out = Vec::new();
            let mut err = Vec::new();
            assert_eq!(run([sub, "sample.vr"], &mut out, &mut err), EXIT_DIAGNOSTIC);
            assert!(out.is_empty());
            assert!(String::from_utf8_lossy(&err).contains("VR4001"));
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
