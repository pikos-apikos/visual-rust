# Visual Rust (.vr) Few-Shot Reference Examples

## Example 1: Structs, Enums, Match & Basic Functions

```vr
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
Public Enum TempBand
    Freezing
    Mild
    Hot
End Enum

Public Function classify_celsius(temp_c: i32) Returns TempBand
    If temp_c <= 0 Then
        Return TempBand::Freezing
    Else If temp_c < 28 Then
        Return TempBand::Mild
    Else
        Return TempBand::Hot
    End If
End Function

Public Function band_code(band: TempBand) Returns u8
    Match band
        Case TempBand::Freezing
            Return 0
        Case TempBand::Mild
            Return 1
        Case TempBand::Hot
            Return 2
    End Match
End Function
```

## Example 2: Mutable Borrow Scope with Using Borrow

```vr
Public Function append_and_tag(items: Vec Of String, suffix: Borrow str) Returns (Vec Of String, usize)
    Dim Mutable buf: Vec Of String = items
    Using Borrow Mutable handle = buf
        handle.push(suffix.to_string())
    End Using
    Dim Mutable total: usize = 0
    Using Borrow view = buf
        total = view.len()
    End Using
    Return (buf, total)
End Function
```

## Example 3: Lifetimes, Traits, Associated Types & Generics

```vr
Public Trait Measurable
    Type Metric
    Function measure(Borrow self) Returns Self.Metric
End Trait

Public Struct Meter Of T
    Public reading: T
End Struct

Impl Of T Measurable For Meter Of T Where T Implements Copy
    Type Metric = T

    Function measure(Borrow self) Returns Self.Metric
        Return self.reading
    End Function
End Impl

Public Function pick_first Of Lifetime a, T(alpha: Borrow Lifetime a T, beta: Borrow Lifetime a T) Returns Borrow Lifetime a T
Where T Implements PartialEq
    If alpha == beta Then
        Return alpha
    End If
    Return alpha
End Function
```

## Example 4: Iterators, Closures, Channels & Async

```vr
Public Function double_odds(nums: Borrow [i32]) Returns Vec Of i32
    Dim out: Vec Of i32 = nums
        .iter()
        .filter(Function(n) => (*n % 2) != 0)
        .map(Function(n) => *n * 2)
        .collect()
    Return out
End Function

Public Function relay_total(values: Vec Of i32) Returns i32
    Dim (tx, rx) = Channel(2)
    Dim worker = Spawn Move Function() Returns i32
        Dim Mutable acc: i32 = 0
        While Let Some(v) = rx.recv().ok()
            acc += v
        End While
        Return acc
    End Function
    For v In values
        Dim _ = tx.send(v)
    End For
    drop(tx)
    Return worker.join().unwrap_or(0)
End Function
```
