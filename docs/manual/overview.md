# 2. Compiler Overview

Part of the [cpic C Compiler User's Guide](../MANUAL.md).

`cpic` is an optimising C compiler for the PIC18 family, the enhanced mid-range PIC16F and PIC16LF parts and the dsPIC33CK64MC105. It translates C99 or C11 source into PIC18, PIC16 or dsPIC33 assembly, and assembles
and links it into the hex file that is programmed into the device: itself for the PIC18 and PIC16, with MPLAB XC-DSC for the
dsPIC33. It is a *whole-program*
compiler: every source file of the program is compiled together, each time, so that the compiler sees every call and every
use of every variable. That is what lets it give each function its variables at fixed addresses, share RAM between functions
that are never active together, and leave out everything nothing uses ([ADR 0002](../adr/0002-whole-program-compilation.md)).

## 2.1 Device description

This section describes the PIC18 architecture, section 2.1.7 the enhanced mid-range PIC16 and section 2.1.8 the dsPIC33, as far as it shapes the C a program can use and the code the compiler writes.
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
another family (the PIC10, PIC12 and PIC16 parts that are not enhanced mid-range, the PIC24, the other dsPIC33 parts) is refused with a message.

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

### 2.1.7 The enhanced mid-range PIC16

The PIC16F and PIC16LF parts of these families are supported (sizes from Table 1 of each data sheet; an LF part has the
figures of its F twin):

| Parts | Program memory | Data RAM | Data EEPROM | Data sheet |
|---|---|---|---|---|
| 16F18325, 16F18345, 16LF18325, 16LF18345 | 8 K words | 1024 bytes | 256 bytes | DS40001795K |
| 16F18313, 16F18323, 16LF18313, 16LF18323 | 2 K words | 256 bytes | 256 bytes | DS40001799F |
| 16F18324, 16F18344, 16LF18324, 16LF18344 | 4 K words | 512 bytes | 256 bytes | DS40001800E |
| 16F18326, 16F18346, 16LF18326, 16LF18346 | 16 K words | 2048 bytes | 256 bytes | DS40001839E |
| 16F15354, 16LF15354 | 4 K words | 512 bytes | none | DS40001853E |
| 16F15355, 16LF15355 | 8 K words | 1024 bytes | none | DS40001853E |
| 16F15325, 16F15345, 16LF15325, 16LF15345 | 8 K words | 1024 bytes | none | DS40001865F |
| 16F15375, 16F15385, 16LF15375, 16LF15385 | 8 K words | 1024 bytes | none | DS40001866E |
| 16F15356, 16F15376, 16F15386, 16LF15356, 16LF15376, 16LF15386 | 16 K words | 2048 bytes | none | DS40001866E |
| 16F15324, 16F15344, 16LF15324, 16LF15344 | 4 K words | 512 bytes | none | DS40001889E |
| 16F15313, 16F15323, 16LF15313, 16LF15323 | 2 K words | 256 bytes | none | DS40001897C |
| 16F15213, 16F15223, 16F15243 | 2 K words | 256 bytes | none | DS40002195E |
| 16F15214, 16F15224, 16F15244 | 4 K words | 512 bytes | none | DS40002195E |
| 16F18056, 16F18076 | 16 K words | 2048 bytes | 256 bytes | DS40002325C |
| 16F17126, 16F17146 | 16 K words | 2048 bytes | 256 bytes | DS40002343F |
| 16F13113, 16F13123, 16F13143 | 2 K words | 256 bytes | none | DS40002519D |
| 16F13114, 16F13124, 16F13144 | 4 K words | 512 bytes | none | DS40002519D |
| 16F13115, 16F13125, 16F13145 | 8 K words | 1024 bytes | none | DS40002519D |
| 16F13214, 16F13224, 16F13244 | 4 K words | 512 bytes | 256 bytes | DS40002686B |
| 16F13215, 16F13225, 16F13245 | 8 K words | 1024 bytes | 256 bytes | DS40002686B |

The test suite builds and runs a set of programs on every one of these parts, and checks the register declarations of
`<cpic.h>` against Microchip's headers. What differs from the PIC18, as it shows in C:

* **One interrupt vector,** at 0004h. There are no priorities: `__interrupt(high_priority)` and `__interrupt(low_priority)`
  are refused, and a second routine for the vector is an error (`E-ISR`). The core saves the context itself on an interrupt
  (the data sheet's "Automatic Interrupt Context Saving"), so the routine needs no prologue for it.
* **A 16-level hardware return stack.** `cpic` reports the depth the program can need, and a deeper one is an error as on the
  PIC18; recursion uses the software stack (ADR 0008).
* **Banked RAM** in blocks of 80 bytes (addresses 20h to 6Fh of each bank) and 16 bytes common to all banks (70h to 7Fh). The
  compiler places objects and selects banks itself; an object may be larger than a bank, and is reached through the linear
  data memory that starts at 2000h.
* **Program memory is read through the FSRs** (an address of 8000h or more), so a pointer to `const` data is the same
  three-byte generic pointer as on the PIC18 (ADR 0003), and a `const` table costs no RAM.
* **Sizes.** `int` is 16 bits, `long` 32 and a data pointer 16, as on the PIC18.
* **`#pragma config`** writes the configuration words, from 8007h on; the setting names are those of the device pack.
* **Assembly modules** work as on the PIC18 (section 5.12.4) but are written in the mid-range instruction set, and name C objects
  `C_name` the same way. Put a module's RAM in a psect of class `RAM` (`PSECT mydata,class=RAM,space=1,delta=1`).

Not provided on the PIC16: the vector table of the Q41. The data EEPROM routines and `__eeprom` are for the PIC16 parts
(section 5.4.6).

### 2.1.8 The dsPIC33

The six parts of the dsPIC33CK64MC105 family (DS70005399D table 1, p.3) are described: dsPIC33CK32MC102, 32MC103, 32MC105, 64MC102, 64MC103 and 64MC105 (`devices/DSPIC33CK*.toml`, from the device pack dsPIC33CK-MC_DFP). All have 8 Kbytes of RAM at 0x1000; the program memory is 32 or 64 Kbytes. Its code is
written as assembly and assembled and linked by the MPLAB XC-DSC compiler's `xc-dsc-gcc` (found as `CPIC_XCDSC`, `xc-dsc`
in the settings file, `PATH`, or `/opt/microchip/xc-dsc`), with the linker script of the pack's `xc16` folder (`--dfp`
or `CPIC_DFP` names it); no XC-DSC start-up code or library is linked except the soft-float routines.

* The core has sixteen working registers, 24-bit instructions and a data space of bytes. `int` is 16 bits, `long` 32 and
  `long long` 64, as on the PIC18; `float` and `double` are 32 bits.
* **Alignment follows XC-DSC.** A member of two bytes or more (an `int`, `long`, `float`, pointer, `long long` or a structure
  holding one) is on an even address, and the size of a structure is a multiple of its alignment, so `struct { char c; int i; }`
  is 4 bytes here and 3 on the PIC18. `_Alignof` gives 2 for those types. Bit-fields keep the XC8 layout. The test suite
  compares sizes and offsets with XC-DSC's.
* **Odd addresses.** A generic pointer and `__uint24` take 3 bytes, so every other element of an array of them starts at an
  odd address, where a word move raises an address error trap (DS70005399D 4.2.2). A program with such an array moves words
  byte by byte through a pointer, and by an index that cannot be shown to be even, and is a little larger for it.
* **Interrupts.** A routine is named after its source or trap: `void __interrupt() T1(void)`, `AddressError`, `U1RX`
  (the names of the `IFSx` flags and traps; XC-DSC's `_T1Interrupt` is accepted too). It is placed in the vector the linker
  script names `__T1Interrupt`. `irq(SOURCE)` names the source or trap instead, so the routine may be called anything:
  `void __interrupt(irq(T1)) on_timer(void)`; `base()` is refused. `ei()` and `di()` set and clear GIE, bit 15 of INTCON2
  (DS70005399D Register 7-4, p.95).
* **Registers** are found by name, with `REGbits.FIELD` for a field (`IFS0bits.T1IF`); a register is 16 bits.
* `__at` objects in RAM (which starts at 0x1000) are reserved: nothing else is put there and start-up does not clear them. The stack starts above the highest of them, so an `__at` object high in RAM
  leaves the RAM below it unused by the stack (an object at the very top leaves no stack, which is an error).
  `__persistent` objects are placed after the others and are not cleared.
* Constant data and string literals are in program memory and read with table reads (`TBLPAG` stays 0: program memory is
  under 64 Kbytes).
* `#pragma config` takes the configuration settings of the part (`FWDTEN`, `ICS`, ...); the PIC18 ones are refused.
* `_Alignas(2)`, or `_Alignas` of a type of two bytes or more, puts an object of any size on an even address; a larger
  alignment is refused.
* **Assembly modules** (`.s`, `.S`) on the command line are assembled by `xc-dsc-gcc` and linked with the program, with
  the convention of the PIC18: a routine labelled `_name:` is the C function `void name(void)`, and the module names C
  objects `C_name` (an absolute symbol, `volatile` from then on). It may change `W0` to `W7` and must keep the other
  registers, and returns with `return`. The program takes RAM from 0x1000 up to 64 bytes short of the end and the linker
  has the rest: its own stack and guard band (32 bytes) and what data (`.bss`) the modules need there, so a module has
  about 32 bytes of its own; more fails to link ("Could not allocate section .bss").
* Not supported: the alternate interrupt vector table, and calling C from a module.
* Errata (DS80000910C, read for this family): the CPU erratum is that `div.sd` may not set the overflow bit. The code
  generator divides with `div.sw` and `div.uw` only, so it is not affected; assembly of your own that uses `div.sd` is.

The tests are `tests/dspic.rs`: every program of `tests/c` and `tests/cdspic` that applies runs in the simulator, and the
results are compared with XC-DSC's where it has the same meaning (not for XC8-only syntax or the places where cpic follows
XC8: the size of an enumeration, bit-field layout, `__STDC_HOSTED__`).

## 2.2 C standards

`cpic` implements C99 (ISO/IEC 9899:1999) and C11 (ISO/IEC 9899:2011) for a *freestanding* environment: one with no
operating system, where the program starts at `main` and the standard library is the part the standard requires of a
freestanding implementation (`<float.h>`, `<iso646.h>`, `<limits.h>`, `<stdalign.h>`, `<stdarg.h>`, `<stdbool.h>`,
`<stddef.h>`, `<stdint.h>`, `<stdnoreturn.h>`), together with much of `<string.h>`, `<stdlib.h>`, `<ctype.h>` and the output
half of `<stdio.h>`. `-std=c11` is the default and stays the default; `-std=c99` selects C99.

`-std=c23` selects C23 (ISO/IEC 9899:2024), of which `cpic` has the larger part of the language and the preprocessor and
little of the library, and does not claim conformance. Appendix F lists, feature by feature, what it supports of C11 and of
C23 and what it refuses.

What is supported, clause by clause, is in [`CONFORMANCE.md`](../CONFORMANCE.md); section 5.1 summarises it, and lists what
is refused. The choices the standard leaves to an implementation are in chapter 11.

## 2.3 Host machines

`cpic` is a program written in Rust, built from its source with `cargo` (section 3.1). It is developed and tested on Linux on
x86-64. Nothing in it is specific to Linux: it looks for its settings file and for the Microchip tools in the usual places of
Windows and macOS as well (section 4.7), but the test suite has run only on Linux.

It makes the hex file of a PIC18 or PIC16 program with its own assembler (section 4.6.14); MPLAB XC8 is not needed. A dsPIC33 program needs `xc-dsc-gcc` of MPLAB XC-DSC.

## 2.4 Terms

The terms this guide uses for the compiler's own mechanisms (frame, overlay, generic pointer, software stack, main line) are
defined in section 1.1.2. Where XC8's guide speaks of a *compiled stack*, `cpic` has the same thing under the name *frame*:
the fixed RAM of each function, shared between functions that cannot be active together.

## 2.5 Compatible development tools

| Tool | Use with `cpic` |
|---|---|
| MPLAB XC8 (`pic-as`) | not needed. `--pic-as` assembles and links with it instead (section 4.6.14); the tests compare the two, with version 4.00 |
| Microchip device packs | not needed, except by a named `pic-as`, or for a program that includes one of Microchip's C headers by name (section 4.7) |
| MPLAB X IPE, MPLAB X IDE, or another programmer | to program the hex file into the device |
| MPLAB X IDE debugger or simulator | can load the ELF file written beside the hex file (section 7.5) |
| VS Code, Make, or any editor and build tool | the compiler is an ordinary command-line program; section 4.8 shows a task and a makefile |
| `basil-sim` | the PIC18 simulator the test suite runs programs in (section 3.1) |
| An AI coding assistant | through the separate `cpic-agentic` tools (Appendix D) |
