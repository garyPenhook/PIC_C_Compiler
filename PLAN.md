# Plan

## Where it stands (0.1.0, 2026-12-03)
PIC18 and the enhanced mid-range PIC16 (all 67 parts with a description). C99/C11 front end with integers up to 64 bits, `float`, pointers, aggregates, function pointers, recursion,
interrupts, `#pragma config`, compile-time `printf`, `_Generic`, compound literals and one-dimensional variable length
arrays, in one or several source files (ADR 0011). The tests run programs for the PIC18F27Q10 in a simulator.

## Next
1. Verify more PIC18 parts than the 27Q10 by running the execution tests on them.
2. `<math.h>` and the other features chapter 12 of the manual lists as refused.
3. Re-check `docs/CONFORMANCE.md` row by row.
4. dsPIC33. Its code generator is in `crates/backend`; the front end does not accept those parts yet. (The enhanced
   mid-range PIC16 is done: `tests/pic16.rs`.)

## Rules
* Nothing in this repository depends on a source tree outside it.
* Unsupported C is rejected with a message, never miscompiled.
* A change is done when it builds without warnings, has a test that runs in the simulator where code is generated, and
  the documentation says what it does.
