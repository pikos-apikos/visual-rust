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
        .arg("2024")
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
        .arg("--edition=2024")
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

#[test]
fn compiles_wave4a_bitwise_labels_let_chains_patterns_value_if_and_closures() -> std::io::Result<()>
{
    let vr = "\
Public Function wave4a_demo(
    (a, b): (u32, u32),
    Mutable acc: u32,
    opt: Option Of u32,
    bytes: Borrow [u8],
    Mutable cb: Impl FnMut(u32) Returns bool
) Returns u32
    acc |= (a << 2) & 0xFF
    acc ^= b >> 1
    acc &= 0xFFFF
    acc <<= 1
    acc >>= 1

    Dim Some(base) = opt Else
        Return 0
    End Dim

    'scan: Loop
        If base > 0 && Let Some(first) = bytes.first() && *first >= b'0' Then
            Match *first
                Case b'0'..=b'9' | b'a'..=b'f'
                    acc += 1
                Case _
                    Break 'scan
            End Match
        End If
        Dim step = If acc > 0 Then
            Dim doubled = acc * 2
            Yield doubled
        Else
            Yield 1
        End If
        If !cb(step) Then
            Break 'scan
        End If
        Continue 'scan
    End Loop

    Dim count = bytes.iter().filter(Function(Borrow Borrow ch) => ch >= b'0' && ch <= b'9').count() As u32
    Dim mapped = (Function(x: u32)
        Dim y = x + count
        Yield y
    End Function)(acc)
    Return mapped + (If count > 0 Then 1 Else 2 End If)
End Function
";
    compile_vr_warning_free("wave4a_demo", vr)
}

#[test]
fn compiles_wave4a_review_regressions_with_rustc() -> std::io::Result<()> {
    let vr = "\
Public Struct Flag
    Public ok: bool
End Struct

Public Function review_regressions(
    opt: Option Of u32,
    Mutable acc: u32,
    a: bool,
    b: bool,
    _: i32,
    Borrow r: Borrow i32,
    (p, q): (i32, i32)
) Returns i32
    Dim nested_if = If a Then
        Yield If b Then 1 Else 2 End If
    Else
        Yield 3
    End If
    Dim else_nested = If a Then
        Yield 1
    Else
        Yield If b Then 2 Else 3 End If
    End If
    Dim Some(v) = If a Then Some(1) Else None End If Else
        Return 0
    End Dim
    If (Flag { ok: true }.ok || false) && Let Some(u) = opt Then
        acc |= u
    End If
    Match r
        Case 0
            acc &= 0xFF
            acc |= 0x01
            acc ^= 0x02
            acc <<= 1
            acc >>= 1
        Case _
            Dim _ = 0
    End Match
    Block
        Dim _ = acc
    End Block
    Return nested_if + else_nested + v + p + q
End Function
";
    compile_vr_warning_free("wave4a_review_regressions", vr)
}

#[test]
fn compiles_wave4b_value_match_block_uninit_dim_turbofish_struct_update_and_macros()
-> std::io::Result<()> {
    let vr = "\
Public Struct Opts
    Public a: i32
    Public b: i32
End Struct

Public Const SEED: i32 = Block
    Dim x: i32 = 3
    Yield x * 2
End Block

Public Function wave4b_demo(s: Borrow str, opt: Option Of i32, base: Opts) Returns i32
    Dim parsed: i32
    parsed = s.parse::<i32>().unwrap_or(0)
    Dim Mutable list = Vec::<i32>::new()
    list.push(parsed)
    Dim sum = list.iter().copied().sum::<i32>()

    Dim m = Match opt
        Case Some(v)
            Dim t = v + sum
            Yield t
        Case None => Match sum
            Case 0 => SEED
            Case n => n
        End Match
    End Match

    Dim Some(val) = Match m
        Case 0 => None
        Case v => Some(v)
    End Match Else
        Return 0
    End Dim

    Dim Some(val2) = 'blk: Block
        If val > 100 Then
            Break 'blk Some(100)
        End If
        Yield Some(val)
    End Block Else
        Return 0
    End Dim

    Dim r = Opts { a: val2, ..base }
    Dim Borrow Some(n) = Borrow Match r.a
        Case 0 => None
        Case k => Some(k)
    End Match Else
        Return 0
    End Dim
    thread_local! {
        static BONUS: std::cell::Cell<i32> = const { std::cell::Cell::new(1) };
    }
    Return n + r.b + BONUS.with(Function(c) => c.get())
End Function
";
    compile_vr_warning_free("wave4b_demo", vr)
}

#[test]
fn compiles_wave4c_types_local_items_inline_mod_and_assoc_binding() -> std::io::Result<()> {
    let vr = "\
Public Const BITS: usize = 2
Public Const BASE: usize = 3

Public Type Callback = Box Of Dyn FnMut(i32) Returns i32
#[allow(type_alias_bounds)]
Public Type Tagged Of T Where T Implements Clone = (T, usize)

Public Struct Table
    Public slots: [u8; 1 << BITS]
    Public extra: [u8; BASE + 1]
End Struct

Impl Table
    Public Const Function new() Returns Self
        Return Self { slots: [0; 1 << BITS], extra: [1; BASE + 1] }
    End Function

    Public Const Sub noop()
    End Sub
End Impl

Public Const Function table_size() Returns usize
    Return 1 << BITS
End Function

Public Function diverge() Returns !
    panic!(\"unreachable\")
End Function

Public Function collect_sum Of T, S(prefix: S, items: Impl IntoIterator Of Item = i32, seed: T, cb: Option Of Borrow Mutable Dyn FnMut(i32)) Returns Tagged Of String Where T Implements Clone + Default, S Implements AsRef Of str
    Use std::string::String As StrBuf
    Const OFFSET: i32 = 1
    Static SEP: Borrow Lifetime static str = \":\"
    Dim _ = seed.clone()
    Dim Mutable acc = OFFSET
    For n In items
        acc += n
    End For
    If Let Some(f) = cb Then
        f(acc)
    End If
    Dim pair = (acc, 99)
    Dim (first, ..) = pair
    Dim out: StrBuf = format!(\"{}{}{}\", prefix.as_ref(), SEP, first)
    Return (out, table_size())
End Function

Public Module helpers Block
    Public Function make_cb() Returns super::Callback
        Return Box::new(Function(x: i32) => x + 1)
    End Function
End Module
";
    compile_vr_warning_free("wave4c_demo", vr)
}

#[test]
fn compiles_security_hardening_m2_cast_let_else_and_brace_macro() -> std::io::Result<()> {
    let vr = "\
#[derive(PartialEq, Eq)]
Public Struct BoxedVal
    Public v: u32
End Struct

Public Function m2_demo(a: u32, b: u32, c: u32) Returns u32
    Dim shifted = a As u32 << 1
    Dim cmp = a + b As u32 < c
    Dim true = BoxedVal { v: 1 } == BoxedVal { v: shifted } Else
        Return 0
    End Dim
    Dim _ = vec! { 1, 2, 3 }
    If cmp Then
        Return shifted
    End If
    Return shifted + 1
End Function
";
    compile_vr_warning_free("sec_hardening_m2", vr)
}
