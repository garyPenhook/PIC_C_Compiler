# cpic C Compiler User's Guide

`cpic` compiles C99 and C11 programs for PIC18 microcontrollers. It is organised after the MPLAB XC8 C Compiler User's
Guide so that someone who knows that compiler can find the same topics in the same order. Where `cpic` behaves differently
from XC8 the text says so, and chapter 12 collects the differences.

This guide describes what the compiler does today. Behaviour that is planned but not built is marked *(planned)* and is
refused with a diagnostic rather than compiled as something else. The reference tables behind this guide are
[`DIALECT.md`](DIALECT.md) (every choice the standard leaves open), [`CONFORMANCE.md`](CONFORMANCE.md) (clause by clause) and the
decision records in [`docs/adr`](adr/), all files of the source folder, where [`CHANGELOG.md`](../CHANGELOG.md) lists what
changed and when.

**Contents**

1. [Introduction](#1-introduction)
2. [Installing and setting up](#2-installing-and-setting-up)
3. [Getting started](#3-getting-started)
4. [Command-line driver](#4-command-line-driver)
5. [C language features](#5-c-language-features)
6. [Libraries](#6-libraries)
7. [Interrupts](#7-interrupts)
8. [Program start-up, memory and the stacks](#8-program-start-up-memory-and-the-stacks)
9. [Optimisation](#9-optimisation)
10. [Diagnostics](#10-diagnostics)
11. [Implementation-defined behaviour](#11-implementation-defined-behaviour)
12. [Differences from MPLAB XC8](#12-differences-from-mplab-xc8)
13. [Limits and what is not built yet](#13-limits-and-what-is-not-built-yet)

**Further chapters** (separate files)

* [Tutorial](manual/tutorial.md): five worked lessons, from a blinking LED to structures, function pointers and recursion. The programs are in [`examples/tutorial`](../examples/tutorial) and are built and run by the test suite.
* [Reading the build output](manual/report.md): the summary, every column of `--report`, and the files written.
* [Diagnostics reference](manual/diagnostics.md): every error and warning code with an example.
* [Appendix A: architecture decision records](manual/adr-index.md): what each decision means for a user and how much of it is built.

---

## 1. Introduction

### 1.1 What cpic is

`cpic` is a whole-program compiler: it reads the C source files of a program (and everything they include), checks them, turns
them into the one intermediate representation of its back end (`crates/backend`), and has the back end produce PIC18
assembly. The assembler and linker of MPLAB XC8 (`pic-as`) then make the hex file. Because the whole program is compiled at
once, the compiler sees every call: it works out the exact call graph, shares RAM between functions that are never active
together, removes functions nothing calls, and gives every function its parameters and locals in fixed RAM, with no run-time
stack except for recursion (section 8.4). See [ADR 0002](adr/0002-whole-program-compilation.md).

### 1.2 Supported devices

A device is selected with `--device` and described by a device file (generated from Microchip's device pack:
[`DEVICE-FORMAT.md`](DEVICE-FORMAT.md)). Descriptions of these PIC18 parts are built in:

* PIC18F27Q10
* PIC18F04Q41, 05Q41, 06Q41, 14Q41, 15Q41, 16Q41
* PIC18F23K22, 24K22, 25K22, 26K22, 43K22, 44K22, 45K22, 46K22 and their PIC18LF versions

The test suite runs its programs in the simulator on the PIC18F27Q10. On the PIC18F46K22 and 16Q41 it runs the tests of
interrupts (`ei()`, `di()`, one and two priorities), and for every part it checks the register declarations of `<cpic.h>`. Parts differ in which registers they have (the PIC18F04Q41,
05Q41 and 06Q41 have no port B, for example). `cpic` accepts the PIC18 family only and refuses other cores with a message.

### 1.3 The compilation sequence

```
file.c
  |  preprocessor            macros, #include
  |  lexer                   tokens
  |  parser                  syntax tree
  |  checker and lowering    types, constants, conversions
  |  back end                optimiser, code generation
file.S                       assembly
  |  pic-as                  assembler and linker
file.hex                     the program image
```

With several source files, each is preprocessed and parsed on its own and all are lowered into the one program (section
5.15). With `-S` the sequence stops at the assembly file. Nothing is written when there is an error.

### 1.4 Conventions in this guide

* `monospace` is source text, a command, or a file name.
* "XC8" means MPLAB XC8 C Compiler v4.00, the target vendor's compiler, which `cpic` uses as a reference and as an oracle in
  its test suite: a test program is built by both compilers, run in a simulator, and the results compared.
* "The device pack" is the Microchip device family pack (`PIC18F-Q_DFP`, `PIC18F-K_DFP`) that supplies the assembler's
  device data and Microchip's own C headers. The device descriptions built into `cpic` are generated from it.

---

## 2. Installing and setting up

### 2.1 What you need

| Item | Used for | How `cpic` finds it |
|---|---|---|
| The `cpic` program | the compiler | built with `cargo build --release` in the source folder |
| Device descriptions (`.toml`) | memory sizes, registers, configuration settings | built into the compiler; `--devices DIR` or `$CPIC_DEVICES` names a folder to use instead |
| `pic-as` (from MPLAB XC8) | assembling and linking | `--pic-as PATH`, then `$CPIC_PICAS`, then the settings file, then `pic-as` on the path, then the newest MPLAB XC8 installed |
| The device pack | assembler device data (and its C headers, for a program that includes one by name) | `--dfp DIR`, then `$CPIC_DFP`, then `dfp` in the settings file, then an installed pack (below) |

The compiler needs no device pack for the C it reads: `<cpic.h>` is built from its own device descriptions. A missing pack
is an error only when the program includes one of its files, or when the assembler is run.

An installed pack is looked for in the folders of `$CPIC_PACKS`, of `packs` in the settings file, in
`~/.mchp_packs/Microchip`, and in each installed MPLAB X, in that order, as `<pack>/<version>/xc8`. The version the device
description was made from is taken where there is one; otherwise another version is used, with a warning.

The **settings file** is optional: `$XDG_CONFIG_HOME/cpic/config` or `~/.config/cpic/config` (`%APPDATA%\cpic\config` on
Windows), with lines of the form `key = value`; a line that starts with `#` is a comment:

```
pic-as = /opt/microchip/xc8/v4.00/pic-as/bin/pic-as
# packs may be given more than once
packs = /srv/microchip/packs
# dfp  = the xc8 folder of one pack
```

### 2.2 Building the compiler

```
cd PIC_C_Compiler
cargo build --release          # target/release/cpic
cargo test --release --workspace   # the whole test suite
```

The execution tests run programs in the `basil-sim` simulator (the `picsim` folder next to this one; `CPIC_SIM` names
another one) and, when XC8 is installed, compare every result with XC8's. Without the simulator the execution tests fail
unless `CPIC_ALLOW_NO_SIM=1` says that is expected. The test that compares `<cpic.h>` with Microchip's device headers
needs the device packs, and `CPIC_ALLOW_NO_PACKS=1` skips it. The device descriptions are made from the packs by
`tools/devgen` ([`DEVICE-FORMAT.md`](DEVICE-FORMAT.md)). The randomised tests run more programs with `CPIC_FUZZ_ROUNDS=n`
(first seed `CPIC_FUZZ_SEED`) and `CPIC_ROBUST_ROUNDS=n`.

### 2.3 Environment variables

| Variable | Meaning |
|---|---|
| `CPIC_DEVICES` | folder of device `.toml` files to use instead of the built-in ones |
| `CPIC_PICAS` | path to `pic-as` |
| `CPIC_DFP` | the device pack's `xc8` folder |
| `CPIC_PACKS` | folders that hold packs, as `<pack>/<version>/xc8`, separated as in `PATH` |
| `CPIC_JOBS` | how many trial builds the optimiser may run at once (default: the processors, up to a limit) |
| `CPIC_SIM` | the simulator used by the tests |
| `CPIC_XC8`, `CPIC_ORACLE_DFP` | the oracle compiler and pack used by the tests |
| `CPIC_ALLOW_NO_SIM`, `CPIC_ALLOW_NO_PACKS` | set to 1 to let the tests that need the simulator or the device packs be skipped |
| `SOURCE_DATE_EPOCH` | seconds since 1970-01-01 UTC: the moment `__DATE__` and `__TIME__` give (section 5.14); a malformed value is an error |
| `NO_COLOR` | switches off colour in the memory summary |

---

## 3. Getting started

### 3.1 A first program

```c
// blink.c
#include <cpic.h>
#pragma config FEXTOSC = OFF, RSTOSC = HFINTOSC_64MHZ, WDTE = OFF

int main(void)
{
    TRISBbits.TRISB0 = 0;          /* RB0 is an output */
    for (;;) {
        LATBbits.LATB0 ^= 1;
        for (volatile unsigned int i = 0; i < 20000; i++)
            ;
    }
}
```

Build it:

```
cpic blink.c --device 18F27Q10 -o blink.hex
```

`cpic` writes `blink.S` (the assembly), `blink.hex` and `blink.map`, prints the number of words, and ends with a summary of
program and data memory. Add `--report` to see the words used by each function and every RAM object.

### 3.2 Writing source code

* The program is one or more `.c` files, all named on the command line (section 5.15). Declarations they share go in headers
  (section 5.14).
* `main` is `int main(void)` or `void main(void)`. When it returns, the program halts (section 8.1).
* Include `<cpic.h>` for the special function registers, bit names and the macros of section 6.2.
* Say how the device is configured with `#pragma config` (section 5.2.4); the compiler does not choose oscillator or watchdog
  settings for you.

### 3.3 When something does not work

* `--report` shows what was allocated where; `-S` leaves the assembly to read.
* `--ir` prints the intermediate representation handed to the back end.
* `-O0` turns the optimiser off. If a program behaves differently with and without `-O0`, that is a compiler fault: please report
  it with the source.
* Every diagnostic has a code (section 10) and a source position.

---

## 4. Command-line driver

### 4.1 Invoking the compiler

```
cpic <file.c>... --device NAME [options]
```

The source files named are one program, compiled together (whole-program build,
[ADR 0002](adr/0002-whole-program-compilation.md)); see section 5.15. The options apply to all of them.

### 4.2 Option descriptions

| Option | Meaning |
|---|---|
| `--device NAME` | the target, for example `18F27Q10` (a leading `PIC` is accepted). Required |
| `-o FILE` | the hex file to write (default: the first source name with `.hex`); the `.S` and `.map` files are written beside it |
| `-S` | stop after writing the assembly; do not run the assembler |
| `-std=c99`, `-std=c11` | the language standard (default `c11`); sets `__STDC_VERSION__` |
| `-I DIR`, `-IDIR` | add `DIR` to the folders `#include` searches |
| `-D NAME[=VAL]`, `-DNAME[=VAL]` | define a macro (`VAL` defaults to 1) |
| `-fsigned-char`, `-funsigned-char` | plain `char` is signed or unsigned (default: unsigned, as XC8) |
| `--report` | print words used per function and every RAM object |
| `--ir` | print the intermediate representation |
| `-O0` | no optimisation. `-O1`, `-O2`, `-Os` are accepted and mean the default |
| `--stack-size N` | bytes of the software stack used by recursive functions (default: the RAM the program leaves free) |
| `--vla-size N` | bytes of RAM set aside for variable length arrays (default 256; used only by a program that has one) |
| `--devices DIR` | a folder of device descriptions to use instead of the built-in ones |
| `--pic-as PATH` | the assembler |
| `--dfp DIR` | the device pack's `xc8` folder |
| `-h`, `--help` | print the usage |

### 4.3 Include search order

For `#include "x.h"` the folder of the including file is searched first. Then, for both forms: the `-I` folders in the order
given, then the device pack's `pic/include` and `pic/include/proc` folders (when the pack is found), then the headers built
into the compiler (section 6.1), among them the register declarations that `<cpic.h>` includes. A folder you name therefore
overrides a built-in header of the same name.

### 4.4 Predefined macros

| Macro | Value |
|---|---|
| `__STDC__`, `__STDC_VERSION__` | 1; `199901L` or `201112L` |
| `__STDC_HOSTED__` | 0 (a freestanding environment) |
| `__DATE__`, `__TIME__` | `"Mmm dd yyyy"` and `"hh:mm:ss"`, in UTC (section 5.14) |
| `__STDC_NO_ATOMICS__`, `__STDC_NO_THREADS__`, `__STDC_NO_VLA__`, `__STDC_NO_COMPLEX__` | 1, with `-std=c11` |
| `__PIC18__`, `_<DEVICE>`, `__<DEVICE>` | 1 (for example `_18F27Q10`, `__18F27Q10`) |
| `__CPIC__` | 1 |
| `__SIZEOF_SHORT__`, `__SIZEOF_INT__`, `__SIZEOF_LONG__` | 2, 2, 4 |
| `__STDC_UTF_16__`, `__STDC_UTF_32__` | 1, with `-std=c11` |
| `__CHAR_UNSIGNED__` | 1 unless `-fsigned-char` |
| `__XC8`, `__PICC18__`, `_XC8_VERSION` | defined by `<xc.h>` only; `_XC8_VERSION` is 4000 |

### 4.5 Compiler output

| File | Content |
|---|---|
| `NAME.S` | the assembly, for `pic-as`; names are `C_<name>` for globals and functions, `C_<function>__<name>` for locals |
| `NAME.hex` | the program image, including configuration words and ID locations |
| `NAME.map` | the linker's map |

The summary printed at the end shows program memory and data memory used and free. `--report` adds the words per function and the
address of every object.

---

## 5. C language features

### 5.1 C standard compliance

`cpic` implements C99 and C11 for a freestanding environment. Clause by clause status is in
[`CONFORMANCE.md`](CONFORMANCE.md). Features that are accepted but have no effect: `restrict`, `inline`, `_Noreturn`, and
`register` apart from its rule that the address of such an object cannot be taken.
Features refused with a diagnostic that names what is missing: `_Thread_local`, `_Complex`, an `_Alignas` of more than 1, a
variable length array that is not an automatic object with one run-time dimension. K&R parameter lists are not accepted, and a `()`
declaration means "parameters not known" as in C99. Also refused: hexadecimal floating constants, universal character names in
identifiers, `_Atomic`, `_Imaginary`, a call through a pointer to a variadic function, and XC8's `__persistent`, `__eeprom`,
`__near`, `__far`, `__section` and `__attribute__` other than the XC-DSC `interrupt` form.

Also part of C99, and supported: variadic functions with `<stdarg.h>` (section 5.8), `<float.h>` (section 6.1), flexible array
members and bit-fields as wide as their type (section 5.3.4), `static` and qualifiers inside the brackets of an array parameter
(`void f(int a[static 4], int b[const])`: the qualifiers are the pointer's own, `static` is a promise the compiler does not
check), and `__DATE__` and `__TIME__` (section 5.14). A comma operator in a constant expression is reported (`E-CONST`).

The C11 features added last are:

* **`_Generic`** selects an expression by the type of another, which is not evaluated. `char` and `unsigned char`, `short` and
  `int`, and `float`, `double` and `long double` are each one type here, so an association list may not name both of a pair
  (`E-GENERIC`). The installed XC8 stops with an internal error on any `_Generic`, so the tests run only on `cpic`.
* **Compound literals**, `(struct P){1, 2}`, `(int[]){1, 2, 3}`, `&(int){0}`. In a function the object is automatic and is
  initialised each time the expression is reached; at file scope it is static. A `const` one made of constants is kept in program
  memory like any `const` table.
* **`_Alignas`**: every type has alignment 1, so `_Alignas(0)`, `_Alignas(1)` and `_Alignas(type)` are accepted and change
  nothing; a larger alignment is refused (`E-UNSUPPORTED`) because data is not aligned.
* **Wide and UTF literals**: `L'x'` and `L"x"` (`wchar_t`, which is `long`, as in XC8), `u'x'` and `u"x"` (`char16_t`, `unsigned int`,
  UTF-16), `U'x'` and `U"x"` (`char32_t`, `unsigned long`), `u8"x"` (UTF-8 `char`), universal character names `\u00e9` and
  `\U0001F600`, and a string next to a wide one takes its kind. `<uchar.h>` has the two types; there are no conversion
  functions. Each element of a wide string takes 2 or 4 bytes of program memory.
* **Variable length arrays** are taken from a pool of RAM (section 5.3.7).

### 5.2 Device-related features

#### 5.2.1 Device header files

`#include <cpic.h>` brings in the macros of section 6.2 and the registers of the part named with `--device`. The compiler
writes these declarations from its device description: every special function register as a variable placed with `__at`,
its named bits as a union of bit-fields (`LATBbits.LATB0`), the registers of several bytes (`TMR1`), the bits whose name
means one bit of the part as `__bit` objects (`RB0`), and the `_REG_FIELD_POSN`, `_MASK` and related macros. The names and
places are those of Microchip's device headers, and so are their other macros (`IDLOC0_ADDRESS`, `BANKMASK`, the `IRQ_`
numbers); `tests/device_header.rs` compares them for every PIC18 part. Not provided: the `const` objects of program memory
(`_CONFIG1L`, `_CONFIG1Lbits`, `_DIA_MUI`: reading them was never supported), the `_bit` operands of inline assembly
(`ACC0_bit`, which need XC8's own headers) and `_DEPRECATED`. A file may include the pack's header for the part besides
`<cpic.h>`, in either order; two files of one program, one with each, disagree about the types of some `REGbits`
(`E-REDECL`).

`<xc.h>`, for source written for MPLAB XC8, is `<cpic.h>` with `__XC8`, `__PICC18__` and `_XC8_VERSION` defined.

#### 5.2.2 Absolute placement: `__at`

```c
extern volatile unsigned char port __at(0xF8D);   /* PORTB of the PIC18F27Q10 (DS40002043F, register summary) */
extern volatile __bit pin __at(0xF8D * 8 + 0);    /* its bit 0 */
```

`__at(address)` after a file-scope declarator places the object at that data-memory address. The object is not allocated and
takes no start-up code, and it cannot be initialised. For a `__bit` object the number is a bit address, `byte * 8 + bit`.
Two names at one address are the same memory. Objects above data memory (configuration words, ID locations) are declared but
cannot be read from C.

#### 5.2.3 Special function registers

With `<cpic.h>` the registers are declared. Without it, an identifier that is not declared and names a special
function register of the target is that register: `volatile unsigned char`, or `volatile unsigned int` for the joined pairs
(`FSR0`, `TMR1`, ...). The address of a register may be taken (`&PORTB`).

#### 5.2.4 Configuration bits: `#pragma config`

```c
#pragma config FEXTOSC = OFF, RSTOSC = HFINTOSC_64MHZ
#pragma config WDTE = OFF
#pragma config CONFIG1L = 0x20        /* a whole register */
#pragma config IDLOC0 = 0x15, IDLOC1 = 0x1234
```

* `setting = value`: the setting is named as the device description names it, the value is a name or a number.
* `register = number`: the whole configuration register.
* Only the registers you name are written (and `CONFIG3` for `MVECEN`, below), starting from their default value; other
  registers keep the device's default.
* `IDLOCn = value` writes the ID location `n` (0 to 127); an ID location is a 16-bit word, and a value that does not fit 16 bits is cut to its low 16 bits with a warning `W-CONFIG`.
  The values appear in the hex file at 0x200000 + 2n.
* Two settings the generated code depends on are looked after. In a program with an interrupt routine `MVECEN` (the vector
  table of the PIC18-Q41, on when unprogrammed) is written `OFF` without being asked, and `MVECEN = ON` is refused. `XINST = ON`
  (the extended instruction set) is refused in any program. Both are `E-CONFIG`.
* A name that is not a setting of the device is an error `E-CONFIG` with the closest names suggested. Pragmas other than
  `config` are ignored, as C99 6.10.6 allows.

#### 5.2.5 Delays

```c
#define _XTAL_FREQ 64000000
__delay_ms(10);
__delay_us(25);
```

`__delay_ms(n)` and `__delay_us(n)` (from `<cpic.h>`) wait that long at the clock `_XTAL_FREQ`, an integer number of hertz from
1 MHz to 100 MHz that you define before the call. The back end counts instruction cycles, four clocks each, so a constant delay
is exact. A variable `n` must be 8 or 16 bits and needs a clock at which one unit is a whole number of cycles. `_XTAL_FREQ` is
what you tell the compiler; it is not checked against the oscillator configuration. A floating-point value for `_XTAL_FREQ`
is not accepted; write the frequency as an integer. `_delay(cycles)` is not provided.

### 5.3 Supported data types and variables

#### 5.3.1 Integer types

| Type | Size | Range |
|---|---|---|
| `_Bool` | 8 bits | 0, 1 |
| `char` | 8 bits | unsigned by default (`-fsigned-char` changes it) |
| `signed char` / `unsigned char` | 8 bits | -128..127 / 0..255 |
| `short`, `int` | 16 bits | -32768..32767 (`unsigned`: 0..65535) |
| `__int24`, `__uint24` | 24 bits | the XC8 types |
| `long` | 32 bits | -2147483648..2147483647 (`unsigned`: 0..4294967295) |
| `long long` | 64 bits | -9223372036854775808..9223372036854775807 (`unsigned`: 0..18446744073709551615) |
| `__bit` | 1 bit | only as `__bit name __at(bit address);` |

Integer literals take the first type that holds the value, as C99 6.4.4.1 lists (`int`, `long` for decimal; also the unsigned
types for hexadecimal and octal, and `long long` for a value that needs it). Suffixes `u`, `l`, `ul`, `ll`, `ull`; binary literals
(`0b101`) are accepted. `<stdint.h>` gives the fixed-width types up to 64 bits (`__int24` and `__uint24` have no `<stdint.h>`
name), and `<limits.h>` has `LLONG_MIN`, `LLONG_MAX` and `ULLONG_MAX`.

#### 5.3.2 Floating-point types

`float`, `double` and `long double` are all the same 32-bit IEEE 754 single-precision type, as in XC8: sign 1 bit, exponent 8,
fraction 23. Floating constants (`1.5`, `2e3`, `0.5f`) are decimal; hexadecimal floating constants are refused.

A program that names `float` or `double`, or has a floating constant, gets a library (`include/__float.h`) added in front of it;
other programs do not see it, and a routine of the library that is never called costs nothing. Addition, subtraction,
multiplication, division, the six comparisons, negation, `!`, `?:`, `++`, `--`, compound assignment and the conversions to and
from every integer type up to 32 bits all work, and a constant expression is folded by the compiler.

* Rounding is to nearest, ties to even. Infinities and NaNs behave as in IEEE 754; a NaN is unequal to everything, itself
  included, and is true as a condition.
* A denormal operand is read as zero, and a result too small for a normal number becomes zero with its sign kept.
* Converting a float to an integer cuts towards zero. A NaN gives 0, and a value out of range gives the nearest limit of the
  integer type (a negative value converted to an unsigned type gives 0). The C standard leaves this undefined.
* `%`, shifts and the bit operators refuse a floating operand with `E-TYPE`. A floating array size or index is refused too.
* The library takes code space and is slow on an 8-bit core. Use integers or fixed point where the speed or the size matters.
* `printf` takes `%f` (section 6.4) but not `%e` or `%g` (`E-UNSUPPORTED`); `<math.h>` is not provided.

The library is checked against the host's own single-precision arithmetic, bit for bit, by `tests/floatfuzz.rs`. See chapter 13.

#### 5.3.2a 64-bit integers

`long long` and `unsigned long long` (and `int64_t`, `uint64_t` and the rest of the 64-bit `<stdint.h>` types) have 64 bits. The
PIC18 has no 64-bit arithmetic and neither has the shared back end, so a 64-bit value is eight bytes, low word first, that is copied
like a structure, and its operators are C routines that the compiler adds to a program that has `long long` in it
([ADR 0005](adr/0005-64-bit-integers.md)). A program that does not use the type does not see the library, and a routine of it that
is never called costs nothing.

* Everything C allows on an integer works: `+ - * / %`, `& | ^ ~`, `<< >>`, the comparisons, `&& || ! ?:`, `++ --`, compound
  assignment, casts to and from every integer type, `float` and `double`, `_Bool`, arguments, results (also in recursive
  functions), arrays, structure members, pointers, initialisers, `sizeof`, `switch`, array indices and pointer offsets (only
  the low 32 bits of an index or offset count), `%lld %llu %llx %llX %llo` in `printf`.
* The usual arithmetic conversions make an operation 64-bit when one operand is, and unsigned when a 64-bit operand is.
* A shift count of 64 or more gives 0, or all ones for `>>` of a negative value. Division by zero gives all ones, and the
  remainder is the dividend; neither traps (the same as the narrower types, see section 12).
* A conversion from a float cuts towards zero; a not-a-number gives 0 and a value out of range the nearest limit.
* **Cost.** An operation is a call and some copying: a multiplication is about as slow as a 32-bit division, and a 64-bit division
  runs a loop of 64 steps. Keep `long` where 32 bits are enough.
* **Not atomic.** An interrupt that changes a 64-bit variable can come between the reads of its words. The library routines are
  shared like any function, so a program may not use 64-bit arithmetic in an interrupt routine and in the main line.
* A 64-bit value is refused as a bit-field type and in a conversion to or from a pointer (`E-TYPE`). A `const` 64-bit object is kept in RAM,
  not in program memory, and a `const long long *` reads it.

#### 5.3.3 Pointers

| Kind | Size | Holds |
|---|---|---|
| `T *` (data pointer) | 16 bits | an address in data memory |
| `const T *` ("generic") | 24 bits | bit 23 set: data memory; clear: program memory |
| pointer to function | 8 bits | the number of the function, 0 for null |

A `const T *` can point to a `const` table in program memory and to ordinary RAM, so the same function can print a string
literal and a string in RAM. Converting between pointer kinds follows [ADR 0003](adr/0003-pointer-kinds.md): `void *`, null and
casts work, and a conversion that drops `const` or changes signedness gets a warning (`W-PTR-QUAL`, `W-PTR-SIGN`).

A pointer to function holds a small number that names the function, not an address. A call through it goes to a hidden
dispatcher for the function's signature, which tests the number and calls the right function directly, so the back end still
sees every call. At most 255 functions may have their address taken. A function pointer cannot be converted to an integer or
to a pointer to a different function type, and `sizeof` of one is 1 (XC8 gives 2 or 3).

#### 5.3.4 Structures, unions, enumerations and bit-fields

* Members are packed with no padding and no alignment, as XC8 does. `sizeof` of a structure is the sum of its members.
* Bit-fields ([ADR 0012](adr/0012-wide-and-signed-bit-fields.md)) of up to 8 bits start at the low bit of a byte and never cross a
  byte, as in XC8; a field that does not fit starts the next byte. A wider field, up to the width of its type (`int` 16 bits,
  `long` 32), starts a byte and takes the bytes it needs; following fields may use the rest of its last byte. A field of plain `int`
  is unsigned, as in XC8; any other field has the signedness of its type, so `signed int s : 4` holds -8 to 7 (XC8 makes it
  unsigned with a warning). A field reads as a `char` of its signedness when it has up to 8 bits, as `int` when it has fewer
  than 16, and as its own type from 16 bits (`_Bool` for a `_Bool` field). A constant that does not fit is cut, with `W-OVERFLOW`.
  The address of a field and `sizeof` of one are errors. A store to a field shares a read-modify-write of its bytes with the
  fields beside it, so an interrupt that changes those bytes can interleave with it.
* A flexible array member, `struct msg { unsigned char len; unsigned char data[]; };`, is the last member of a structure with
  other members. It adds nothing to `sizeof`, cannot be initialised, and is reached through a pointer to a larger object:
  `struct msg *m = (struct msg *)buf; m->data[i]`. Assignment copies the members before it. Such a structure is not an array
  element or a member of another structure (`E-TYPE`).
* Initialisers (C99 6.7.8): nested braces, brace elision, `.member` and `[index]` designators (also chained, `[1].x = 3`),
  string literals for `char` members, bit-fields, `struct S b = a;`. A static object is written at start-up; an automatic one is
  cleared where the list leaves gaps and then assigned member by member, so its elements may be run-time values. A `const`
  structure is kept in RAM.
* Structures by value (M4e): a parameter of structure type is an ordinary variable of the function that the caller fills from the
  argument, a function may return a structure (`s = f();`, `g(f())`, `f().member`, `return f();`), and `a = b` copies. The
  structure that is the value of `?:`, `=` or `,` can be used in the same places (it is a copy, and cannot be assigned to). Limits:
  an argument over 128 bytes, a result over 255 bytes, no call through a function pointer of such a function, and a function
  that returns a structure may not be part of a call cycle (an error at the call).
* An enumeration has the smallest of `unsigned char`, `signed char`, `unsigned int` and `int` that holds its constants (signed
  when one is negative), as in XC8; its constants have type `int`.

#### 5.3.5 Type qualifiers

* `const`: an initialised `const` object of integer type that is not `volatile` is placed in program memory when it is a static
  object or an array. Reading it costs table reads; take its address with a `const T *`.
* `volatile`: every access is made, in program order. An object whose address is taken is treated as `volatile` by every
  optimisation ([ADR 0009](adr/0009-address-taken-is-volatile.md)).
* `restrict` is accepted and not used.

#### 5.3.6 Storage classes

* `static`, `extern` and plain declarations work as in C. A function's locals and parameters live at fixed addresses
  (section 8.3); `static` locals do too, and keep their value between calls.
* `register` and `inline` are accepted and change nothing in the code; `&` on a `register` object is an error, as the
  standard says. `auto` is the default.
* Static objects are zero-filled at start-up and then initialised by constants or address constants. Automatic objects are not
  cleared.
* A file-scope declaration with neither `extern` nor an initialiser is a tentative definition (C99 6.9.2), and its type may be
  completed later in the same file: `int a[];` takes the size a later declaration gives, or one element, and
  `struct s x;` may come before `struct s` is defined, which it must be by the end of the file. With `static` the type has to
  be complete at once.

#### 5.3.7 Variable length arrays

`int a[n];` in a function, with `n` a value known only at run time, takes `n * sizeof(int)` bytes from a pool of RAM and gives
them back when the block ends (ADR 0010). The pool is 256 bytes unless `--vla-size N` says otherwise, it exists only in a program
that has such an array, and it is shared by every array of the program like a stack: the arrays of a function that calls
another are below the other's.

```c
int sum(int n)
{
    int a[n], i, s = 0;
    for (i = 0; i < n; i++) a[i] = i;
    for (i = 0; i < n; i++) s += a[i];
    return s + sizeof a;            /* sizeof a is n * 2, found at run time */
}
```

* The first dimension may vary and the element must have a constant size: `int a[n]`, `struct P p[n]`, `int m[n][3]`. `int m[3][n]`
  is `E-VLA`. `sizeof a` and `sizeof(int[n])` are run-time values; `a[i]`, `a + i`, `*a` and passing `a` work as for any array.
* A parameter `int a[n]` or `int a[*]` is a pointer, as always; `n` is not evaluated.
* An array cannot be initialised, `static`, `extern`, a member or a typedef; `&a` and `int (*p)[n]` are refused. A function an
  interrupt routine can reach may not declare one (the pool is shared with the main line).
* **Overflow.** An array that does not fit what is left of the pool (or a negative or enormous size) resets the part, as a
  recursion deeper than the software stack does (ADR 0008); the program starts again from `main`. Size the pool for the worst
  case: `--vla-size`, and `--report` lists it with the other RAM objects (`__vla_pool`).
* **Lifetime.** The end of the block, `break`, `continue` and `return` give the arrays back. `goto` out of a block does not: its
  arrays stay in the pool until the block that holds the label ends.
* `__STDC_NO_VLA__` stays 1: variably modified types other than these are not supported.

### 5.4 Memory allocation and access

The compiler chooses all addresses: RAM for globals and locals, program memory for code and constant tables. There are no
sections to name and no linker script. `--report` lists the placement. The back end may place locals of different functions at
the same address when those functions are never active together (a function and the functions it calls are not; two functions
called one after the other are). Banking is handled by the compiler: you never write a bank selection.

### 5.5 Operators and statements

All operators of C99 on integers are implemented (arithmetic, bitwise, shifts, comparisons, `&&`, `||`, `!`, `?:`, `,`,
assignment and compound assignment, `++`, `--`, casts, `sizeof`, `_Alignof`, calls, subscripts, `&`, `*`, pointer arithmetic,
pointer difference). All statements are implemented: `if`, `while`, `do`, `for` (with a declaration), `switch`, `goto`, labels,
`break`, `continue`, `return`. A `case` label inside a nested statement of the `switch` (Duff's device) is refused.

Operands narrower than `int` become `int` (16 bits). The usual arithmetic conversions follow C99 6.3.1.8 on the widths 16, 24,
32 and 64, so `-1 < 1u` is false. Operands are evaluated left to right, and an operand with side effects on the right of a binary
operator makes the left operand be read first. See `DIALECT.md` for division by zero, shifts by too large a count and signed
overflow, which wrap and never trap.

### 5.6 Register usage

The back end uses the working register, the file select registers FSR0 to FSR2 (FSR2 as the software stack pointer in programs
with recursion), the table pointer and the product registers as it needs them, and a few bytes of the access bank as scratch.
It does not expect C code to preserve any of them. A routine written in assembly (section 5.12) must not assume any register
keeps its value across a call of a C function.

### 5.7 Stacks

There is no run-time stack for ordinary functions: parameters, locals and return values are at fixed addresses. The hardware
return stack holds the return addresses of calls; the compiler computes the deepest nesting and refuses a program whose call
nesting exceeds the stack of the device. Recursive functions use a software stack (section 8.4).

### 5.8 Functions

* Parameters and results of integer, floating, pointer and structure type are supported.
* A function may be variadic: `int sum(int n, ...)`, read with `<stdarg.h>` ([ADR 0006](adr/0006-printf-and-varargs.md)):

  ```c
  #include <stdarg.h>
  int sum(int n, ...)
  {
      va_list ap;
      int s = 0;
      va_start(ap, n);
      while (n--)
          s += va_arg(ap, int);
      va_end(ap);
      return s;
  }
  ```

  Each call stores its variable arguments in an area of the function, after the default promotions: `char`, `short` and `_Bool`
  are passed as `int`, `float` as `double` (the same here), an array as a pointer. `va_arg` takes the promoted type; `va_arg(ap,
  char)` is an error. Integers, `long long`, floating values, pointers and structures can be passed. The area takes as many
  bytes of RAM as the call that passes the most; its address is taken, so it is volatile. A `va_list` may be passed to another
  function (a `vprintf`-like helper), and `va_copy` copies one. A variadic function can be recursive. It cannot be called
  through a function pointer (`E-UNSUPPORTED`). `printf` and `sprintf` are not such functions: they are expanded at compile
  time (section 6.4).
* Recursion, direct and indirect, is supported (section 8.4).
* A function nothing calls is removed from the image.
* `main`, interrupt routines and functions called from them are placed so that they cannot share RAM with the main program
  (section 7).
* A function cannot be declared with a parameter of `void` type or with the result of an array or function type.

### 5.9 Interrupts

See chapter 7.

### 5.10 Main, runtime start-up and reset

See chapter 8.

### 5.11 Libraries

See chapter 6.

### 5.12 Mixing C and assembly

`asm("instruction");` inside a function inserts the instruction. Examples are `asm("nop")`, `asm("clrwdt")` and `asm("sleep")`.
At file scope the only form accepted is `asm("NAME equ VALUE");`, which Microchip's device headers use and which is
dropped. Inline assembly is passed through to `pic-as`; the compiler does not look at it, so a function that contains it is
not optimised across the `asm` and the registers it uses are your concern.

### 5.13 Optimisations

See chapter 9.

### 5.14 Preprocessing

Trigraphs are replaced, as the standard requires (`"??("` is `"["`; write `"?\?("` to keep the three characters), and
digraphs are read. A trigraph in a literal, or one that joins two lines, is warned about (`W-TRIGRAPH`). All C99 directives are supported: `#define` (object-like, function-like, variadic, `#`, `##`, and the GNU `, ##__VA_ARGS__`),
`#undef`, `#if` family with `defined`, `#include` (quoted, angled, macro-expanded), `#error`, `#warning`, `#pragma`, `#pragma once`,
`_Pragma`. Predefined: `__LINE__`, `__FILE__`, `__COUNTER__` and the macros of section 4.4; in a function, `__func__` is its name. Expressions in `#if` are evaluated in
64 bits. `#line N` and `#line N "file"` set what `__LINE__` and `__FILE__` say; diagnostics keep giving the place in the file
as it is. `__DATE__` (`"Dec  4 2026"`) and `__TIME__` (`"14:05:09"`) give the moment the compiler started, in UTC; when the
environment variable `SOURCE_DATE_EPOCH` is set (seconds since 1970), they give that moment instead, so that a build can be
repeated byte for byte. A value that is not a whole number of seconds from 0 to the end of the year 9999 is an error (`E-PP`),
so that a build is never silently not repeatable.

### 5.15 Linking programs

Name every source file of the program on one command line:

```
cpic main.c uart.c lcd.c --device 18F27Q10 -o app.hex
```

Each file is a translation unit of its own, with its own macros, `static` names, tags and typedefs; `extern` names and
functions are shared, as in C ([ADR 0011](adr/0011-linkage-in-the-front-end.md)). There are no object files and no libraries
to link: all the files are compiled each time, so that variables are overlaid and unused functions removed across them. The
`pic-as` step assembles the single assembly file and places it.

* Declarations of one name in different files must agree, structures member by member; a name is defined in one file only
  (`E-REDECL`). `int x;` in two files is two definitions, also when one of them declares `x` `extern` first: write
  `extern int x;` in the header and define `x` in one file.
* A name that is used and defined nowhere is `E-UNDEF`.
* The routines and data of the built-in headers are in the program once, however many files include them.
* `#pragma config` lines and `_XTAL_FREQ` are the program's: put the configuration in one file. Two files that set one
  configuration bit differently are `E-CONFIG`.
* A fixed address (`__at`) belongs on the declaration the files share.

---

## 6. Libraries

### 6.1 Built-in headers

These headers are part of the compiler. Their functions are written in C and compiled with the program, and only the functions
a program calls take space.

| Header | Content |
|---|---|
| `<cpic.h>` | the registers of the part, `NOP()`, `CLRWDT()`, `SLEEP()`, `RESET()`, `ei()`, `di()`, `__delay_ms`, `__delay_us` |
| `<xc.h>` | `<cpic.h>` and the macros `__XC8`, `__PICC18__`, `_XC8_VERSION`, for source written for XC8 |
| `<stdint.h>` | fixed-width types up to 64 bits, limits |
| `<float.h>` | the characteristics of `float`, `double` and `long double`, which are all IEEE single precision: `FLT_MANT_DIG` 24, `FLT_DIG` 6, `FLT_EPSILON`, `FLT_MIN`, `FLT_MAX`..., the `DBL_` and `LDBL_` ones equal to them; no subnormals, so `FLT_TRUE_MIN` (C11) is `FLT_MIN`, where XC8 gives the smallest subnormal |
| `<stdarg.h>` | `va_list`, `va_start`, `va_arg`, `va_copy`, `va_end` (section 5.8) |
| `<uchar.h>` | `char16_t`, `char32_t`; no conversion functions |
| `<stdbool.h>`, `<stddef.h>`, `<limits.h>`, `<stdalign.h>`, `<stdnoreturn.h>`, `<iso646.h>` | as in the standard (`<stddef.h>` has `NULL`, `size_t`, `ptrdiff_t`, `offsetof`) |
| `<string.h>` | `memcpy`, `memmove`, `memset`, `memcmp`, `memchr`, `strlen`, `strcpy`, `strncpy`, `strcat`, `strncat`, `strcmp`, `strncmp`, `strchr`, `strrchr`, `strstr` |
| `<ctype.h>` | `isalnum` ... `isxdigit`, `tolower`, `toupper`, in the C locale |
| `<stdlib.h>` | `abs`, `labs`, `atoi`, `atol`, `strtol`, `strtoul`, `rand`, `srand`, `qsort`, `bsearch`, `exit`, `abort`; XC8's `itoa`, `utoa`, `ltoa`, `ultoa` (buffer first) |
| `<stdio.h>` | `printf`, `sprintf`, `puts`, `putchar` (section 6.4) |

`<math.h>` is not provided, and `printf` has `%f` only. There is no `malloc` and no heap, no `div`
and `ldiv`, and no `<time.h>`, `<setjmp.h>` or `<signal.h>`.

### 6.2 `<cpic.h>` macros

| Macro | Does |
|---|---|
| `NOP()`, `CLRWDT()`, `SLEEP()`, `RESET()` | the instruction of that name |
| `ei()`, `di()` | set or clear the global interrupt enable bit: `INTCONbits.GIE`, or `INTCON0bits.GIE` on the PIC18-Q41 parts. With two priorities it is GIEH, which holds off both (section 7.3) |
| `__delay_ms(n)`, `__delay_us(n)` | section 5.2.5 |

### 6.3 Departures in `<string.h>` and `<stdlib.h>`

* `memchr`, `strchr`, `strrchr` and `strstr` return `const` pointers (C returns `void *` or `char *`). A result inside program
  memory stays valid as a generic pointer; assigning it to a non-const pointer warns.
* The `end` argument of `strtol` and `strtoul` may be a `char **`, as in C, or a `const char **`. A `char *` cannot point into
  program memory, so for a string there (a literal, a `const` array) pass a `const char **`; a `char *` receives a null pointer.
  The choice is made by a macro of the same name, so a call through a pointer to `strtol` takes only the `char **` form.
* `rand` is a linear congruential generator; its sequence is not the same as XC8's.

### 6.4 `printf` and `sprintf`

`printf` and `sprintf` are not functions in the usual sense ([ADR 0006](adr/0006-printf-and-varargs.md)). When the format is a
string literal, the compiler expands the call into calls of small routines, one for each piece of text and each conversion, so a
conversion that no call uses costs nothing. The program supplies the output routine, as with XC8:

```c
#include <cpic.h>
#include <stdio.h>
void putch(char c) { while (!PIR3bits.TX1IF) ; TX1REG = c; }

printf("t=%d.%02u V\n", whole, frac);
```

| Item | Supported |
|---|---|
| Conversions | `d i u o x X c s %`, and `f` (`F`) for a `float` or `double` argument |
| Flags | `-` `0` `+` space `#` |
| Width | a number up to 255 |
| Length | `l` (long); `h` and `hh` are accepted and ignored |
| Result | the number of characters written |
| Precision | `%f` only: `.0` to `.9`, default 6, rounded to nearest with ties to even (`printf("%.1f", 2.25)` prints `2.2`); `inf`, `-inf` and `nan` print as words |
| Not supported | `%e %g %a`, a precision on any other conversion, `*`, `ll`, `%p`, `%n`, a format that is not a string literal, input functions |

`sprintf(buf, "...", ...)` writes to `buf` and ends it with a null. `puts` and `putchar` call `putch`, which only a program that writes output has to define. A mismatch between the
number of conversions and the number of arguments is an error. The routines share their output state, so do not call `printf`
from an interrupt routine and from the main line. `%f` needs a floating argument (an integer is `E-PRINTF`, since C leaves it undefined); every digit printed is that of the float's exact value.

---

## 7. Interrupts

### 7.1 Writing an interrupt routine

```c
void __interrupt() isr(void)
{
    if (PIR0bits.TMR0IF) {
        PIR0bits.TMR0IF = 0;
        ticks++;
    }
}
```

* `void __interrupt() name(void)` is the routine at the interrupt vector. It takes no parameters, returns nothing, cannot be
  `static` and cannot be called.
* With one routine and no priority named, it is at the vector at address 0008h and the compatibility mode (IPEN clear) is used.
* With `__interrupt(high_priority)` and `__interrupt(low_priority)` the routines are at 0008h and 0018h and the priority
  interrupt bit IPEN is set at start-up. A routine with no priority is high priority when another names one. There is one
  routine per vector.
* The compiler saves and restores what the routine uses. For the high-priority vector the device's shadow registers are used.
* On the PIC18-Q41 parts the routines are at the same two vectors, which needs the configuration bit `MVECEN` off; the
  compiler sets it (section 5.2.4).

The vector addresses and the IPEN behaviour are from the device data sheet (DS40002043, interrupt chapter).

### 7.2 Calling functions from an interrupt routine

A routine may call functions. The functions it reaches get frames of their own, so a call from the interrupt cannot overwrite the
variables of a call that the main line was making. A function that is reached from an interrupt routine and from the main line
(or from two routines) is an error, because both would use the same variables; give each its own copy of the function.

### 7.3 Sharing data with the main line

An object that an interrupt routine and the main line both use must be `volatile`. A multi-byte object is not read or written
atomically: disable interrupts (`di()`), copy it, and enable them again (`ei()`), or compare two reads. A bit-field store is a
read-modify-write of its byte.

On the PIC18F27Q10 and the K22 parts an interrupt that arrives as `GIE` is being cleared can still be taken (seen in
simulation, not tried on a part), and the return from it sets the bit again. `di()` therefore clears the bit until it reads back clear; use it rather than a single
`INTCONbits.GIE = 0;`. On the Q41 parts one write is enough. With two priorities `ei()` sets only GIEH: the low priority also
needs its own enable, GIEL, set once.

---

## 8. Program start-up, memory and the stacks

### 8.1 Start-up

At reset the program:

1. clears the RAM that holds static objects;
2. writes the initial values of initialised static objects, including address constants, then the configuration of interrupt
   priority when `__interrupt` priorities are used;
3. runs `main`;
4. when `main` returns, halts in a loop. The return value of `main` is discarded.

Configuration words and ID locations are not code: they go to the hex file from `#pragma config`.

### 8.2 Program memory

Code, the `const` tables placed in program memory, and string literals used through `const char *` go to program memory. The
size of the image is printed after the build. An image larger than the device's program memory is an error (`E-ROM`).

### 8.3 Data memory

Every variable has a fixed address chosen by the compiler. `--report` shows each object with its address and size. Locals and
parameters of different functions share RAM when their functions cannot be active at the same time. A `static` or global object
has its own place for the whole run.

### 8.4 Recursion and the software stack

A function that can call itself (directly or through others) saves its variables and its return address on a software stack
before the recursive call and restores them after it ([ADR 0008](adr/0008-software-return-stack.md)). The stack takes the RAM the
program leaves free, or `--stack-size N` bytes. The depth is bounded by that RAM, not by the hardware return stack (31 levels
on the PIC18F27Q10 and the K22 parts, 127 on the Q41 parts). A call that would overflow the stack sets the stack-overflow flag
and executes RESET, as a hardware stack overflow does with the reset enabled. The compiler cannot prove the depth of a recursive function.

Because the caller's variables are restored after a recursive call:

* a pointer to a local of a recursive function does not stay valid across a call that can come back to the function, and
* a function that returns a structure may not be recursive (it is refused).

---

## 9. Optimisation

The back end optimises by default. Among its passes: constant folding and propagation (also through calls and across
functions), removal of dead code and unused functions, inlining of functions called once, specialising a function for a
constant argument when that makes the program smaller, sharing RAM between functions that are not active together, and
removing stores whose value is never read. `-O0` switches all of it off. `volatile` objects, objects whose address is taken, and
device registers are never optimised away. See [ADR 0009](adr/0009-address-taken-is-volatile.md).

---

## 10. Diagnostics

A diagnostic has the form

```
file.c:LINE:COL: error[E-CODE]: message
    the source line
    ^^^^ the place
  = help: what to do
```

An error stops the build and nothing is written. A warning does not. `cpic` never compiles an unsupported construct as
something else: it is refused with `E-UNSUPPORTED` and the message says what is missing.

| Code | Meaning |
|---|---|
| `E-SYNTAX`, `E-LEX` | the text is not C |
| `E-PP`, `E-PP-INCLUDE`, `E-PP-ERROR` | a preprocessor error; a file that cannot be found; `#error` |
| `E-DECL`, `E-REDECL`, `E-UNDEF` | a bad, repeated or undeclared name |
| `E-TYPE` | a type error: operand, conversion, member, assignment |
| `E-LVALUE` | something that must be an object is not |
| `E-CONST`, `E-STATIC-ASSERT` | a constant expression is needed or `_Static_assert` failed |
| `E-ALIGN` | a bad or misplaced `_Alignas` |
| `E-GENERIC` | a `_Generic` with no matching, or two matching, associations |
| `E-VLA` | a variable length array that cannot be built |
| `E-INIT` | an initialiser is wrong |
| `E-ARGS` | the arguments of a call do not match |
| `E-INDEX`, `E-CASE`, `E-LABEL`, `E-STMT` | statements: bad index, duplicate or misplaced `case`, label problems |
| `E-MAIN` | `main` has the wrong form |
| `E-ISR` | a problem with an interrupt routine |
| `E-CONFIG` | an unknown configuration setting or a bad value |
| `E-DELAY` | `_XTAL_FREQ` or a delay value is not usable |
| `E-PRINTF` | a bad `printf` format or argument count |
| `E-DEPTH` | an expression nests too deeply for the compiler |
| `E-UNSUPPORTED` | valid C that `cpic` does not do yet; the message names what |
| `W-OVERFLOW` | a constant does not fit its type and was changed |
| `W-INIT` | excess elements in an initialiser |
| `W-PTR-INT`, `W-PTR-SIGN`, `W-PTR-QUAL`, `W-PTR-CMP` | a pointer conversion or comparison that loses information |
| `W-RETURN`, `W-RETURN-LOCAL` | missing return value; returning the address of a local |
| `W-SHIFT`, `W-DIV0`, `W-BOUNDS` | a shift count, division by zero, or index that is out of range |
| `W-UNUSED`, `W-DECL`, `W-MULTICHAR` | an unused value, an empty declaration, a multi-character constant |
| `W-CONFIG` | a configuration value was cut to fit |
| `W-PP-WARNING`, `W-PP-REDEF` | `#warning`; a macro redefined differently |

A header of the device pack that a program includes by name, and the assembler, can add their own messages; assembler messages
are shown with the prefix `pic-as:`.

The full reference, with one real example of every code, the meaning of each and what to do about it, is
[manual/diagnostics.md](manual/diagnostics.md).

---

## 11. Implementation-defined behaviour

The table follows the order of C99 Annex J.3. The complete list with the tests is in [`DIALECT.md`](DIALECT.md).

| Area | Behaviour |
|---|---|
| Environment | freestanding; `main` is `int main(void)` or `void main(void)`; the program halts when it returns |
| Identifiers | `$` is allowed; significant length is not limited; no universal character names |
| Characters | `char` is 8 bits and unsigned by default; a multi-character constant gets a warning and has the value of its characters |
| Integers | `short` and `int` 16 bits, `long` 32, `long long` 64, `__int24` 24; signed overflow wraps; right shift of a negative value is arithmetic; conversion to a narrower type wraps |
| Shift counts, division | a count of the width or more gives 0 (all ones for `>>` of a negative value); division by zero gives all ones with remainder equal to the dividend; neither traps |
| Floating point | 32-bit IEEE 754 for `float`, `double`, `long double`; round to nearest even; denormals read as zero |
| Pointers | 16-bit data, 24-bit generic (`const`), 8-bit function pointers; integer to pointer conversion by cast |
| Arrays | up to the data memory size |
| Structures | packed, no padding or alignment; bit-fields as in 5.3.4 (plain `int` fields unsigned, others signed as their type; wider than a byte from a byte boundary); a union overlaps its members |
| Enumerations | the smallest of `unsigned char`, `signed char`, `unsigned int`, `int` that holds the constants |
| Qualifiers | access to a `volatile` object is made exactly as written |
| Preprocessing | integers in `#if` are 64-bit; `#pragma config` and `#pragma once` are the pragmas with an effect |
| Library | section 6; `rand` differs from XC8's |

---

## 12. Differences from MPLAB XC8

| Topic | MPLAB XC8 | `cpic` |
|---|---|---|
| Programs | `.c` files and libraries, compiled separately and linked | the `.c` files are compiled together each time; no object files or libraries |
| Device header | `<xc.h>`, from the compiler and the device pack | `<cpic.h>`, from the compiler's device descriptions; `<xc.h>` is accepted. What is not declared: section 5.2.1 |
| Compiler options | `-mcpu`, `-Wl,...`, `-O1/-O2/-O3/-Os`, ... | the options of section 4.2 |
| Pointers to functions | 2 or 3 bytes holding an address | 1 byte holding the function's number |
| `printf` | a variadic library function | expanded at compile time from a literal format; `%f` but no `%e` or `%g` |
| `rand` | XC8's generator | a linear congruential generator |
| Return stack for recursion | compiled stack, reentrant functions need qualifiers | automatic software stack for recursive functions |
| Interrupt routines calling functions | allowed, the function is duplicated when also called from main | a function reached from an interrupt and from main is an error |
| `const` structures | in program memory | in RAM |
| Bit-fields | at most 8 bits, always unsigned | as wide as the type; `signed` and other signed types are signed (plain `int` stays unsigned) |
| `va_arg` of a structure | refused | supported |
| `__delay_ms` argument | a floating-point constant expression is allowed | an integer expression; `_XTAL_FREQ` an integer |
| `__persistent`, `__eeprom`, `__interrupt(__base/__irq/__flags)`, `__near`/`__far`, `__section`, `__attribute__` other than `interrupt` | accepted | not provided; `__eeprom` does not exist for PIC18 |
| `long long` | 64 bits | 64 bits, by a library ([ADR 0005](adr/0005-64-bit-integers.md)); see section 5.3.2a |
| Diagnostics | numbered messages | codes such as `E-TYPE` with the position, the line and a hint |
| Optimiser | levels with assembler-level passes | one default level, `-O0` for none |

The compiler does not claim bit-for-bit identical output with XC8; the test suite checks that a program computes the same
results.

---

## 13. Limits and what is not built yet

Refused with a diagnostic (`E-UNSUPPORTED` for most), in the order they are planned:

| Feature | Notes |
|---|---|
| `<math.h>`, `printf` `%e`/`%g`, hexadecimal floating constants, floating `_XTAL_FREQ` | after the floating-point library, which is done |
| `_Alignas` of more than 1, pointers to variable length arrays and variable inner dimensions, `<uchar.h>` conversion functions | |
| Devices other than the PIC18 family | |
| `__persistent`, other `__interrupt` forms | |
| A call through a pointer to a variadic function | |

Hard limits: 255 functions with their address taken; structures passed by value up to 128 bytes and returned up to 255 bytes;
a width of at most 255 in a `printf` conversion.

---

*This guide is also built as one PDF, `docs/cpic-users-guide.pdf`, by `python3 tools/manual/build.py` (pandoc and
WeasyPrint).*

*This guide is a working document. When a feature changes, change it here, in `CHANGELOG.md` and in the table of
`DIALECT.md` in the same commit.*
