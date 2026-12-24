#![forbid(unsafe_code)]

use std::ffi::{OsStr, OsString};
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command as ProcessCommand;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_SOURCE_FILE_BYTES: u64 = 16 * 1024 * 1024;

use vr_lower::{Formatter, LowerOutput, Lowerer, Unlowerer};
use vr_spans::{
    Diagnostic, DiagnosticLevel, SourceFile, map_rustc_diagnostic_for_file,
    parse_rustc_json_diagnostics,
};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub const EXIT_OK: u8 = 0;
pub const EXIT_DIAGNOSTIC: u8 = 1;
pub const EXIT_USAGE: u8 = 2;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrateType {
    Lib,
    Bin,
}

impl CrateType {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Lib => "lib",
            Self::Bin => "bin",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Check {
        path: PathBuf,
        json: bool,
    },
    Build {
        path: PathBuf,
        output: Option<PathBuf>,
        crate_type: CrateType,
        json: bool,
    },
    EmitRs {
        path: PathBuf,
        json: bool,
    },
    FromRs {
        path: PathBuf,
        json: bool,
    },
    Fmt {
        path: PathBuf,
        check: bool,
        write: bool,
    },
    Version,
    Help,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    MissingSubcommand,
    UnknownSubcommand(String),
    MissingPath(&'static str),
    MissingFlagValue(&'static str),
    InvalidFlagValue { flag: &'static str, value: String },
    ConflictingFlags(&'static str),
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
            Self::MissingFlagValue(flag) => {
                format!("option `{flag}` requires a value")
            }
            Self::InvalidFlagValue { flag, value } => {
                format!("invalid value `{value}` for option `{flag}`")
            }
            Self::ConflictingFlags(msg) => String::from(*msg),
            Self::UnexpectedArgument(arg) => {
                format!("unexpected argument `{arg}`; run `vr --help` for usage")
            }
        }
    }
}

/// Parses CLI arguments (excluding argv[0]) from `OsString`s without panicking on non-UTF-8 paths.
///
/// # Errors
/// Returns `ParseError` on missing/unknown subcommands, invalid flags, or conflicting options.
pub fn parse_args_os<I, S>(args: I) -> Result<Command, ParseError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let items: Vec<OsString> = args
        .into_iter()
        .map(|s| s.as_ref().to_os_string())
        .collect();
    let Some(first) = items.first() else {
        return Err(ParseError::MissingSubcommand);
    };
    let Some(first_str) = first.to_str() else {
        return Err(ParseError::UnknownSubcommand(
            first.to_string_lossy().into_owned(),
        ));
    };

    match first_str {
        "-h" | "--help" | "help" => Ok(Command::Help),
        "-V" | "--version" | "version" => {
            if let Some(extra) = items.get(1) {
                return Err(ParseError::UnexpectedArgument(
                    extra.to_string_lossy().into_owned(),
                ));
            }
            Ok(Command::Version)
        }
        "check" => {
            let (path, json) = parse_path_and_json_os("check", &items[1..])?;
            Ok(Command::Check { path, json })
        }
        "emit-rs" => {
            let (path, json) = parse_path_and_json_os("emit-rs", &items[1..])?;
            Ok(Command::EmitRs { path, json })
        }
        "from-rs" => {
            let (path, json) = parse_path_and_json_os("from-rs", &items[1..])?;
            Ok(Command::FromRs { path, json })
        }
        "build" => parse_build_args_os(&items[1..]),
        "fmt" => parse_fmt_args_os(&items[1..]),
        other => Err(ParseError::UnknownSubcommand(other.to_owned())),
    }
}

fn is_flag_os(arg: &OsStr) -> bool {
    arg.as_encoded_bytes().starts_with(b"-")
}

fn parse_path_and_json_os(
    cmd: &'static str,
    rest: &[OsString],
) -> Result<(PathBuf, bool), ParseError> {
    let mut path: Option<PathBuf> = None;
    let mut json = false;
    for arg in rest {
        if arg == "--json" {
            json = true;
        } else if is_flag_os(arg) {
            return Err(ParseError::UnexpectedArgument(
                arg.to_string_lossy().into_owned(),
            ));
        } else if path.is_none() {
            path = Some(PathBuf::from(arg));
        } else {
            return Err(ParseError::UnexpectedArgument(
                arg.to_string_lossy().into_owned(),
            ));
        }
    }
    let path = path.ok_or(ParseError::MissingPath(cmd))?;
    Ok((path, json))
}

fn parse_build_args_os(rest: &[OsString]) -> Result<Command, ParseError> {
    let mut path: Option<PathBuf> = None;
    let mut output: Option<PathBuf> = None;
    let mut crate_type = CrateType::Lib;
    let mut json = false;

    let mut i = 0;
    while i < rest.len() {
        let arg = &rest[i];
        if arg == "--json" {
            json = true;
            i += 1;
        } else if arg == "-o" || arg == "--output" {
            let val = rest.get(i + 1).ok_or(ParseError::MissingFlagValue("-o"))?;
            output = Some(PathBuf::from(val));
            i += 2;
        } else if arg == "--crate-type" {
            let val = rest
                .get(i + 1)
                .ok_or(ParseError::MissingFlagValue("--crate-type"))?;
            crate_type = match val.to_str() {
                Some("lib") => CrateType::Lib,
                Some("bin") => CrateType::Bin,
                _ => {
                    return Err(ParseError::InvalidFlagValue {
                        flag: "--crate-type",
                        value: val.to_string_lossy().into_owned(),
                    });
                }
            };
            i += 2;
        } else if is_flag_os(arg) {
            return Err(ParseError::UnexpectedArgument(
                arg.to_string_lossy().into_owned(),
            ));
        } else if path.is_none() {
            path = Some(PathBuf::from(arg));
            i += 1;
        } else {
            return Err(ParseError::UnexpectedArgument(
                arg.to_string_lossy().into_owned(),
            ));
        }
    }

    let path = path.ok_or(ParseError::MissingPath("build"))?;
    Ok(Command::Build {
        path,
        output,
        crate_type,
        json,
    })
}

fn parse_fmt_args_os(rest: &[OsString]) -> Result<Command, ParseError> {
    let mut path: Option<PathBuf> = None;
    let mut check = false;
    let mut write = false;

    for arg in rest {
        if arg == "--check" {
            check = true;
        } else if arg == "--write" || arg == "-i" {
            write = true;
        } else if is_flag_os(arg) {
            return Err(ParseError::UnexpectedArgument(
                arg.to_string_lossy().into_owned(),
            ));
        } else if path.is_none() {
            path = Some(PathBuf::from(arg));
        } else {
            return Err(ParseError::UnexpectedArgument(
                arg.to_string_lossy().into_owned(),
            ));
        }
    }

    if check && write {
        return Err(ParseError::ConflictingFlags(
            "`vr fmt` cannot combine `--check` and `--write`",
        ));
    }

    let path = path.ok_or(ParseError::MissingPath("fmt"))?;
    Ok(Command::Fmt { path, check, write })
}

/// Executes the `vr` CLI with `OsString` arguments (never panicking on non-UTF-8).
pub fn run_os<I, S, WOut, WErr>(args: I, stdout: &mut WOut, stderr: &mut WErr) -> u8
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
    WOut: Write,
    WErr: Write,
{
    let cmd = match parse_args_os(args) {
        Ok(c) => c,
        Err(err) => {
            let _ = writeln!(stderr, "error: {}", err.message());
            return EXIT_USAGE;
        }
    };
    dispatch_command(cmd, stdout, stderr)
}

/// Parses CLI arguments (excluding argv[0]).
///
/// # Errors
/// Returns `ParseError` on missing/unknown subcommands, invalid flags, or conflicting options.
pub fn parse_args<I, S>(args: I) -> Result<Command, ParseError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let items: Vec<OsString> = args
        .into_iter()
        .map(|s| OsString::from(s.as_ref()))
        .collect();
    parse_args_os(items)
}

#[must_use]
pub fn usage_text() -> &'static str {
    "\
Visual Rust (.vr) toolchain

USAGE:
    vr <COMMAND> [ARGS]

COMMANDS:
    check <file.vr> [--json]
        Parse, lower, and type/borrow-check via rustc with .vr span mapping
    build <file.vr> [-o <out>] [--crate-type lib|bin] [--json]
        Lower and compile a Visual Rust file into a native Rust artifact via rustc
    fmt <file.vr> [--check | --write | -i]
        Format a Visual Rust source file canonically (stdout by default)
    emit-rs <file.vr> [--json]
        Parse and lower a Visual Rust file to Rust
    from-rs <file.rs> [--json]
        Unlower a supported Rust file to canonical Visual Rust
    version
        Print toolchain version
    help
        Print this help message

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
    let items: Vec<OsString> = args
        .into_iter()
        .map(|s| OsString::from(s.as_ref()))
        .collect();
    run_os(items, stdout, stderr)
}

fn dispatch_command<WOut: Write, WErr: Write>(
    cmd: Command,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> u8 {
    match cmd {
        Command::Help => {
            let _ = write!(stdout, "{}", usage_text());
            EXIT_OK
        }
        Command::Version => {
            let _ = writeln!(stdout, "vr {VERSION}");
            EXIT_OK
        }
        Command::Check { path, json } => run_check(&path, json, stdout, stderr),
        Command::Build {
            path,
            output,
            crate_type,
            json,
        } => run_build(&path, output.as_deref(), crate_type, json, stdout, stderr),
        Command::EmitRs { path, json } => run_emit_rs(&path, json, stdout, stderr),
        Command::FromRs { path, json } => run_from_rs(&path, json, stdout, stderr),
        Command::Fmt { path, check, write } => run_fmt(&path, check, write, stdout, stderr),
    }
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
            let dir = base.join(format!("vr_cli_{pid}_{seq}_{nanos}"));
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

fn sanitize_crate_name(path: &Path) -> String {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("vr_module");
    let mut out = String::new();
    for ch in stem.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push('_');
        }
    }
    if out.is_empty() || out == "_" {
        return String::from("vr_module");
    }
    if out.as_bytes().first().is_some_and(u8::is_ascii_digit) {
        out.insert(0, '_');
    }
    out
}

fn read_bounded_source_file(path: &Path) -> std::io::Result<String> {
    let meta = fs::metadata(path)?;
    if !meta.file_type().is_file() {
        return Err(std::io::Error::new(
            ErrorKind::InvalidInput,
            "not a regular file",
        ));
    }
    if meta.len() > MAX_SOURCE_FILE_BYTES {
        return Err(std::io::Error::new(
            ErrorKind::InvalidData,
            format!("file exceeds maximum allowed size ({MAX_SOURCE_FILE_BYTES} bytes)"),
        ));
    }
    let file = File::open(path)?;
    let mut buf = Vec::new();
    file.take(MAX_SOURCE_FILE_BYTES + 1).read_to_end(&mut buf)?;
    if (buf.len() as u64) > MAX_SOURCE_FILE_BYTES {
        return Err(std::io::Error::new(
            ErrorKind::InvalidData,
            format!("file exceeds maximum allowed size ({MAX_SOURCE_FILE_BYTES} bytes)"),
        ));
    }
    String::from_utf8(buf)
        .map_err(|_| std::io::Error::new(ErrorKind::InvalidData, "file is not valid UTF-8"))
}

fn read_and_lower(path: &Path) -> Result<(SourceFile, LowerOutput), (SourceFile, Vec<Diagnostic>)> {
    let display = path.display().to_string();
    let source = match read_bounded_source_file(path) {
        Ok(s) => s,
        Err(err) => {
            let file = SourceFile::new(display, String::new());
            return Err((
                file,
                vec![
                    Diagnostic::error(
                        vr_spans::DiagnosticOrigin::Lexer,
                        format!("failed to read `{}`: {err}", path.display()),
                        vr_spans::Span::point(0),
                    )
                    .with_code("VR0000"),
                ],
            ));
        }
    };

    let file = SourceFile::new(display, source);
    let parsed = vr_syntax::parse(&file.source);
    if !parsed.diagnostics.is_empty() {
        return Err((file, parsed.diagnostics));
    }

    match Lowerer::new().lower_module(&file.source, &parsed.module) {
        Ok(lowered) => Ok((file, lowered)),
        Err(err) => Err((file, err.diagnostics)),
    }
}

fn run_emit_rs<WOut: Write, WErr: Write>(
    path: &Path,
    json: bool,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> u8 {
    match read_and_lower(path) {
        Ok((file, lowered)) => {
            if json {
                write_json_envelope(
                    stdout,
                    "emit-rs",
                    &file,
                    true,
                    &[],
                    Some(&lowered.rs_source),
                    None,
                    None,
                );
            } else {
                let _ = write!(stdout, "{}", lowered.rs_source);
            }
            EXIT_OK
        }
        Err((file, diags)) => {
            if json {
                write_json_envelope(stdout, "emit-rs", &file, false, &diags, None, None, None);
            } else {
                for diag in &diags {
                    write_diagnostic(stderr, &file, diag);
                }
            }
            EXIT_DIAGNOSTIC
        }
    }
}

fn run_check<WOut: Write, WErr: Write>(
    path: &Path,
    json: bool,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> u8 {
    let (file, lowered) = match read_and_lower(path) {
        Ok(pair) => pair,
        Err((file, diags)) => {
            if json {
                write_json_envelope(stdout, "check", &file, false, &diags, None, None, None);
            } else {
                for diag in &diags {
                    write_diagnostic(stderr, &file, diag);
                }
            }
            return EXIT_DIAGNOSTIC;
        }
    };

    let temp_dir = match TempDirGuard::create() {
        Ok(d) => d,
        Err(err) => {
            let diags = vec![Diagnostic::error(
                vr_spans::DiagnosticOrigin::Rustc,
                format!("failed to create temp directory: {err}"),
                vr_spans::Span::point(0),
            )];
            emit_outcome(
                stdout, stderr, json, "check", &file, false, &diags, None, None, None,
            );
            return EXIT_DIAGNOSTIC;
        }
    };

    let rs_path = temp_dir.path().join("module.rs");
    let rmeta_path = temp_dir.path().join("libvr_check.rmeta");
    if let Err(err) = fs::write(&rs_path, &lowered.rs_source) {
        let diags = vec![Diagnostic::error(
            vr_spans::DiagnosticOrigin::Rustc,
            format!("failed to write lowered Rust: {err}"),
            vr_spans::Span::point(0),
        )];
        emit_outcome(
            stdout, stderr, json, "check", &file, false, &diags, None, None, None,
        );
        return EXIT_DIAGNOSTIC;
    }

    let output = match ProcessCommand::new("rustc")
        .arg("--crate-type")
        .arg("lib")
        .arg("--edition")
        .arg("2024")
        .arg("--error-format=json")
        .arg("--emit=metadata")
        .arg("-o")
        .arg(&rmeta_path)
        .arg(&rs_path)
        .output()
    {
        Ok(out) => out,
        Err(err) => {
            let diags = vec![Diagnostic::error(
                vr_spans::DiagnosticOrigin::Rustc,
                format!("failed to invoke rustc: {err}"),
                vr_spans::Span::point(0),
            )];
            emit_outcome(
                stdout, stderr, json, "check", &file, false, &diags, None, None, None,
            );
            return EXIT_DIAGNOSTIC;
        }
    };

    let rs_path_str = rs_path.display().to_string();
    let mapped_diags = collect_mapped_rustc_diags(&output.stderr, &lowered, &file, &rs_path_str);

    if output.status.success() {
        if json {
            write_json_envelope(
                stdout,
                "check",
                &file,
                true,
                &mapped_diags,
                None,
                None,
                None,
            );
        } else {
            for diag in &mapped_diags {
                write_diagnostic(stderr, &file, diag);
            }
            let _ = writeln!(stdout, "ok: checked {}", file.path);
        }
        EXIT_OK
    } else {
        let mut final_diags = mapped_diags;
        if final_diags.is_empty() {
            final_diags.push(Diagnostic::error(
                vr_spans::DiagnosticOrigin::Rustc,
                format!("rustc exited with status {}", output.status),
                vr_spans::Span::point(0),
            ));
        }
        emit_outcome(
            stdout,
            stderr,
            json,
            "check",
            &file,
            false,
            &final_diags,
            None,
            None,
            None,
        );
        EXIT_DIAGNOSTIC
    }
}

fn run_build<WOut: Write, WErr: Write>(
    path: &Path,
    output_override: Option<&Path>,
    crate_type: CrateType,
    json: bool,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> u8 {
    let (file, lowered) = match read_and_lower(path) {
        Ok(pair) => pair,
        Err((file, diags)) => {
            emit_outcome(
                stdout, stderr, json, "build", &file, false, &diags, None, None, None,
            );
            return EXIT_DIAGNOSTIC;
        }
    };

    let temp_dir = match TempDirGuard::create() {
        Ok(d) => d,
        Err(err) => {
            let diags = vec![Diagnostic::error(
                vr_spans::DiagnosticOrigin::Rustc,
                format!("failed to create temp directory: {err}"),
                vr_spans::Span::point(0),
            )];
            emit_outcome(
                stdout, stderr, json, "build", &file, false, &diags, None, None, None,
            );
            return EXIT_DIAGNOSTIC;
        }
    };

    let rs_path = temp_dir.path().join("module.rs");
    if let Err(err) = fs::write(&rs_path, &lowered.rs_source) {
        let diags = vec![Diagnostic::error(
            vr_spans::DiagnosticOrigin::Rustc,
            format!("failed to write lowered Rust: {err}"),
            vr_spans::Span::point(0),
        )];
        emit_outcome(
            stdout, stderr, json, "build", &file, false, &diags, None, None, None,
        );
        return EXIT_DIAGNOSTIC;
    }

    let crate_name = sanitize_crate_name(path);
    let artifact_path = match output_override {
        Some(p) => p.to_path_buf(),
        None => match crate_type {
            CrateType::Lib => PathBuf::from(format!("lib{crate_name}.rlib")),
            CrateType::Bin => PathBuf::from(&crate_name),
        },
    };

    let output = match ProcessCommand::new("rustc")
        .arg("--edition")
        .arg("2024")
        .arg("--error-format=json")
        .arg("--emit=link")
        .arg("--crate-type")
        .arg(crate_type.as_str())
        .arg("--crate-name")
        .arg(&crate_name)
        .arg("-o")
        .arg(&artifact_path)
        .arg(&rs_path)
        .output()
    {
        Ok(out) => out,
        Err(err) => {
            let diags = vec![Diagnostic::error(
                vr_spans::DiagnosticOrigin::Rustc,
                format!("failed to invoke rustc: {err}"),
                vr_spans::Span::point(0),
            )];
            emit_outcome(
                stdout, stderr, json, "build", &file, false, &diags, None, None, None,
            );
            return EXIT_DIAGNOSTIC;
        }
    };

    let rs_path_str = rs_path.display().to_string();
    let mapped_diags = collect_mapped_rustc_diags(&output.stderr, &lowered, &file, &rs_path_str);
    let artifact_str = artifact_path.display().to_string();

    if output.status.success() {
        if json {
            write_json_envelope(
                stdout,
                "build",
                &file,
                true,
                &mapped_diags,
                None,
                None,
                Some(&artifact_str),
            );
        } else {
            for diag in &mapped_diags {
                write_diagnostic(stderr, &file, diag);
            }
            let _ = writeln!(stdout, "ok: built {artifact_str}");
        }
        EXIT_OK
    } else {
        let mut final_diags = mapped_diags;
        if final_diags.is_empty() {
            final_diags.push(Diagnostic::error(
                vr_spans::DiagnosticOrigin::Rustc,
                format!("rustc exited with status {}", output.status),
                vr_spans::Span::point(0),
            ));
        }
        emit_outcome(
            stdout,
            stderr,
            json,
            "build",
            &file,
            false,
            &final_diags,
            None,
            None,
            None,
        );
        EXIT_DIAGNOSTIC
    }
}

fn run_from_rs<WOut: Write, WErr: Write>(
    path: &Path,
    json: bool,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> u8 {
    let display = path.display().to_string();
    let source = match read_bounded_source_file(path) {
        Ok(s) => s,
        Err(err) => {
            let file = SourceFile::new(display, String::new());
            let diags = vec![
                Diagnostic::error(
                    vr_spans::DiagnosticOrigin::Unlower,
                    format!("failed to read `{}`: {err}", path.display()),
                    vr_spans::Span::point(0),
                )
                .with_code("VR0000"),
            ];
            emit_outcome(
                stdout, stderr, json, "from-rs", &file, false, &diags, None, None, None,
            );
            return EXIT_DIAGNOSTIC;
        }
    };

    let file = SourceFile::new(display, source);
    match Unlowerer::new().unlower(&file.source) {
        Ok(vr_source) => {
            if json {
                write_json_envelope(
                    stdout,
                    "from-rs",
                    &file,
                    true,
                    &[],
                    None,
                    Some(&vr_source),
                    None,
                );
            } else {
                let _ = write!(stdout, "{vr_source}");
            }
            EXIT_OK
        }
        Err(err) => {
            emit_outcome(
                stdout,
                stderr,
                json,
                "from-rs",
                &file,
                false,
                &err.diagnostics,
                None,
                None,
                None,
            );
            EXIT_DIAGNOSTIC
        }
    }
}

fn run_fmt<WOut: Write, WErr: Write>(
    path: &Path,
    check: bool,
    write_in_place: bool,
    stdout: &mut WOut,
    stderr: &mut WErr,
) -> u8 {
    if write_in_place {
        match fs::symlink_metadata(path) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    let _ = writeln!(
                        stderr,
                        "error: refusing to format symlink `{}` in place",
                        path.display()
                    );
                    return EXIT_DIAGNOSTIC;
                }
                if !meta.file_type().is_file() {
                    let _ = writeln!(
                        stderr,
                        "error: refusing to format non-regular file `{}` in place",
                        path.display()
                    );
                    return EXIT_DIAGNOSTIC;
                }
                if meta.permissions().readonly() {
                    let _ = writeln!(
                        stderr,
                        "error: refusing to overwrite read-only file `{}`",
                        path.display()
                    );
                    return EXIT_DIAGNOSTIC;
                }
            }
            Err(err) => {
                let _ = writeln!(stderr, "error: failed to stat `{}`: {err}", path.display());
                return EXIT_DIAGNOSTIC;
            }
        }
    }

    let source = match read_bounded_source_file(path) {
        Ok(s) => s,
        Err(err) => {
            let _ = writeln!(stderr, "error: failed to read `{}`: {err}", path.display());
            return EXIT_DIAGNOSTIC;
        }
    };

    let file = SourceFile::new(path.display().to_string(), source);
    let parsed = vr_syntax::parse(&file.source);
    if !parsed.diagnostics.is_empty() {
        for diag in &parsed.diagnostics {
            write_diagnostic(stderr, &file, diag);
        }
        return EXIT_DIAGNOSTIC;
    }

    let formatted = Formatter::new().format_module(&parsed.module);
    if check {
        if formatted == file.source {
            return EXIT_OK;
        }
        let _ = writeln!(stderr, "{}: not canonically formatted", file.path);
        return EXIT_DIAGNOSTIC;
    }

    if write_in_place {
        if formatted == file.source {
            return EXIT_OK;
        }
        if let Err(err) = atomic_write_file(path, formatted.as_bytes()) {
            let _ = writeln!(stderr, "error: failed to write `{}`: {err}", path.display());
            return EXIT_DIAGNOSTIC;
        }
        return EXIT_OK;
    }

    let _ = write!(stdout, "{formatted}");
    EXIT_OK
}

fn atomic_write_file(target: &Path, contents: &[u8]) -> std::io::Result<()> {
    let target_meta = fs::symlink_metadata(target)?;
    if target_meta.file_type().is_symlink() {
        return Err(std::io::Error::new(
            ErrorKind::InvalidInput,
            "refusing to overwrite symlink",
        ));
    }
    if target_meta.permissions().readonly() {
        return Err(std::io::Error::new(
            ErrorKind::PermissionDenied,
            "refusing to overwrite read-only file",
        ));
    }

    #[cfg(unix)]
    let mode = {
        use std::os::unix::fs::PermissionsExt;
        target_meta.permissions().mode() & 0o777
    };

    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    let pid = std::process::id();
    for _ in 0..64 {
        let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let tmp_path = parent.join(format!(".vr_fmt_tmp_{pid}_{seq}_{nanos}"));
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(mode);
        }
        match opts.open(&tmp_path) {
            Ok(mut f) => {
                if let Err(err) = f.write_all(contents).and_then(|()| f.sync_all()) {
                    let _ = fs::remove_file(&tmp_path);
                    return Err(err);
                }
                drop(f);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    if let Err(err) =
                        fs::set_permissions(&tmp_path, fs::Permissions::from_mode(mode))
                    {
                        let _ = fs::remove_file(&tmp_path);
                        return Err(err);
                    }
                }
                if let Err(err) = fs::rename(&tmp_path, target) {
                    let _ = fs::remove_file(&tmp_path);
                    return Err(err);
                }
                return Ok(());
            }
            Err(err) if err.kind() == ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    }
    Err(std::io::Error::new(
        ErrorKind::AlreadyExists,
        "failed to allocate unique temp file for atomic write",
    ))
}

fn collect_mapped_rustc_diags(
    raw_stderr: &[u8],
    lowered: &LowerOutput,
    file: &SourceFile,
    rs_path_str: &str,
) -> Vec<Diagnostic> {
    let stderr_str = String::from_utf8_lossy(raw_stderr);
    let rustc_diags = parse_rustc_json_diagnostics(&stderr_str);
    let mut out = Vec::with_capacity(rustc_diags.len());
    for rdiag in &rustc_diags {
        let mut mapped = map_rustc_diagnostic_for_file(
            rdiag,
            &lowered.span_map,
            &file.source,
            &lowered.rs_source,
            Some(rs_path_str),
        );
        sanitize_temp_path(&mut mapped, rs_path_str, &file.path);
        out.push(mapped);
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn emit_outcome<WOut: Write, WErr: Write>(
    stdout: &mut WOut,
    stderr: &mut WErr,
    json: bool,
    command: &str,
    file: &SourceFile,
    success: bool,
    diagnostics: &[Diagnostic],
    rs: Option<&str>,
    vr: Option<&str>,
    artifact: Option<&str>,
) {
    if json {
        write_json_envelope(
            stdout,
            command,
            file,
            success,
            diagnostics,
            rs,
            vr,
            artifact,
        );
    } else {
        for diag in diagnostics {
            write_diagnostic(stderr, file, diag);
        }
    }
}

fn sanitize_temp_path(diag: &mut Diagnostic, temp_path: &str, vr_path: &str) {
    if temp_path.is_empty() {
        return;
    }
    let temp_dir = Path::new(temp_path)
        .parent()
        .map(|p| p.display().to_string())
        .filter(|s| !s.is_empty());

    let clean = |text: &mut String| {
        if text.contains(temp_path) {
            *text = text.replace(temp_path, vr_path);
        }
        if let Some(dir) = &temp_dir
            && text.contains(dir.as_str())
        {
            *text = text.replace(dir.as_str(), "<temp>");
        }
    };

    clean(&mut diag.message);
    for sp in &mut diag.spans {
        if let Some(label) = &mut sp.label {
            clean(label);
        }
        if let Some(suggestion) = &mut sp.suggestion {
            clean(suggestion);
        }
    }
    for note in &mut diag.notes {
        clean(note);
    }
}

fn level_to_str(level: DiagnosticLevel) -> &'static str {
    match level {
        DiagnosticLevel::Error => "error",
        DiagnosticLevel::Warning => "warning",
        DiagnosticLevel::Note => "note",
        DiagnosticLevel::Help => "help",
    }
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn json_opt_str(val: Option<&str>) -> String {
    val.map_or_else(|| String::from("null"), json_escape)
}

#[allow(clippy::too_many_arguments)]
fn write_json_envelope<W: Write>(
    out: &mut W,
    command: &str,
    file: &SourceFile,
    success: bool,
    diagnostics: &[Diagnostic],
    rs: Option<&str>,
    vr: Option<&str>,
    artifact: Option<&str>,
) {
    let mut diags_json = String::from("[");
    for (idx, diag) in diagnostics.iter().enumerate() {
        if idx > 0 {
            diags_json.push(',');
        }
        let primary = diag
            .spans
            .iter()
            .find(|s| s.is_primary)
            .or_else(|| diag.spans.first());
        let (line, col) = primary.map_or((0, 0), |p| {
            let lc = file.line_col(p.span.start);
            (lc.line, lc.col)
        });
        let mut notes_json = String::from("[");
        for (ni, note) in diag.notes.iter().enumerate() {
            if ni > 0 {
                notes_json.push(',');
            }
            notes_json.push_str(&json_escape(note));
        }
        notes_json.push(']');

        diags_json.push_str(&format!(
            "{{\"level\":{},\"code\":{},\"message\":{},\"file\":{},\"line\":{line},\"col\":{col},\"notes\":{notes_json}}}",
            json_escape(level_to_str(diag.level)),
            json_opt_str(diag.code.as_deref()),
            json_escape(&diag.message),
            json_escape(&file.path),
        ));
    }
    diags_json.push(']');

    let _ = writeln!(
        out,
        "{{\"schema_version\":1,\"command\":{},\"file\":{},\"success\":{success},\"diagnostics\":{diags_json},\"rs\":{},\"vr\":{},\"artifact\":{}}}",
        json_escape(command),
        json_escape(&file.path),
        json_opt_str(rs),
        json_opt_str(vr),
        json_opt_str(artifact),
    );
}

fn write_diagnostic<W: Write>(out: &mut W, file: &SourceFile, diag: &Diagnostic) {
    let level_str = level_to_str(diag.level);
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
    fn parses_all_supported_subcommands_and_flags() {
        assert_eq!(parse_args(["--help"]), Ok(Command::Help));
        assert_eq!(parse_args(["version"]), Ok(Command::Version));
        assert_eq!(
            parse_args(["check", "main.vr", "--json"]),
            Ok(Command::Check {
                path: PathBuf::from("main.vr"),
                json: true,
            })
        );
        assert_eq!(
            parse_args([
                "build",
                "main.vr",
                "-o",
                "out.rlib",
                "--crate-type",
                "lib",
                "--json"
            ]),
            Ok(Command::Build {
                path: PathBuf::from("main.vr"),
                output: Some(PathBuf::from("out.rlib")),
                crate_type: CrateType::Lib,
                json: true,
            })
        );
        assert_eq!(
            parse_args(["fmt", "main.vr", "--check"]),
            Ok(Command::Fmt {
                path: PathBuf::from("main.vr"),
                check: true,
                write: false,
            })
        );
        assert!(matches!(
            parse_args(["fmt", "main.vr", "--check", "--write"]),
            Err(ParseError::ConflictingFlags(_))
        ));
    }

    #[test]
    fn build_fmt_from_rs_and_json_work_end_to_end() -> io::Result<()> {
        let vr_lib = TempFileGuard::create(
            "m2_lib.vr",
            "Public Function add(a: i32, b: i32) Returns i32\nReturn a + b\nEnd Function\n",
        )?;

        // 1. vr fmt --check fails on unindented input, --write fixes it, --check then passes
        let mut out = Vec::new();
        let mut err = Vec::new();
        assert_eq!(
            run(["fmt", &vr_lib.path_str(), "--check"], &mut out, &mut err),
            EXIT_DIAGNOSTIC
        );
        out.clear();
        err.clear();
        assert_eq!(
            run(["fmt", &vr_lib.path_str(), "--write"], &mut out, &mut err),
            EXIT_OK
        );
        assert_eq!(
            run(["fmt", &vr_lib.path_str(), "--check"], &mut out, &mut err),
            EXIT_OK
        );

        // 2. vr build --crate-type lib & bin
        let temp_out_dir = TempDirGuard::create()?;
        let rlib_out = temp_out_dir.path().join("libm2.rlib");
        out.clear();
        err.clear();
        assert_eq!(
            run(
                [
                    "build",
                    &vr_lib.path_str(),
                    "-o",
                    &rlib_out.display().to_string(),
                    "--crate-type",
                    "lib",
                    "--json",
                ],
                &mut out,
                &mut err
            ),
            EXIT_OK
        );
        assert!(err.is_empty());
        assert!(rlib_out.exists());
        let build_json = String::from_utf8_lossy(&out);
        assert!(build_json.contains("\"schema_version\":1"));
        assert!(build_json.contains("\"command\":\"build\""));
        assert!(build_json.contains("\"success\":true"));

        let vr_bin = TempFileGuard::create(
            "m2_bin.vr",
            "Sub main()\n    Dim x = 42\n    Dim _ = x\nEnd Sub\n",
        )?;
        let bin_out = temp_out_dir.path().join("m2_bin");
        out.clear();
        err.clear();
        assert_eq!(
            run(
                [
                    "build",
                    &vr_bin.path_str(),
                    "-o",
                    &bin_out.display().to_string(),
                    "--crate-type",
                    "bin",
                ],
                &mut out,
                &mut err
            ),
            EXIT_OK
        );
        assert!(bin_out.exists());

        // 3. vr from-rs round-trip + --json determinism
        let rs_file = TempFileGuard::create(
            "m2_rt.rs",
            "pub fn add(a: i32, b: i32) -> i32 {\n    return a + b;\n}\n",
        )?;
        let mut json1 = Vec::new();
        let mut json2 = Vec::new();
        err.clear();
        assert_eq!(
            run(
                ["from-rs", &rs_file.path_str(), "--json"],
                &mut json1,
                &mut err
            ),
            EXIT_OK
        );
        assert_eq!(
            run(
                ["from-rs", &rs_file.path_str(), "--json"],
                &mut json2,
                &mut err
            ),
            EXIT_OK
        );
        assert_eq!(json1, json2);
        assert!(err.is_empty());
        assert!(String::from_utf8_lossy(&json1).contains("Public Function add"));
        Ok(())
    }

    #[test]
    fn negative_rustc_borrow_type_and_resolution_errors_map_to_exact_vr_spans() -> io::Result<()> {
        // (a1) E0596: Using Borrow Mutable on immutable binding -> exact target `v` at 3:30
        let f_e0596 = TempFileGuard::create(
            "e0596.vr",
            "Public Sub bad()\n    Dim v: Vec Of i32 = Vec::new()\n    Using Borrow Mutable m = v\n        m.push(1)\n    End Using\nEnd Sub\n",
        )?;
        assert_check_error(&f_e0596, "E0596", ":3:30:");

        // (a2) E0502: aliasing immutable + mutable borrow -> line 4
        let f_e0502 = TempFileGuard::create(
            "e0502.vr",
            "Public Sub bad()\n    Dim Mutable v: Vec Of i32 = Vec::new()\n    Dim r = Borrow v\n    v.push(1)\n    Dim _ = r.len()\nEnd Sub\n",
        )?;
        assert_check_error(&f_e0502, "E0502", ":4:5:");

        // (a3) E0499: double mutable borrow -> line 4
        let f_e0499 = TempFileGuard::create(
            "e0499.vr",
            "Public Sub bad()\n    Dim Mutable v: Vec Of i32 = Vec::new()\n    Dim r1 = Borrow Mutable v\n    Dim r2 = Borrow Mutable v\n    r1.push(1)\n    r2.push(2)\nEnd Sub\n",
        )?;
        assert_check_error(&f_e0499, "E0499", ":4:");

        // (a4) E0382: use after move -> line 4
        let f_e0382 = TempFileGuard::create(
            "e0382.vr",
            "Public Sub bad()\n    Dim s = String::from(\"hi\")\n    Dim t = s\n    Dim _ = s.len()\n    Dim _ = t\nEnd Sub\n",
        )?;
        assert_check_error(&f_e0382, "E0382", ":4:13:");

        // (b) E0308: type mismatch -> `Dim x: i32 = "text"` at line 2 col 18
        let f_e0308 = TempFileGuard::create(
            "e0308.vr",
            "Public Sub bad()\n    Dim x: i32 = \"text\"\n    Dim _ = x\nEnd Sub\n",
        )?;
        assert_check_error(&f_e0308, "E0308", ":2:18:");

        // (c1) E0425: unresolved identifier -> exact col of `missing_val` at 2:13
        let f_e0425 = TempFileGuard::create(
            "e0425.vr",
            "Public Function bad() Returns i32\n    Return missing_val\nEnd Function\n",
        )?;
        assert_check_error(&f_e0425, "E0425", ":2:12:");

        // (c2) E0599: unresolved method -> exact col of `no_such_method` at 2:15
        let f_e0599 = TempFileGuard::create(
            "e0599.vr",
            "Public Sub bad(x: i32)\n    Dim _ = x.no_such_method()\nEnd Sub\n",
        )?;
        assert_check_error(&f_e0599, "E0599", ":2:15:");

        Ok(())
    }

    fn assert_check_error(file: &TempFileGuard, expected_code: &str, expected_loc: &str) {
        let mut out = Vec::new();
        let mut err = Vec::new();
        assert_eq!(
            run(["check", &file.path_str()], &mut out, &mut err),
            EXIT_DIAGNOSTIC
        );
        let err_str = String::from_utf8_lossy(&err);
        assert!(
            err_str.contains(expected_code),
            "expected {expected_code}, got:\n{err_str}"
        );
        assert!(
            err_str.contains(expected_loc),
            "expected {expected_loc}, got:\n{err_str}"
        );
        assert!(
            !err_str.contains("module.rs"),
            "must not leak temp path:\n{err_str}"
        );

        // Also verify --json mode emits zero stderr chatter and zero temp paths.
        let mut jout = Vec::new();
        let mut jerr = Vec::new();
        assert_eq!(
            run(["check", &file.path_str(), "--json"], &mut jout, &mut jerr),
            EXIT_DIAGNOSTIC
        );
        assert!(jerr.is_empty(), "json mode must not write stderr");
        let jstr = String::from_utf8_lossy(&jout);
        assert!(
            jstr.contains(expected_code),
            "json missing {expected_code}: {jstr}"
        );
        assert!(!jstr.contains("module.rs"), "json leaked temp path: {jstr}");
    }

    #[test]
    fn security_hardening_m4_m5_m6_cli_regressions() {
        // VR-M4: /dev/zero must fail closed immediately without OOM
        #[cfg(unix)]
        {
            let mut out = Vec::new();
            let mut err = Vec::new();
            let code = run(["emit-rs", "/dev/zero"], &mut out, &mut err);
            assert_eq!(code, EXIT_DIAGNOSTIC);
            assert!(
                String::from_utf8_lossy(&err).contains("not a regular file"),
                "expected regular-file error for /dev/zero, got: {}",
                String::from_utf8_lossy(&err)
            );
        }

        // VR-M5: fmt --write preserves 0600 permissions and rejects 0444 read-only & symlinks
        #[cfg(unix)]
        {
            use std::os::unix::fs::{PermissionsExt, symlink};
            let dir = std::env::temp_dir().join(format!("vr_cli_sec_m5_{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            assert!(fs::create_dir_all(&dir).is_ok());

            let private_vr = dir.join("secret.vr");
            assert!(fs::write(&private_vr, "Sub   demo( )\nReturn\nEnd Sub\n").is_ok());
            assert!(fs::set_permissions(&private_vr, fs::Permissions::from_mode(0o600)).is_ok());

            let mut out = Vec::new();
            let mut err = Vec::new();
            assert_eq!(
                run(
                    ["fmt", "--write", &private_vr.display().to_string()],
                    &mut out,
                    &mut err
                ),
                EXIT_OK
            );
            let mode = fs::symlink_metadata(&private_vr)
                .map(|m| m.permissions().mode() & 0o777)
                .unwrap_or(0);
            assert_eq!(mode, 0o600, "vr fmt --write must preserve 0600 mode");

            let ro_vr = dir.join("readonly.vr");
            assert!(fs::write(&ro_vr, "Sub   ro( )\nEnd Sub\n").is_ok());
            assert!(fs::set_permissions(&ro_vr, fs::Permissions::from_mode(0o444)).is_ok());
            let mut ro_out = Vec::new();
            let mut ro_err = Vec::new();
            assert_eq!(
                run(
                    ["fmt", "--write", &ro_vr.display().to_string()],
                    &mut ro_out,
                    &mut ro_err
                ),
                EXIT_DIAGNOSTIC
            );

            let link_vr = dir.join("link.vr");
            assert!(symlink(&private_vr, &link_vr).is_ok());
            let mut ln_out = Vec::new();
            let mut ln_err = Vec::new();
            assert_eq!(
                run(
                    ["fmt", "--write", &link_vr.display().to_string()],
                    &mut ln_out,
                    &mut ln_err
                ),
                EXIT_DIAGNOSTIC
            );

            let _ = fs::set_permissions(&ro_vr, fs::Permissions::from_mode(0o644));
            let _ = fs::remove_dir_all(&dir);
        }

        // VR-M6: non-UTF-8 CLI arguments must exit cleanly with EXIT_USAGE (2), never panic
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            let bad_arg = OsStr::from_bytes(b"--\xffbad").to_os_string();
            let mut out = Vec::new();
            let mut err = Vec::new();
            let code = run_os([bad_arg], &mut out, &mut err);
            assert_eq!(code, EXIT_USAGE);
        }
    }
}
