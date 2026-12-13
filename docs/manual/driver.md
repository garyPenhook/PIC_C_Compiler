# 4. Command-line Driver

Part of the [cpic C Compiler User's Guide](../MANUAL.md).

`cpic` is the only program you run. It reads the C source files, compiles them into one assembly file, runs `pic-as` (for a
PIC18 or PIC16) or `xc-dsc-gcc` (for a dsPIC33) to assemble and link that file, and prints a summary of the memory the program uses. This chapter describes how to run it,
what it does at each step, the files it writes, its messages, every option, and where it looks for the tools and files it
needs.

## 4.1 Invoking the compiler

```
cpic FILE.c... --device NAME [OPTION...]
```

* `FILE.c...` are the C source files of **one program**. All of them are compiled together each time; there are no object
  files and there is no separate link step (section 4.2, section 5.15).
* `--device NAME` is required: it names the part (section 4.6.1).
* Options and file names may come in any order. An option that takes a value takes the next argument (`-o app.hex`); `-I`
  and `-D` also take a value written onto them (`-Iinc`, `-DDEBUG`).
* An argument that starts with `-` and is not an option is an error: `cpic: unknown option ...`, followed by the usage.
* A file ending in `.s`, `.S`, `.asm` or `.as` is an assembly module, linked with the program (section 5.12.4). A program
  has at least one C file. An `.inc` file is refused: the modules that need it include it.

The smallest command builds one file:

```
cpic main.c --device 18F27Q10
```

This writes `main.hex` and the files of section 4.4.2 beside `main.c`. A program of three files with its own include folder,
written to a build folder:

```
cpic main.c uart.c lcd.c --device 18F27Q10 -I include -o build/app.hex
```

### 4.1.1 Long command lines

`cpic` takes its arguments from the command line only; it has no command file. A build tool (section 4.8) keeps a long list
of files in one place.

### 4.1.2 Exit status

| Status | Meaning |
|---|---|
| 0 | the build succeeded (with or without warnings), or `--help` was given |
| 1 | an error: in the source, on the command line, in finding a tool, or in assembling and linking |
| 101 | the compiler itself failed (a fault in `cpic`; please report it with the source that caused it) |

A build tool can therefore stop on the first failure by checking the status, as `make` does.

## 4.2 The compilation sequence

```
main.c  uart.c  ...              the source files of the program
  |   preprocessor               each file on its own: #include, macros, conditional text
  |   parser                     each file on its own: the syntax tree
  |   checker                    types, constants, conversions; the files joined into one program
  |   back end                   optimisation, RAM allocation, code generation
app.S                            one assembly file for the whole program
  |   pic-as                     assembler and linker: MPLAB XC8 (PIC18, PIC16)
  |   or xc-dsc-gcc              or MPLAB XC-DSC, then xc-dsc-bin2hex (dsPIC33)
app.hex                          the program image, with app.map, app.elf and the rest of section 4.4.2
```

*Figure 4-1. The compilation sequence.*

Each source file is preprocessed and parsed as its own translation unit, with its own macros and its own `static` names;
the checker then joins the files into one program, matching each `extern` name to its one definition (section 5.15). From
there on there is one program: the back end sees every function and every call, which is what lets it place each function's
variables at fixed addresses, share RAM between functions that are never active together, and leave out anything no one
calls.

Nothing is written when the source has an error: the message is printed and the compiler stops before the back end. With
`-S` the sequence stops after `app.S` is written, and `pic-as` is not run.

## 4.3 Runtime files

XC8 links a program with library and start-up files chosen for the part. `cpic` has neither: what a program needs beyond its
own source is generated or compiled with it.

| What | Where it comes from |
|---|---|
| Start-up code (clearing RAM, initial values, the jump to `main`) | generated for each program by the back end; only what the program needs (section 5.10) |
| Interrupt entry and exit (saving and restoring registers) | generated for each interrupt routine (section 5.9) |
| The standard headers and their functions (`<string.h>`, `<stdlib.h>`, ...) | built into the compiler as C source, compiled with the program; a function the program does not call takes no space (chapter 9) |
| The register declarations of `<cpic.h>` | written by the compiler from its description of the part (section 5.2.3) |
| Floating-point arithmetic | a library (C, and assembly for `+ - * /` on the PIC18 and PIC16), added to a program that uses `float` or `double` (section 5.3.2) |
| 64-bit arithmetic | a library in C, added to a program that uses `long long` (section 5.3.3) |
| `printf` | expanded at each call into calls of small routines (section 9.6) |
| Microchip's device headers (`<pic18f27q10.h>`, ...) | read from the device pack, for a program that includes one by name (section 4.7.3) |

## 4.4 Compiler output

### 4.4.1 What the compiler prints

Messages go to the standard error. A successful build prints one line that names the files and the size of the program in
words, then a summary of the memory used:

<!-- check: skip -->
```c
/* main.c */
#include <cpic.h>
#pragma config FEXTOSC = OFF, RSTOSC = HFINTOSC_64MHZ, WDTE = OFF
int main(void)
{
    TRISBbits.TRISB0 = 0;
    for (;;)
        LATBbits.LATB0 ^= 1;
}
```

```
cpic: main.c -> main.hex (11 words)
PIC18F27Q10:
  Flash █░░░░░░░░░░░░░░░░░░░░░░░      22 / 131072 bytes  (0.0%)
  RAM   ░░░░░░░░░░░░░░░░░░░░░░░░       0 / 3359 bytes  (0.0%)
```

The bars are in colour when the standard error is a terminal; the environment variable `NO_COLOR` turns the colour off. The
RAM line counts the bytes the program's objects take out of the general-purpose RAM the compiler can use (section 2.1.1). A
program that recurses takes all the RAM left over for its software stack, so its RAM line is near 100% (section 5.7.3).

With `-S` the line is `cpic: wrote main.S (11 words)` and there is no summary, because the program has not been linked.

`--report` adds a table of the words and cycles of each function and of every object in RAM, on the standard output, so that
it can be sent to a file apart from the messages: `cpic main.c --device 18F27Q10 --report > main.txt`. Chapter 8 explains
every column.

### 4.4.2 Output files

The files are written beside the hex file, with its base name. With no `-o` that is the first source file's name:
`cpic main.c uart.c` writes `main.hex`, `main.elf`, `main.map` and `main.lst`.

| File | Written by | Content |
|---|---|---|
| `NAME.S` | `cpic` | with `--save-temps` or `-S`: the assembly of the whole program, for `pic-as` (chapter 6) |
| `NAME.lst` | `cpic` | each C line above its instructions and their addresses (section 4.6.19) |
| `NAME.hex` | `pic-as` or `cpic` | the program image in Intel HEX: code, constant data, configuration words, ID locations and EEPROM data. This is the file a programmer writes into the part |
| `NAME.map` | `pic-as` or `cpic` | the linker's map: where each section was placed, and the symbols (section 7.4) |
| `NAME.elf` | `pic-as` or `cpic` | ELF with DWARF line and variable information about the C source, for a debugger or simulator (section 7.5) |
| `NAME.sym` | `pic-as` or `cpic` | with `--save-temps`: the linker's symbol file |
| `NAME.cmf` | `pic-as` | with `--save-temps`: the Cromwell map file, from which XC8's tools make other debug formats |
| `NAME.hxl` | `pic-as` | with `--save-temps`: the log of Hexmate, the tool of XC8 that writes the hex file |

(The XC8 user's guide, DS-50002737L, describes Hexmate and its `.hxl` log in section 8.2; the `.cmf` file is the input of
XC8's Cromwell utility, which converts debug formats. `cpic` itself reads none of the three. The built-in assembler (section
4.6.14) writes neither `.cmf` nor `.hxl`.)

On the dsPIC33 the files are `NAME.hex`, `NAME.map`, `NAME.elf` and `NAME.lst` (and `NAME.S` with `--save-temps`) only: XC-DSC's linker writes the ELF file and the
map, and `xc-dsc-bin2hex` converts the ELF file to the hex file (section 7.8).

The folder of the hex file is made when it does not exist. `pic-as` works in a temporary folder of its own; its other
intermediate files are not kept. No file is written when there is an error in the source, and an existing hex file is not
replaced by a failed build.

## 4.5 Compiler messages

### 4.5.1 Messages about the source

A message about the source gives the file, the line and the column, its severity and code, the text, the source line with
the place marked, and often a hint:

<!-- check: error E-SYNTAX; as main.c -->
```c
int main(void)
{
    int x = 1
    return x;
}
```

<!-- check: output -->
```
main.c:4:5: error[E-SYNTAX]: expected ';' but found 'return'
        return x;
        ^^^^^^
```

* **Errors** (`error[E-...]`) stop the build after the whole source has been checked, so that one run reports every error it
  can; the last line is then `cpic: N errors; nothing was written`.
* **Warnings** (`warning[W-...]`) are printed and the build goes on.

The code names the kind of problem. Chapter 10 lists every code with an example, what it means and what to do about it.
`cpic` has no option to turn a warning off or into an error: a warning is given when the source does something that is
allowed but very likely wrong, and the way to quieten it is to say in the source what is meant (a cast, a `(void)`, a
suffix).

### 4.5.2 Messages of the driver

Problems that are not in the source are given on one line that starts with `cpic:`. For example:

| Message | Cause |
|---|---|
| `cpic: no --device given` | `--device` is missing |
| `cpic: unknown device 18F99Q10; the PIC18, PIC16 and dsPIC33 parts described are ...` | the part has no description (section 2.1.1) |
| `cpic: unknown option -x` | an option `cpic` does not have |
| `cpic: -o needs a file` | an option that takes a value is the last argument |
| `cpic: the hardware return stack can need 33 levels but the device has 31` | calls nest too deeply (section 5.7.1) |
| `cpic: device pack PIC18F-Q_DFP 1.31.492 not found. Looked for: ...` | `pic-as` needs a pack that is not installed (section 4.7.2) |
| `cpic: warning: device pack PIC18F-Q_DFP 1.31.492 is not installed; using 1.28.451 (...)` | another version of the pack was found and is used |

### 4.5.3 Messages of the assembler

What `pic-as` reports is passed on with `pic-as:` in front; on the dsPIC33, what `xc-dsc-gcc` and `xc-dsc-bin2hex` report is
passed on with `xc-dsc:` in front. A correct program should get none. If `pic-as` fails, the
compiler says `cpic: the assembler or linker failed; see NAME.S` and keeps the assembly file to look at. Please report such a
failure, with the source: it is a fault in `cpic`.

## 4.6 Option descriptions

The options are listed here in the order of the help text (`cpic --help`). Each has an example. Table 4-1 summarises them by
purpose.

*Table 4-1. Option summary.*

| Purpose | Option | Effect | Default | Section |
|---|---|---|---|---|
| Target | `--device NAME` | the part to compile for | none: required | 4.6.1 |
| Language | `-std=c99`, `-std=c11` | the C standard | `-std=c11` | 4.6.2 |
| | `-fsigned-char`, `-funsigned-char` | whether plain `char` is signed | unsigned | 4.6.5 |
| Preprocessor | `-I DIR` | add a folder to the `#include` search | none | 4.6.3 |
| | `-D NAME[=VALUE]` | define a macro | none | 4.6.4 |
| Output | `-o FILE` | the hex file, and the base name of the other files | first source file, with `.hex` | 4.6.6 |
| | `-S` | stop after the assembly file | build the hex file | 4.6.7 |
| | `--lst` | require the listing on the dsPIC33 | the listing is written | 4.6.19 |
| | `--save-temps` | keep `NAME.S`, `.sym`, `.cmf`, `.hxl` | not kept | 4.6.19 |
| Information | `--report` | words, cycles and RAM of every function and object | off | 4.6.8 |
| | `--ir` | the intermediate representation | off | 4.6.9 |
| | `-h`, `--help` | the usage | | 4.6.16 |
| | `-V`, `--version` | the version | | 4.6.16 |
| Optimisation | `-O0` | no optimisation | optimised | 4.6.10 |
| | `-O2` | optimise for speed (PIC18, PIC16) | optimised for size | 4.6.10 |
| | `-O1`, `-Os` | the same as no option | | 4.6.10 |
| Memory | `--stack-size N` | bytes of the software stack | the RAM left free | 4.6.11 |
| | `--vla-size N` | bytes of the pool of variable length arrays | 256 | 4.6.12 |
| Tools | `--devices DIR` | device descriptions to use instead of the built-in ones | built in | 4.6.13 |
| | `--pic-as PATH` | the `pic-as` assembler (PIC18, PIC16) | searched for | 4.6.14 |
| | `--builtin-assembler` | write the hex and debugger files without `pic-as` (PIC18, PIC16) | off, unless no `pic-as` is found | 4.6.14 |
| | `--dfp DIR` | the device pack | searched for | 4.6.15 |

### 4.6.1 `--device NAME`: the part

```
cpic main.c --device 18F46K22
cpic main.c --device PIC18F16Q41
```

Names the part to compile for. The name may be written with or without the `PIC` in front, in any case: `18F27Q10`,
`PIC18F27Q10` and `pic18f27q10` are the same, and so are `16F18345` and `PIC16F18345`. A dsPIC33 part is named in full, in
any case: `dsPIC33CK64MC105` or `DSPIC33CK64MC105`. The parts are those of section 2.1.1; any other name is refused with the list of
the parts. The choice sets the memory sizes, the registers `<cpic.h>` declares, the configuration settings `#pragma config`
accepts, the size of the return stack, the macros of section 4.6.18, and the processor `pic-as` is told of.

### 4.6.2 `-std=c99`, `-std=c11`: the language standard

```
cpic main.c --device 18F27Q10 -std=c99
```

Selects the C standard. The default is C11. The choice sets `__STDC_VERSION__` (`199901L` or `201112L`) and the macros C11
defines (`__STDC_NO_VLA__`, `__STDC_UTF_16__`, ...; section 4.6.18); the language accepted is the same in both, so C11
keywords such as `_Static_assert` and `_Generic` are also accepted with `-std=c99`. Code that must build under both can test
the version:

<!-- check: args -std=c99 -->
```c
#if __STDC_VERSION__ >= 201112L
_Static_assert(sizeof(int) == 2, "int is 16 bits");
#endif
```

### 4.6.3 `-I DIR`: an include folder

```
cpic main.c --device 18F27Q10 -I include -I ../common/include
cpic main.c --device 18F27Q10 -Iinclude
```

Adds `DIR` to the folders `#include` searches, after the ones already given. The search order is in section 4.7.3.

### 4.6.4 `-D NAME[=VALUE]`: define a macro

```
cpic main.c --device 18F27Q10 -D DEBUG
cpic main.c --device 18F27Q10 -DBAUD=9600 -D 'GREETING="hello"'
```

Defines `NAME` as if `#define NAME VALUE` were the first line of every source file; without `=VALUE` the value is `1`. The
quotes around the last example are for the shell, so that the macro's value is the string literal `"hello"`.

<!-- check: args -DBAUD=9600 -DDEBUG -->
```c
#ifndef BAUD
#error "say -DBAUD=... on the command line"
#endif
#if DEBUG
static const unsigned long baud = BAUD;
#endif
```

### 4.6.5 `-fsigned-char`, `-funsigned-char`: the signedness of `char`

```
cpic main.c --device 18F27Q10 -fsigned-char
```

Plain `char` is unsigned by default, as in XC8 (section 5.3.1). `-fsigned-char` makes it signed (−128 to 127);
`-funsigned-char` says the default. The macro `__CHAR_UNSIGNED__` is defined when `char` is unsigned:

<!-- check: args -fsigned-char -->
```c
#include <limits.h>
_Static_assert(CHAR_MIN == -128, "char is signed with -fsigned-char");
#ifdef __CHAR_UNSIGNED__
#error "not with -fsigned-char"
#endif
```

### 4.6.6 `-o FILE`: the hex file

```
cpic main.c uart.c --device 18F27Q10 -o build/app.hex
```

Names the hex file. The other files of section 4.4.2 are written beside it with its base name (`build/app.lst`,
`build/app.map`, ...), and its folder is made when needed. The default is the first source file's name with `.hex`. With
`-S`, `-o` still sets the name of the assembly file: `-S -o build/app.hex` writes `build/app.S`.

### 4.6.7 `-S`: stop after the assembly

```
cpic main.c --device 18F27Q10 -S
```

Writes the assembly file and stops: `pic-as` is not run, and neither the assembler nor a device pack is needed. Use it to
read the code the compiler made (chapter 6), or to check a program on a machine without MPLAB XC8.

### 4.6.8 `--report`: where everything went

```
cpic main.c --device 18F27Q10 --report
```

Prints, on the standard output, the words and static cycle count of each function and the address and size of every object
in RAM. Chapter 8 describes it in full. It may be given with `-S`.

### 4.6.9 `--ir`: the intermediate representation

```
cpic main.c --device 18F27Q10 -S --ir
```

Prints, on the standard output, the program as the front end hands it to the back end: one block per function, one line per
statement. It is meant for finding a fault in the compiler, and its form changes from version to version.

### 4.6.10 `-O0`, `-O1`, `-O2`, `-Os`: optimisation

```
cpic main.c --device 18F27Q10 -O0
```

The optimiser is on unless `-O0` is given. It makes the program small: that is what no option does, and `-Os` and `-O1`
mean the same. `-O2` makes it faster at the cost of flash, on the PIC18 and the enhanced mid-range PIC16; on the dsPIC33 it
changes nothing. With `-O2` the compiler

* does not move repeated runs of instructions into shared routines, each use of which costs a call and a return (PIC18);
* writes out more copies, shifts and comparisons where it would otherwise loop or call a routine;
* chooses a jump table for a `switch` where that is faster.

How much it gains depends on the program. Two measured on the PIC18F27Q10 with the simulator, from `benchmarks`:

| Program | Flash, bytes | Instruction cycles | Flash, bytes, `-O2` | Instruction cycles, `-O2` |
|---|---|---|---|---|
| `bench.c` | 5584 | 1 990 505 | 6368 | 1 040 746 |
| `large/large.c` | 9462 | 1 481 289 | 11684 | 1 221 624 |

A program that fits the part without `-O2` can be too large with it. `-O0` turns off every optimisation of section 5.13: the
code is larger and slower, and each statement's code is plainly there to read. Of several `-O` options the last one counts.
A program that behaves differently with and without `-O0`, or with and without `-O2`, has found a fault in the compiler;
please report it.

### 4.6.11 `--stack-size N`: the software stack

```
cpic main.c --device 18F27Q10 --stack-size 512
```

Sets the bytes of RAM for the software stack that recursive functions use (section 5.7.3). By default the stack takes all
the RAM the program leaves free, so that recursion can go as deep as the part allows. A smaller stack leaves the rest of the
RAM unused by the compiler and makes the summary show the RAM the program really needs. `N` must be a whole number above 0. A
program without recursion has no software stack, and the option changes nothing.

### 4.6.12 `--vla-size N`: the pool of variable length arrays

```
cpic main.c --device 18F27Q10 --vla-size 600
```

Sets the bytes of RAM set aside for variable length arrays, from 1 to 65535; the default is 256. Only a program that has such
an array gets the pool (section 5.3.9).

### 4.6.13 `--devices DIR`: other device descriptions

```
cpic main.c --device 18F27Q10 --devices ./devices
```

Takes the description of the part from `DIR/18F27Q10.toml` instead of the one built into the compiler. This is for testing a
description made by `tools/devgen` ([`DEVICE-FORMAT.md`](../DEVICE-FORMAT.md)); it is not needed to use the compiler. The
environment variable `CPIC_DEVICES` does the same.

### 4.6.14 `--pic-as PATH` and `--builtin-assembler`: the assembler

```
cpic main.c --device 18F27Q10 --pic-as /opt/microchip/xc8/v4.00/pic-as/bin/pic-as
```

Names the `pic-as` program to run. Without it the compiler looks for one as section 4.7.1 describes. A path that is not a
file is an error; the compiler does not then look elsewhere. A dsPIC33 build does not use `pic-as`, and ignores the option:
its assembler is found as section 4.7.1 describes.

```
cpic main.c --device 18F27Q10 --builtin-assembler
```

Writes the hex file and the debugger files of a PIC18 or PIC16 program with the assembler built into `cpic`: neither
`pic-as` nor a device pack is needed. The hex file is, byte for byte, the one `pic-as` makes from the same `.S` file; the test suite compares the two
for every part. It is also used without being asked for when no `pic-as` is found, and the compiler then says so:

```text
cpic: note: using the built-in assembler: pic-as not found. Looked in:
```

Beside the hex file it writes `NAME.elf` and `NAME.map`, and with `--save-temps` `NAME.sym` (section 7.5). The ELF file loads the same bytes,
names the same symbols at the same addresses and gives each instruction the same line of `NAME.S` as the one `pic-as`
makes; the test suite compares these for every part. Its DWARF information is version 2 and describes `NAME.S` alone,
and the map is `cpic`'s own: the address ranges the program takes and its symbols.

It differs from `pic-as` in what it does not do:

- It writes no `.cmf` or `.hxl`, which are XC8's own working files. Such files left by an earlier build are not touched.
- It does not link assembly modules (section 5.12.2), and it is not used by itself for a program that has them.
- Inline assembly (section 5.12.1) may use instructions, labels, `$`, `equ`, `db`, constant expressions (evaluated as
  `pic-as` evaluates them, which is not as C does: write parentheses), `BANKMASK` and
  `PAGEMASK`, and the names of registers and their `_POSN`, `_POSITION`, `_SIZE`, `_LENGTH` and `_MASK` values. The other
  directives and macros of `pic-as` (`banksel`, `pagesel`, `fcall`, other sections, conditional assembly) and the
  one-bit names of `<xc.inc>` are errors that name the line, as are temporary labels (`1:`, `1b`) and a `set` that
  gives a name a second value.

It is not used by itself when `CPIC_PICAS` or the settings file names a `pic-as` that is not there: that is an error, as
in section 4.7.1.

### 4.6.15 `--dfp DIR`: the device pack

```
cpic main.c --device 18F27Q10 --dfp ~/.mchp_packs/Microchip/PIC18F-Q_DFP/1.31.492/xc8
```

Names the `xc8` folder of the device pack to use, for `pic-as` and for Microchip's headers. Without it the compiler looks for
the pack as section 4.7.2 describes. For a dsPIC33 part, name the pack's `xc16` folder instead, which holds the linker script
(`cpic main.c --device dsPIC33CK64MC105 --dfp ~/.mchp_packs/Microchip/dsPIC33CK-MC_DFP/VERSION/xc16`).

### 4.6.16 `-h`, `--help`, `-V`, `--version`

`-h` prints the usage and the list of options on the standard output; `-V` prints the version, as `cpic 0.10.0`. Both stop
with status 0.

### 4.6.17 Options of XC8 that `cpic` does not have

`cpic` refuses an option it does not know, rather than ignore it. The options of `xc8-cc` that have no counterpart are those
of separate compilation (`-c`, `-E`, object files and libraries), of memory placement (`-Wl,...`, `--ROM`, `--RAM`: the
compiler places everything), of message control (`-W...`, `-w`), of debugging formats (`-g`, `-gcoff`) and of the
optimisation levels `-O3` and `-Og`. Chapter 12 lists the other differences between the two compilers.

### 4.6.18 Macros the driver defines

These macros are defined in every source file:

| Macro | Value |
|---|---|
| `__STDC__` | `1` |
| `__STDC_VERSION__` | `201112L`, or `199901L` with `-std=c99` |
| `__STDC_HOSTED__` | `0`: a freestanding implementation |
| `__STDC_NO_ATOMICS__`, `__STDC_NO_COMPLEX__`, `__STDC_NO_THREADS__`, `__STDC_NO_VLA__` | `1`, in C11 mode (section 5.1) |
| `__STDC_UTF_16__`, `__STDC_UTF_32__` | `1`, in C11 mode: `char16_t` and `char32_t` hold UTF-16 and UTF-32 |
| `__DATE__`, `__TIME__` | the date `"Mmm dd yyyy"` and time `"hh:mm:ss"` the build started, in UTC (section 5.14.3) |
| `__LINE__`, `__FILE__`, `__COUNTER__` | the line, the file name, and a counter that goes up by one at each use |
| `__CPIC__` | `1`: the compiler is `cpic` |
| `__PIC18__`, `__PIC16__`, `__dsPIC33__` | `1`: the family of the part; exactly one of the three is defined (`__PIC16__` for the enhanced mid-range PIC16) |
| `_PIC18` | `1` on a PIC18, as MPLAB XC8 defines it |
| `_PIC14E`, `_PIC14EX` | `1` on a PIC16, as MPLAB XC8 defines them: `_PIC14EX` on the parts with 64 banks of data memory (whose SFRs reach 1000h and above: the PIC16F131xx, 132xx, 152xx, 153xx, 171xx and 180x6 parts), `_PIC14E` on the others (the PIC16F183xx) |
| `_18F27Q10`, `__18F27Q10` | `1`: the part, without `PIC` (one pair, for the part given: `_16F18345` and `__16F18345` for the PIC16F18345, `_DSPIC33CK64MC105` and `__DSPIC33CK64MC105` for the dsPIC33CK64MC105) |
| `__SIZEOF_SHORT__`, `__SIZEOF_INT__`, `__SIZEOF_LONG__` | `2`, `2`, `4` |
| `__CHAR_UNSIGNED__` | `1` unless `-fsigned-char` |
| `_EEPROMSIZE` | the bytes of data EEPROM of the part, 0 if it has none; PIC18 and PIC16 only |

`<xc.h>` adds `__XC`, `__XC8` and `__XC8_VERSION` (`40000`), and `__PICC18__` on a PIC18 or `__PICC__` and `__PICCPRO__` on a PIC16,
for source that tests them (section 9.7.10). On the dsPIC33 it adds nothing to `<cpic.h>`.

<!-- check: device 16F18345 -->
```c
#include <xc.h>
#if defined(__PIC16__) && defined(_PIC14E) && defined(__PICC__) && !defined(__PIC18__) && !defined(__PICC18__)
static const unsigned char family = 16;
#else
#error "not a 32-bank enhanced mid-range PIC16"
#endif
```

<!-- check: device 18F46K22 -->
```c
#if defined(__CPIC__) && defined(__PIC18__) && defined(_18F46K22) && __STDC_HOSTED__ == 0
const char built[] = __DATE__ " " __TIME__;
#else
#error "not cpic building for the PIC18F46K22"
#endif
```

### 4.6.19 The listing file, `--lst` and `--save-temps`

Every build writes a listing, `NAME.lst`, beside the hex file.

```
cpic main.c --device 18F27Q10            # main.hex, main.elf, main.map, main.lst
cpic main.c --device 18F27Q10 --save-temps    # also main.S, main.sym, main.cmf, main.hxl
```

The other files of a build are intermediates, kept with `--save-temps` (XC8 has `-save-temps` too, which is also accepted).
Without it, those an earlier build left under the same name are removed: a simulator that reads `NAME.S` would take stale
symbols from it. If the assembler fails, `NAME.S` is kept.

On the PIC18 and PIC16 the listing is made by `cpic` from its assembly, with either assembler and with `-S`. It gives the
configuration settings, the RAM map, the size of each routine, and then the code: each C statement above the instructions it
became, with the address of every instruction (in bytes on the PIC18, in words on the PIC16), and variables under their C names
where only one object has the name. Constants placed with `__at` are listed last. The code of assembly modules is not listed.
The instructions of a statement may be in more than one place, because the optimiser moves and merges code.

On the dsPIC33 the listing is the disassembly of the linked program with its C lines, made by `xc-dsc-objdump`, so `-S` writes
none. If it cannot be made the build warns; with `--lst` that is an error, and `--lst` cannot be given with `-S`.

## 4.7 Settings, the environment, and the search for tools

### 4.7.1 Finding `pic-as`

The first of these that is given is used:

1. `--pic-as PATH`;
2. the environment variable `CPIC_PICAS`;
3. `pic-as = PATH` in the settings file (section 4.7.4);
4. `pic-as` in a folder of `PATH`;
5. the newest MPLAB XC8 installed in the usual place: `/opt/microchip/xc8/VERSION/pic-as/bin` on Linux,
   `/Applications/microchip/xc8/...` on macOS, `C:\Program Files\Microchip\xc8\...` on Windows.

When one of the first three names a file that does not exist, that is an error: a path you give is never passed over for
another. When none is found, a program with no assembly modules is assembled by the assembler built into `cpic`
(section 4.6.14); otherwise the message lists every place looked in.

**For a dsPIC33 part** the compiler runs `xc-dsc-gcc` of MPLAB XC-DSC instead, and the `xc-dsc-bin2hex` beside it. The first
of these that is given is used:

1. the environment variable `CPIC_XCDSC`;
2. `xc-dsc = PATH` in the settings file;
3. `xc-dsc-gcc` in a folder of `PATH`;
4. the newest MPLAB XC-DSC installed in the usual place: `/opt/microchip/xc-dsc` on Linux, `/Applications/microchip/xc-dsc`
   on macOS, `C:\Program Files\Microchip\xc-dsc` on Windows.

There is no command-line option for it. The same rule holds: a path given that is not a file is an error.

### 4.7.2 Finding the device pack

Each part's description names the device pack it was made from and its version (for the PIC18F27Q10, `PIC18F-Q_DFP` version
`1.31.492`). `pic-as` needs that pack's `xc8` folder:

1. `--dfp DIR`, or else the environment variable `CPIC_DFP`, or else `dfp = DIR` in the settings file, is used as it is;
2. otherwise these folders are searched, in order, for `PACK/VERSION/xc8`:
   the folders of `CPIC_PACKS` (separated as in `PATH`), the `packs` lines of the settings file, `~/.mchp_packs/Microchip`
   (where MPLAB X keeps the packs it downloads), and the `packs/Microchip` folder of each MPLAB X installed, newest first;
3. when no folder has that version, the newest version of the same pack found in those folders is used, with the warning of
   section 4.5.2.

**For a dsPIC33 part** the pack is `dsPIC33CK-MC_DFP`, and the folder needed is its `xc16` folder, which holds the linker
script of the part (`support/dsPIC33C/gld/p33CK64MC105.gld`). `--dfp`, `CPIC_DFP` and `dfp =` name that folder; otherwise the
same folders are searched for `PACK/VERSION/xc16`, and the newest version is used, with a warning, when the exact one is not
there.

The compiler itself needs no pack: `<cpic.h>` is written from its own descriptions. A missing pack is an error only when
`pic-as` is run, or when the program includes one of the pack's headers by name.

### 4.7.3 The include search

`#include "file.h"` looks first in the folder of the file that has the `#include`. Then both forms, `"file.h"` and
`<file.h>`, look in:

1. the `-I` folders, in the order given;
2. the device pack's `pic/include` and `pic/include/proc` folders, when the pack is found (this is where
   `<pic18f27q10.h>` and Microchip's other headers are);
3. the headers built into the compiler (chapter 9, and `<cpic.h>`).

A folder you name therefore comes before a built-in header of the same name: a project can have its own `<stdint.h>`. A
header that is not found is `E-PP-INCLUDE`, with the folders searched.

### 4.7.4 The settings file

An optional file holds the paths of a machine, so that they need not be given each time:

* `$XDG_CONFIG_HOME/cpic/config`, or `~/.config/cpic/config` when `XDG_CONFIG_HOME` is not set (Linux and macOS);
* `%APPDATA%\cpic\config` on Windows.

Each line is `key = value`. Blank lines, and lines that start with `#`, are skipped; a value may be in quotes.

```
# ~/.config/cpic/config
pic-as = /opt/microchip/xc8/v4.00/pic-as/bin/pic-as
# folders that hold PACK/VERSION/xc8; may be given more than once
packs = /srv/microchip/packs
packs = /home/me/packs
# or one pack's xc8 folder, used for every part
# dfp = /home/me/.mchp_packs/Microchip/PIC18F-Q_DFP/1.31.492/xc8
```

| Key | Meaning | Repeats |
|---|---|---|
| `pic-as` | the assembler (section 4.7.1, step 3) | the last one is used |
| `xc-dsc` | `xc-dsc-gcc`, for the dsPIC33 (section 4.7.1) | the last one is used |
| `dfp` | one pack's `xc8` folder (section 4.7.2, step 1) | the last one is used |
| `packs` | a folder of packs (section 4.7.2, step 2) | each one is searched, in order |

An option or an environment variable comes before the settings file.

### 4.7.5 Environment variables

| Variable | Meaning |
|---|---|
| `CPIC_PICAS` | the `pic-as` program (section 4.7.1) |
| `CPIC_XCDSC` | the `xc-dsc-gcc` program, for the dsPIC33 (section 4.7.1) |
| `CPIC_DFP` | one pack's `xc8` folder (section 4.7.2) |
| `CPIC_PACKS` | folders of packs, separated as in `PATH` (section 4.7.2) |
| `CPIC_DEVICES` | a folder of device descriptions, as `--devices` |
| `CPIC_JOBS` | how many trial builds the optimiser runs at once; a whole number of 1 or more. The default is the number of processors, but at most 3 (on a machine whose clock slows when most of its cores are busy, more builds at once finish later). `CPIC_JOBS=1` uses one thread. The output is the same whatever the number |
| `SOURCE_DATE_EPOCH` | seconds since 1970-01-01 00:00 UTC: the moment `__DATE__` and `__TIME__` give, so that a build can be repeated byte for byte (section 5.14.3) |
| `NO_COLOR` | set to anything: the summary has no colour |
| `XDG_CONFIG_HOME`, `APPDATA`, `HOME` | where the settings file is (section 4.7.4) |

The test suite has more variables of its own (the simulator, XC8 for comparison); they are described in section 3.1.

## 4.8 Using `cpic` from an IDE or a build tool

`cpic` is an ordinary command-line program. It has no MPLAB X plug-in; the hex file it writes can be programmed with MPLAB X
IPE or any programmer, and the ELF file loaded in the MPLAB X debugger or simulator (section 7.5).

**Make.** All the source files go to one command, because the program is compiled as a whole:

```
SRC    = main.c uart.c lcd.c
DEVICE = 18F27Q10

build/app.hex: $(SRC) $(wildcard include/*.h)
	cpic $(SRC) --device $(DEVICE) -I include -o $@

clean:
	rm -rf build
```

**VS Code.** A task in `.vscode/tasks.json` runs the build, and the problem matcher turns the messages into links to the
source:

```
{
  "version": "2.0.0",
  "tasks": [{
    "label": "cpic build",
    "type": "shell",
    "command": "cpic main.c uart.c --device 18F27Q10 -o build/app.hex",
    "group": { "kind": "build", "isDefault": true },
    "problemMatcher": {
      "owner": "cpic",
      "fileLocation": ["relative", "${workspaceFolder}"],
      "pattern": {
        "regexp": "^(.+):(\\d+):(\\d+): (error|warning)\\[([A-Z0-9-]+)\\]: (.*)$",
        "file": 1, "line": 2, "column": 3, "severity": 4, "code": 5, "message": 6
      }
    }
  }]
}
```

The editor's C support can be given the built-in headers by adding `include/` of the compiler's source folder to its include
path, and the macros `__CPIC__`, the family's macro (`__PIC18__`, `__PIC16__` or `__dsPIC33__`) and the part's macro (`_18F27Q10`) to its defines.
