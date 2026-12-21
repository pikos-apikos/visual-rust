# Visual Rust (.vr) Few-Shot Examples (v0.2, Task-Disjoint)

These four standalone examples illustrate idiomatic Visual Rust syntax (including Wave 3 features) on unrelated domains.

## Example 1: Dual Lifetimes, `Using Borrow Mutable`, and Checked Arithmetic

```vr
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
Public Struct SpanPair Of Lifetime a, Lifetime b
    Public left: Borrow Lifetime a [i32]
    Public right: Borrow Lifetime b [i32]
End Struct

Public Function pick_heavier Of Lifetime a, Lifetime b(
    pair: Borrow SpanPair Of Lifetime a, Lifetime b
) Returns Borrow Lifetime b [i32]
    Where Lifetime a Outlives Lifetime b
    Dim s1: i32 = pair.left.iter().copied().sum()
    Dim s2: i32 = pair.right.iter().copied().sum()
    If s1 >= s2 Then
        Return pair.left
    Else
        Return pair.right
    End If
End Function

Public Function bump_first(buf: Borrow Mutable Vec Of i32, inc: i32) Returns Option Of i32
    Using Borrow Mutable slot = *buf
        If slot.is_empty() Then
            Return None
        End If
        Match slot[0].checked_add(inc)
            Case Some(v)
                slot[0] = v
            Case None
                Return None
        End Match
    End Using
    Using Borrow view = *buf
        Return Some(view[0])
    End Using
End Function
```

## Example 2: `Impl Fn` / `Impl FnMut` and Closure Parameter Patterns

```vr
Public Function transform_tuples(
    pairs: Borrow [(i32, i32)],
    f: Impl Fn(i32) Returns i32
) Returns Vec Of i32
    Return pairs
        .iter()
        .map(Function(Borrow (lo, hi)) => f(lo) + f(hi))
        .collect()
End Function

Public Function make_stepper(initial: i64, stride: i64) Returns Impl FnMut(i64) Returns i64
    Dim Mutable cur: i64 = initial
    Return Move Function(ticks: i64) Returns i64
        cur += ticks * stride
        Return cur
    End Function
End Function
```

## Example 3: Trait with Associated Types and `While Let` Loop

```vr
Public Trait Decoder
    Type Token
    Function decode_one(Borrow self, raw: u8) Returns Option Of Self.Token
End Trait

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
Public Struct AsciiFlag
End Struct

Impl Decoder For AsciiFlag
    Type Token = bool

    Function decode_one(Borrow self, raw: u8) Returns Option Of Self.Token
        Match raw
            Case 0u8
                Return Some(false)
            Case 1u8
                Return Some(true)
            Case _
                Return None
        End Match
    End Function
End Impl

Public Function drain_decoded Of D(
    dec: Borrow D,
    bytes: Borrow [u8]
) Returns Vec Of D.Token
    Where D Implements Decoder
    Dim Mutable queue: Vec Of u8 = bytes.iter().copied().rev().collect()
    Dim Mutable out: Vec Of D.Token = Vec::new()
    While Let Some(b) = queue.pop()
        Match dec.decode_one(b)
            Case Some(tok)
                out.push(tok)
            Case None
                Dim _ = 0
        End Match
    End While
    Return out
End Function
```

## Example 4: Recursive `Box Of` Enum and Generic Owned Wrapper

```vr
#[derive(Debug, Clone, PartialEq, Eq)]
Public Enum TreeNode
    Leaf(i64)
    Branch(Box Of TreeNode, Box Of TreeNode)
End Enum

Public Function tree_sum(node: Borrow TreeNode) Returns i64
    Match node
        Case TreeNode::Leaf(v)
            Return *v
        Case TreeNode::Branch(l, r)
            Return tree_sum(l) + tree_sum(r)
    End Match
End Function

#[derive(Debug, Clone, PartialEq, Eq)]
Public Struct Holder Of T
    Public data: Vec Of T
End Struct

Impl Of T Holder Of T
    Public Function empty() Returns Self
        Return Holder { data: Vec::new() }
    End Function

    Public Function map_all Of U(self, f: Impl Fn(T) Returns U) Returns Vec Of U
        Return self.data.into_iter().map(f).collect()
    End Function
End Impl
```
