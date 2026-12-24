use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Default bounded execution timeout for compiled positive fixtures.
pub const DEFAULT_RUN_TIMEOUT: Duration = Duration::from_secs(10);

/// Symbolic command string for binary compilation (never contains temp paths).
pub const CMD_COMPILE_BIN: &str =
    "rustc --edition 2024 --crate-type bin -D warnings --error-format=json -o <out> <src>";

/// Symbolic command string for library metadata compilation (never contains temp paths).
pub const CMD_COMPILE_LIB: &str =
    "rustc --edition 2024 --crate-type lib --error-format=json --emit=metadata -o <rmeta> <src>";

/// Symbolic command string for unlowering checks.
pub const CMD_UNLOWER: &str = "vr-lower::Unlowerer::unlower(<src>)";

/// RAII temporary directory created atomically with restrictive permissions (`0o700` on Unix).
#[derive(Debug)]
pub struct TempWorkspace {
    dir: PathBuf,
}

impl TempWorkspace {
    /// Creates a unique temporary workspace directory atomically.
    ///
    /// # Errors
    /// Returns an error if a unique directory cannot be created after bounded retries.
    pub fn new(prefix: &str) -> Result<Self, String> {
        let base = std::env::temp_dir();
        let pid = std::process::id();

        for attempt in 0..64u64 {
            let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let name = format!("{prefix}_{pid}_{seq}_{nanos}_{attempt}");
            let candidate = base.join(name);

            let mut builder = fs::DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }

            match builder.create(&candidate) {
                Ok(()) => return Ok(Self { dir: candidate }),
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(err) => {
                    return Err(format!(
                        "failed to create temporary conformance directory: {err}"
                    ));
                }
            }
        }

        Err(String::from(
            "failed to allocate unique temporary conformance directory after retries",
        ))
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.dir
    }
}

impl Drop for TempWorkspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// Output of invoking `rustc` directly without a shell.
#[derive(Debug, Clone)]
pub struct CompileOutcome {
    pub success: bool,
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub rs_path: PathBuf,
    pub bin_path: Option<PathBuf>,
    pub temp_dir_str: String,
}

/// Output of executing a compiled fixture binary with bounded timeout.
#[derive(Debug, Clone)]
pub struct RunOutcome {
    pub exit_code: Option<i32>,
    pub timed_out: bool,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

/// Queries `rustc --version` directly.
///
/// # Errors
/// Returns an error if `rustc` cannot be executed.
pub fn rustc_version() -> Result<String, String> {
    let output = Command::new("rustc")
        .arg("--version")
        .output()
        .map_err(|e| format!("failed to execute rustc --version: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "rustc --version failed with status {}",
            output.status
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// Compiles `rs_source` as a binary with `-D warnings` inside `workspace`.
///
/// # Errors
/// Returns an error if writing the source file or spawning `rustc` fails.
pub fn compile_bin(
    workspace: &TempWorkspace,
    stem: &str,
    rs_source: &str,
) -> Result<CompileOutcome, String> {
    let rs_path = workspace.path().join(format!("{stem}.rs"));
    let bin_name = if cfg!(windows) {
        format!("{stem}.exe")
    } else {
        stem.to_string()
    };
    let bin_path = workspace.path().join(bin_name);
    fs::write(&rs_path, rs_source)
        .map_err(|e| format!("failed to write temporary Rust source: {e}"))?;

    let output = Command::new("rustc")
        .arg("--edition")
        .arg("2024")
        .arg("--crate-type")
        .arg("bin")
        .arg("-D")
        .arg("warnings")
        .arg("--error-format=json")
        .arg("-o")
        .arg(&bin_path)
        .arg(&rs_path)
        .output()
        .map_err(|e| format!("failed to invoke rustc: {e}"))?;

    Ok(CompileOutcome {
        success: output.status.success(),
        exit_code: output.status.code(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        rs_path,
        bin_path: Some(bin_path),
        temp_dir_str: workspace.path().display().to_string(),
    })
}

/// Compiles `rs_source` as a library (`--emit=metadata`) inside `workspace`.
///
/// # Errors
/// Returns an error if writing the source file or spawning `rustc` fails.
pub fn compile_lib_metadata(
    workspace: &TempWorkspace,
    stem: &str,
    rs_source: &str,
) -> Result<CompileOutcome, String> {
    let rs_path = workspace.path().join(format!("{stem}.rs"));
    let rmeta_path = workspace.path().join(format!("lib{stem}.rmeta"));
    fs::write(&rs_path, rs_source)
        .map_err(|e| format!("failed to write temporary Rust source: {e}"))?;

    let output = Command::new("rustc")
        .arg("--edition")
        .arg("2024")
        .arg("--crate-type")
        .arg("lib")
        .arg("--error-format=json")
        .arg("--emit=metadata")
        .arg("-o")
        .arg(&rmeta_path)
        .arg(&rs_path)
        .output()
        .map_err(|e| format!("failed to invoke rustc: {e}"))?;

    Ok(CompileOutcome {
        success: output.status.success(),
        exit_code: output.status.code(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        rs_path,
        bin_path: None,
        temp_dir_str: workspace.path().display().to_string(),
    })
}

/// Runs a compiled fixture binary with bounded timeout and concurrent stdout/stderr draining.
///
/// # Errors
/// Returns an error if the child process cannot be spawned or monitored.
pub fn run_binary(bin_path: &Path, timeout: Duration) -> Result<RunOutcome, String> {
    let mut child = Command::new(bin_path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("failed to execute compiled fixture binary: {e}"))?;

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    const MAX_CHILD_PIPE_BYTES: u64 = 16 * 1024 * 1024;
    let stdout_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(pipe) = stdout_pipe {
            let _ = pipe.take(MAX_CHILD_PIPE_BYTES).read_to_end(&mut buf);
        }
        buf
    });
    let stderr_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(pipe) = stderr_pipe {
            let _ = pipe.take(MAX_CHILD_PIPE_BYTES).read_to_end(&mut buf);
        }
        buf
    });

    let start = Instant::now();
    let mut timed_out = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Some(st),
            Ok(None) => {
                if start.elapsed() >= timeout {
                    timed_out = true;
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(err) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_handle.join();
                let _ = stderr_handle.join();
                return Err(format!("failed while waiting for fixture binary: {err}"));
            }
        }
    };

    let stdout = stdout_handle.join().unwrap_or_default();
    let stderr = stderr_handle.join().unwrap_or_default();

    Ok(RunOutcome {
        exit_code: status.and_then(|s| s.code()),
        timed_out,
        stdout,
        stderr,
    })
}
