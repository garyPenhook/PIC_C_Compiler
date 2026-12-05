# 2. Compiler Overview

Part of the [cpic C Compiler User's Guide](../MANUAL.md).

`cpic` is an optimising C compiler for the PIC18 family. It translates C99 or C11 source into PIC18 assembly, and runs the
assembler and linker of MPLAB XC8 (`pic-as`) to make the hex file that is programmed into the device. It is a *whole-program*
compiler: every source file of the program is compiled together, each time, so that the compiler sees every call and every
use of every variable. That is what lets it give each function its variables at fixed addresses, share RAM between functions
that are never active together, and leave out everything nothing uses ([ADR 0002](../adr/0002-whole-program-compilation.md)).

## 2.1 Device description

This section describes the PIC18 architecture as far as it shapes the C a program can use and the code the compiler writes.
The data sheet of each part is the full description.

### 2.1.1 The supported parts

A part is chosen with `--device` (section 4.6.1). The compiler has a description of each of these parts built in, made from
Microchip's device packs; the figures are those of the data sheets.

| Part | Program memory | Data RAM | Data EEPROM | Return stack | Data sheet |
|---|---|---|---|---|---|
| PIC18F27Q10 | 128 KB | 3615 bytes, of which 256 are the NVM sector buffer | 1024 bytes | 31 levels | DS40002043F |
| PIC18F04Q41, 14Q41 | 16 KB | 1024 bytes | 512 bytes | 127 levels | DS40002214G |
| PIC18F05Q41, 15Q41 | 32 KB | 2048 bytes | 512 bytes | 127 levels | DS40002214G |
| PIC18F06Q41, 16Q41 | 64 KB | 4096 bytes | 512 bytes | 127 levels | DS40002214G |
| PIC18(L)F23K22, 43K22 | 8 KB | 512 bytes | 256 bytes | 31 levels | DS40001412H |
| PIC18(L)F24K22, 44K22 | 16 KB | 768 bytes | 256 bytes | 31 levels | DS40001412H |
| PIC18(L)F25K22, 45K22 | 32 KB | 1536 bytes | 256 bytes | 31 levels | DS40001412H |
| PIC18(L)F26K22, 46K22 | 64 KB | 3896 bytes | 1024 bytes | 31 levels | DS40001412H |

Sources: DS40002043F table 1 and 11.1.2; DS40002214G tables 1 and 2 and 9.1.3; DS40001412H table 1 and 5.1.2.

The compiler's own summary of a build counts the RAM it can use. On the PIC18F27Q10 that is 3359 bytes: the 3615 bytes of the
data sheet less the 256-byte sector buffer of the memory controller, which the data sheet counts as SRAM (DS40002043F table 1,
note 2) but which holds no variables.

The test suite runs every execution test on the PIC18F27Q10, and the interrupt tests also on the PIC18F46K22 and PIC18F16Q41.
For every part it checks the register declarations of `<cpic.h>` against Microchip's headers (section 5.2.3). A part of
another family is refused: `cpic` compiles for the PIC18 only.

### 2.1.2 Program memory

Program memory holds the instructions and the constant data the program keeps there. It is addressed in bytes, with a 21-bit
program counter, but every instruction is one 16-bit word or, for a few, two words; so the program counter always holds an even
address (DS40002043F 11.1.1). Two addresses matter to every program:

| Address | Use |
|---|---|
| 000000h | the reset vector: execution starts here |
| 000008h | the high-priority interrupt vector (the only one when priorities are not used) |
| 000018h | the low-priority interrupt vector |

(DS40002043F figure 11-1; DS40001412H 9.3. On the PIC18-Q41 the same two addresses are used when the vector table is switched
off, `MVECEN = OFF`, DS40002214G 11.3.3; routines that name `irq()` use the table instead, section 5.9.3.)

The ID locations (200000h on), the configuration words (300000h on) and, on the PIC18F27Q10, the data EEPROM (310000h on)
are in the program memory space too, above the code. Program memory is read by a *table read*: the address goes into the
table pointer `TBLPTR` and the instruction `TBLRD` copies a byte into `TABLAT`. That is how a `const` table in program
memory is read (section 5.4.3). On the PIC18F27Q10 a table read reaches program memory, the ID locations and the
configuration words, but not the data EEPROM (DS40002043F table 12-1).

### 2.1.3 Data memory

Data memory is static RAM with a 12-bit address: up to 4096 bytes, in 16 *banks* of 256 bytes (DS40002043F 11.3). It holds
both the general-purpose RAM the program's variables live in and the *special function registers* (SFRs) that control the
device and its peripherals. Most instructions name only 8 bits of an address; the other 4 come from the *bank select
register* `BSR`, or the instruction says that it means the *Access Bank*: the first 96 bytes of bank 0 (000h–05Fh) and the
last 160 bytes of bank 15 (F60h–FFFh), where the most used SFRs are (DS40002043F 11.3.2). On the PIC18-Q41 the SFRs are lower
and the Access Bank is the first 96 bytes of bank 5 (500h–55Fh), which are general-purpose RAM, and the last 160 bytes of
bank 4 (460h–4FFh), which are SFRs (DS40002214G 9.5.2). The instruction `MOVFF` names two full 12-bit addresses and needs
neither.

The compiler chooses every address and writes every bank selection: a C program never deals with banks. It puts the
variables used most into the Access Bank, where an access needs no bank selection, and the rest into banked RAM
(section 5.4.2).

Three *file select registers*, `FSR0`, `FSR1` and `FSR2`, hold full 12-bit addresses for indirect access, which is how a
pointer is followed and an array is indexed at run time.

### 2.1.4 The return stack

A call pushes the return address on a stack inside the processor, which is not part of data memory and holds return
addresses only: 31 of them on the PIC18F27Q10 and the K22 parts, 127 on the PIC18-Q41 (DS40002043F 11.1.2, DS40002214G 9.1.3).
An interrupt takes a level too. When the stack is full a further call resets the device (with the configuration bit
`STVREN` set, its default) and sets the `STKOVF` bit of `PCON0` (DS40002043F 11.1.2.2; `STVREN` is set by default).

There is no data stack in hardware. The compiler therefore gives every function its parameters and locals at fixed addresses,
and checks at compile time that the deepest chain of calls fits the return stack (section 5.7). Recursion needs more than
that: a recursive function keeps a copy of its variables and of its return address on a software stack in RAM
(section 5.7.3).

### 2.1.5 Instructions and timing

An instruction cycle is four cycles of the oscillator, Q1 to Q4: at 64 MHz, one instruction cycle takes 62.5 ns
(DS40002043F 11.2.2; DS40002214G, features). Instructions are single-cycle except those that change the program counter
(a branch taken, a call, a return), which take two (DS40002043F 11.2.2). The PIC18 has an 8 × 8 multiplier (`MULWF`, `MULLW`)
that gives a 16-bit product in `PRODH:PRODL` in one instruction cycle (DS40002043F 13.1); it has no divide instruction. The compiler counts cycles for the delays of section 5.2.9 and for the static figures of
`--report` (chapter 8).

The PIC18 also has an *extended instruction set* (`XINST`), which changes the meaning of some addresses. The code `cpic` writes
uses the standard instruction set only, and `#pragma config XINST = ON` is refused (section 5.2.4).

### 2.1.6 Interrupts

The K22 and PIC18F27Q10 parts have two interrupt vectors: with the interrupt priority bit `IPEN` clear every interrupt goes to
000008h; with it set, each source is high or low priority, and a high-priority interrupt can interrupt a low-priority
routine (DS40001412H 9.1 to 9.3). The PIC18-Q41 has a vectored interrupt controller with a vector for each source; `cpic` uses it
in its compatible mode, with the same two vectors (section 5.9). Interrupt routines are written in C with `__interrupt()`.

## 2.2 C standards

`cpic` implements C99 (ISO/IEC 9899:1999) and C11 (ISO/IEC 9899:2011) for a *freestanding* environment: one with no
operating system, where the program starts at `main` and the standard library is the part the standard requires of a
freestanding implementation (`<float.h>`, `<iso646.h>`, `<limits.h>`, `<stdalign.h>`, `<stdarg.h>`, `<stdbool.h>`,
`<stddef.h>`, `<stdint.h>`, `<stdnoreturn.h>`), together with much of `<string.h>`, `<stdlib.h>`, `<ctype.h>` and the output
half of `<stdio.h>`. `-std=c11` is the default; `-std=c99` selects C99.

What is supported, clause by clause, is in [`CONFORMANCE.md`](../CONFORMANCE.md); section 5.1 summarises it, and lists what
is refused. The choices the standard leaves to an implementation are in chapter 11.

## 2.3 Host machines

`cpic` is a program written in Rust, built from its source with `cargo` (section 3.1). It is developed and tested on Linux on
x86-64. Nothing in it is specific to Linux: it looks for its settings file and for the Microchip tools in the usual places of
Windows and macOS as well (section 4.7), but the test suite has run only on Linux.

It needs `pic-as` from MPLAB XC8 to make a hex file; the tests use MPLAB XC8 v4.00. Without `pic-as` the compiler can still
check a program and write its assembly (`-S`).

## 2.4 Terms

The terms this guide uses for the compiler's own mechanisms (frame, overlay, generic pointer, software stack, main line) are
defined in section 1.1.2. Where XC8's guide speaks of a *compiled stack*, `cpic` has the same thing under the name *frame*:
the fixed RAM of each function, shared between functions that cannot be active together.

## 2.5 Compatible development tools

| Tool | Use with `cpic` |
|---|---|
| MPLAB XC8 (`pic-as`) | required for a hex file: `cpic` runs it to assemble and link (chapter 7). Version 4.00 is the one tested |
| Microchip device packs | the assembler's data for each part, found where MPLAB X or XC8 installed them (section 4.7); and Microchip's C headers, for a program that includes one by name |
| MPLAB X IPE, MPLAB X IDE, or another programmer | to program the hex file into the device |
| MPLAB X IDE debugger or simulator | can load the ELF file `pic-as` writes beside the hex file (section 7.5) |
| VS Code, Make, or any editor and build tool | the compiler is an ordinary command-line program; section 4.8 shows a task and a makefile |
| `basil-sim` | the PIC18 simulator the test suite runs programs in (section 3.1) |
