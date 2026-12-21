#![forbid(unsafe_code)]

use std::fs::{self, DirBuilder};
use std::io::ErrorKind;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use vr_lower::{Formatter, Lowerer, Unlowerer};
use vr_syntax::parse;

static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

struct TempCompileDir {
    dir: PathBuf,
}

impl TempCompileDir {
    fn new(tag: &str) -> std::io::Result<Self> {
        let pid = std::process::id();
        let base = std::env::temp_dir();
        for _ in 0..64 {
            let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos());
            let dir = base.join(format!("vr_rustc_e2e_{pid}_{seq}_{nanos}_{tag}"));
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
            "failed to allocate unique temp compile directory",
        ))
    }
}

impl Drop for TempCompileDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn compile_vr_warning_free(tag: &str, vr_source: &str) -> std::io::Result<()> {
    let parsed1 = parse(vr_source);
    assert!(
        parsed1.diagnostics.is_empty(),
        "[{tag}] parser diagnostics: {:?}",
        parsed1.diagnostics
    );
    let lowered1 = Lowerer::new().lower_module(vr_source, &parsed1.module);
    let lowered1 = match lowered1 {
        Ok(out) => out,
        Err(err) => {
            return Err(std::io::Error::other(format!(
                "[{tag}] lowerer failed: {:?}",
                err.diagnostics
            )));
        }
    };

    // Verify determinism: identical .vr produces byte-identical .rs and SpanMap.
    let parsed2 = parse(vr_source);
    let lowered2 = match Lowerer::new().lower_module(vr_source, &parsed2.module) {
        Ok(out) => out,
        Err(err) => {
            return Err(std::io::Error::other(format!(
                "[{tag}] second lowering failed: {:?}",
                err.diagnostics
            )));
        }
    };
    assert_eq!(lowered1.rs_source, lowered2.rs_source);
    assert_eq!(lowered1.span_map, lowered2.span_map);

    // R2a: Formatter idempotence: fmt(fmt(v)) == fmt(v)
    let fmt1 = Formatter::new().format_module(&parsed1.module);
    let parsed_fmt1 = parse(&fmt1);
    assert!(
        parsed_fmt1.diagnostics.is_empty(),
        "[{tag}] re-parse of formatted .vr failed: {:?}\n--- FMT1 ---\n{fmt1}",
        parsed_fmt1.diagnostics
    );
    let fmt2 = Formatter::new().format_module(&parsed_fmt1.module);
    assert_eq!(fmt1, fmt2, "[{tag}] R2a formatter not idempotent");

    // R2b: lower(parse(fmt(v))) == lower(parse(v))
    let lowered_fmt = match Lowerer::new().lower_module(&fmt1, &parsed_fmt1.module) {
        Ok(out) => out,
        Err(err) => {
            return Err(std::io::Error::other(format!(
                "[{tag}] lowering formatted .vr failed: {:?}",
                err.diagnostics
            )));
        }
    };
    assert_eq!(
        lowered_fmt.rs_source, lowered1.rs_source,
        "[{tag}] R2b lowering of formatted .vr diverged"
    );

    // R3a: lower(parse(unlower(lower(parse(v))))) == lower(parse(v))
    let unlowered_vr = match Unlowerer::new().unlower(&lowered1.rs_source) {
        Ok(vr) => vr,
        Err(err) => {
            return Err(std::io::Error::other(format!(
                "[{tag}] unlower failed: {:?}\n--- RS ---\n{}",
                err.diagnostics, lowered1.rs_source
            )));
        }
    };
    let reparsed_vr = parse(&unlowered_vr);
    assert!(
        reparsed_vr.diagnostics.is_empty(),
        "[{tag}] re-parse of unlowered .vr failed: {:?}\n--- UNLOWERED VR ---\n{unlowered_vr}",
        reparsed_vr.diagnostics
    );
    let relowered = match Lowerer::new().lower_module(&unlowered_vr, &reparsed_vr.module) {
        Ok(out) => out,
        Err(err) => {
            return Err(std::io::Error::other(format!(
                "[{tag}] re-lower failed: {:?}",
                err.diagnostics
            )));
        }
    };
    assert_eq!(
        relowered.rs_source, lowered1.rs_source,
        "[{tag}] R3a round-trip mismatch!\n--- ORIG RS ---\n{}\n--- RE-LOWERED RS ---\n{}",
        lowered1.rs_source, relowered.rs_source
    );

    let tmp = TempCompileDir::new(tag)?;
    let rs_path = tmp.dir.join(format!("{tag}.rs"));
    let rmeta_path = tmp.dir.join(format!("lib{tag}.rmeta"));
    fs::write(&rs_path, &lowered1.rs_source)?;

    let output = Command::new("rustc")
        .arg("--crate-type")
        .arg("lib")
        .arg("--edition")
        .arg("2021")
        .arg("-D")
        .arg("warnings")
        .arg("--emit=metadata")
        .arg("-o")
        .arg(&rmeta_path)
        .arg(&rs_path)
        .output()?;

    assert!(
        output.status.success(),
        "[{tag}] rustc failed!\n--- LOWERED RS ---\n{}\n--- STDERR ---\n{}",
        lowered1.rs_source,
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}

#[test]
fn compiles_readme_showcase_a_async_and_using_borrow_mutable() -> std::io::Result<()> {
    let vr = "\
#[derive(Debug)]
Public Struct TransferError
    Public code: u32
End Struct

Async Function authorize_transfer(amount: u64) Returns Result Of String, TransferError
    If amount == 0 Then
        Return Err(TransferError { code: 1 })
    End If
    Return Ok(format!(\"ok:{}\", amount))
End Function

Public Async Function collect_receipts(
    amounts: Borrow [u64]
) Returns Result Of Vec Of String, TransferError
    Dim Mutable buffer: Vec Of String = Vec::new()

    For amount In amounts
        Dim receipt = authorize_transfer(*amount).await?
        Using Borrow Mutable out = buffer
            out.push(receipt)
        End Using
    End For

    Return Ok(buffer)
End Function
";
    compile_vr_warning_free("showcase_a", vr)
}

#[test]
fn compiles_readme_showcase_b_lifetimes_and_where_bounds() -> std::io::Result<()> {
    let vr = "\
Public Function largest Of Lifetime a, T(
    first: Borrow Lifetime a T,
    second: Borrow Lifetime a T
) Returns Borrow Lifetime a T
    Where T Implements PartialOrd, T Outlives Lifetime a
    If first >= second Then
        Return first
    Else
        Return second
    End If
End Function
";
    compile_vr_warning_free("showcase_b", vr)
}

#[test]
fn compiles_readme_showcase_c_iterators_and_closures() -> std::io::Result<()> {
    let vr = "\
Public Function sum_positive_squares(values: Borrow [i64]) Returns i64
    Dim total: i64 = values
        .iter()
        .copied()
        .filter(Function(x) => *x > 0)
        .map(Function(x) => x * x)
        .sum()
    Return total
End Function

Public Sub log_all(values: Borrow [i64])
    values.iter().for_each(Sub(x)
        println!(\"{}\", x)
    End Sub)
End Sub
";
    compile_vr_warning_free("showcase_c", vr)
}

#[test]
fn compiles_readme_showcase_d_traits_associated_types_and_match() -> std::io::Result<()> {
    let vr = "\
Public Trait Container
    Type Item
    Function pop(Borrow Mutable self) Returns Option Of Self.Item
End Trait

Public Struct List Of T
    items: Vec Of T
End Struct

Impl Of T Container For List Of T
    Type Item = T

    Function pop(Borrow Mutable self) Returns Option Of Self.Item
        Match self.items.pop()
            Case Some(value)
                Return Some(value)
            Case None
                Return None
        End Match
    End Function
End Impl
";
    compile_vr_warning_free("showcase_d", vr)
}

#[test]
fn compiles_readme_showcase_e_concurrency_channel_spawn_while_let() -> std::io::Result<()> {
    let vr = "\
Public Sub run_worker(jobs: Vec Of String)
    Dim (tx, rx) = Channel()

    Dim handle = Spawn Move Function() Returns usize
        Dim Mutable count: usize = 0
        While Let Ok(job) = rx.recv()
            println!(\"processing: {}\", job)
            count += 1
        End While
        Return count
    End Function

    For job In jobs
        Dim _ = tx.send(job)
    End For
    drop(tx)
    Dim _ = handle.join()
End Sub
";
    compile_vr_warning_free("showcase_e", vr)
}

#[test]
fn compiles_full_control_flow_struct_lit_in_headers_and_async_trait() -> std::io::Result<()> {
    let vr = "\
#[derive(Debug, PartialEq)]
Public Struct Point
    Public x: i32
    Public y: i32
End Struct

#[derive(Debug)]
Public Enum Step
    Done
    Advance(i32)
End Enum

Public Trait AsyncWorker
    Async Function run(Borrow self, input: i32) Returns i32
End Trait

Public Struct Doubler
    factor: i32
End Struct

Impl AsyncWorker For Doubler
    Async Function run(Borrow self, input: i32) Returns i32
        Return input * self.factor
    End Function
End Impl

Public Function exercise_control_flow(items: Borrow [i32]) Returns i32
    Dim Mutable acc: i32 = 0
    If Point { x: 1, y: 2 } == Point { x: 1, y: 2 } Then
        acc += items[0]
    Else If acc > 10 Then
        acc -= 1
    Else
        acc = 0
    End If

    For i In 0..=3
        acc += i
    End For

    Dim Mutable n: i32 = 2
    While n > 0
        acc += n
        n -= 1
    End While

    Dim step = Step::Advance(5)
    Match step
        Case Step::Advance(delta)
            acc += delta
        Case Step::Done
            acc += 0
    End Match

    Dim v = vec![1, 2, 3]
    Return acc + v[0]
End Function
";
    compile_vr_warning_free("full_control_flow", vr)
}

#[test]
fn compiles_external_module_companion_file_with_rustc() -> std::io::Result<()> {
    let helper_vr = "\
Public Function double_val(x: i32) Returns i32
    Return x * 2
End Function
";
    let main_vr = "\
Module helper
Use helper::double_val

Sub main()
    println!(\"{}\", double_val(21))
End Sub
";

    let parsed_helper = parse(helper_vr);
    assert!(parsed_helper.diagnostics.is_empty());
    let lowered_helper = Lowerer::new()
        .lower_module(helper_vr, &parsed_helper.module)
        .map_err(|e| std::io::Error::other(format!("helper lower failed: {:?}", e.diagnostics)))?;

    let parsed_main = parse(main_vr);
    assert!(parsed_main.diagnostics.is_empty());
    let lowered_main = Lowerer::new()
        .lower_module(main_vr, &parsed_main.module)
        .map_err(|e| std::io::Error::other(format!("main lower failed: {:?}", e.diagnostics)))?;

    let temp = TempCompileDir::new("external_mod")?;
    let helper_rs = temp.dir.join("helper.rs");
    let main_rs = temp.dir.join("main.rs");
    let bin_path = temp.dir.join("ext_mod_bin");

    fs::write(&helper_rs, &lowered_helper.rs_source)?;
    fs::write(&main_rs, &lowered_main.rs_source)?;

    let compile = Command::new("rustc")
        .arg("--edition=2021")
        .arg("--crate-type=bin")
        .arg("-D")
        .arg("warnings")
        .arg(&main_rs)
        .arg("-o")
        .arg(&bin_path)
        .output()?;
    assert!(
        compile.status.success(),
        "rustc failed on external module companion file:\nstderr:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );

    let run = Command::new(&bin_path).output()?;
    assert!(run.status.success());
    assert_eq!(String::from_utf8_lossy(&run.stdout), "42\n");
    Ok(())
}
