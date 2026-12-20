# 6. The Generated Assembly

Part of the [cpic C Compiler User's Guide](../MANUAL.md).

XC8 has its own macro assembler, which chapter 6 of its guide describes. `cpic` has none: it writes one assembly file for the
whole program, in the language of MPLAB XC8's `pic-as` (described in the *MPLAB XC8 PIC Assembler User's Guide*) for a PIC18
or PIC16, or of MPLAB XC-DSC's assembler for a dsPIC33, and runs that assembler on it, together with any assembly modules of the program (chapter 7, section 5.12.4). This chapter describes that file, so that it can be read: to see what code a statement became, where
an object is, or why a function is the size it is.

## 6.1 Where it is

The file has the name of the hex file with `.S` (`main.S` beside `main.hex`; section 4.4.2). It is written on every build that
gets past the front end, and is kept; `-S` stops after writing it.

## 6.2 The layout of the file

This program:

<!-- check: nomain; args -S -->
```c
#pragma config WDTE = OFF
const unsigned char tab[4] = { 1, 2, 3, 4 };
volatile unsigned char i, v;

static unsigned char get(unsigned char k)
{
    return tab[k & 3];
}

int main(void)
{
    v = get(i) + get(i + 1);
    return 0;
}
```

gives a file of these parts, in this order (shortened here):

<!-- check: listing -->
```asm
#include <xc.inc>
CONFIG CONFIG1L = 0xFF
CONFIG CONFIG3L = 0x9F
C_i equ 0x001
PSECT code,class=CODE,abs,delta=1
    ORG 0x0000
__reset:
    rcall C_get
__halt:
    bra __halt
C_get:
    tblrd*+
    return
C_tab:
    db 0x01, 0x02, 0x03, 0x04
    END __reset
```

1. **A comment** naming the compiler and the part, and `#include <xc.inc>`, which gives `pic-as` the names of the part's
   registers and bits.
2. **`CONFIG` lines**, one for each configuration register, when the program has `#pragma config` (section 5.2.4), and the ID
   locations (`CONFIG IDLOC0 = ...`).
3. **The data section**: one `equ` line for each object in RAM, giving the address the compiler chose and, in the comment, the
   C name and the size: `C_i equ 0x001  ; i (1 byte)`. Then the scratch bytes (`__A0` ...), the frames' temporaries, the
   interrupt save areas (`__ISV0`), and the software stack (`__SWSTK`) and VLA pool when there are any. There is no RAM
   section for the linker to place: every address is fixed here.
4. **`GLOBAL` lines** naming the program's functions, tables and RAM objects, so that `pic-as` puts them in the map and the
   ELF file's symbol table (section 7.5).
5. **One absolute code section**, `PSECT code,class=CODE,abs,delta=1`, starting with `ORG 0x0000`:
   * the reset vector: the start-up code at `__reset` itself, or, in a program with interrupts, `bra __reset`; with a
     `powerup` routine (section 5.10.3), `goto powerup` and then the label `start`, to which the routine returns;
   * in a program with interrupts, `ORG 0x0008` and the routine itself; or, with two priorities, `ORG 0x0008` and a branch to
     `__ISR_H`, and `ORG 0x0018` and a branch to `__ISR_L` (section 5.9);
   * the start-up code (section 5.10.2), then `main` (inlined there, or called), then `__halt: bra __halt`;
   * each function, introduced by the comment `; Sub/Function name`, at the label `C_name`;
   * the routines the compiler adds for arithmetic (`; helper mul2`, `__mul2`, `__div2`, ...) and the dispatchers of
     function pointers;
   * after the section, one `PSECT fixedN` with `ORG` and `DB` for each initialised `const` object placed with `__at`;
   * the constant tables: each `const` table at its label (`C_tab`) and the string literals (`C_STR`, `C_STR_2`, ...), as `db`
     lines.
6. **`;SYM` comments**: the address of every label, as the compiler computed it (`;SYM C_get 0x0016`). `pic-as` places the
   code exactly there, because the section is absolute; the map file (section 7.4) agrees.
7. **`END __reset`**, which names the entry point.

## 6.3 Names

| Name | What |
|---|---|
| `C_name` | a function, or an object with static storage at file scope |
| `C_f__x` | the parameter, local or `static` local `x` of function `f` |
| `C_f__RESULT` | the result of `f` |
| `C_f__T1`, `C_f__T2`, ... | temporaries of `f` |
| `C_f__TMP` | the bytes `f` uses to hold values across a call |
| `C_name_2`, `C_name_3` | a `static` object or function of another file with the same name |
| `C_STR`, `C_STR_2`, ... | string literals |
| `__A0` ... `__D3` | the scratch bytes in the Access Bank (section 5.6) |
| `__ISV0`, `__ISV1` | the save areas of the interrupt routines (section 5.9.5) |
| `__ISR_H`, `__ISR_L` | the high- and low-priority interrupt routines |
| `__v_hi`, `__v_lo` | the two vectors, when each holds a branch to its routine |
| `__isr_end0`, `__isr_end1` | the context restore at the end of each interrupt routine |
| `__SWSTK` | the software stack (section 5.7.3) |
| `C___vla_pool`, `C___vla_top` | the pool of variable length arrays and its top (section 5.3.9) |
| `__reset`, `__halt` | the start of the program and the loop after `main` |
| `__mul2`, `__div2`, `__divk2`, `__sdiv2`, `__shl`, ... | arithmetic routines, each after a comment `; helper name` |
| `__PL0`, `__PL1`, ... | runs of instructions that occurred more than once, moved into a block that is called (section 5.13) |
| `_L1`, `_L2`, `_Lm0`, ... | labels inside a function |
| `__SSP` | the software stack pointer on the PIC16, in common RAM (section 5.6.2) |
| `__T1Interrupt`, `__U1RXInterrupt`, ... | on the dsPIC33, the entry of an interrupt routine, named after its source (section 5.9.9) |
| `L1`, `L2`, ... | on the dsPIC33, labels inside a function |

A C name never clashes with these: every C name has the prefix `C_`, and the compiler's own names start with `_` (the pool
of variable length arrays is named like a C object, from the reserved C name `__vla_pool`).

## 6.4 Reading the code

Each instruction names its operand's address mode: `, c` for the Access Bank, `, b` for banked RAM after a `movlb` that selects
the bank. A comment line `; <ctx` ... `; ctx>` brackets the saving and restoring of registers in an interrupt routine. A C
statement's code is not marked with the source line: the optimiser moves and merges code across statements. To relate code to
source, build with `-O0` (section 4.6.10), where each statement's code is where the statement is.

## 6.5 Assembly-level optimisations

The code is placed as the compiler wrote it: the section is absolute, so each instruction is at the address the compiler
computed, as the listing (section 6.6) and the map file (section 7.4) show. The work an assembly optimiser would do is done by the compiler (section 5.13), which knows the C program.

## 6.6 Listing files and comments

On the PIC18 and PIC16 the comments of the C source are copied into both `NAME.S` and `NAME.lst`, above the instructions
they belong to: the comment lines directly above a statement, the one at its end (in the listing, as part of the quoted
line), the comment above its function and the one the file begins with, which goes at the top. Each is written once. They are in the order of the
instructions, which is not always that of the source. A comment with no instructions to stand above is left out: one on a
declaration, or on code the optimiser removed. Comments of assembly modules are not copied.

Every build writes a listing (section 4.6.19): each C statement above its instructions, the address of each, the RAM map and the
size of each routine. The `.S` file holds no source line marks: `cpic` gives the assembler those for
the debug information and leaves them out of the file it keeps. (If the assembler fails, the file is left as it saw it.)
`pic-objdump`, which XC8 provides (XC8 user's guide, section 8.3), disassembles the ELF file with the address
and the bytes of each instruction:

```
/opt/microchip/xc8/v4.00/bin/pic-objdump -D main.elf
```

## 6.7 The PIC16 file

For an enhanced mid-range PIC16 the file is in the same language, for `pic-as`, and has the same parts in the same order
(section 6.2). The program of section 6.2, built for the PIC16F18345:

<!-- check: nomain; device 16F18345; args -S -->
```c
#pragma config WDTE = OFF
const unsigned char tab[4] = { 1, 2, 3, 4 };
volatile unsigned char i, v;

static unsigned char get(unsigned char k)
{
    return tab[k & 3];
}

int main(void)
{
    v = get(i) + get(i + 1);
    return 0;
}
```

<!-- check: listing -->
```asm
#include <xc.inc>
CONFIG CONFIG1 = 0x3FFF
CONFIG CONFIG2 = 0x3FF3
C_i equ 0x072
PSECT code,class=CODE,abs,delta=2
    ORG 0x0000
__reset:
    call C_get
__halt:
    bra __halt
C_get:
    movlw (high (C_tab)) | 0x80
    movwf FSR0H
    moviw 0[FSR0]
    return
C_tab:
    retlw 0x01
    retlw 0x02
    retlw 0x03
    retlw 0x04
    END __reset
```

What differs from the PIC18 file:

* **`delta=2`.** The code section counts its addresses in words, as the PIC16's program memory is addressed, and `ORG` and
  the listing give word addresses.
* **Configuration words** are written `CONFIG CONFIGn = value`, one 14-bit word each, from the setting names of the device
  pack (section 5.2.4).
* **The data section** gives each object an address in the banked RAM of the part; an address of 70h to 7Fh is in common RAM,
  where the compiler keeps its scratch bytes and the objects used most (section 5.6.2). There are no `GLOBAL` lines, so the
  map file does not list the program's symbols: the listing gives the address of each function and table, and `--report` every
  object in RAM (chapter 8).
* **The vectors.** Without an interrupt routine the start-up code begins at 0000h. With one, 0000h holds `bra __reset` and
  the routine itself starts at the interrupt vector, 0004h (section 5.9.8). With a `powerup` routine, 0000h holds `pagesel
  powerup` and `goto powerup`, and the label `start` is at `__reset`.
* **Constant tables** are `retlw` instructions, one byte in each, which the code reads through an FSR: an FSR address with
  bit 15 set reads program memory, so `(high (C_tab)) | 0x80` puts the table's address into `FSR0H` with that bit set
  (DS40001795K 4.1.1.2). The same tables serve generic pointers (section 5.3.8.2).
* **Banks.** A direct access to banked RAM or an SFR is preceded, where the bank changes, by `movlb`; the operand carries the
  low seven bits of the address only. A call in a program of more than one 2K-word page is preceded by `movlp`, which sets
  `PCLATH`, where the page is not selected already. A program with a pointer that may reach `PCLATH` (made
  from its address, from a number such as `(volatile uint8_t *)0x0C`, or in a union) selects the page at every call; one made from the name of
  an object or of another register, `&LATA`, does not count.

## 6.8 The dsPIC33 file

For a dsPIC33 the file is in the language of the XC-DSC assembler (the *MPLAB XC-DSC Assembler, Linker and Utilities User's
Guide*, DS50003590), which is that of the GNU assembler: directives start with a dot, and a comment with `;`. The program of
section 6.2, without its `#pragma config`, built for the dsPIC33CK64MC105:

<!-- check: nomain; device dsPIC33CK64MC105; args -S -->
```c
const unsigned char tab[4] = { 1, 2, 3, 4 };
volatile unsigned char i, v;

static unsigned char get(unsigned char k)
{
    return tab[k & 3];
}

int main(void)
{
    v = get(i) + get(i + 1);
    return 0;
}
```

<!-- check: listing -->
```asm
.equ C_i, 0x1000
.equ C_v, 0x1001
.text
.global __reset
__reset:
mov #0x1006,W15
mov #0x2FFE,W0
mov W0,0x20
rcall C_main
.global __halt
__halt:
bra __halt
C_get:
mov #tbloffset(C_tab),W3
tblrdl.b [W3],W0
return
C_main:
rcall C_get
return
C_tab:
.word 0x0201
.word 0x0403
```

1. **`.equ` lines** give each object in RAM its address, from 1000h, the start of RAM, with words and larger objects on even
   addresses (section 2.1.8). The comment gives the C name and the size.
2. **`.text`** holds all the code: the start-up code at `__reset`, then each function at `C_name`, each interrupt routine at the
   symbol of its vector (`__T1Interrupt`; section 5.9.9), the compiler's routines, and the constant tables.
3. **The start-up code** sets the stack pointer `W15` to the first even address above the objects, sets `SPLIM` (at 0020h)
   to the last word of RAM, clears the objects with a `repeat` of `clr [W0++]`, gives objects their initial values, and calls
   `main` (section 5.10.2). After `main`, `__halt` loops.
4. **Constant tables** are `.word` lines, two bytes of data in the low 16 bits of each 24-bit program word, read with
   `tblrdl` at the table's `tbloffset` (`TBLPAG` stays 0, section 5.6.3).
5. **Configuration words**, when the program has `#pragma config`, are each in a section of their own named after the
   register, `.section __FOSC.sec,code`, with the value as a `.pword`; the linker script of the device pack places each
   section at its register's address (section 7.8).

There is no `END` line: the XC-DSC linker places `.text` where the linker script says. The map file
gives the address of the section and of the global symbols (`__reset`, `__halt` and the interrupt entries), but not of the
functions, whose labels are local; `--report` gives the size of each (chapter 8, section 7.8).
