# cpic: a C compiler for PIC microcontrollers

[![Rust](https://github.com/garyPenhook/PIC_C_Compiler/actions/workflows/rust.yml/badge.svg?branch=main)](https://github.com/garyPenhook/PIC_C_Compiler/actions/workflows/rust.yml)

Version 0.21.0 (`cpic --version`). Adds `-std=c23`: most of C23's language and preprocessor, and its freestanding library (`<stdbit.h>`, `<stdckdint.h>`, the `_WIDTH` macros and more). C11 stays the default.

`cpic` is an optimising C99 and C11 compiler (with most of C23 under `-std=c23`) for PIC18, enhanced mid-range PIC16 (PIC16F/LF) and dsPIC33CK
microcontrollers. The front end, the optimiser, the code generators, the device descriptions and an assembler for the
PIC18 and PIC16 are all in this repository. It compiles every source file of a program together, so it gives each
function its variables at fixed addresses, shares RAM between functions that are never active together, and leaves out
what nothing uses.

```
cargo build --release
target/release/cpic examples/blink.c --device 18F27Q10 -o blink.hex
```

To install it for your user: `cargo install --path . --locked` (into `~/.cargo/bin`).

## Parts

96 parts, chosen with `--device`. The [user's guide](docs/MANUAL.md) section 2.1 lists their memory sizes and data sheets.

| Family | Parts | Needs, for the hex file |
|---|---|---|
| PIC18 (23) | 27Q10; 04Q41, 05Q41, 06Q41, 14Q41, 15Q41, 16Q41; (L)F23K22 to (L)F46K22 | nothing |
| Enhanced mid-range PIC16 (67) | 16F13xxx, 15xxx, 17xxx, 180xx and 183xx, F and LF | the same |
| dsPIC33CK (6) | CK32MC102/103/105, CK64MC102/103/105 | `xc-dsc-gcc` of MPLAB XC-DSC |

## The language

* All of C99 and C11 for a freestanding implementation, with the exceptions below: integers to 64 bits, 32-bit `float`
  and `double`, structures and unions by value, bit-fields, pointers to data, program memory and functions, recursion,
  variadic functions, variable length arrays, compound literals, designated initialisers, flexible array members,
  `_Generic`, `_Static_assert`, `_Alignof`, `_Noreturn`, anonymous structures and unions, wide and Unicode literals.
* The whole preprocessor, with `#pragma once`, `push_macro`, `pop_macro`, `#warning`, and C23's `#elifdef` and `#elifndef`.
* `const` tables, structures and `float`s are kept in program memory and take no RAM.
* Several source files in one command: `cpic main.c uart.c --device 18F27Q10`.
* Not supported, and refused with a message: `_Imaginary`, `_Atomic`, `_Thread_local`, hexadecimal floating constants,
  K&R parameter lists, `case` labels inside nested statements.

## Using the hardware

* `<cpic.h>` declares the part's registers, their bits and fields (`LATBbits.LATB0`, `T0CON1bits.T0CKPS`), and
  `NOP`, `CLRWDT`, `SLEEP`, `RESET`, `ei`, `di`, `di_save`, `ei_restore`, `__delay_ms` and `__delay_us`.
* `<xc.h>` is `<cpic.h>` with XC8's compiler macros, for source written for XC8.
* `#pragma config` for the configuration words and ID locations.
* Interrupt routines with `__interrupt()`: priorities, and the PIC18-Q41's vector table with `irq()`.
* `__at` for fixed addresses (initialised `const` tables too), `__bit`, `__persistent`, `__uint24`, `__rom`/`__ram`,
  `_delay`, a `powerup` assembly routine, and on mid-range parts `__eeprom` and `eeprom_read`/`eeprom_write`.
* Inline assembly with `asm()`, and assembly modules (`.s`, `.S`) linked with the program.

## Library

`<ctype.h>`, `<string.h>`, `<stdlib.h>` (conversions, `rand`, `qsort`, `bsearch`, a heap), `<stdio.h>` (`printf`, `sprintf`,
`snprintf` and their `v` forms, `putchar`, `puts`, output through your `putch`), `<assert.h>`, `<math.h>`, `<errno.h>`, `<inttypes.h>`, `<locale.h>`, `<tgmath.h>`,
`<time.h>`, `<signal.h>`, `<fenv.h>`, `<wchar.h>`, `<wctype.h>`, `<setjmp.h>`, `<complex.h>`, and the freestanding headers `<float.h>`,
`<iso646.h>`, `<limits.h>`, `<stdalign.h>`, `<stdarg.h>`, `<stdbool.h>`, `<stddef.h>`, `<stdint.h>`,
`<stdnoreturn.h>` and `<uchar.h>`.

## Output and tools

* Intel HEX, the assembly file, and for debugging `.elf`, `.sym` and `.map`. The `.elf` file maps the code to the lines
  of the C source and describes the variables with their types, so that PicSim shows the source and the variables.
* `--report`: words, cycles and RAM of every function and object. Each build prints its flash and RAM use.
* `-O2` builds for speed rather than size (PIC18 and PIC16).
* `-S` stops at the assembly, `-O0` turns the optimiser off, `--ir` prints the intermediate representation.
* `cpic --help` lists every option.

## The built-in assembler

For the PIC18 and PIC16, `cpic` writes the hex and debugger files itself: MPLAB XC8 is not needed. Its `pic-as` is run only
when named with `--pic-as`, `CPIC_PICAS` or the settings file. The hex file is byte for byte the one `pic-as` makes from the
same assembly.

It assembles and links assembly modules (`.s`, `.S`), inline assembly and programs written all in assembly, with `banksel`, `pagesel`, `fcall`,
sections, macros and conditional assembly. It is not all of `pic-as`: what it does not know is an error that names the
line. [Appendix E of the manual](docs/manual/assembler.md) describes it completely.

The dsPIC33 always needs XC-DSC.

## Documentation

* [User's guide](docs/MANUAL.md)
* [Implementation-defined behaviour](docs/DIALECT.md) and [conformance table](docs/CONFORMANCE.md)
* [Changelog](CHANGELOG.md) and [plan](PLAN.md)

## Building and testing

`cargo test --release --workspace` runs the tests. The execution tests need a simulator, by default
`../picsim/target/release/basil-sim` (`CPIC_SIM` names another path); when XC8 and XC-DSC are installed they also
compare results with them, and the built-in assembler with `pic-as`.

[The size benchmark](benchmarks/size/README.md), flash and RAM next to XC8 and SDCC 4.6.5, runs apart from
`cargo test`: `tools/size-bench/size_bench.py`.

The device descriptions in `devices/*.toml` are generated from Microchip's device packs by `tools/devgen`
(`cargo run -p devgen -- gen <pack>/edc/<PART>.PIC devices/<part>.toml`).

Licence: GPL-3.0 (see `LICENSE`).
