# SDCC's regression suite, run with cpic

4,954 small C programs with known results (each counts its passed and failed `ASSERT`s), from SDCC's regression
suite. `tools/sdcc-regress/sdcc_regress.py` builds each one with cpic, runs it in the simulator and records the result,
so cpic has a large correctness corpus it did not write itself.

```sh
cargo build --release
tools/sdcc-regress/sdcc_regress.py run                         # 18F27Q10; also --device 16F18345, -j N, --only REGEX
tools/sdcc-regress/sdcc_regress.py run --write tests/sdcc/results/18F27Q10.tsv   # record a new reference
tools/sdcc-regress/sdcc_regress.py compare tests/sdcc/results/18F27Q10.tsv target/sdcc-regress/18F27Q10/results.tsv
```

`compare` lists the programs whose result changed and exits 1 when any got worse, so it can gate a change. Each
program's output and cpic's message are in `target/sdcc-regress/<DEVICE>/out/`, its build in `build/`.

## What is here

| Folder | Programs | From |
|---|---|---|
| `tests/` | SDCC's own tests: `X.c` (one program) and `X.c.in` templates (one program per combination of the values in the leading comment) | SDCC |
| `gte/` | gcc torture tests (`execute`), less those in `gte-skip.txt` | GCC's test suite, through SDCC |
| `qct/`, `tcc/` | QuickC and Tiny C Compiler test programs | through SDCC |
| `m4include/` | macros for the one m4 test | SDCC |
| `fwk/` | the framework: `testfwk.h`, and `testfwk.c` with `main` | SDCC |
| `support.c` | cpic's end of the framework: output to a RAM buffer the tool reads after the run | written for cpic |

Copied from SDCC 4.6.5 (snapshot r17356, `support/regression`). Unchanged, except in `fwk/lib/testfwk.c`:

1. `__putchar('-')` is `_putchar('-')`. SDCC's file calls a `__putchar` that is declared nowhere (SDCC accepts the
   implicit declaration); cpic, as C99 requires, does not.
2. `%s` takes its argument with `va_arg(ap, const char *)`. A string literal is a 3-byte generic pointer in cpic
   (docs/DIALECT.md, pointers); read as `char *` it gave an empty string.
3. `__finishSuite()` (cpic only): cpic has no `<setjmp.h>`, so a test's `exit()` cannot jump back as under SDCC. The
   wrapper's `exit(i)` asserts `i == 0`, prints the summary and stops the program at `__halt`.

The tool generates the programs as SDCC's `cases/Makefile.in`, `generate-cases.py` and `mkdrv.py` do; for the
programs with a `main` of their own (gte, qct, tcc) it writes for cpic what SDCC writes under `#ifdef __SDCC`. SDCC's
storage-class keywords (`__code`, `__data`, ...) are defined to nothing on the command line.

## Licences

These files are test input for cpic, kept beside it; they are not part of the compiler.

| Files | Licence |
|---|---|
| `gte/` | from GCC's test suite; SDCC's manual ("SDCC Suite Licenses"): "no license explicitely specified, but since it is a part of GCC is probably GPLv3 licensed" |
| `qct/` | MIT, per Quick C's licence quoted in `qct/README` |
| `tcc/` | MIT, per TinyCC's relicensing notice quoted in `tcc/README`; `tcc/46_grep.c` carries its own DECUS notice |
| `tests/`, `fwk/`, `m4include/` | part of SDCC; most files carry no notice of their own (35 name the GPL). Some keep the notice of the code they came from: `blake2s.c` the Revised BSD licence (RFC 7693), `rabbit.c`, `lonesha256.c`, `dilithium-ntt.c`, `kyber-ntt.c` and `tinyaes.c.in` public domain or CC0, `gcrypt-serpent.c.in` the Serpent authors' statement (GPL for their optimised code) |

## Results

Each row of a results file is one program: group, sub-case, status, failures, tests, cases, note.

| Status | Meaning |
|---|---|
| `pass` | the summary line, no failed `ASSERT` |
| `fail` | the summary line, with failed `ASSERT`s (the `.out` file names them) |
| `compile` | cpic refused the program or could not build it; `note` is cpic's first error |
| `timeout` | the cycle limit (200 million) or the time limit ended the run |
| `abnormal` | the program stopped without a summary line |

`compile` is often right: cpic refuses C it does not support rather than miscompile it (no `<setjmp.h>`, `<assert.h>`,
GCC extensions, programs larger than the part). `fail`, `abnormal` and an unexpected `compile` are what to look at.

## Where it stands (2026-12-06)

`results/18F27Q10.tsv` and `results/16F18345.tsv`; each run takes about 21 minutes on 6 threads.

| Part | pass | fail | compile | timeout | abnormal |
|---|---|---|---|---|---|
| PIC18F27Q10 | 4546 | 19 | 388 | 1 | 0 |
| PIC16F18345 | 4400 | 58 | 486 | 10 | 0 |

`compile` is mostly what cpic refuses by design: a missing header (`<math.h>` 28 programs, `<setjmp.h>` 12, `<errno.h>`
8), `__at` on a local, implicit declarations, GCC extensions. The `fail` rows (PLAN.md, Next) include wrong code: `swap`,
`dilithium-ntt`, both serpent tests, `gcc-torture-execute-{920429-1,991227-1,20000412-2,20101013-1,lto-tbaa-1}`,
`bug3183823`; `#pragma push_macro` ignored without a message (`gte_pushpop_macro`, `tcc_77_push_pop_macro`); `__func__`
not of type `const char *` in `_Generic` (`bug-1952`). On the PIC16, 48 of the fails are bit-field template cases.
