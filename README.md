<div align="center">

# cpic

**An optimising C compiler for PIC18, PIC16 and dsPIC33 microcontrollers**

C99 and C11 for a freestanding implementation, most of C23 under `-std=c23`, a built-in assembler and linker, and no
vendor compiler needed for PIC18 and PIC16.

[![CI](https://github.com/garyPenhook/PIC_C_Compiler/actions/workflows/rust.yml/badge.svg?branch=main)](https://github.com/garyPenhook/PIC_C_Compiler/actions/workflows/rust.yml)
[![CodeQL](https://github.com/garyPenhook/PIC_C_Compiler/actions/workflows/codeql.yml/badge.svg?branch=main)](https://github.com/garyPenhook/PIC_C_Compiler/actions/workflows/codeql.yml)
[![Security audit](https://github.com/garyPenhook/PIC_C_Compiler/actions/workflows/audit.yml/badge.svg?branch=main)](https://github.com/garyPenhook/PIC_C_Compiler/actions/workflows/audit.yml)
[![Release](https://img.shields.io/github/v/release/garyPenhook/PIC_C_Compiler?display_name=tag)](https://github.com/garyPenhook/PIC_C_Compiler/releases/latest)
[![License: GPL-3.0](https://img.shields.io/badge/license-GPL--3.0-blue.svg)](LICENSE)
![Rust 2024](https://img.shields.io/badge/rust-2024%20edition-orange.svg)

[Install](#install) ·
[Quick start](#quick-start) ·
[What is supported](#what-is-supported) ·
[Documentation](#documentation) ·
[Contributing](CONTRIBUTING.md)

</div>

---

`cpic` compiles every source file of a program together as one unit. It gives each function its variables at fixed
addresses, shares RAM between functions that are never active at the same time, and leaves out whatever nothing uses.
The front end, the optimiser, the code generators, the device descriptions, and an assembler and linker for the PIC18
and PIC16 are all in this repository. It is one self-contained program written in Rust.

## Highlights

* **96 parts** in three families: PIC18, enhanced mid-range PIC16 (PIC16F/LF) and dsPIC33CK.
* **C99, C11 and most of C23** (`-std=c23`), freestanding, with 64-bit integers, structures by value, bit-fields,
  recursion, variable length arrays, `_Generic` and more. C11 is the default.
* **No vendor toolchain for PIC18 and PIC16.** The built-in assembler writes the hex and debug files, and the hex file
  is byte for byte the one MPLAB XC8's `pic-as` makes from the same assembly.
* **Whole-program optimisation** for small RAM: overlaid frames, dead-code removal, `-O2` for speed.
* **Debuggable output:** Intel HEX, an ELF file that maps code to C lines and describes variables, a map file and a
  listing.
* **A C library for 8-bit parts:** `printf`, `qsort`, `<math.h>`, `<stdbit.h>` and the rest of the freestanding headers.
* **Source-compatible with XC8 style code:** `<xc.h>`, `#pragma config`, `__interrupt()`, `__at`, `__delay_ms`.

## Install

Pick whichever fits. Nothing else is installed: `cpic` carries its device descriptions and headers inside the
executable.

### Prebuilt binaries

Each [release](https://github.com/garyPenhook/PIC_C_Compiler/releases/latest) has a build for:

| Host | File |
|---|---|
| Linux, x86-64 | `cpic-<version>-x86_64-unknown-linux-gnu.tar.gz` |
| Windows, x86-64 | `cpic-<version>-x86_64-pc-windows-msvc.zip` |
| macOS, Apple silicon | `cpic-<version>-aarch64-apple-darwin.tar.gz` |

**Linux and macOS**

```sh
tar xzf cpic-*.tar.gz
sudo install -m 755 cpic-*/cpic /usr/local/bin/cpic     # or copy it to any folder on your PATH
cpic --version
```

**Windows (PowerShell)**

```powershell
Expand-Archive cpic-*.zip -DestinationPath $HOME\cpic
# add the folder that holds cpic.exe to your PATH, then open a new terminal
cpic --version
```

On macOS a downloaded binary may be quarantined; clear it with `xattr -d com.apple.quarantine cpic`.

### From source (any host Rust supports)

You need the [Rust toolchain](https://rustup.rs) (stable, 2024 edition) and `git`. No C compiler or other library is
needed.

```sh
git clone https://github.com/garyPenhook/PIC_C_Compiler.git
cd PIC_C_Compiler
cargo install --path . --locked      # installs cpic into ~/.cargo/bin (%USERPROFILE%\.cargo\bin on Windows)
```

To build without installing: `cargo build --release`, which writes `target/release/cpic`.

> **Host support.** `cpic` is developed and its test suite is run on Linux (x86-64). The Windows and macOS binaries are
> built by the release workflow, and the compiler looks for its settings and for Microchip's tools in the usual places
> of both systems, but their test coverage is thinner. Please report anything that behaves differently.

### Optional Microchip tools

| Tool | When you need it |
|---|---|
| MPLAB XC-DSC (`xc-dsc-gcc`) | **dsPIC33 only.** It assembles and links the output. |
| MPLAB XC8 (`pic-as`) | Never required. Only if you ask for it with `--pic-as`. |
| A device pack (DFP) | Only to include Microchip's own C headers by name, or for a named `pic-as`. |

## Quick start

```c
/* blink.c: blinks the LED on RB0 of a PIC18F27Q10 */
#include <cpic.h>

#pragma config FEXTOSC = OFF, RSTOSC = HFINTOSC_64MHZ, WDTE = OFF
#define _XTAL_FREQ 64000000         /* the clock in Hz, for __delay_ms */

int main(void)
{
    TRISB = 0xFE;                   /* RB0 is an output */
    for (;;) {
        LATB ^= 0x01;
        __delay_ms(500);
    }
}
```

```sh
cpic blink.c --device 18F27Q10 -o blink.hex
```

Each build prints its flash and RAM use and writes `blink.hex`, `blink.elf`, `blink.map`, `blink.lst` and the assembly
`blink.S` beside it. Program the hex file with MPLAB X IPE or any programmer.

```sh
cpic main.c uart.c --device 16F18076 -O2      # several files, optimised for speed
cpic main.c --device 18F46K22 -std=c23        # C23
cpic main.c --device 18F27Q10 --report        # words, cycles and RAM of every function
cpic --help                                   # every option
```

More: [`examples/`](examples) and the five-lesson [tutorial](examples/tutorial) (blink, button, timer, `printf`, data).

## What is supported

### Parts

Chosen with `--device`. The [user's guide](docs/MANUAL.md) section 2.1 lists memory sizes and data sheets.

| Family | Parts | Hex file made by |
|---|---|---|
| **PIC18** (23) | 18F27Q10; 18F04Q41, 05Q41, 06Q41, 14Q41, 15Q41, 16Q41; 18(L)F23K22 to 18(L)F46K22 | built-in assembler |
| **Enhanced mid-range PIC16** (67) | 16(L)F13xxx, 15xxx, 17xxx, 180xx and 183xx | built-in assembler |
| **dsPIC33CK** (6) | 33CK32MC102/103/105, 33CK64MC102/103/105 | `xc-dsc-gcc` of MPLAB XC-DSC |

### The language

| | |
|---|---|
| **C99, C11** | freestanding, all of it but the items below: integers to 64 bits, 32-bit `float` and `double`, structures and unions by value, bit-fields, pointers to data, program memory and functions, recursion, variadic functions, variable length arrays, compound literals, designated initialisers, flexible array members, `_Generic`, `_Static_assert`, `_Alignof`, `_Noreturn`, anonymous members, wide and Unicode literals |
| **C23** (`-std=c23`) | `constexpr` objects (scalars, arrays, structures and compound literals), `nullptr`, `typeof`, `typeof_unqual`, `auto`, `bool`/`true`/`false`, `_BitInt(N)` up to 32 bits, `[[attributes]]` (`noreturn`, `deprecated`, `nodiscard`), enumerations with a fixed type, `#embed`, `__has_include`, `__has_c_attribute`, `__VA_OPT__`, `u8` character constants, digit separators, binary literals, `{}` initialisers, `static_assert` without a message, `void f(...)`, UTF-8 identifiers, and `<stdbit.h>`, `<stdckdint.h>` and the `*_WIDTH` macros |
| **Preprocessor** | all of it, plus `#pragma once`, `push_macro`, `pop_macro`, `#warning`, `#elifdef`, `#elifndef` |
| **Program memory** | `const` tables, structures and `float`s are kept in flash and take no RAM |
| **Refused, with a message** | `_Imaginary`, `_Atomic`, `_Thread_local`, K&R parameter lists, `case` labels inside nested statements |

C11 stays the default. C23 is never switched on unless you ask. What is and is not done, clause by clause, is in the
[conformance table](docs/CONFORMANCE.md) and the [C23 plan](docs/C23_PLAN.md). `double` is IEEE single precision, as in
XC8, so `cpic` offers C23's features without claiming full conformance.

### The hardware

* `<cpic.h>` declares the part's registers, bits and fields (`LATBbits.LATB0`, `T0CON1bits.T0CKPS`) and `NOP`,
  `CLRWDT`, `SLEEP`, `RESET`, `ei`, `di`, `di_save`, `ei_restore`, `__delay_ms` and `__delay_us`.
* `<xc.h>` is the same with XC8's compiler macros, for source written for XC8.
* `#pragma config` for configuration words and ID locations.
* Interrupts with `__interrupt()`: priorities, and the PIC18-Q41's vector table with `irq()`.
* `__at` for fixed addresses (including initialised `const` tables), `__bit`, `__persistent`, `__uint24`,
  `__rom`/`__ram`, `__eeprom` with `eeprom_read`/`eeprom_write` on mid-range parts, and a `powerup` routine.
* Inline assembly with `asm()`, and assembly modules (`.s`, `.S`) linked with the program.

### The library

| Group | Headers |
|---|---|
| Everyday | `<stdio.h>` (`printf`, `sprintf`, `snprintf` and their `v` forms, output through your `putch`), `<stdlib.h>` (conversions, `rand`, `qsort`, `bsearch`, a heap), `<string.h>`, `<ctype.h>`, `<math.h>`, `<tgmath.h>`, `<assert.h>`, `<errno.h>`, `<setjmp.h>`, `<signal.h>`, `<time.h>` |
| Text and locale | `<wchar.h>`, `<wctype.h>`, `<locale.h>`, `<uchar.h>`, `<inttypes.h>` |
| Numerics | `<float.h>`, `<fenv.h>`, `<complex.h>`, `<stdbit.h>`, `<stdckdint.h>` |
| Freestanding | `<iso646.h>`, `<limits.h>`, `<stdalign.h>`, `<stdarg.h>`, `<stdbool.h>`, `<stddef.h>`, `<stdint.h>`, `<stdnoreturn.h>` |

### Output and tools

* Intel HEX; the assembly file; for debugging an `.elf` (code mapped to C lines, variables with their types), `.sym`,
  `.map` and a `.lst` listing. The ELF file works with PicSim and MPLAB X.
* `--report`: words, cycles and RAM of every function and object. Every build prints its flash and RAM use.
* `-O2` builds for speed, `-Os` (the default) for size, `-O0` turns the optimiser off. `-S` stops at the assembly and
  `--ir` prints the intermediate representation.

### The built-in assembler

For the PIC18 and PIC16 `cpic` writes the hex and debugger files itself, so MPLAB XC8 is not needed. It assembles and
links assembly modules (`.s`, `.S`), inline assembly, and programs written wholly in assembly, with `banksel`,
`pagesel`, `fcall`, sections, macros and conditional assembly. It is not all of `pic-as`: what it does not know is an
error that names the line. [Appendix E of the manual](docs/manual/assembler.md) describes it completely. The dsPIC33
always needs XC-DSC.

## Documentation

| | |
|---|---|
| [User's guide](docs/MANUAL.md) | installing, the command line, the language as implemented, the library, diagnostics |
| [How-tos](docs/manual/howto.md) | the questions that come up when a first program is written |
| [Dialect](docs/DIALECT.md) | every implementation-defined choice |
| [Conformance](docs/CONFORMANCE.md) | the standard, clause by clause: supported, refused, tested by |
| [C23 plan](docs/C23_PLAN.md) | what of C23 is done and what is open |
| [C++ study](docs/CPP_PLAN.md) | what C++ support would take (not started) |
| [Size benchmark](benchmarks/size/README.md) | flash and RAM next to XC8 and SDCC 4.6.5 |
| [Changelog](CHANGELOG.md) and [plan](PLAN.md) | what changed, and what is next |
| [Design decisions](docs/manual/adr-index.md) | the architecture decision records |

## Building and testing

```sh
cargo build --release
cargo test --release --workspace
```

The front-end tests need nothing else. The execution tests run compiled programs in the `basil-sim` PIC simulator
(`../picsim/target/release/basil-sim`, or the path in `CPIC_SIM`); without one, set `CPIC_ALLOW_NO_SIM=1` to skip them.
When XC8 and XC-DSC are installed the tests also compare results with them. The variables are listed in
[the how-tos](docs/manual/howto.md#313-how-do-i-run-the-test-suite).

The device descriptions in `devices/*.toml` are generated from Microchip's device packs by `tools/devgen`:

```sh
cargo run -p devgen -- gen <pack>/edc/<PART>.PIC devices/<part>.toml
```

## Repository layout

| Path | Contents |
|---|---|
| `src/` | the compiler: preprocessor, lexer, parser, type checker and lowering, driver |
| `crates/backend/` | the optimiser, the PIC18, PIC16 and dsPIC33 code generators, the assembler and the linker |
| `crates/devdesc/` | the device description format |
| `devices/` | the 96 generated part descriptions |
| `include/` | the C library and `<cpic.h>` |
| `tools/` | `devgen` (device generator), the size benchmark, the manual builder |
| `tests/` | front-end, execution and conformance tests; `tests/c/` holds the C programs |
| `docs/` | the user's guide, conformance and dialect, design records |

## Contributing

Bug reports, test programs that show a fault, and patches are welcome: see [CONTRIBUTING.md](CONTRIBUTING.md). To report
a security problem privately, see [SECURITY.md](SECURITY.md).

## Licence

GPL-3.0. See [LICENSE](LICENSE).

*PIC, dsPIC, MPLAB and XC8 are trademarks of Microchip Technology Inc. This project is independent and is neither
affiliated with nor endorsed by Microchip.*
