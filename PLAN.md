# Plan

## Where it stands (0.1.0, 2026-12-03)
PIC18 and the enhanced mid-range PIC16 (all 67 parts with a description). C99/C11 front end with integers up to 64 bits, `float`, pointers, aggregates, function pointers, recursion,
interrupts, `#pragma config`, compile-time `printf`, `_Generic`, compound literals and one-dimensional variable length
arrays, in one or several source files (ADR 0011). The tests run programs for the PIC18F27Q10 in a simulator.

## Next
1. Verify more PIC18 parts than the 27Q10 by running the execution tests on them.
2. `<math.h>` and the other features chapter 12 of the manual lists as refused.
3. Re-check `docs/CONFORMANCE.md` row by row.
4. More dsPIC33 families (the CK64MC105 family of six parts is done), and the alternate interrupt vector table. (The enhanced mid-range
   PIC16 is done: `tests/pic16.rs`; the dsPIC33CK64MC105: `tests/dspic.rs`.)
5. Flash and RAM against Basil on the same program (`benchmarks/bench.c` and `bench.bas`, PIC18F27Q10): cpic 6078 bytes,
   Basil 5484, RAM equal. What remains: arguments are copied with `movff`/`movlw` pairs where Basil keeps them in place;
   cpic outlines 38 `__PL` helper routines to Basil's 24; a loop whose limit is a variable (`i < n`) is not yet turned into
   a counting loop (only a constant limit is), nor is a loop whose counter is read after it.
6. The enhanced mid-range PIC16 cannot share a routine's `Result` with its callee's: with `share_results` on, `float2` on the
   16F15386 and 16F18076 gives a wrong value (the generator seems to assume bytes of the shared result are already in place;
   cause not found). `main.rs` turns the pass off for that family.
7. The enhanced mid-range PIC16 does not report a routine reachable from both an interrupt routine and the main line (the
   PIC18 does, `shared_with_isr`); the copying of shared functions should make it unreachable, but that is unchecked.
8. The optimiser was never called until now (0.1.0 built it and did not use it). It passes every test, but the tests are
   the only evidence: run the execution tests against XC8 on hardware before trusting it for production firmware.
9. Failures last seen with SDCC's regression suite, no longer kept here (commit aed1c93 has it, in tests/sdcc). Of those
   listed for the PIC18F27Q10 as possible wrong code, analysed on 2026-12-07; the three optimiser bugs found are fixed.
   Open:
   * The address of a local of a recursive routine passed into the recursion (`20000412-2`) is refused, but not one that
     goes by way of a global or of an object reached through a pointer, a structure result included. The check does not
     follow the order of statements, so it also refuses a variable that held the address earlier (section 5.7.3 of the
     manual).
   * `991227-1`: a string literal reached through `?:` and converted to `char *` is only warned about (`W-PTR-QUAL`), and
     then reads the wrong memory; without the `?:` it is an error.
   * `__func__` is not of type `const char *` in `_Generic` (`bug-1952`).
   * Not bugs: `gcrypt-serpent`, `0039-sizeof` (assume a 32-bit `int` or 8-byte pointers), `920429-1` (drops `const`,
     which is warned about), `bug3183823`, `bug3474855` (denormals read as zero, docs/DIALECT.md), `swap` (XC8 gives the
     same results), `77_push_pop_macro` (the suite renames its `main`, which then returns no value); `86_memory-model`
     passes.
   * To check: `pass_w_return` takes a branch to a local label to stay in its routine, which is not always so (the bank
     analysis did the same and was wrong). No failure has been seen.
   * Not analysed: on the PIC16F18345, 48 bit-field cases fail (templates `bitfields-bits1`, `-checks`, `-nibbles`);
     `bug-2732` ran past the cycle or time limit, on the PIC16 also `strncmp-1`, `bitfields-dead-loop`, `reentrant`,
     `0042-prime`, `122_vla_reuse`.
10. Size: `tools/size-bench/size_bench.py --compare benchmarks/size/baseline.tsv` before and after code-generation
   changes. cpic is 0.90x XC8 -Os on fixmath, 1.13-1.39x on kernels and 1.37-1.74x on textproto (benchmarks/size).
11. Compile time: `free_loop_ends` clones a routine's body for each candidate variable; fine for the test programs, untested
   on very large ones.

## Rules
* Nothing in this repository depends on a source tree outside it.
* Unsupported C is rejected with a message, never miscompiled.
* A change is done when it builds without warnings, has a test that runs in the simulator where code is generated, and
  the documentation says what it does.
