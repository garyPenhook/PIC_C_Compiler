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
5. Flash and RAM against Basil on the same program (`benchmarks/bench.c` and `bench.bas`, PIC18F27Q10): cpic 5748 bytes,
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
   * The address of a local of a recursive routine is refused where it can reach another level (section 5.7.3 of the
     manual). The check does not follow the order of statements, so it refuses
     some correct programs.
   * Not bugs: `gcrypt-serpent`, `0039-sizeof` (assume a 32-bit `int` or 8-byte pointers), `920429-1` (drops `const`,
     which is warned about), `bug3183823`, `bug3474855` (denormals read as zero, docs/DIALECT.md), `swap` (XC8 gives the
     same results), `77_push_pop_macro` (the suite renames its `main`, which then returns no value); `86_memory-model`
     passes.
   * Analysed, PIC16F18345: the 48 bit-field failures and the `bitfields-dead-loop` timeouts come from the test's fixed
     address `0xCA00`, which is program memory there (all pass with it moved to RAM). `0042-prime` and `strncmp-1` are
     restarted by the watchdog, which the tests leave on; `reentrant` (long long) needs more RAM than the part has;
     `122_vla_reuse` never ends with a 16-bit `int` (`n < 100000`; with a
     `long` counter its `goto` loop over an array runs as it should, on the PIC18F27Q10). `bug-2732` was the `%s` hang, fixed.
10. Size: `tools/size-bench/size_bench.py --compare benchmarks/size/baseline.tsv` before and after code-generation
   changes. cpic is 0.90x XC8 -Os on fixmath, 1.13-1.39x on kernels and 1.37-1.74x on textproto (benchmarks/size).
11. Compile time: `free_loop_ends` clones a routine's body for each candidate variable; fine for the test programs, untested
   on very large ones.
12. `printf` and `sprintf` keep their destination in one static (`__pf_sink`), so a `putch` that itself calls either would
    redirect the rest of the outer output (seen from the code, not tested).
13. A recursive function that returns the address of its own local is accepted. It is undefined in C, but a diagnostic
    would help: the caller's level has its own object at that address.

## Rules
* Nothing in this repository depends on a source tree outside it.
* Unsupported C is rejected with a message, never miscompiled.
* A change is done when it builds without warnings, has a test that runs in the simulator where code is generated, and
  the documentation says what it does.
