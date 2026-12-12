# Plan

## Where it stood at 0.1.0 (2026-12-03)
PIC18 and the enhanced mid-range PIC16 (all 67 parts with a description). C99/C11 front end with integers up to 64 bits, `float`, pointers, aggregates, function pointers, recursion,
interrupts, `#pragma config`, compile-time `printf`, `_Generic`, compound literals and one-dimensional variable length
arrays, in one or several source files (ADR 0011). The tests run programs for the PIC18F27Q10 in a simulator.

## Next, first: floating-point speed and size
Measured 2026-12-10 on the PIC18F27Q10, in the simulator, against XC8 v4.00 and Basil: 32 inputs a operation (`x` from 0.05
to 50, `y` from -3 to 3), each program less the same program copying `x`. cpic is the most accurate and, except for `div`,
the slowest.

| Cycles a call | cpic | XC8 -O2 | Basil |   | Flash bytes added | cpic | XC8 -Os | Basil |
|---|---|---|---|---|---|---|---|---|
| add | 695 | 239 | 174 |   | add | 1460 | 654 | 494 |
| sub | 703 | 280 | 177 |   | sub | 1482 | 712 | 496 |
| mul | 1331 | 337 | 176 |   | mul | 1420 | 606 | 458 |
| div | 1152 | 1227 | 822 |   | div | 1014 | 504 | 424 |
| sqrt | 3943 | 2187 | 3106 |   | sqrt | 706 | 698 | 1120 |
| exp | 25746 | 6755 | 4185 |   | exp | 6158 | 3662 | 1896 |
| log | 23661 | 8461 | 3838 |   | log | 5054 | 3242 | 1908 |
| log10 | 34767 | 10988 | 4034 |   | log10 | 5612 | 3596 | 1972 |
| pow | 177627 | 33763 | 8534 |   | pow | 10524 | 10096 | 2990 |
| sin | 30670 | 5146 | 3821 |   | sin | 7892 | 3982 | 1792 |
| cos | 30622 | 5103 | 4003 |   | cos | 7746 | 4000 | 1852 |
| tan | 48319 | 6661 | 8704 |   | tan | 8640 | 4118 | 2274 |

A program using all twelve: cpic 19630 bytes, XC8 -Os 19560, Basil 4922.

Targets: no operation slower or larger than XC8's, and the errors of section 9.9 of the manual kept. In this order:
1. `__fadd`, `__fmul` and `__fdiv` are assembly on the PIC18 and PIC16 (done; on the PIC18F27Q10 `x + y` 386 bytes and
   132 cycles, `x * y` 384 and 181, `x / y` 300 and 621; all twelve 16286 bytes; the tables above are from before). Multiply
   and divide end alike: a tail shared between them would save some 50 bytes in a program with both.
2. `include/math.h`: measure again, then reduce the work done to twice the precision (`pow` first, then the argument
   reduction of `sin`, `cos` and `tan`), within the limits `tests/mathlib.rs` holds.

Measure a change with `tools/float-bench/float_bench.py`, which prints these tables (cargo build --release first).

## Open failures (2026-12-10)
* `cargo test -p backend --lib`: `result_build_moves_to_saved_copy_before_overlaid_frame_write` and
  `result_build_proves_all_paths_across_indirect_reads` fail since commit 253b464 (they pass at e6318e3). The `sole_use`
  rule of `pass_retarget_build` looks for the result's name only, and the tests read the byte through the name of an
  overlaid object. From reading the code no valid program does that; confirm it and change the tests, or the rule.
* `tests/dspic.rs`, `printf_putch`: cpic gives the expected values and the XC-DSC build zeros. The same output comes from
  the compiler at commit 2b85b97.

## Next
1. Verify more PIC18 parts than the 27Q10 by running the execution tests on them.
2. The features chapter 12 of the manual lists as refused. `<math.h>` and `<errno.h>` are done (their speed is above); the
   other hosted headers and the language refusals are not.
3. Re-check `docs/CONFORMANCE.md` row by row.
4. More dsPIC33 families (the CK64MC105 family of six parts is done), and the alternate interrupt vector table. (The enhanced mid-range
   PIC16 is done: `tests/pic16.rs`; the dsPIC33CK64MC105: `tests/dspic.rs`.)
5. Flash and RAM against Basil on the same program (`benchmarks/bench.c` and `bench.bas`, PIC18F27Q10): cpic 5686 bytes,
   Basil 5484, RAM equal. What remains (measured 2026-12-09; the copies of a result into `volatile res[]` are the ones that
   can be built in place only when the value is stored once, which crc32 is and the read-modify-write sums of adler32,
   parse, ring, sine and search are not): arguments are copied with `movff`/`movlw` pairs where Basil keeps them in place;
   cpic outlines 38 `__PL` helper routines to Basil's 24. A loop whose limit is a variable (`i < n`) is not turned into a
   counting loop (only a constant limit is), but measured on 2026-12-09 that is worth 2 words and the counter's byte
   only where nothing reads the counter, and none of the loops of `bench.c` is of that kind (each indexes with `i`, most
   with a 16-bit `n`), so it would not close the gap. `p[i]` with a 16-bit `i` now goes to FSR0 directly (no gain on
   `bench.c` either: it is used once there). A 16 x 16 -> 32 unsigned multiply helper was tried on 2026-12-09 and
   dropped: `bench.c` has two such products, which save about 4 words each, and the helper costs about 25.
   The `__PL` count is not a lever (measured 2026-12-09): with outlining off `bench.c` is 3192 words, with it 2851, and
   stopping after any number of rounds never gives a smaller program than running to the end (10 rounds 2930, 20 2885,
   30 2860, 34 and more 2851). Choosing the run by longest or by most sites instead of most words saved gives 2942 and
   2874. The one `call __PL18` / `call __PL23` pair in the matrix loop occurs once, so a joint helper would cost more
   than the 2 words it saves. The 109 words of the gap are the argument copies, not the helpers.
   `prep_ab` no longer spills an operand anywhere in `bench.c` (measured 2026-12-09: the four that were left, the matrix
   product's `mb[k * 6 + j]`, now go through `__A`), so no more is to be had from its temporaries.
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
   changes. cpic is below XC8 -Os on all three (measured 2026-12-09): fixmath 0.90x on both parts, kernels 0.95x (PIC18)
   and 0.93x (PIC16), textproto 0.91x and 0.95x. Left on the PIC16: `crc16` copies `crc` and `p` to temporaries and
   back (the IR keeps `T = crc; ... crc = T ^ x` and a branch-local result copied after the `if`; the PIC18 has the
   same copies), a 16-bit element read through FSR goes through `__A0` before its destination, and RAM is 5-10 bytes
   above XC8's.
11. Compile time: `free_loop_ends` clones a routine's body for each candidate variable; fine for the test programs, untested
   on very large ones.

## Rules
* Nothing in this repository depends on a source tree outside it.
* Unsupported C is rejected with a message, never miscompiled.
* A change is done when it builds without warnings, has a test that runs in the simulator where code is generated, and
  the documentation says what it does.
