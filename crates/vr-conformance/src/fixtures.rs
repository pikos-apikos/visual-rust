#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Category {
    C01BorrowScopeAliasing,
    C02ReborrowNll,
    C03TwoPhaseBorrow,
    C04EarlyReturnTryControlFlow,
    C05RaiiDropOrder,
    C06AsyncAwaitDropSend,
    C07ShadowingNamespacesHygiene,
    C08Utf8MultibyteSpans,
    C09MacroExpansionDiagnostics,
    C10GenericsLifetimesHrtb,
    C11UnsupportedRustFailClosed,
    C12FormatterRoundtripStability,
}

impl Category {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::C01BorrowScopeAliasing => "C01_borrow_scope_aliasing",
            Self::C02ReborrowNll => "C02_reborrow_nll",
            Self::C03TwoPhaseBorrow => "C03_two_phase_borrow",
            Self::C04EarlyReturnTryControlFlow => "C04_early_return_try_control_flow",
            Self::C05RaiiDropOrder => "C05_raii_drop_order",
            Self::C06AsyncAwaitDropSend => "C06_async_await_drop_send",
            Self::C07ShadowingNamespacesHygiene => "C07_shadowing_namespaces_hygiene",
            Self::C08Utf8MultibyteSpans => "C08_utf8_multibyte_spans",
            Self::C09MacroExpansionDiagnostics => "C09_macro_expansion_diagnostics",
            Self::C10GenericsLifetimesHrtb => "C10_generics_lifetimes_hrtb",
            Self::C11UnsupportedRustFailClosed => "C11_unsupported_rust_fail_closed",
            Self::C12FormatterRoundtripStability => "C12_formatter_roundtrip_stability",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixtureKind {
    Positive {
        vr_source: &'static str,
        rs_source: &'static str,
        expected_exit_code: i32,
    },
    NegativeCompile {
        vr_source: &'static str,
        rs_source: &'static str,
        expected_code: &'static str,
        error_class: &'static str,
        expected_line: usize,
        expected_col: Option<usize>,
        expected_anchor: &'static str,
        expect_macro_opaque: bool,
    },
    NegativeUnlower {
        rs_source: &'static str,
        expected_token: &'static str,
        error_class: &'static str,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fixture {
    pub id: &'static str,
    pub category: Category,
    pub description: &'static str,
    pub kind: FixtureKind,
}

pub const FIXTURES: &[Fixture] = &[
    // =========================================================================
    // POSITIVE FIXTURES (P01..P11)
    // =========================================================================
    Fixture {
        id: "P01",
        category: Category::C01BorrowScopeAliasing,
        description: "Sequential Using Borrow Mutable scopes followed by Using Borrow read",
        kind: FixtureKind::Positive {
            vr_source: "\
Sub main()
    Dim Mutable values: Vec Of i64 = Vec::new()
    Using Borrow Mutable w1 = values
        w1.push(10)
    End Using
    Using Borrow Mutable w2 = values
        w2.push(25)
    End Using
    Using Borrow view = values
        println!(\"len={} sum={}\", view.len(), view[0] + view[1])
    End Using
End Sub
",
            rs_source: "\
fn main() {
    let mut values: Vec<i64> = Vec::new();
    {
        let w1 = &mut values;
        w1.push(10);
    }
    {
        let w2 = &mut values;
        w2.push(25);
    }
    {
        let view = &values;
        println!(\"len={} sum={}\", view.len(), view[0] + view[1]);
    }
}
",
            expected_exit_code: 0,
        },
    },
    Fixture {
        id: "P02",
        category: Category::C02ReborrowNll,
        description: "Nested Using Borrow Mutable reborrow (*outer) and lifetime shortening",
        kind: FixtureKind::Positive {
            vr_source: "\
Function shorten Of Lifetime a, Lifetime b(
    x: Borrow Lifetime a i32
) Returns Borrow Lifetime b i32
    Where Lifetime a Outlives Lifetime b
    Return x
End Function

Sub main()
    Dim Mutable value: i32 = 10
    Using Borrow Mutable outer = value
        *outer += 5
        Using Borrow Mutable inner = *outer
            *inner += 7
        End Using
        *outer += 3
    End Using
    Dim r = shorten(Borrow value)
    println!(\"val={}\", *r)
End Sub
",
            rs_source: "\
fn shorten<'a, 'b>(x: &'a i32) -> &'b i32
where
    'a: 'b,
{
    return x;
}

fn main() {
    let mut value: i32 = 10;
    {
        let outer = &mut value;
        *outer += 5;
        {
            let inner = &mut *outer;
            *inner += 7;
        }
        *outer += 3;
    }
    let r = shorten(&value);
    println!(\"val={}\", *r);
}
",
            expected_exit_code: 0,
        },
    },
    Fixture {
        id: "P03",
        category: Category::C03TwoPhaseBorrow,
        description: "Two-phase borrow items.push(items.len()) directly and inside Using Borrow Mutable",
        kind: FixtureKind::Positive {
            vr_source: "\
Sub main()
    Dim Mutable items: Vec Of usize = Vec::new()
    items.push(items.len())
    Using Borrow Mutable out = items
        out.push(out.len())
        out.push(out.len())
    End Using
    println!(\"{:?}\", items)
End Sub
",
            rs_source: "\
fn main() {
    let mut items: Vec<usize> = Vec::new();
    items.push(items.len());
    {
        let out = &mut items;
        out.push(out.len());
        out.push(out.len());
    }
    println!(\"{:?}\", items);
}
",
            expected_exit_code: 0,
        },
    },
    Fixture {
        id: "P04",
        category: Category::C04EarlyReturnTryControlFlow,
        description: "Nested For/Match/Using Borrow Mutable with early Return and ? propagation",
        kind: FixtureKind::Positive {
            vr_source: "\
Function validate(n: i32) Returns Result Of i32, String
    If n < 0 Then
        Return Err(String::from(\"neg\"))
    End If
    Return Ok(n * 2)
End Function

Function accumulate(xs: Borrow [i32]) Returns Result Of Vec Of i32, String
    Dim Mutable acc: Vec Of i32 = Vec::new()
    For x In xs
        Using Borrow Mutable out = acc
            Dim v = validate(*x)?
            Match v
                Case 0
                    Return Ok(acc)
                Case _
                    out.push(v)
            End Match
        End Using
    End For
    Return Ok(acc)
End Function

Sub main()
    Dim a = vec![1, 2, 0, 5]
    Dim b = vec![1, -3]
    Dim r1 = accumulate(Borrow a)
    Dim r2 = accumulate(Borrow b)
    println!(\"{:?} {:?}\", r1, r2)
End Sub
",
            rs_source: "\
fn validate(n: i32) -> Result<i32, String> {
    if n < 0 {
        return Err(String::from(\"neg\"));
    }
    return Ok(n * 2);
}

fn accumulate(xs: &[i32]) -> Result<Vec<i32>, String> {
    let mut acc: Vec<i32> = Vec::new();
    for x in xs {
        {
            let out = &mut acc;
            let v = validate(*x)?;
            match v {
                0 => {
                    return Ok(acc);
                }
                _ => {
                    out.push(v);
                }
            }
        }
    }
    return Ok(acc);
}

fn main() {
    let a = vec![1, 2, 0, 5];
    let b = vec![1, -3];
    let r1 = accumulate(&a);
    let r2 = accumulate(&b);
    println!(\"{:?} {:?}\", r1, r2);
}
",
            expected_exit_code: 0,
        },
    },
    Fixture {
        id: "P05",
        category: Category::C05RaiiDropOrder,
        description: "RAII Drop order across nested Using scopes and ? Err propagation from main",
        kind: FixtureKind::Positive {
            vr_source: "\
Struct Guard
    label: Borrow Lifetime static str
End Struct

Impl Drop For Guard
    Sub drop(Borrow Mutable self)
        println!(\"drop:{}\", self.label)
    End Sub
End Impl

Function fail_step() Returns Result Of (), String
    Return Err(String::from(\"boom\"))
End Function

Function main() Returns Result Of (), String
    Dim outer = Guard { label: \"outer\" }
    Dim Mutable log: Vec Of i32 = Vec::new()
    Using Borrow Mutable out = log
        Dim inner = Guard { label: \"inner\" }
        out.push(1)
        Dim _ = inner.label
        fail_step()?
    End Using
    Dim _ = outer.label
    Return Ok(())
End Function
",
            rs_source: "\
struct Guard {
    label: &'static str,
}

impl Drop for Guard {
    fn drop(&mut self) {
        println!(\"drop:{}\", self.label);
    }
}

fn fail_step() -> Result<(), String> {
    return Err(String::from(\"boom\"));
}

fn main() -> Result<(), String> {
    let outer = Guard { label: \"outer\" };
    let mut log: Vec<i32> = Vec::new();
    {
        let out = &mut log;
        let inner = Guard { label: \"inner\" };
        out.push(1);
        let _ = inner.label;
        fail_step()?;
    }
    let _ = outer.label;
    return Ok(());
}
",
            expected_exit_code: 1,
        },
    },
    Fixture {
        id: "P06",
        category: Category::C06AsyncAwaitDropSend,
        description: "Safe std-only block_on with Async Function borrowing across .await and Send bound",
        kind: FixtureKind::Positive {
            vr_source: "\
Use std::future::Future
Use std::task::Context
Use std::task::Poll
Use std::task::Waker

Function block_on Of F(fut: F) Returns F.Output
    Where F Implements Future
    Dim waker = Waker::noop()
    Dim Mutable cx = Context::from_waker(waker)
    Dim Mutable pinned = std::pin::pin!(fut)
    Dim Mutable polls: usize = 0
    While polls < 1000
        Match pinned.as_mut().poll(Borrow Mutable cx)
            Case Poll::Ready(val)
                Return val
            Case Poll::Pending
                polls += 1
        End Match
    End While
    panic!(\"future did not complete\")
End Function

Function require_send Of F(fut: F) Returns F
    Where F Implements Future + Send
    Return fut
End Function

Async Function step(x: i32) Returns i32
    Return x + 1
End Function

Async Function compute(base: Borrow i32) Returns i32
    Dim a = step(*base).await
    Dim b = step(*base + a).await
    Return b
End Function

Sub main()
    Dim seed: i32 = 10
    Dim res = block_on(require_send(compute(Borrow seed)))
    println!(\"async={}\", res)
End Sub
",
            rs_source: "\
use std::future::Future;
use std::task::Context;
use std::task::Poll;
use std::task::Waker;

fn block_on<F>(fut: F) -> F::Output
where
    F: Future,
{
    let waker = Waker::noop();
    let mut cx = Context::from_waker(waker);
    let mut pinned = std::pin::pin!(fut);
    let mut polls: usize = 0;
    while polls < 1000 {
        match pinned.as_mut().poll(&mut cx) {
            Poll::Ready(val) => {
                return val;
            }
            Poll::Pending => {
                polls += 1;
            }
        }
    }
    panic!(\"future did not complete\");
}

fn require_send<F>(fut: F) -> F
where
    F: Future + Send,
{
    return fut;
}

async fn step(x: i32) -> i32 {
    return x + 1;
}

async fn compute(base: &i32) -> i32 {
    let a = step(*base).await;
    let b = step(*base + a).await;
    return b;
}

fn main() {
    let seed: i32 = 10;
    let res = block_on(require_send(compute(&seed)));
    println!(\"async={}\", res);
}
",
            expected_exit_code: 0,
        },
    },
    Fixture {
        id: "P07",
        category: Category::C06AsyncAwaitDropSend,
        description: "Async cancellation drop order: unpolled dropped future vs polled completion",
        kind: FixtureKind::Positive {
            vr_source: "\
Use std::future::Future
Use std::task::Context
Use std::task::Poll
Use std::task::Waker

Struct DropTag
    name: Borrow Lifetime static str
End Struct

Impl Drop For DropTag
    Sub drop(Borrow Mutable self)
        println!(\"tag:{}\", self.name)
    End Sub
End Impl

Function block_on Of F(fut: F) Returns F.Output
    Where F Implements Future
    Dim waker = Waker::noop()
    Dim Mutable cx = Context::from_waker(waker)
    Dim Mutable pinned = std::pin::pin!(fut)
    Dim Mutable polls: usize = 0
    While polls < 1000
        Match pinned.as_mut().poll(Borrow Mutable cx)
            Case Poll::Ready(val)
                Return val
            Case Poll::Pending
                polls += 1
        End Match
    End While
    panic!(\"future did not complete\")
End Function

Async Function tracked(tag: DropTag) Returns i32
    println!(\"polled:{}\", tag.name)
    Return 42
End Function

Sub main()
    Dim unpolled = tracked(DropTag { name: \"cancelled\" })
    std::mem::drop(unpolled)
    Dim done = block_on(tracked(DropTag { name: \"completed\" }))
    println!(\"done={}\", done)
End Sub
",
            rs_source: "\
use std::future::Future;
use std::task::Context;
use std::task::Poll;
use std::task::Waker;

struct DropTag {
    name: &'static str,
}

impl Drop for DropTag {
    fn drop(&mut self) {
        println!(\"tag:{}\", self.name);
    }
}

fn block_on<F>(fut: F) -> F::Output
where
    F: Future,
{
    let waker = Waker::noop();
    let mut cx = Context::from_waker(waker);
    let mut pinned = std::pin::pin!(fut);
    let mut polls: usize = 0;
    while polls < 1000 {
        match pinned.as_mut().poll(&mut cx) {
            Poll::Ready(val) => {
                return val;
            }
            Poll::Pending => {
                polls += 1;
            }
        }
    }
    panic!(\"future did not complete\");
}

async fn tracked(tag: DropTag) -> i32 {
    println!(\"polled:{}\", tag.name);
    return 42;
}

fn main() {
    let unpolled = tracked(DropTag { name: \"cancelled\" });
    std::mem::drop(unpolled);
    let done = block_on(tracked(DropTag { name: \"completed\" }));
    println!(\"done={}\", done);
}
",
            expected_exit_code: 0,
        },
    },
    Fixture {
        id: "P08",
        category: Category::C07ShadowingNamespacesHygiene,
        description: "Shadowing, value/macro namespace separation (vec/format vs vec!/format!), explicit drop",
        kind: FixtureKind::Positive {
            vr_source: "\
#[derive(Debug)]
Enum Kind
    Alpha
    Beta(i32)
End Enum

Sub main()
    Dim x: i32 = 2
    Dim x: i32 = x + 3
    Dim vec: Vec Of i32 = vec![x, x * 2]
    Dim kind = Kind::Beta(vec[1])
    Dim Mutable payload: i32 = 0
    Match kind
        Case Kind::Alpha
            payload += 1
        Case Kind::Beta(n)
            payload += n
    End Match
    Dim format: String = format!(\"{}:{}\", payload, vec[0])
    println!(\"{} {:?}\", format, Kind::Alpha)
    std::mem::drop(format)
End Sub
",
            rs_source: "\
#[derive(Debug)]
enum Kind {
    Alpha,
    Beta(i32),
}

fn main() {
    let x: i32 = 2;
    let x: i32 = x + 3;
    let vec: Vec<i32> = vec![x, x * 2];
    let kind = Kind::Beta(vec[1]);
    let mut payload: i32 = 0;
    match kind {
        Kind::Alpha => {
            payload += 1;
        }
        Kind::Beta(n) => {
            payload += n;
        }
    }
    let format: String = format!(\"{}:{}\", payload, vec[0]);
    println!(\"{} {:?}\", format, Kind::Alpha);
    std::mem::drop(format);
}
",
            expected_exit_code: 0,
        },
    },
    Fixture {
        id: "P09",
        category: Category::C08Utf8MultibyteSpans,
        description: "Materialized UTF-8 identifiers and multibyte string literals preserved across round-trip",
        kind: FixtureKind::Positive {
            vr_source: "\
Sub main()
    Dim \u{6F22}\u{5B57}: Borrow Lifetime static str = \"caf\u{00E9} \u{6F22}\u{5B57} \u{1F600}\"
    println!(\"chars={} bytes={}\", \u{6F22}\u{5B57}.chars().count(), \u{6F22}\u{5B57}.len())
End Sub
",
            rs_source: "\
fn main() {
    let \u{6F22}\u{5B57}: &'static str = \"caf\u{00E9} \u{6F22}\u{5B57} \u{1F600}\";
    println!(\"chars={} bytes={}\", \u{6F22}\u{5B57}.chars().count(), \u{6F22}\u{5B57}.len());
}
",
            expected_exit_code: 0,
        },
    },
    Fixture {
        id: "P10",
        category: Category::C10GenericsLifetimesHrtb,
        description: "Generic lifetime+Where bounds and parenthesized nested Option Of (Result Of i32, String)",
        kind: FixtureKind::Positive {
            vr_source: "\
Function longest Of Lifetime a, T(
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

Function unwrap_nested(v: Option Of (Result Of i32, String)) Returns i32
    Match v
        Case Some(Ok(n))
            Return n
        Case Some(Err(_))
            Return -1
        Case None
            Return 0
    End Match
End Function

Sub main()
    Dim top = longest(Borrow 14, Borrow 99)
    Dim a = unwrap_nested(Some(Ok(*top)))
    Dim b = unwrap_nested(Some(Err(String::from(\"e\"))))
    Dim c = unwrap_nested(None)
    println!(\"{} {} {}\", a, b, c)
End Sub
",
            rs_source: "\
fn longest<'a, T>(first: &'a T, second: &'a T) -> &'a T
where
    T: PartialOrd,
    T: 'a,
{
    if first >= second {
        return first;
    } else {
        return second;
    }
}

fn unwrap_nested(v: Option<Result<i32, String>>) -> i32 {
    match v {
        Some(Ok(n)) => {
            return n;
        }
        Some(Err(_)) => {
            return -1;
        }
        None => {
            return 0;
        }
    }
}

fn main() {
    let top = longest(&14, &99);
    let a = unwrap_nested(Some(Ok(*top)));
    let b = unwrap_nested(Some(Err(String::from(\"e\"))));
    let c = unwrap_nested(None);
    println!(\"{} {} {}\", a, b, c);
}
",
            expected_exit_code: 0,
        },
    },
    Fixture {
        id: "P11",
        category: Category::C12FormatterRoundtripStability,
        description: "Omnibus runnable fixture: docs, attrs, Struct/Enum/Trait/Impl, struct-lit If, ranges, closures, Using Borrow, async trait",
        kind: FixtureKind::Positive {
            vr_source: "\
//! Module doc for omnibus fixture

/// Point struct doc
#[derive(Debug, PartialEq, Eq)]
Struct Point
    /// x coordinate
    x: i32
    y: i32
End Struct

/// Async trait doc
#[allow(dead_code)]
Trait AsyncScorer
    Async Function score(Borrow self, n: i32) Returns i32
End Trait

Impl AsyncScorer For Point
    Async Function score(Borrow self, n: i32) Returns i32
        Return self.x + self.y + n
    End Function
End Impl

Sub main()
    Dim Mutable nums: Vec Of i32 = Vec::new()
    For i In 1..=3
        Using Borrow Mutable out = nums
            out.push(i)
        End Using
    End For
    Dim sum: i32 = nums.iter().copied().map(Function(n) => n * 2).sum()
    Dim Mutable count: i32 = 0
    nums.iter().for_each(Sub(n)
        If *n > 1 Then
            count += 1
        End If
    End Sub)
    If Point { x: 1, y: 2 } == Point { x: 1, y: 2 } Then
        println!(\"sum={} count={}\", sum, count)
    End If
End Sub
",
            rs_source: "\
//! Module doc for omnibus fixture

/// Point struct doc
#[derive(Debug, PartialEq, Eq)]
struct Point {
    /// x coordinate
    x: i32,
    y: i32,
}

#[allow(async_fn_in_trait)]
/// Async trait doc
#[allow(dead_code)]
trait AsyncScorer {
    async fn score(&self, n: i32) -> i32;
}

impl AsyncScorer for Point {
    async fn score(&self, n: i32) -> i32 {
        return self.x + self.y + n;
    }
}

fn main() {
    let mut nums: Vec<i32> = Vec::new();
    for i in 1..=3 {
        {
            let out = &mut nums;
            out.push(i);
        }
    }
    let sum: i32 = nums.iter().copied().map(|n| n * 2).sum();
    let mut count: i32 = 0;
    nums.iter().for_each(|n| {
        if *n > 1 {
            count += 1;
        }
    });
    if (Point { x: 1, y: 2 } == Point { x: 1, y: 2 }) {
        println!(\"sum={} count={}\", sum, count);
    }
}
",
            expected_exit_code: 0,
        },
    },
    // =========================================================================
    // NEGATIVE COMPILE-REJECT FIXTURES (N01..N08)
    // =========================================================================
    Fixture {
        id: "N01",
        category: Category::C01BorrowScopeAliasing,
        description: "E0502: immutable borrow live while mutable borrow occurs",
        kind: FixtureKind::NegativeCompile {
            vr_source: "\
Public Sub bad_alias()
    Dim Mutable v: Vec Of i32 = Vec::new()
    Dim view = Borrow v
    v.push(1)
    Dim _ = view.len()
End Sub
",
            rs_source: "\
pub fn bad_alias() {
    let mut v: Vec<i32> = Vec::new();
    let view = &v;
    v.push(1);
    let _ = view.len();
}
",
            expected_code: "E0502",
            error_class: "borrow_aliasing_immut_mut",
            expected_line: 4,
            expected_col: Some(5),
            expected_anchor: "v",
            expect_macro_opaque: false,
        },
    },
    Fixture {
        id: "N02",
        category: Category::C01BorrowScopeAliasing,
        description: "E0499: two simultaneous Borrow Mutable borrows",
        kind: FixtureKind::NegativeCompile {
            vr_source: "\
Public Sub bad_double_mut()
    Dim Mutable v: Vec Of i32 = Vec::new()
    Dim m1 = Borrow Mutable v
    Dim m2 = Borrow Mutable v
    m1.push(1)
    m2.push(2)
End Sub
",
            rs_source: "\
pub fn bad_double_mut() {
    let mut v: Vec<i32> = Vec::new();
    let m1 = &mut v;
    let m2 = &mut v;
    m1.push(1);
    m2.push(2);
}
",
            expected_code: "E0499",
            error_class: "borrow_double_mutable",
            expected_line: 4,
            expected_col: None,
            expected_anchor: "v",
            expect_macro_opaque: false,
        },
    },
    Fixture {
        id: "N03",
        category: Category::C01BorrowScopeAliasing,
        description: "E0597: dangling reference to local stored into outer lifetime parameter",
        kind: FixtureKind::NegativeCompile {
            vr_source: "\
Public Sub dangling Of Lifetime a(slot: Borrow Mutable Option Of (Borrow Lifetime a i32))
    Dim local: i32 = 42
    *slot = Some(Borrow local)
End Sub
",
            rs_source: "\
pub fn dangling<'a>(slot: &mut Option<&'a i32>) {
    let local: i32 = 42;
    *slot = Some(&local);
}
",
            expected_code: "E0597",
            error_class: "dangling_local_reference",
            expected_line: 3,
            expected_col: None,
            expected_anchor: "local",
            expect_macro_opaque: false,
        },
    },
    Fixture {
        id: "N04",
        category: Category::C02ReborrowNll,
        description: "E0596: Using Borrow Mutable through shared Borrow i32",
        kind: FixtureKind::NegativeCompile {
            vr_source: "\
Public Sub bad_reborrow(x: Borrow i32)
    Using Borrow Mutable m = *x
        *m += 1
    End Using
End Sub
",
            rs_source: "\
pub fn bad_reborrow(x: &i32) {
    {
        let m = &mut *x;
        *m += 1;
    }
}
",
            expected_code: "E0596",
            error_class: "mutable_borrow_of_shared_ref",
            expected_line: 2,
            expected_col: None,
            expected_anchor: "x",
            expect_macro_opaque: false,
        },
    },
    Fixture {
        id: "N05",
        category: Category::C04EarlyReturnTryControlFlow,
        description: "E0277: ? conversion failure inside Using Borrow Mutable",
        kind: FixtureKind::NegativeCompile {
            vr_source: "\
Public Function bad_try(x: Result Of i32, i32) Returns i32
    Dim Mutable buf: Vec Of i32 = Vec::new()
    Using Borrow Mutable out = buf
        Dim v = x?
        out.push(v)
    End Using
    Return 0
End Function
",
            rs_source: "\
pub fn bad_try(x: Result<i32, i32>) -> i32 {
    let mut buf: Vec<i32> = Vec::new();
    {
        let out = &mut buf;
        let v = x?;
        out.push(v);
    }
    return 0;
}
",
            expected_code: "E0277",
            error_class: "try_operator_incompatible_return",
            expected_line: 4,
            expected_col: Some(18),
            expected_anchor: "?",
            expect_macro_opaque: false,
        },
    },
    Fixture {
        id: "N06",
        category: Category::C06AsyncAwaitDropSend,
        description: "E0277: non-Send Rc<i32> held across .await checked by require_send",
        kind: FixtureKind::NegativeCompile {
            vr_source: "\
Use std::future::Future
Use std::rc::Rc

Function require_send Of F(fut: F) Returns F
    Where F Implements Future + Send
    Return fut
End Function

Async Function noop() Returns i32
    Return 1
End Function

Async Function not_send() Returns i32
    Dim rc = Rc::new(7)
    Dim v = noop().await
    Return *rc + v
End Function

Public Sub check_send()
    Dim _ = require_send(not_send())
End Sub
",
            rs_source: "\
use std::future::Future;
use std::rc::Rc;

fn require_send<F>(fut: F) -> F
where
    F: Future + Send,
{
    return fut;
}

async fn noop() -> i32 {
    return 1;
}

async fn not_send() -> i32 {
    let rc = Rc::new(7);
    let v = noop().await;
    return *rc + v;
}

pub fn check_send() {
    let _ = require_send(not_send());
}
",
            expected_code: "E0277",
            error_class: "non_send_across_await",
            expected_line: 20,
            expected_col: None,
            expected_anchor: "not_send()",
            expect_macro_opaque: false,
        },
    },
    Fixture {
        id: "N07",
        category: Category::C08Utf8MultibyteSpans,
        description: "E0308: multibyte UTF-8 line verifying exact 1-based Unicode-scalar column mapping",
        kind: FixtureKind::NegativeCompile {
            // Line 2: "    Dim \u{6F22}\u{5B57}: i32 = \"caf\u{00E9}\""
            // Scalars before '"': 4 spaces + "Dim " (4) + 2 CJK + ": i32 = " (8) = 18 -> '"' is col 19!
            vr_source: "\
Public Sub bad_utf8()
    Dim \u{6F22}\u{5B57}: i32 = \"caf\u{00E9}\"
    Dim _ = \u{6F22}\u{5B57}
End Sub
",
            rs_source: "\
pub fn bad_utf8() {
    let \u{6F22}\u{5B57}: i32 = \"caf\u{00E9}\";
    let _ = \u{6F22}\u{5B57};
}
",
            expected_code: "E0308",
            error_class: "utf8_multibyte_type_mismatch",
            expected_line: 2,
            expected_col: Some(19),
            expected_anchor: "\"caf\u{00E9}\"",
            expect_macro_opaque: false,
        },
    },
    Fixture {
        id: "N08",
        category: Category::C09MacroExpansionDiagnostics,
        description: "E0425 inside opaque println! maps to call site with macro note and no suggestion",
        kind: FixtureKind::NegativeCompile {
            vr_source: "\
Public Sub bad_macro()
    Dim value: i32 = 1
    println!(\"{}\", vlaue)
    Dim _ = value
End Sub
",
            rs_source: "\
pub fn bad_macro() {
    let value: i32 = 1;
    println!(\"{}\", vlaue);
    let _ = value;
}
",
            expected_code: "E0425",
            error_class: "macro_expansion_unresolved_ident",
            expected_line: 3,
            expected_col: Some(5),
            expected_anchor: "println!(\"{}\", vlaue)",
            expect_macro_opaque: true,
        },
    },
    // =========================================================================
    // NEGATIVE FAIL-CLOSED UNLOWER FIXTURES (U01..U11)
    // =========================================================================
    Fixture {
        id: "U01",
        category: Category::C11UnsupportedRustFailClosed,
        description: "Fail-closed VR3001 on unsafe fn and unsafe block",
        kind: FixtureKind::NegativeUnlower {
            rs_source: "pub unsafe fn danger() { unsafe {} }\n",
            expected_token: "unsafe",
            error_class: "unsupported_unsafe",
        },
    },
    Fixture {
        id: "U02",
        category: Category::C11UnsupportedRustFailClosed,
        description: "Fail-closed VR3001 on *const / *mut raw pointers",
        kind: FixtureKind::NegativeUnlower {
            rs_source: "pub fn raw_ptr(p: *const i32, q: *mut i32) { let _ = (p, q); }\n",
            expected_token: "*",
            error_class: "unsupported_raw_pointer",
        },
    },
    Fixture {
        id: "U03",
        category: Category::C11UnsupportedRustFailClosed,
        description: "Fail-closed VR3001 on std::arch::asm! inline assembly",
        kind: FixtureKind::NegativeUnlower {
            rs_source: "pub fn inline_asm() {\n    std::arch::asm!(\"nop\");\n}\n",
            expected_token: "std::arch::asm!(\"nop\")",
            error_class: "unsupported_inline_asm",
        },
    },
    Fixture {
        id: "U04",
        category: Category::C11UnsupportedRustFailClosed,
        description: "Fail-closed VR3001 on extern \"C\" block",
        kind: FixtureKind::NegativeUnlower {
            rs_source: "extern \"C\" { fn puts(s: *const u8) -> i32; }\n",
            expected_token: "extern",
            error_class: "unsupported_extern",
        },
    },
    Fixture {
        id: "U05",
        category: Category::C11UnsupportedRustFailClosed,
        description: "Fail-closed VR3001 on nested pub mod inner",
        kind: FixtureKind::NegativeUnlower {
            rs_source: "pub mod inner {}\n",
            expected_token: "mod",
            error_class: "unsupported_mod",
        },
    },
    Fixture {
        id: "U06",
        category: Category::C11UnsupportedRustFailClosed,
        description: "Fail-closed VR3001 on const generic struct Buf<const N: usize>",
        kind: FixtureKind::NegativeUnlower {
            rs_source: "pub struct Buf<const N: usize> { len: usize }\n",
            expected_token: "const",
            error_class: "unsupported_const_generic",
        },
    },
    Fixture {
        id: "U07",
        category: Category::C11UnsupportedRustFailClosed,
        description: "Fail-closed VR3001 on &dyn std::fmt::Display trait object",
        kind: FixtureKind::NegativeUnlower {
            rs_source: "pub fn show(d: &dyn std::fmt::Display) { let _ = d; }\n",
            expected_token: "dyn",
            error_class: "unsupported_dyn_trait",
        },
    },
    Fixture {
        id: "U08",
        category: Category::C11UnsupportedRustFailClosed,
        description: "Fail-closed VR3001 on impl std::fmt::Debug return type",
        kind: FixtureKind::NegativeUnlower {
            rs_source: "pub fn make() -> impl std::fmt::Debug { return 1; }\n",
            expected_token: "impl",
            error_class: "unsupported_impl_trait",
        },
    },
    Fixture {
        id: "U09",
        category: Category::C04EarlyReturnTryControlFlow,
        description: "Fail-closed VR3001 on break inside for loop",
        kind: FixtureKind::NegativeUnlower {
            rs_source: "pub fn stop() { for i in 0..5 { if i == 2 { break; } } }\n",
            expected_token: "break",
            error_class: "unsupported_break",
        },
    },
    Fixture {
        id: "U10",
        category: Category::C04EarlyReturnTryControlFlow,
        description: "Fail-closed VR3001 on continue inside for loop",
        kind: FixtureKind::NegativeUnlower {
            rs_source: "pub fn skip() { for i in 0..5 { if i == 2 { continue; } } }\n",
            expected_token: "continue",
            error_class: "unsupported_continue",
        },
    },
    Fixture {
        id: "U11",
        category: Category::C10GenericsLifetimesHrtb,
        description: "Fail-closed VR3001 on HRTB where for<'a> F: Fn(&'a str) -> &'a str",
        kind: FixtureKind::NegativeUnlower {
            rs_source: "pub fn apply<F>(f: F) where for<'a> F: Fn(&'a str) -> &'a str { let _ = f; }\n",
            expected_token: "for",
            error_class: "unsupported_hrtb",
        },
    },
];
