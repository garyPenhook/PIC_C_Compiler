# 1. Preface

Part of the [cpic C Compiler User's Guide](../MANUAL.md).

This guide describes `cpic`, a C compiler for PIC18, enhanced mid-range PIC16 and dsPIC33 microcontrollers: how to install it
and run it, the C it accepts and what that C becomes on the device, the libraries it brings, the files it writes and every message it can give. It is written for
someone who programs embedded systems in C. It does not teach C, and it does not repeat the data sheet of the device, but it
says where each of the two ends and the compiler begins.

The guide follows the order of the *MPLAB XC8 C Compiler User's Guide for PIC MCU* (DS-50002737L), Microchip's guide for its
own compiler for the same parts, chapter for chapter where the subject is the same: chapter 5 is the C language in both,
section 5.9 is interrupts in both, and so on. Someone who knows that compiler finds a topic where they expect it, and the text
says plainly where `cpic` does something else. Section 1.3 maps the chapters, and chapter 12 collects every difference.

## 1.1 Conventions used in this guide

### 1.1.1 Typography

| Convention | Meaning | Example |
|---|---|---|
| `monospace` | source text, a command, a file name, a register or a bit | `#pragma config`, `cpic main.c`, `INTCONbits.GIE` |
| *italic* | a term defined where it appears, or the title of a document | the *main line* |
| `NAME` in an option or a syntax line | something you replace | `--device NAME` |
| `[x]` in a syntax line | `x` may be left out | `-D NAME[=VAL]` |
| `x...` in a syntax line | `x` may be repeated | `cpic FILE.c...` |
| `0x1F`, `1Fh` | hexadecimal; the first in C and in the compiler's messages, the second where the data sheet writes it so | `0x300000`, `300000h` |
| `0b101` | binary | |

A section number such as "section 5.3.6" refers to this guide. A reference to a data sheet gives its document number and the
place in it, for example "DS40002043F, 11.1.2". A reference to the C standard gives the clause, for example "C99 6.7.2.1".

### 1.1.2 Terms

| Term | Meaning |
|---|---|
| *the device*, *the part* | the microcontroller the program is compiled for (`--device`): a PIC18, an enhanced mid-range PIC16 or a dsPIC33 |
| *PIC18*, *PIC16*, *dsPIC33* | the three device families `cpic` compiles for (sections 2.1, 2.1.7, 2.1.8). *PIC16* in this guide always means the enhanced mid-range PIC16F1xxxx core; the older mid-range and baseline parts are not supported |
| *XC8* | MPLAB XC8 C Compiler v4.00 for PIC, Microchip's compiler for the same parts. `cpic` uses its assembler and linker (`pic-as`); its test suite also builds every test program with XC8, runs both in a simulator, and compares the results |
| *pic-as* | the assembler and linker of MPLAB XC8, which `cpic` runs to turn its assembly into a hex file |
| *the device pack* | the Microchip device family pack (`PIC18F-Q_DFP`, `PIC18F-K_DFP`) that holds the assembler's data for each part and Microchip's own C headers |
| *device description* | the compiler's own file for a part (memory, registers, configuration settings), made from the device pack and built into the compiler |
| *main line* | the code that runs from `main`, as opposed to interrupt routines |
| *frame* | the RAM a function's parameters, locals, temporaries and result live in |
| *overlay* | giving two functions' frames the same RAM because they are never active at once |
| *word* | a unit of program memory: 16 bits on the PIC18, where an instruction is one or two words; 14 bits on the PIC16, one instruction; 24 bits on the dsPIC33, one instruction or half of a two-word one. The build summary gives the program's size in words (section 8.1) |
| *generic pointer* | a 24-bit pointer to `const` data that can point to data memory or to program memory (section 5.3.8) |
| *software stack* | the stack in RAM that recursive functions use (section 5.7.3); the device's own return stack is the *hardware stack* |
| *front end* | the part of the compiler that reads the source, checks it against the C standard, and gives every error about the source (section 4.2) |
| *back end* | the part that takes the checked program, optimises it, places it in memory and writes the assembly; its few messages have no code (section 10.2) |
| *scratch bytes* | the bytes `__A` to `__D` (in the Access Bank on the PIC18, in common RAM on the PIC16), which the compiler's code uses for arithmetic (section 5.6) |
| *ADR* | an architecture decision record: a short document in `docs/adr` that says why the compiler does something one way, cited as "ADR 0003" (Appendix B) |

### 1.1.3 Examples

Every C example in this guide is compiled by the test suite (`tests/manual.rs`) whenever the tests run (the synopses of
chapter 9, which list the declarations of a header, are not examples, and are not). An example that
the text says is an error must be refused with the code given; an example whose output is shown must print that output; an
assembly listing shown after an example must match the assembly the compiler writes for it; and an example that the text says
computes a value is run in the simulator and must compute it. An example that has no `main` is compiled with an empty one. So
the examples are correct for the compiler this guide comes with. Examples are built for the PIC18F27Q10 unless they say
otherwise.

A code example that names special function registers includes `<cpic.h>`; the names and bit positions are those of the
device's data sheet.

### 1.1.4 Notes and callouts

Three kinds of paragraph are set apart from the text:

> [!NOTE]
> A note adds a fact that is easy to overlook: a limit, an exception, or the reason for a rule.

> [!IMPORTANT]
> An important paragraph states something that, if ignored, makes a program fail to build or behave wrongly.

> [!WARNING]
> A warning points out something that can damage data or hardware, or that the compiler cannot detect.

An older form, a paragraph that begins with **Note:** in bold, means the same as the first kind.

### 1.1.5 Family-specific text

Most of this guide applies to every device family. Text that applies to one family only says so at its start ("On the
PIC16, ..."), or is in a section of its own whose title names the family (for example section 5.9.8, *Interrupts on the
PIC16*). A section, table or example that names no family describes the PIC18, which was the first target of the compiler
and is the one the examples are built for (section 1.1.3).

## 1.2 Recommended reading

These documents describe what this guide leaves to them.

**The C language**

* ISO/IEC 9899:1999, *Programming languages — C* (C99), and ISO/IEC 9899:2011 (C11). `cpic` implements both for a
  freestanding environment; clause numbers in this guide are those of C99 unless they say C11.

**The devices**

The data sheet of the part is the reference for its registers, its peripherals, its configuration settings and its electrical
characteristics; the silicon errata list where a part does not behave as the data sheet says. For the parts `cpic` describes:

| Document | Parts |
|---|---|
| DS40002043F, *PIC18F27/47Q10 Data Sheet* | PIC18F27Q10 |
| DS80000832G, *PIC18F27/47Q10 Silicon Errata and Data Sheet Clarifications* | PIC18F27Q10 |
| DS40002214G, *PIC18F06/16Q41 Data Sheet* (tables 1 and 2 also list the 04, 05, 14 and 15Q41) | PIC18F04/05/06/14/15/16Q41 |
| DS80000901H, *PIC18F06/16Q41 Silicon Errata and Data Sheet Clarifications* | PIC18F06/16Q41 |
| DS40001412H, *PIC18(L)F2X/4XK22 Data Sheet* | PIC18(L)F23/24/25/26/43/44/45/46K22 |
| DS80000514J, *PIC18(L)F26/46K22 Silicon Errata and Data Sheet Clarification* | PIC18(L)F26/46K22 |

The instruction set of the PIC18 is described in the data sheet of each part (DS40002043F chapter 38, for example). The data
sheets of the PIC16 and dsPIC33 parts are listed with the parts, in sections 2.1.7 and 2.1.8; the instruction set of the
enhanced mid-range PIC16 is in each of them (DS40001795K chapter 34, for example), and that of the dsPIC33 in the *16-bit MCU and DSC
Programmer's Reference Manual* (DS-70000157), to which the XC-DSC assembler guide refers.

**The tools**

* *MPLAB XC8 C Compiler User's Guide for PIC MCU*, DS-50002737L, installed with XC8 as
  `docs/MPLAB_XC8_C_Compiler_User_Guide_for_PIC.pdf`. Chapter 12 of this guide lists where `cpic` differs from it.
* *MPLAB XC8 PIC Assembler User's Guide*, installed with XC8 as `docs/MPLAB_XC8_PIC_Assembler_User_Guide.pdf`: the language
  of the assembly files `cpic` writes for the PIC18 and PIC16, and the options of `pic-as`.
* *MPLAB XC-DSC Assembler, Linker and Utilities User's Guide for dsPIC33C/E/F and dsPIC30 DSC* (DS50003590), installed with
  XC-DSC in its `docs` folder: the language of the assembly files `cpic` writes for the dsPIC33, and the linker that places
  them (section 7.8).
* *MPLAB XC-DSC C Compiler User's Guide for dsPIC33C/E/F MCU* (DS50003589), installed beside it: the compiler whose data layout and
  interrupt names `cpic` follows on the dsPIC33 (section 2.1.8).

**This compiler**

* [`CHANGELOG.md`](../../CHANGELOG.md): what changed in each version.
* [`DIALECT.md`](../DIALECT.md): every choice the C standard leaves to the implementation, with its source and its test.
* [`CONFORMANCE.md`](../CONFORMANCE.md): the C standard clause by clause, with the tests that check each one.
* The architecture decision records in [`docs/adr`](../adr/), summarised in Appendix B.

## 1.3 How this guide relates to the XC8 user's guide

| XC8 user's guide (DS-50002737L) | This guide |
|---|---|
| 1 Preface | 1 Preface |
| 2 Compiler Overview | 2 Compiler Overview |
| 3 How Tos | 3 How Tos |
| 4 Command-line Driver | 4 Command-line Driver |
| 5 C Language Features | 5 C Language Features (the same sections, 5.1 to 5.15) |
| 6 Macro Assembler | 6 The Generated Assembly: `cpic` writes assembly in the language of `pic-as`, and assembles it with `pic-as` or with its own assembler (section 4.6.14), which has no macro language |
| 7 Linker | 7 Assembling and Linking: how `pic-as` is run, the map file, the hex file |
| 8 Utilities | 8 Build Output and Reports |
| 9 Library Functions | 9 Library Functions |
| 10 Error and Warning Messages | 10 Diagnostics |
| 11 Implementation-Defined Behavior | 11 Implementation-Defined Behaviour |
| 12 Document Revision History | 13 Document Revision History; the changes to the compiler are in [`CHANGELOG.md`](../../CHANGELOG.md) |
| — | 12 Differences from MPLAB XC8 |
| — | Appendix A, Tutorial; Appendix B, Architecture Decision Records; Appendix C, Glossary |

## 1.4 Keeping this guide true

This guide describes what the compiler does now. Behaviour that is not built is said to be not supported, and the compiler
refuses it with a message (`E-UNSUPPORTED`) rather than compiling it as something else. When a feature changes, the change
is made in the compiler, in this guide, in `CHANGELOG.md` and, when it is a choice the standard leaves open, in `DIALECT.md`,
in the same commit; a release of the guide that changes what it says adds a line to its revision history (chapter 13). The examples are checked as section 1.1.3 says. The guide is also built as one PDF,
`docs/cpic-users-guide.pdf`, by `python3 tools/manual/build.py` (pandoc and WeasyPrint).

## 1.5 Reporting problems

`cpic` is developed in the open, and problems are tracked as issues of its source repository. A report is most useful
when it lets the fault be reproduced:

1. **The smallest program that shows the problem.** Remove what does not matter until removing anything more makes the
   problem go away. Every source file and header of that program is needed, since the compiler compiles them together
   (section 4.2).
2. **The command line**, with `--device`, and the version of `cpic` (`CHANGELOG.md` of the source it was built from, or the
   commit).
3. **What happened, and what was expected.** For a build that fails, the messages, word for word. For a program that runs
   wrongly, what it did, what it should have done, and the assembly file (`-S`, section 4.6.7). A program that behaves
   differently with and without `-O0` (section 4.6.10) points at the optimiser; say which way it works.
4. For a problem with the hex file, the map file or a device pack, the versions of MPLAB XC8 or XC-DSC and of the pack
   (section 4.7).

Three kinds of message are always faults in `cpic` and should always be reported: an exit status of 101 (section 4.1.2), a
failure of `pic-as` or `xc-dsc-gcc` on the assembly the compiler wrote (section 4.5.3), and a message of the back end that
says it cannot generate code (section 10.2). A statement of this guide that the compiler contradicts is a fault too: one of
the two is wrong.
