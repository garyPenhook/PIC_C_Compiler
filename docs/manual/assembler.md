# Appendix E. The Built-in Assembler

`cpic` has an assembler and linker of its own for the PIC18 and the enhanced mid-range PIC16. With it a program, its inline
assembly and its assembly modules, or a program written all in assembly (section E.4), are built without MPLAB XC8 and
without a device pack. It is the assembler `cpic` uses; nothing of Microchip's has to be installed. This appendix describes
all of it.
The dsPIC33 is not covered: it is always assembled and linked by XC-DSC (section 7.8).

Its model is XC8's `pic-as` (release 4.00): for the source it accepts, the hex file it writes is meant to be byte for byte
the one `pic-as` writes, and the test suite compares the two. The *MPLAB XC8 PIC Assembler User's Guide* (DS50002974)
describes the language in general; this appendix says which of it the built-in assembler has, and where the two differ
(section E.16).

## E.1 When it is used

| What is given | Assembler |
|---|---|
| nothing | the built-in one, whether or not MPLAB XC8 is installed |
| `--pic-as PATH`, or `CPIC_PICAS` or the settings file names one (section 4.7.1) | that `pic-as` |
| `--builtin-assembler` | the built-in one, whatever `CPIC_PICAS` and the settings file say |

```
cpic main.c fast.S --device 18F27Q10
```

`--builtin-assembler` with `--pic-as` is an error, as is `--builtin-assembler` for a dsPIC33. A `pic-as` that is named and
is not there is an error too: the built-in assembler does not quietly take its place.

## E.2 What it writes

| File | Contents |
|---|---|
| `NAME.hex` | Intel hex, with the configuration words and ID locations when any are given |
| `NAME.elf` | the program in ELF, with DWARF line information, the C variables and the global symbols, for a debugger or PicSim |
| `NAME.map` | the address ranges the program takes and its symbols |
| `NAME.lst` | with a C file, each C line above its instructions and their addresses (the program's own code, not the modules'); for a program all in assembly, each source line beside its address and words, then the symbols |
| `NAME.sym` | with `--save-temps`, the symbol file |
| `NAME.S` | with `--save-temps`, or when the assembler reports an error: the program's assembly |

It writes no `.cmf` or `.hxl`, which are XC8's own working files. The DWARF information is version 2. After a build `cpic`
prints the program memory and RAM used. For a program all in assembly that counts everything; with a C file it counts the
compiled C program, not the code and data of assembly modules, and the map lists the ranges everything takes.

## E.3 A worked example

A C program calls a routine in an assembly module, which adds up an array of the program's.

<!-- check: skip -->
```c
#include <cpic.h>
#include <stdint.h>

extern void add_bytes(void);

volatile uint8_t total;
volatile uint8_t values[4] = {1, 2, 3, 4};

int main(void)
{
    add_bytes();
    LATB = total;
    for (;;) {
    }
}
```

The module, `sum.S`:

```asm
#include <xc.inc>
#define COUNT 4

GLOBAL _add_bytes, C_values, C_total

add MACRO from
    addwf   BANKMASK(from), w, b
ENDM

PSECT udata_bank1
index:  DS 1

PSECT sum_code, class=CODE, reloc=2
_add_bytes:
    banksel C_values
    movlw   0
n SET 0
    REPT COUNT
    add     C_values+n
n SET n+1
    ENDM
    banksel C_total
    movwf   BANKMASK(C_total), b
    bsf     LATC0
    return
    END
```

```
cpic main.c sum.S --device 18F27Q10 --builtin-assembler
```

The C name `values` is `C_values` in assembly, and a C function declared `void add_bytes(void)` is the label `_add_bytes`
(section 5.12.4).

## E.4 A program all in assembly

With no C file named, the program is the assembly files alone, as with `pic-as`. Nothing is added: no start-up code, no
interrupt vectors, no initialisation of RAM and no configuration. This is for the PIC18 and PIC16.

```
cpic blink.S --device 18F27Q10 -Wl,-presetVec=0h -Wl,-pisrVec=8h
```

That writes `blink.hex`, `blink.elf`, `blink.map` and `blink.lst`, and with `--save-temps` `blink.sym`, and prints the
program memory and RAM used. `-S` and `--report`, which are made from C, are errors. With `--pic-as` there is no listing.

### Placing the vectors

The processor starts at address 0 and takes an interrupt at a fixed address. Put each vector's code in a section of its
own and say where it goes with `-Wl,-pNAME=ADDRESS`, as *the PIC Assembler User's Guide* does. An address is decimal, or
hexadecimal written `8h` or `0x8`, and counts bytes on the PIC18 and words on the PIC16.

| Part | Reset | Interrupt |
|---|---|---|
| PIC18F27Q10 | 0 | 8h; with `IPEN` set, 8h for high priority and 18h for low (DS40002043 chapter 15) |
| PIC16F18345 | 0 | 4h (DS40001795 section 8.2) |

Other parts differ, and some have a table of vectors: see the interrupts chapter of the part's data sheet.

* Every file's part of a section named by `-p` is placed one after another from that address, in the order of the files,
  as `pic-as` places them: on the PIC18 a part with `reloc=2` is padded to a whole word, and otherwise the next part
  follows at once. The address has to be on the first part's `reloc` boundary.
* The part has to have that memory. A data EEPROM address is the one the hex file has (section 3.4.14), so it is not an
  offset from the start of the EEPROM. `pic-as` takes any address; `cpic` refuses one the part does not have.
* `-p` cannot move an `abs` section, and nothing may overlap a section it places.
* Relocatable code is put clear of them, and packed right after them unless they are at the bottom of memory.
* `-p` is the only linker option taken.

You can instead give a vector an `abs` section and `org`. Take care with `pic-as` if you do: with more than one `abs`
section it may place relocatable code over them, with only a warning. The built-in assembler keeps clear of them, so its
hex file then differs.

### An example

This program is for the PIC18F27Q10. Timer0 interrupts it on each overflow; the interrupt counts them, and `RB0` shows
one bit of the count, the one named by a byte in program memory. `<xc.inc>` is the name `pic-as` gives its include file,
so the same source builds with either assembler; the built-in one supplies its own and needs no XC8.

```asm
#include <xc.inc>

    config FEXTOSC = OFF
    config RSTOSC = HFINTOSC_64MHZ
    config WDTE = OFF

PSECT udata_acs                 ; RAM in the access bank
ticks:  DS 2
mask:   DS 1

PSECT resetVec, class=CODE, reloc=2
start:                          ; at 0: -Wl,-presetVec=0h
    goto    main

PSECT isrVec, class=CODE, reloc=2
isr:                            ; at 8: -Wl,-pisrVec=8h
    banksel PIR0                ; PIR0 is not in the access bank
    btfss   TMR0IF
    retfie  1
    bcf     TMR0IF              ; software clears the flag
    infsnz  ticks, f, c
    incf    ticks+1, f, c
    retfie  1                   ; 1: puts back WREG, STATUS and BSR

PSECT data                      ; a constant, in program memory
shown:  db      0x10

PSECT code
main:
    clrf    ticks, c            ; nothing clears RAM for you
    clrf    ticks+1, c

    movlw   low highword shown  ; read the constant through TBLPTR
    movwf   TBLPTRU, c
    movlw   high shown
    movwf   TBLPTRH, c
    movlw   low shown
    movwf   TBLPTRL, c
    tblrd*
    movf    TABLAT, w, c
    movwf   mask, c

    bcf     TRISB0              ; RB0 is an output
    movlw   0x43                ; Timer0: FOSC/4, prescaler 1:8
    movwf   T0CON1, c
    movlw   0x90                ; on, 16 bits
    movwf   T0CON0, c
    banksel PIR0                ; PIE0 is in the same bank
    bcf     TMR0IF
    bsf     TMR0IE
    bsf     GIE
loop:
    movf    ticks, w, c
    andwf   mask, w, c          ; sets Z when the bit is 0
    bz      off
    bsf     LATB0
    bra     loop
off:
    bcf     LATB0
    bra     loop
    END     start
```

### Things to remember

* **Banks.** An instruction holds only part of a data address. Either the address is in the access bank (the `c` or `a`
  operand) or you select its bank with `banksel` and use the banked form. The one-bit names (`bsf TMR0IE`) pick the form
  for you; the `banksel` is still yours to write.
* **Interrupts on the PIC18.** `retfie 1` restores `WREG`, `STATUS` and `BSR` from their shadow registers
  (DS40002043 section 38.1). Anything else the handler uses, it must save itself.
* **The PIC16.** Give every program-memory section `delta=2`, the classes of RAM are `COMMON` and `BANKn` (section E.11),
  constants are read through `FSR`, and the processor saves its main registers on an interrupt itself
  (DS40001795 section 8.2).
* **Instructions.** What each one does, its cycles and the status bits it changes are in the *Instruction Set Summary*
  chapter of the part's data sheet. Timers, ports and the other peripherals are described there too.

## E.5 Source lines

A line is an optional label, then an instruction or directive with its operands:

```
loop:   decfsz  count, f        ; a comment
```

* **Comments** are `;` to the end of the line, `//` to the end of the line, and `/* */`, which may span lines.
* **Labels** need their colon. A name is letters, digits, `_` and `?`, and does not start with a digit. Temporary
  labels (`1:`, `1b`, `1f`) are not supported.
* **Case.** Mnemonics, directives and operators are taken in either case. Names (labels, symbols, registers, `PSECT`
  names, macros, configuration settings) are case-sensitive.
* **Names across files.** A label or `equ` is known in its own file. `GLOBAL name` in the file that defines it and in the
  file that uses it shares it. Two files may not both share one name.

## E.6 Numbers and expressions

| Number | Written |
|---|---|
| decimal | `10` |
| hexadecimal | `0x0A`, `0Ah` |
| octal | `12q`, `12o` |
| binary | `0b1010`, `1010B` (upper case `B`: `1b` is a temporary label to `pic-as`) |
| character | `'A'` |

An expression may be used wherever a number may.

| Operators | Meaning |
|---|---|
| `-x`, `+x`, `~x`, `not x` | unary |
| `low x`, `high x`, `highword x` | bits 0 to 7, 8 to 15, 16 to 31 |
| `+`, `-`, `*`, `/`, `mod` | arithmetic |
| `<<`, `shl`, `>>`, `shr` | shifts |
| `&`, `and`, `\|`, `^` | bitwise |
| `=`, `eq`, `<>`, `ne`, `<`, `lt`, `<=`, `le`, `>`, `gt`, `>=`, `ge` | comparisons: 1 when true, 0 when not |
| `( )` | grouping |
| `$` | the address of the current statement |

**The ranking is not C's.** Unary operators bind tightest. After that, on the PIC18 every binary operator has the same
rank and they are applied left to right: `2+3*4` is 20. On the PIC16 it is the same except that the right operand of `+`
or `-` takes its `*`, `/` and `mod` with it: `10-2*3` is 4 there and 24 on the PIC18. This is what `pic-as` does. Write
parentheses.

`BANKMASK(x)` keeps the part of a data address an instruction holds (`x` and `0xFF` on the PIC18, `x` and `0x7F` on the
PIC16). `PAGEMASK(x)` does the same for a program address (`0xFFFFF` on the PIC18, `0x7FF` on the PIC16).

A literal or data byte keeps the low eight bits of its value. An operand with a range, such as a bit number, is an error
outside it.

## E.7 Symbols

```
limit   equ 4           ; a name for an expression, worked out where it is used
count   set 2           ; a value that may be changed by a later set
count   set count+1
```

A name given by `equ` may be defined once. `set` of a constant expression gives the value at that line, so it can count in
a `REPT`; `set` of an expression with a label or `$` in it is taken as `equ` is, and so only once.

`<xc.inc>`, and `<pic.inc>` and `<pic18.inc>`, are the assembler's own. They give:

* the name of every special function register of the part (`LATB`, `INTCON`), with its full address;
* every one-bit name, usable in place of the register and bit of `bsf`, `bcf`, `btfss`, `btfsc` and `btg`: `bsf LATB0` is
  `bsf BANKMASK(LATB), 0, a`;
* for each bit field, `REGISTER_FIELD_POSN`, `_POSITION`, `_SIZE`, `_LENGTH` and `_MASK`;
* `BANKMASK` and `PAGEMASK`;
* the sections of section E.11.

The names come from the device description built into `cpic`, not from a device pack. A name that the pack's include file
has and the description has not is unknown to the built-in assembler.

## E.8 PIC18 instructions

| Operands | Instructions |
|---|---|
| none | `nop sleep clrwdt push pop daw reset callw` |
| none (table) | `tblrd* tblrd*+ tblrd*- tblrd+* tblwt* tblwt*+ tblwt*- tblwt+*` |
| `f [, d [, a]]` | `addwf addwfc andwf comf decf decfsz dcfsnz incf incfsz infsnz iorwf movf rlcf rlncf rrcf rrncf subfwb subwf subwfb swapf xorwf` |
| `f [, a]` | `clrf cpfseq cpfsgt cpfslt movwf mulwf negf setf tstfsz` |
| `f, b [, a]` | `bcf bsf btfsc btfss btg` |
| `k` | `addlw andlw iorlw movlw mullw retlw sublw xorlw` |
| `n` | `bra rcall` (11-bit reach), `bc bn bnc bnn bnov bnz bov bz` (8-bit reach) |
| `k [, s]` | `call` |
| `k` | `goto` |
| `[s]` | `return retfie` |
| `k` | `movlb` |
| `fsr, k` | `lfsr`: `fsr` is 0, 1 or 2 |
| `fs, fd` | `movff`; `movffl` on the parts that have it |
| `fsr, k` | `addfsr subfsr`, on the parts with the vectored interrupt controller |

The destination `d` is `w`, `f`, 0 or 1, and is `f` when left out. The access bit `a` is `a`, `c` or 0 (access bank) or `b`
or 1 (banked). `s` is `f`, 0 or 1.

**When the access bit is left out**, it is 0 only if the address is known as the line is read to be in the access bank: a
number, a register, or an `equ` or `set` defined above. An address that involves a label, `$`, another file's name or a
name defined further on is banked, as `pic-as` has it. Write the access bit.

## E.9 PIC16 (enhanced mid-range) instructions

| Operands | Instructions |
|---|---|
| none | `nop reset return retfie callw brw sleep clrwdt clrw` |
| `f [, d]` | `addwf addwfc andwf asrf comf decf decfsz incf incfsz iorwf lslf lsrf movf rlf rrf subwf subwfb swapf xorwf` |
| `f` | `movwf clrf` |
| `f, b` | `bcf bsf btfsc btfss` |
| `k` | `addlw andlw iorlw movlw retlw sublw xorlw` |
| `k` | `movlb movlp` |
| `n` | `call goto bra` |
| `f` | `tris` (5 to 7) |
| `FSRn, k` | `addfsr` |
| `++FSRn` `--FSRn` `FSRn++` `FSRn--` `k[FSRn]` | `moviw movwi` |

Only the offset into the bank of a file operand is encoded, and only the offset into the page of a `call` or `goto`: select
the bank and the page first (section E.10). `FSRn` is `FSR0`, `FSR1`, 0 or 1. `movfw` is not an instruction of these parts.

## E.10 Banks, pages and far calls

| Written | PIC18 | PIC16 |
|---|---|---|
| `banksel x` | `movlb` with the bank of `x` | `movlb` with the bank of `x` |
| `pagesel x` | nothing | `movlp` with the page of `x` |
| `fcall x` | `call x` | `movlp` for `x`, `call x`, `movlp` for the start of this section |
| `ljmp x` | `goto x` | as `fcall` with `goto`; on a part with one page, `goto x` alone |

`banksel` and `pagesel` may be written with parentheses, `banksel(x)`.

## E.11 Sections

Code and data go in sections, named by `PSECT`. A line before the first `PSECT` that produces anything is an error.

```
PSECT name, class=CODE, reloc=2, delta=1
```

Writing `PSECT name` again continues that section of the file.

| Flag | Meaning |
|---|---|
| `class=` | the linker class, which says where the section may go |
| `abs` | absolute: `org` gives addresses, and the section is not moved |
| `space=` | 1 (or `SPACE_DATA`) for data memory, 0 for program memory |
| `reloc=` | the boundary the section starts on |
| `delta=` | bytes to an address: 2 for program memory on the PIC16 |
| `ovrld` | each file's part of the section starts at the same address (RAM; in program memory only one may put bytes there) |
| `global local noexec merge keep pure note optim inline split lowdata size` | accepted; they change nothing here |

Any other flag is an error, `with` among them. A relocatable section needs a class, from its own `PSECT` line or because it is one of these,
which `<xc.inc>` declares:

| Section | Class | Holds |
|---|---|---|
| `udata_acs` (PIC18), `udata_shr` (PIC16) | `COMRAM`, `COMMON` | RAM every bank sees |
| `udata_bankN` | `BANKn` | RAM of bank N, for each bank the part has RAM of its own in |
| `udata` | `RAM` | banked RAM, any bank |
| `code` | `CODE` | code |
| `data` | `CONST` (PIC18), `STRCODE` (PIC16) | constants in program memory |
| `edata` | `EEDATA` | EEPROM, on the parts that have it |

The classes:

| Class | Where a section of it goes |
|---|---|
| `CODE` | program memory; on the PIC16 within one page |
| `CONST` | program memory; on the PIC16 within a 256-word block, as do `STRING` and `ENTRY` |
| `STRCODE` (PIC16) | anywhere in program memory |
| `COMRAM` (PIC18), `COMMON` (PIC16) | the RAM every bank sees |
| `RAM` | banked RAM, one bank |
| `BANKn` | bank N |
| `ABS1` | any general purpose RAM |
| `BIGRAM` (PIC18) | any general purpose RAM, across banks |
| `EEDATA` | EEPROM |

The PIC16's linear-memory class `BIGRAM` is not supported.

Sections of one class are placed largest first. A program section is put as high as it fits and a data section as low,
except that the room above something placed by name (`-Wl,-p`, `DABS`) is filled first.

## E.12 Data and position

| Directive | Effect |
|---|---|
| `db x, ...` | one byte for each value and for each character of a string. On the PIC16, one program word each |
| `ddw x, ...` | four bytes, low first, for each value and character |
| `dw x, ...` | one word for each value and character: two bytes on the PIC18, one program word on the PIC16 |
| `ds n` | reserves `n` addresses without filling them: the way to reserve RAM |
| `DABS space, address, bytes [, name]` | reserves memory at a fixed address, and gives it `name` if one is written. `space` is 1 for RAM, or 0 for program memory on the PIC18. It does not move the variables of a C program out of the way |
| `org n` | sets the position, from the start of the section |
| `align n` | moves on to the next multiple of `n`; in program memory the gap is filled with zeros, which execute as `nop` |

`db` and `dw` in data memory are errors. In a PIC18 code section, an odd number of `db` bytes is not padded: end with
`align 2` before an instruction.

## E.13 Conditions, macros and repeats

```
    IF mode eq 1                    name MACRO first, second
        movlw 1                         LOCAL again
    ELSIF mode eq 2                 again:
        movlw 2                         movlw first
    ELSE                                ...
        movlw 3                         ENDM
    ENDIF
    ENDIF                               name 1, <2, 3>
```

* `IF expression`, `ELSIF`, `ELSE`, `ENDIF`. **`ELSIF` is an `ELSE` followed by an `IF`, and needs its own `ENDIF`**, as
  with `pic-as`. A chain with one `ELSIF` ends with two.
* The expression of `IF` or `REPT` uses numbers, registers, and names given by `set` or by a constant `equ` above it. It
  cannot use labels or `$`.
* `name MACRO params` to `ENDM`; the macro is then used as `name arguments`. `<...>` makes one argument of text with
  commas. A macro may use macros.
* `LOCAL a, b` in a macro or repeat makes those names unique in each expansion.
* `&` joins a parameter to the text beside it: `value&_low`.
* `REPT n` ... `ENDM` repeats the lines `n` times.
* `IRP p, a, b, c` ... `ENDM` repeats them once for each argument, `IRPC p, abc` once for each character.

Expansion stops with an error at 64 levels of nesting or about a million lines.

## E.14 The preprocessor and the other directives

A module is run through the preprocessor first, so `#include`, `#define`, `#if`, `#ifdef`, `#error`, `#warning` and the
rest work in it. `-I` and `-D` apply, and these are defined: `_18F27Q10` and `__18F27Q10` (for that part), `_PIC18` or
`_PIC14E`, `__ASSEMBLER__` and `__PICAS`. Register and one-bit names are macros for themselves, so `#ifdef LATB0` tells
whether the part has the bit. Inline assembly is part of the C file's output and is not preprocessed again.

| Directive | Effect |
|---|---|
| `global`, `extrn`, `public` | share names between files (section E.5) |
| `config` | configuration words and ID locations, below |
| `error text` | stops with that message |
| `warn text`, `messg text` | prints it as a warning |
| `radix hex`, `dec`, `oct` | the base of the numbers below that have none of their own. A final `B` still means binary, as with `pic-as` |
| `include "file"` | the lines of the file, which the preprocessor does not see, as with `pic-as`. It is looked for beside the including file and in the `-I` folders (`pic-as` looks only in the folder it runs in) |
| `end` | accepted |
| `processor`, `list`, `nolist`, `title`, `subtitle`, `page`, `pagelen`, `pagewidth`, `expand`, `noexpand`, `cond`, `nocond`, `opt`, `asmopt`, `errorlevel`, `signat`, `callstack`, `line`, `file` | accepted and ignored |

`config` takes a setting, a whole register, or an ID location:

```
    config WDTE = OFF
    config CONFIG3L = 0x9F
    config IDLOC0 = 0x1234
```

The names of settings and values are those of `#pragma config` (section 5.2.4), in the case of the device description; a
value may also be a number. Registers not named keep their unprogrammed values. A later line may repeat what an earlier one
set but not change it. **Give the configuration in one file**: either the C program's `#pragma config` or the `config`
lines of one module. `pic-as` cannot merge two, and the built-in assembler refuses them too.

## E.15 Linking

The compiled program chooses its own addresses. The absolute sections of modules are where they say, those named by
`-Wl,-p` are where it says (section E.4), and the linker places the others clear of them and of the program's code and
objects.

Each file's part of a section is placed by itself. Sections are taken in this order:

1. by the size of their class, the smaller first, so that a bank's own sections come before those that may go anywhere;
2. then by their own size, the larger first;
3. then the later file on the command line first;
4. then in the order declared.

A section goes in the first range of its class that has room, on its `reloc` boundary. In a bank, common or access RAM it
goes as low as it can. In program memory and in `ABS1` and `BIGRAM` it goes as high as it can, except that room left above
a section already placed is filled from its bottom. When a section does not fit, the build fails with `no room for the
section`. These are the rules `pic-as`'s linker was measured to follow.

## E.16 Differences from `pic-as`

* The listing is `cpic`'s own. With a C file it has the C program's code only, and the line table for the lines a macro or repeat expands to may not be the
  one `pic-as` writes. The DWARF information is version 2.
* The PIC16's `BIGRAM`, the `PSECT` flags `with` and those not in section E.11, the operators `rol` and `ror` (which
  `pic-as` 4.00 takes and does not carry out), and any directive or class not in this appendix are errors. `pic-as` 4.00 has
  no temporary labels either.
* An operand marked for the access bank that the access bank does not reach is warned of (section E.17).
* A relocatable section is kept clear of every `abs` section; `pic-as` may put one over them (section E.4).
* On the PIC16, a section of class `ABS1` is kept clear of the program's own objects; `pic-as` may put it over them.
* On a part with no RAM of its own in bank 0, a `BANK0` section is an error; `pic-as` puts it at address 0 of program
  memory.
* A value too wide for a configuration setting is an error; `pic-as` cuts it down.
* In a module, a setting's value that is also a bit's name (`config WDTE = SWDTEN`) is taken; `pic-as` rejects it.
* Names that only the device pack's include files define may be unknown (section E.7).

## E.17 Messages

A message names the file and line: a module by its name, inline assembly by the line of `NAME.S`, which is then written so
that it can be looked at.

```text
cpic: error: sum.S: line 3: unknown symbol 'nowhere'
cpic: the built-in assembler failed
```

| Message | Cause |
|---|---|
| `the built-in assembler does not know '...'` | not an instruction or directive of this appendix |
| `unknown symbol 'x'` | not defined here, or defined elsewhere without `GLOBAL` |
| `'x' is defined twice`, `'x' is defined in two files` | two labels or `equ` of one name |
| `'...' is v, outside lo to hi` | an operand out of its field's range |
| `'bra' cannot reach 'x'` | a branch target too far for the instruction |
| `two values at address 0x...` | two sections, or an `org`, put bytes in one place |
| `the section 'x' has no class to place it by` | a relocatable `PSECT` without `class=` |
| `the built-in assembler does not have the class 'x'` | a class not of section E.11 for this part |
| `the section 'x' is in program memory: it needs 'delta=2'` | PIC16 |
| `no room for the section 'x'` | the class is full |
| `no 'ENDIF' for an 'IF'`, `no 'ENDM' for this` | a block left open |
| `macros nest too deeply`, `too many lines after macros and repeats are expanded` | a runaway macro or repeat |
| `'x' puts bytes in data memory` | `db`, `dw` or an instruction in a data section |
| `the device has no configuration register or setting 'x'` | a `config` name the part has not |
| `CONFIG lines in two files` | see section E.14 |
| `warning: ... 'x' is at 0x..., which is not in the access bank` | PIC18: `c`, `a` or 0 was written for an address the access bank does not have, so the instruction uses another one. Use the banked form after `banksel`. The access bank is the first RAM of bank 0 and the registers at the top of bank 15 (DS40002043F section 11.3.2 gives 00h to 5Fh and F60h to FFFh on the PIC18F27Q10). A number below 100h, or one the program cuts to a field with `BANKMASK`, `low` or `&`, is taken as written |
| `-Wl,-pX: no file has a section of that name` | a misspelt name |
| `-Wl,-p gives the section 'x' an address twice` | name each section once |
| `the section 'x' does not fit in the part's memory at that address` | the part has no such program memory, RAM or EEPROM there |
| `the section 'x' would overlap what is already there` | two sections placed at one address |
| `the section 'x' has an address off its 'reloc' boundary` | the address given to `-p` |
| `the section 'x' is absolute: -Wl,-p cannot move it` | use `org` or `-p`, not both |

## E.18 How it is checked

The test suite (`tests/hexasm.rs`) compares the built-in assembler's output with `pic-as`'s: every compiled test program,
a program for every part, random expressions, modules using each directive, every one-bit name and configuration setting on
a set of parts, random collections of sections, programs all in assembly, the directives, and the examples of sections E.3 and E.4. The comparisons run where MPLAB XC8 is
installed.
