# 13. Document Revision History

Part of the [cpic C Compiler User's Guide](../MANUAL.md).

Each revision of this guide is listed here with the changes it made to the guide. Changes to the compiler itself are in
[`CHANGELOG.md`](../../CHANGELOG.md); a revision that describes a change in the compiler is made in the same commit as the
change (section 1.4).

| Revision | Date | Description |
|---|---|---|
| AM | December 2026 | Unreleased, after `cpic` 0.21.0: `<stdckdint.h>` (sections 9.8.12 and 9.8.13). |
| AL | December 2026 | For `cpic` 0.21.0: Appendix F, new, lists what `cpic` supports of C11 and of C23, feature by feature; `-std=c23` now has most of C23's language and preprocessor (sections 2.2, 4.6.2 and 5.1) and its freestanding library: `<stdbit.h>`, `memccpy`, `memset_explicit`, `memalignment`, `unreachable`, the `const`-keeping string searches, the `_WIDTH` macros, the new `<float.h>` macros and `__STDC_VERSION_<HEADER>_H__` (sections 9.4, 9.5, 9.8.2 to 9.8.5, 9.8.11 and 9.8.12). |
| AK | December 2026 | For `cpic` 0.20.0: `_Complex` and `<complex.h>`, `<setjmp.h>` (sections 9.10.5 and 9.10.6), `<time.h>`, `<signal.h>`, `<fenv.h>`, `<wchar.h>` and `<wctype.h>` (section 9.10), and `<tgmath.h>` for complex arguments (section 9.8.9). |
| AJ | December 2026 | For `cpic` 0.19.3: the `W-AT` warning for an address the part does not have (sections 5.4.5 and `W-AT`), and IDLOC locations of the PIC18 K22 (section 5.2.4.3). |
| AI | December 2026 | For `cpic` 0.19.2: version numbers only; the change is to the size of the code generated and the RAM it uses. |
| AH | December 2026 | For `cpic` 0.19.1: version numbers only; the change is to the size of the code generated. |
| AG | December 2026 | For `cpic` 0.19.0: variably modified types (section 5.3.9) and `-std=c23` (section 4.6.2); new measurements of `-O2` (section 4.6.10). |
| AF | December 2026 | For `cpic` 0.18.0: `<assert.h>` (section 9.8.10). |
| AE | December 2026 | For `cpic` 0.17.0: the source's comments are copied into `NAME.S` and `NAME.lst` (section 6.6). |
| AD | December 2026 | For `cpic` 0.16.0: a build keeps `NAME.S` without `--save-temps` (sections 4.4.2 and 4.6.19). |
| AC | December 2026 | For `cpic` 0.15.0: section 5.13 says what data an optimised build leaves out, and how to keep a `const` object that nothing reads. |
| AB | December 2026 | For `cpic` 0.14.0: Appendix E describes the warning for an operand the access bank does not reach, the listing of a program all in assembly, the new directives and the `ovrld` flag, and where data is placed. |
| AA | December 2026 | For `cpic` 0.13.0: the built-in assembler is the default for the PIC18 and PIC16, and `pic-as` is run only when named (sections 4.6.14 and 4.7.1); `eeprom_read` and `eeprom_write` come with `<cpic_eeprom.h>`; the examples include cpic's own headers. |
| Z | December 2026 | For `cpic` 0.12.0: section E.4, new, describes programs written all in assembly and `-Wl,-p`, with a complete example; the sections of Appendix E after it are renumbered; examples that need nothing from `<xc.h>` include `<cpic.h>`. |
| Y | December 2026 | For `cpic` 0.11.1: no change to the text; the compiler is the same, and its tests remove their scratch folders. |
| X | December 2026 | For `cpic` 0.11.0: Appendix E, new, describes the built-in assembler, which now takes assembly modules (sections 4.6.14 and 5.12.4). |
| W | December 2026 | For `cpic` 0.10.3: no change to the text; a block-scope `extern` for the name of a file-scope enumeration constant or `typedef` is accepted. |
| V | December 2026 | For `cpic` 0.10.2: no change to the text; a block-scope `extern` or function declaration that clashes with a name the block declares is refused. |
| U | December 2026 | For `cpic` 0.10.1: no change to the text; more names declared twice in one scope are refused. |
| T | December 2026 | For `cpic` 0.10.0: `<math.h>` is smaller and faster; its cost is given again (section 9.9). |
| S | December 2026 | For `cpic` 0.9.0: every build writes a listing and keeps the intermediate files only with `--save-temps` (section 4.6.19); the assembly file holds its `;SYM` comments again, but no source line marks (chapter 6). |
| R | December 2026 | For `cpic` 0.8.0: listing files with `--lst` (section 4.6.19); the assembly file kept holds no source marks or `;SYM` comments (chapter 6). |
| Q | December 2026 | For `cpic` 0.7.0: XC8's `__bit` objects (section 5.3.4), `__rom` and `__ram` (section 5.3.14), initialised tables at a fixed address (section 5.4.4), `__eeprom`, `eeprom_read`, `eeprom_write`, `__EEPROM_DATA` and `_delay` (sections 5.4.6 and 9.7.11 to 9.7.13), and the `powerup` routine (section 5.10.3). |
| P | December 2026 | For `cpic` 0.6.0: the remaining functions of `<string.h>` (section 9.4.5), the `long long` and floating-point conversions of `<stdlib.h>` (section 9.5.2), the heap (section 9.5.7), `<inttypes.h>`, `<locale.h>` and `<tgmath.h>` (section 9.2); structures are copied through pointers to `const`. |
| O | December 2026 | For `cpic` 0.5.1: on the dsPIC33, words of arrays with 3-byte elements are moved byte by byte where the address may be odd (section 2.1.8); the statements about alignment and padding now say where the dsPIC33 differs. |
| N | December 2026 | For `cpic` 0.5.0: `const` structures and `float`s in program memory (section 5.3.13.1); `snprintf`, `vsnprintf`, `vsprintf`, `vprintf` and the `j`, `z`, `t` lengths (section 9.6); `di_save` and `ei_restore` (section 9.7.5; `ei` and what follows it are renumbered); `#elifdef` and `#elifndef`. |
| M | December 2026 | For `cpic` 0.4.2: `float` addition, subtraction, multiplication and division are assembly on the PIC18 and PIC16 (section 5.3.2); new sizes for `<math.h>` (section 9.9), plain `printf` (section 9.6.4) and `-O2` (section 4.6.10). |
| L | December 2026 | For `cpic` 0.4.0: the start-up code copies initialised data from a flash image with a loop (section 5.10.2). |
| K | December 2026 | Added Appendix D, the tools for AI coding assistants (`cpic-agentic`): installation, the tools, simulating, programming with a PICkit 4, the skills and the examples. |
| J | December 2026 | Added the small routines for plain `printf` conversions, with their sizes compared with XC8 and examples (section 9.6.4; "Not provided" is now 9.6.5). |
| I | December 2026 | For `cpic` 0.3.0: the ELF file holds C source lines and typed variables (sections 4.4.2 and 7.5). |
| H | December 2026 | For `cpic` 0.2.0: added `--version` (section 4.6.16); the built-in assembler writes the ELF, symbol and map files (sections 4.4.2, 4.6.14 and 7.5). |
| G | December 2026 | Added the built-in assembler for the PIC18 and the enhanced mid-range PIC16, `--builtin-assembler` (section 4.6.14): `pic-as` is no longer required to make their hex files (chapters 2, 3 and 7). |
| F | December 2026 | Professional edition. Added the Notice to Readers, this revision history (chapter 13) and the Glossary (Appendix C). The preface (section 1.5) says how to report a problem. Chapter 4 gained an option summary (Table 4-1), the macros each device family defines (section 4.6.18: `__PIC16__`, `_PIC18`, `_PIC14E` and `_PIC14EX` are new, and `__PIC18__` is no longer defined on the PIC16; `<xc.h>` defines XC8's `__XC` and `__XC8_VERSION`, 40000, in place of `_XC8_VERSION`) and the search for MPLAB XC-DSC (section 4.7.1). Register usage (section 5.6), interrupts (sections 5.9.8 and 5.9.9), the generated assembly (sections 6.7 and 6.8), assembling and linking (sections 7.7 and 7.8) and the build summary (section 8.1) now describe the enhanced mid-range PIC16 and the dsPIC33 as well as the PIC18. The functions and macros of `<cpic.h>` (section 9.7) are described one by one, each with its synopsis, description, example and related sections. Notes are set apart as callouts. |
| E | December 2026 | Added `<math.h>` and `<errno.h>` (section 9.9). |
| D | December 2026 | Described string literals given to a `char *` (section 5.3.8.5), `#pragma push_macro` and `pop_macro` (section 5.14.4), the refusal of a local's address that a recursion can reach, the evaluation of every `printf` argument before any output (section 9.6.3), and the use of the shadow registers by interrupt routines (section 5.9.5). |
| C | December 2026 | Added the enhanced mid-range PIC16 (section 2.1.7) and the dsPIC33CK64MC105 family (section 2.1.8). |
| B | December 2026 | Closed differences from XC8: special type qualifiers, assembly modules, functions shared by interrupt routines and the main line, and the vector table of the PIC18-Q41. |
| A | December 2026 | First edition, organised after the *MPLAB XC8 C Compiler User's Guide for PIC MCU* (DS-50002737L): chapters 1 to 12 and Appendices A and B, with every C example compiled by the test suite. |
