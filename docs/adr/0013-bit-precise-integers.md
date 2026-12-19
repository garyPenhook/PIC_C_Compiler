# ADR 0013 — Bit-precise integers, `_BitInt(N)`

Status: accepted 2026-12-17

## Context
C23 adds `_BitInt(N)` and `unsigned _BitInt(N)` (6.2.5.2): integers of exactly N bits, with `5wb` and `5uwb` constants
(6.4.4.1). They differ from the standard integers in three ways: they are never promoted (6.3.1.1p2), so `_BitInt(3) + _BitInt(3)` is a
`_BitInt(3)` that wraps at 3 bits when unsigned; of two operands the one of greater width decides the type of the result, the
standard type when the widths are equal (6.3.1.8); and they are types of their own for `_Generic` and for compatibility.
`BITINT_MAXWIDTH` must be at least the width of `unsigned long long`, 64, for a conforming implementation.

The back ends (PIC18, PIC16, dsPIC33) know integers of 8, 16, 24 and 32 bits (and `long long` through library calls). Teaching
each of them an N-bit integer, with masking and sign extension after every operation, would be three copies of the same work.

## Decision
* `CTy::BitInt(n, signed)` is a type of the front end only. It is held in the smallest of 8, 16, 24 and 32 bits that has room
  (the *container*), and what it holds is always the value: sign-extended if signed, zero-extended if not. `sizeof` is the size
  of the container; the code generator and the library see an ordinary integer of that width.
* An operation is done in the container, as the integer of that width and signedness, and its result is wrapped to N bits
  again: an unsigned one by a mask, a signed one by shifting the sign bit up and back down (`bitint_tag`). Nothing else changes
  from one operation to the next, so every existing integer operation, constant fold and IR node is used as it is.
* Conversions to a `_BitInt` convert to the container and wrap; conversions from one take the container as the source. A
  constant is wrapped at N bits at once (and `W-OVERFLOW` is given where a conversion warns elsewhere).
* The type of a binary operation follows 6.3.1.8: the standard operand is promoted first, a `_BitInt` is not; the wider decides
  the width; the standard type wins an equal width; mixed signs give the unsigned type if it is at least as wide, else the signed.
  Floating, `long long`, complex and pointer operands take the `_BitInt` as the integer of its container.
* `5wb` has the signed type just wide enough for the value and its sign bit, `5uwb` the unsigned one just wide enough for the value.
* **`BITINT_MAXWIDTH` is 32, not 64.** `_BitInt(33)` and wider are `E-UNSUPPORTED`, naming the limit.
* A bit-field of a `_BitInt` type is allowed, at most N bits wide: the member is a `_BitInt` of the field's width. `printf` has no `%wN` conversion.

## Why not
* A `_BitInt` as the standard type that holds it, with a mask after each store, gives wrong types to `_Generic` and `sizeof`, and
  `_BitInt(3)` would promote, which is the one thing it must not do.
* Widths 33 to 64 would hold the value in a `long long`, which is a structure of the library (`src/ll.rs`) and not an integer of the
  IR; every operation would be a call and the wrapping a second call. The container scheme works for them in principle, but each
  of `ll_arith`, `ll_convert` and the shifts needs the wrap, and nothing a PIC program does with a bit-precise integer needs
  them yet. Raising the limit to 64 is the work of those three functions and a test; nothing in this record depends on 32.

## Consequences
`_BitInt` of 32 bits or fewer works in arithmetic, comparisons, shifts, `++`, compound assignment, conversions, parameters,
results, arrays, structure members, `switch`, `constexpr`, `auto`, `typeof` and `_Generic`, with no change to the back ends.
The compiler does not claim C23 conformance for this feature: `BITINT_MAXWIDTH` is below what the standard asks.
