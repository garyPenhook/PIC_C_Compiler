# ADR 0005 — 64-bit integers: required, done in the front end (D5)

Status: accepted 2026-12-01; revised 2026-12-02 (built, without a 64-bit IR width)

## Context
C99 and C11 both require `long long` of at least 64 bits and the 64-bit `<stdint.h>` types.
The IR width model is 8/16/24/32 with a `u32` mask, used by three code generators.

## Decision
`long long` and `unsigned long long` are an eight-byte object (low word first) that the front end treats as a built-in
structure for storage: it is copied with `St::Copy`, passed in two words, returned through a hidden address, and sits in arrays
and structures. Its arithmetic is done by C routines in `include/__ll.h`, which the front end puts in front of a program that has
`long long` in it (as it does `include/__float.h` for floating point). A value that is not a constant lives in a hidden
eight-byte temporary, and an operator calls a routine with the addresses of its operands and of a fresh temporary. A constant is
folded by the compiler in 128-bit arithmetic and stored only when a routine needs its bytes. Conversions to and from the other
integers are a routine call (to) or a read of the low word (from); to and from `float`, routines in the same library.

The back end is not changed. The earlier plan, a 64-bit width in the IR, would have touched the three code generators, the
peephole passes, for a type whose operations are slow on an 8-bit core in any case.

## Consequences
* A 64-bit operation costs a call and some copying. A program that does not use the type pays nothing.
* A call that returns a 64-bit value copies the result out of the callee's destination at once. In a recursion cycle the
  destination is a global, because the back end restores the caller's variables after the call; this lets recursive functions
  return `long long`, which structures cannot yet.
* A 64-bit access is not atomic. The routines are functions like any other, which the compiler copies for an interrupt
  routine that shares them with the main line.
* The type is not an integer for the places that need a number of known width (bit-field, pointer conversion); those give
  `E-TYPE`. An array index and a pointer offset are cut to 32 bits; a `switch` compares both words.

## Revisit when
A project needs fast 64-bit arithmetic (then a hand-written assembly routine for `__ll_add` and friends, or a 64-bit width in
the IR), or reading 64-bit objects from program memory is needed.
