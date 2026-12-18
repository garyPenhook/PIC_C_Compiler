# Plan

## Where it stood at 0.1.0 (2026-12-03)
PIC18 and the enhanced mid-range PIC16 (all 67 parts with a description). C99/C11 front end with integers up to 64 bits, `float`, pointers, aggregates, function pointers, recursion,
interrupts, `#pragma config`, compile-time `printf`, `_Generic`, compound literals and one-dimensional variable length
arrays, in one or several source files (ADR 0011). The tests run programs for the PIC18F27Q10 in a simulator.

## Floating-point speed and size
Measured 2026-12-13 on the PIC18F27Q10, in the simulator, against XC8 v4.00 and Basil: 32 inputs a operation (`x` from
0.05 to 50, `y` from -3 to 3), each program less the same program copying `x` (`tools/float-bench/float_bench.py`). No
operation is slower or larger than XC8's with `-Os`, and cpic is the most accurate.

| Cycles a call | cpic | XC8 -Os | Basil |   | Flash bytes added | cpic | XC8 -Os | Basil |
|---|---|---|---|---|---|---|---|---|
| add | 132 | 238 | 174 |   | add | 386 | 654 | 494 |
| sub | 151 | 273 | 177 |   | sub | 420 | 712 | 496 |
| mul | 181 | 455 | 176 |   | mul | 384 | 606 | 458 |
| div | 621 | 1261 | 822 |   | div | 300 | 504 | 424 |
| sqrt | 1880 | 2247 | 3106 |   | sqrt | 614 | 698 | 1120 |
| exp | 4834 | 7498 | 4185 |   | exp | 2632 | 3662 | 1896 |
| log | 4988 | 10276 | 3838 |   | log | 2934 | 3242 | 1908 |
| log10 | 7109 | 13206 | 4034 |   | log10 | 3456 | 3596 | 1972 |
| pow | 21598 | 38984 | 8534 |   | pow | 7018 | 10096 | 2990 |
| sin | 4155 | 6809 | 3821 |   | sin | 3726 | 3982 | 1792 |
| cos | 4213 | 6744 | 4003 |   | cos | 3692 | 4000 | 1852 |
| tan | 7502 | 8627 | 8704 |   | tan | 4064 | 4118 | 2274 |

A program using all twelve: cpic 14282 bytes, XC8 -Os 19560, Basil 4922.

What is left, against Basil (which is less accurate): `pow` takes two and a half times Basil's cycles, and a program using
all twelve is nearly three times Basil's size. Most of `pow` is `__m_log2wide`'s compensated sums in soft floating point;
going lower means working its logarithm in fixed point. On the PIC18 the error of a product comes from `__fmulerr`, in
assembly (measured 2026-12-14: `pow` 36655 cycles before, 21623 after); the PIC16 still works it in C.
Multiply and divide end alike: a tail shared between them would save some 50
bytes in a program with both.

Measure a change with `tools/float-bench/float_bench.py`, which prints these tables (cargo build --release first).

## Next
1. PIC18 parts other than the 27Q10: `CPIC_TEST_DEVICE=18F16Q41 cargo test --release --test exec` runs the execution tests
   on a part. Run on 2026-12-16 for the six Q41, the 27Q10 and the F K22 parts (the LF descriptions differ only in the
   device ID). All pass on the 06Q41, 16Q41, 27Q10, 26K22 and 46K22. On the smaller parts, what fails is a program that
   does not fit in flash or RAM, a recursion deeper than the software stack left there, or a fixed address the part does
   not have. The simulator does not model `RCON` on the K22.
2. The features chapter 12 of the manual lists as refused. (`<setjmp.h>` and `<complex.h>` are done.)
3. Re-check `docs/CONFORMANCE.md` row by row.
4. More dsPIC33 families (the CK64MC105 family of six parts is done), and the alternate interrupt vector table. (The enhanced mid-range
   PIC16 is done: `tests/pic16.rs`; the dsPIC33CK64MC105: `tests/dspic.rs`.)
5. Flash and RAM against Basil on the same program (`benchmarks/bench.c` and `bench.bas`, PIC18F27Q10): cpic 5500 bytes,
   Basil 5484, RAM 2 bytes less (measured 2026-12-14). Call arguments are no longer copied differently. Byte indexes and
   factors that a condition bounds are now worked in a byte (`opt/byte_range.rs`). cpic's shift helpers step by whole
   bytes, which is larger than Basil's and faster, on purpose. Tried before and dropped (2026-12-09): a 16 x 16 -> 32
   unsigned multiply helper (two uses, the helper costs about 25 words and saves 8); turning `i < n` loops into counting
   loops (2 words, and no loop of `bench.c` qualifies); another choice or number of outlined routines (all larger).
   Seen in `large.c` and left: `a[j] = a[j - 1]` on 16-bit elements with a byte index goes through a temporary.
6. C23: `docs/C23_PLAN.md`.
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
10. Flash: `docs/FLASH_OPPORTUNITIES.md` lists what can still get smaller, with the saving and the order to do it in.
   Size: `tools/size-bench/size_bench.py --compare benchmarks/size/baseline.tsv` before and after code-generation
   changes. Against XC8 -Os (measured 2026-12-15, 0.19.1): kernels 0.84x (PIC18) and 0.81x (PIC16), fixmath 0.78x and
   0.81x, textproto 0.89x and 0.91x, thermostat 1.00x and 1.11x. Power-of-two `/` and `%` and pointers to array elements and most
   copies are fixed since (2026-12-16): thermostat is 0.93x on both parts. To fix, in this order; `benchmarks/size/GAPS.md`
   has the test cases, and `tools/size-bench/attribute.py` shows where the flash goes:
   1. `v -= res + bit` in `isqrt` works the sum out again in `__A`.
   2. RAM in `textproto.c` (49 bytes against XC8's 45 on the PIC16, 44 against 42 on the PIC18): the scratch bytes are
      kept apart from the frames, and the PIC16 keeps two bytes of `put_u16`'s remainder that are never read.
11. Compile time: `free_loop_ends` clones a routine's body for each candidate variable; fine for the test programs, untested
   on very large ones.

## Rules
* Nothing in this repository depends on a source tree outside it.
* Unsupported C is rejected with a message, never miscompiled.
* A change is done when it builds without warnings, has a test that runs in the simulator where code is generated, and
  the documentation says what it does.
