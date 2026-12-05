# 6. The Generated Assembly

Part of the [cpic C Compiler User's Guide](../MANUAL.md).

XC8 has its own macro assembler, which chapter 6 of its guide describes. `cpic` has none: it writes one assembly file for the
whole program, in the language of MPLAB XC8's `pic-as` (described in the *MPLAB XC8 PIC Assembler User's Guide*), and runs
`pic-as` on it, together with any assembly modules of the program (chapter 7, section 5.12.4). This chapter describes that file, so that it can be read: to see what code a statement became, where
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
   * the reset vector: the start-up code at `__reset` itself, or, in a program with interrupts, `bra __reset`;
   * in a program with interrupts, `ORG 0x0008` and the routine itself; or, with two priorities, `ORG 0x0008` and a branch to
     `__ISR_H`, and `ORG 0x0018` and a branch to `__ISR_L` (section 5.9);
   * the start-up code (section 5.10.2), then `main` (inlined there, or called), then `__halt: bra __halt`;
   * each function, introduced by the comment `; Sub/Function name`, at the label `C_name`;
   * the routines the compiler adds for arithmetic (`; helper mul2`, `__mul2`, `__div2`, ...) and the dispatchers of
     function pointers;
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

A C name never clashes with these: every C name has the prefix `C_`, and the compiler's own names start with `_` (the pool
of variable length arrays is named like a C object, from the reserved C name `__vla_pool`).

## 6.4 Reading the code

Each instruction names its operand's address mode: `, c` for the Access Bank, `, b` for banked RAM after a `movlb` that selects
the bank. A comment line `; <ctx` ... `; ctx>` brackets the saving and restoring of registers in an interrupt routine. A C
statement's code is not marked with the source line: the optimiser moves and merges code across statements. To relate code to
source, build with `-O0` (section 4.6.10), where each statement's code is where the statement is.

## 6.5 Assembly-level optimisations

The code is placed as the compiler wrote it: the section is absolute, and the addresses of the `;SYM` comments are those of the
map file. The work an assembly optimiser would do is done by the compiler (section 5.13), which knows the C program.

## 6.6 Listing files

`pic-as` is not asked for a listing file. The `.S` file with its `;SYM` addresses, together with the map file, gives the same
information; `pic-objdump`, which XC8 provides (XC8 user's guide, section 8.3), disassembles the ELF file with the address
and the bytes of each instruction:

```
/opt/microchip/xc8/v4.00/bin/pic-objdump -D main.elf
```
