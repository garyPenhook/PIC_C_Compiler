# 12. Differences from MPLAB XC8

Part of the [cpic C Compiler User's Guide](../MANUAL.md).

`cpic` compiles much of the C written for MPLAB XC8 for PIC18 unchanged: it has XC8's `__interrupt`, `__at`, `__bit`,
`__int24`, `__eeprom`, `__rom`, `__ram`, `#pragma config`, `__delay_ms`, `_delay`, `ei()`, `di()`, `<xc.h>` and its register names, and its sizes of types. This chapter
lists where the two differ, so that code can be moved from one to the other. Each XC8 behaviour is cited from the *MPLAB XC8 C
Compiler User's Guide for PIC MCU* (DS-50002737L, installed with XC8 v4.00 as
`docs/MPLAB_XC8_C_Compiler_User_Guide_for_PIC.pdf`) or the *Microchip Unified Standard Library Reference Guide*, also
installed.

## 12.1 The Same in Both

| Topic | Both compilers | This guide |
|---|---|---|
| sizes | `char` 8, `short` and `int` 16, `__int24` 24, `long` 32, `long long` 64 bits (DS-50002737L 5.3.2) | 5.3.1 |
| plain `char` | unsigned (5.3.2) | 5.3.1 |
| `float`, `double`, `long double` | IEEE 754 single precision; subnormal numbers are zero (5.3.4) | 5.3.2 |
| byte order | little endian (5.3.2, 5.3.4) | 11.13 |
| enumerations | the smallest type of `unsigned char`, `signed char`, `unsigned int`, `int` that fits (11) | 5.3.10 |
| `__bit` | file-scope and `static` objects and function results; a value assigned keeps its lowest bit; no pointer to it (5.3.2.1) | 5.3.4 |
| delays | `__delay_ms`, `__delay_us` and `_delay(cycles)` (9.2.9); `cpic` also takes an 8- or 16-bit variable count | 5.2.9 |
| `powerup` | an assembly routine run after reset, before the start-up code (5.10.3) | 5.10.3 |
| `eeprom_read`, `eeprom_write`, `__EEPROM_DATA` | on the mid-range parts with EEPROM; `__EEPROM_DATA` on the PIC18 too | 5.4.6 |
| bit-fields | from the least significant bit; a field of up to 8 bits does not cross a byte (5.3.5.2) | 5.3.7 |
| `__interrupt()` | the routine at 0008h, or `high_priority` at 0008h and `low_priority` at 0018h (5.9.1.1, 5.9.1.2) | 5.9 |
| `#pragma config` | setting = value, register = value (5.2.4) | 5.2.4 |
| `printf` | the routines are fitted to the conversions the program uses, and the program defines `putch` (5.11.2) | 9.6 |

## 12.2 Language

| Topic | XC8 | `cpic` | This guide |
|---|---|---|---|
| standards | C90 and C99 (`-std=c90`, `-std=c99`; 4.6) | C99 and C11, C11 the default; no C90 mode | 4.6.2, 5.1 |
| bit-fields | unsigned only, at most 8 bits (5.3.5.2) | any integer type, signed or unsigned, as wide as its type | 5.3.7 |
| `const` objects | in program memory, whatever their type (5.3.8.1) | in program memory when they are integers, `float`s, arrays, structures or unions of these, or (PIC18, PIC16) structures of pointers to program memory and functions; other pointers and `long long` are in RAM | 5.3.13 |
| data pointers | 8, 16 or 24 bits, chosen for each pointer from what it is seen to point to (5.3.6.3) | 2 bytes for a pointer to a non-`const` object (RAM), 3 bytes for a pointer to `const` (either memory) | 5.3.8 |
| function pointers | 16 or 24 bits, the address of the function (5.3.6.4) | 1 byte, the number of the function, called through a dispatcher; at most 255 functions have their address taken; no conversion to an integer | 5.3.8.4 |
| `const` table at a fixed address | the linker places the program around it (5.4.4.2) | the address must be past the program's code, which starts at 0; not on the dsPIC33 | 5.4.4 |
| `__rom`, `__ram` (5.3.9.6) | binding or ignored, as `-maddrqual` says | always checked | 5.3.14 |
| `__eeprom` (5.4.5.1) | objects in data EEPROM, Baseline and Mid-range | mid-range: elements and members, one access at a time; no whole structures or pointers to EEPROM | 5.4.6 |
| `__section` (5.3.9.7) | places an object or function in a section the linker positions | ignored (`W-SECTION`) | 5.3.14 |
| C11 forms (`_Generic`, `_Static_assert`, `_Alignof`, ...) | not provided: XC8 v4.00 stops with "unknown expression type" on a `_Generic` | accepted | 5.1 |
| variable length arrays | not supported (5.1.3.6) | from a pool; also pointers to them and variably sized parameters | 5.3.9 |

## 12.3 Functions, Stacks and Interrupts

| Topic | XC8 | `cpic` | This guide |
|---|---|---|---|
| recursion and reentrancy | a function may use a software stack, through `FSR1`, chosen by the compiler or by `__reentrant` and `-mstack` (5.7.2.2, 5.8.1.3) | every function has a frame at fixed addresses; a recursive function is found from the call graph and saves its frame and return address on a software stack through `FSR2`; `__reentrant`, `__nonreentrant` and `-mstack` are refused | 5.7 |
| a function called from an interrupt routine and the main line | the compiler makes a second copy, also of library routines and of the routines for `/` and `float` arithmetic (5.9.7) | the same: a copy for each interrupt routine; the integer arithmetic routines are shared. A shared function with a label in its inline assembly is refused | 5.9.4 |
| context saving | the hardware saves `WREG`, `STATUS` and `BSR` to shadow registers for the high-priority interrupt, and the Q41's vectored controller saves more registers, for both priorities; the compiler saves the rest (5.9.4.1) | `WREG`, `STATUS` and `BSR` go to the shadow registers and back with `retfie f` (a low-priority routine saves them in RAM when the program also has a high-priority one); the routine saves the rest in RAM | 5.9.5 |
| the PIC18-Q41's vector table | `__interrupt(irq(...), base(...))` routines in the table, `MVECEN` on (5.9.1.3, 5.9.1.4) | the same, with a `goto` between table entry and routine; unnamed vectors are left erased (no `-mundefints` or `-mivt`); `base()` needs `irq()`; `__flags()` is refused | 5.9.3 |
| start-up | clears and initialises objects, keeping `__persistent` ones (5.10.2) | the same; objects placed with `__at` are left untouched too | 5.10.2 |
| in-line assembly | `__asm("...")` and `asm("...")`, with `\n` between instructions (5.12.2) | the same | 5.12.1 |
| assembly modules | `.s` and `.S` files are assembled and linked with the C code, and take and return values (5.12.1) | linked with the C code; their routines are `void name(void)`, they name C objects `C_name`, and cannot call C or be reached from an interrupt | 5.12.4 |
| `#pragma` | `addrqual`, `inline`, `intrinsic`, `interrupt_level`, `pack`, `printf_check`, `psect`, `regsused`, `shift`, `smart_io_format`, `switch`, `warning` (5.14.3) | ignored, except `config` and `once` | 5.14.4 |

## 12.4 The Library

XC8's library is the Microchip Unified Standard Library, with the hosted headers `<assert.h>`, `<complex.h>`, `<errno.h>`,
`<fenv.h>`, `<inttypes.h>`, `<locale.h>`, `<math.h>`, `<setjmp.h>`, `<signal.h>`, `<tgmath.h>`, `<time.h>`, `<wchar.h>` and
`<wctype.h>`. `cpic` has `<assert.h>`, `<errno.h>`, `<inttypes.h>`, `<locale.h>`, `<math.h>` and `<tgmath.h>` and not the others (section 9.2),
and has fewer functions in the headers both have:

| Topic | XC8 | `cpic` | This guide |
|---|---|---|---|
| `malloc`, `calloc`, `realloc`, `free` | a simple heap, sized with `-mheap` (5.4.7.1) | a heap of `_CPIC_HEAP_SIZE` bytes, a macro | 9.5.7 |
| `assert` | prints the file, line and expression and aborts | also names the function; through `putch`, then a loop, as `abort` | 9.8.10 |
| `printf` family | `printf`, `sprintf`, `snprintf`, `vprintf`, `vsprintf`, `vsnprintf`, and the `scanf` family (5.11.2) | the same without `scanf`; the format of `printf`, `sprintf` and `snprintf` must be a string literal | 9.6 |
| `%a`, `%n`, a precision on integers and strings | supported | `%a` and `%n` not provided; the precision only in `vprintf`, `vsprintf` and `vsnprintf` | 9.6.3 |
| the precision of `%f`, `%e`, `%g`; a width | not limited so | at most 9; at most 255 | 9.6.3 |
| `<string.h>` search results | `char *`, `void *`, as in C | `const char *`, `const void *` | 9.4.3 |
| `strerror` | `char *` | `const char *`, naming the values of `<errno.h>` | 9.4.5 |
| `rand` | a sequence of its own | the example generator of C99 7.20.2.2 (16838, 5758, 10113, ...): a program that depends on the sequence gives other numbers | 9.5.4 |

## 12.5 The Tools

| Topic | XC8 | `cpic` | This guide |
|---|---|---|---|
| driver | `xc8-cc`, with GCC-style options (chapter 4 of DS-50002737L) | `cpic`, with the options of section 4.6; the XC8 options it does not have are listed in section 4.6.17 | 4 |
| compilation | each file to an intermediate file, then the whole program by the code generator; libraries linked | the whole program at once, every time; no object files and no libraries | 4.2 |
| assembler and linker | its own assembler for each module, then a linker that places psects (DS-50002737L chapters 6 and 7) | one assembly file with every address fixed, assembled by XC8's `pic-as` or, without it, by `cpic` itself (PIC18 and PIC16) | 6, 7 |
| listing files | `.lst` with the call graph and pointer reference graph | `.lst`: source, instructions, addresses, RAM map; no call graph | 4.6.19, 6.6, 8 |
| debugging | ELF with C source lines, on `-g` options | ELF with C source lines and typed variables, always | 7.5 |
| optimisation levels | `-O0` to `-O3`, `-Os` | size (the default, `-Os`), speed (`-O2`) or off (`-O0`) | 4.6.10, 5.13 |
| messages | numbered messages (chapter 10 of DS-50002737L) | named codes such as `E-TYPE` (chapter 10 of this guide) | 10 |
| parts | the PIC10, PIC12, PIC16 and PIC18 families | the PIC18 parts of section 2.1.1 and the enhanced mid-range PIC16 parts of section 2.1.7 | 2.1 |

## 12.6 Limits

These limits of `cpic` are refused with a message when a program reaches them:

| Limit | Value | Refused with |
|---|---|---|
| functions whose address is taken | 255 (a function pointer is one byte) | `E-UNSUPPORTED` |
| a structure passed by value | 128 bytes | `E-UNSUPPORTED` |
| a structure returned or assigned | 255 bytes | `E-UNSUPPORTED` |
| the width of a `printf` conversion | 255 | `E-PRINTF` |
| the precision of `%f`, `%e` and `%g` | 9 | `E-PRINTF` |
| the nesting of `#include` | 100 files | `E-PP` |
| the nesting of an expression | 2000 levels; about 200 of parentheses or blocks | `E-DEPTH`, `E-SYNTAX` |
| the count of a variable delay | 16 bits | `E-UNSUPPORTED` |
| the count of `_delay` | a constant up to 50463240 | `E-DELAY` |
| `__eeprom` objects and `__EEPROM_DATA` | the part's data EEPROM | `E-CONST` |
| the program, RAM, and the return stack | those of the part | the messages of section 10.2 |

The compiler does not claim to produce the same code as XC8: the test suite checks that a program computes the same results
when built by each, for the programs both accept.

## 12.7 Moving Code from XC8

Most of the work is in what `cpic` refuses:

1. Replace a `__section` that mattered with `__at`: the compiler places everything.
2. On a PIC16, replace copies of whole `__eeprom` structures with member by member accesses.
3. Take the labels out of the inline assembly of functions an interrupt routine shares with the main line.
4. In assembly modules, name C objects `C_name`, and pass parameters and results in objects (section 5.12.4).
5. Give `<string.h>` search results a `const` pointer.
6. Test what depends on the size of a pointer: `sizeof` of a function pointer is 1, of a `const char *` 3.
7. A program that includes `<xc.h>` keeps compiling; one that tests `__XC8` to choose XC8 code should test `__CPIC__` first.
