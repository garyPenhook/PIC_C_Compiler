# 7. Assembling and Linking

Part of the [cpic C Compiler User's Guide](../MANUAL.md).

XC8 has its own linker, which chapter 7 of its guide describes: it places relocatable sections (*psects*) in memory classes
and joins object files and libraries. In `cpic` the compiler has placed everything before the assembler runs, so the linker has
little to do. `cpic` does this work itself (section 4.6.14 and Appendix E), or gives it to a `pic-as` that you
name. This chapter describes how such a `pic-as` is run, what it is given, and the files it writes. Sections 7.1
to 7.6 describe the PIC18; section 7.7 gives what differs on the PIC16, and section 7.8 describes the dsPIC33, which is
assembled and linked by MPLAB XC-DSC instead.

## 7.1 How `pic-as` is run

After writing the assembly file, the compiler assembles and links it itself (section 4.6.14). With a `pic-as` named
(section 4.7.1), it runs that instead, with:

```
pic-as -mcpu=18F27Q10 -mdfp=PACK/xc8 -Wno-1388 -Wl,-Map=NAME.map -o NAME.hex NAME.S
```

| Option | Why |
|---|---|
| `-mcpu=` | the part, from `--device` |
| `-mdfp=` | the device pack (section 4.7.2), from which `pic-as` takes the part's registers, memory and configuration words |
| `-Wno-1388` | the compiler writes each configuration register whole, including bits the device pack does not list as implemented, as their default 1; `pic-as` would report each as truncated although it writes it as given |
| `-Wl,-Map=` | write the map beside the hex file |
| `-o` | the hex file; `pic-as` names its other outputs after it (section 7.5) |

With assembly modules (section 5.12.4), the modules follow `NAME.S`, the `-I` and `-D` options given to `cpic` are passed on,
and a `-mreserve=ram@START:END` for each run of RAM the compiler uses keeps the linker from placing a module's data there.

`pic-as` runs in a temporary folder, and its outputs are moved beside the hex file only when it succeeds (section 4.4.2). What it
prints is passed on only when it is an error or a warning, with `pic-as:` in front (section 4.5.3).

## 7.2 Sections and placement

The assembly file has one section, `PSECT code,class=CODE,abs,delta=1`, which is absolute: it starts at address 0 and every
instruction is at the address the compiler computed (the listing shows them, section 4.6.19). The configuration words are
in the section `pic-as` makes for `CONFIG` lines. RAM has no section: every object is an `equ` at the address the compiler
chose. So there is nothing for the linker to place, and no linker options for it: the memory classes and ranges in the linker
command line of the map file are those `pic-as` sets up for the part, and are not used.

## 7.3 The hex file

The hex file is in Intel HEX format, with extended linear address records for the addresses above 64 KB. It holds:

| Addresses | Content |
|---|---|
| 000000h up | the code and constant tables, as one block |
| above the code | the bytes of initialised `const` objects placed with `__at`, at their addresses (section 5.4.4) |
| 200000h up | the ID locations given with `#pragma config IDLOCn` (section 5.2.4.3) |
| 300000h up | the configuration registers, when the program has `#pragma config` (section 5.2.4.4) |
| 310000h up | the initial data EEPROM bytes of `__EEPROM_DATA`, at the EEPROM's address on the part (PIC18F27Q10 shown) |

For the program of section 6.2, the hex file ends with the configuration words and the end-of-file record:

```
:020000040030CA
:0C000000FFFFFFFF9FFFFFFFFFFFFFFF60
:00000001FF
```

The first record sets the upper address to 0030h, so that the next record is at 300000h; it gives the 12 configuration bytes
of the PIC18F27Q10, `CONFIG1L` first, with `CONFIG3L` = 9Fh (`WDTE = OFF`).

## 7.4 The map file

`NAME.map` is written by `pic-as`'s linker. It has:

* the linker command line, with the memory ranges of the part;
* the sections and where they are: `code` at 0 with its length in bytes, `config` at 300000h;
* the classes, all empty except `CODE`, since the compiler places everything itself;
* the **symbol table**: every function, constant table and RAM object of the program, with its address, because the compiler
  declares them `GLOBAL` (section 6.2). RAM objects are listed with the class `(abs)`. For the program of section 6.2:

```
C_get           code         000016  C_get__RESULT   (abs)        000000
C_get__k        (abs)        000002  C_i             (abs)        000001
```

* a summary of the memory used, by space.

For the RAM, `--report` is clearer: it lists each object with its C name and size, sorted by address (chapter 8).

## 7.5 Debugging files

`pic-as` also writes, beside the hex file:

| File | Content |
|---|---|
| `NAME.elf` | the program in ELF, with DWARF line and variable information for the C source and the program's global symbols |
| `NAME.sym` | the linker's symbol file |
| `NAME.cmf` | the Cromwell map file, XC8's input for converting debugging formats |
| `NAME.hxl` | the log of Hexmate, which writes the hex file |

The built-in assembler (section 4.6.14) writes `NAME.elf`, `NAME.sym` and `NAME.map` too, and no `.cmf` or `.hxl`. Its ELF
file loads the same bytes at the same addresses as `pic-as`'s and gives each instruction the same source line. It
names every symbol `pic-as`'s does; on the PIC16 it also names the program's functions and objects. Its map lists the
address ranges the program takes and its symbols, and has none of the linker's sections and classes of section 7.4.

Every build writes debugging information into the ELF file; no option is needed, and the code is the same with or
without it. The ELF file holds:

* the C file and line of each instruction. Start-up code and the compiler's run-time routines have no source line.
* the globals, and the parameters and locals of each function, with their C types: integers, `_Bool`, `float`, arrays,
  structures, unions and bit-fields. A pointer is shown as the number it holds, under the name of its type. Plain `char`
  is shown as `unsigned char`, so a character array is shown as numbers. A typedef name such as `uint8_t` is shown as
  the type it stands for.

PicSim reads this and shows the C source, sets breakpoints on source lines, steps by line and shows the variables.

The optimiser changes what a debugger can show. A function called once is usually inlined: its variables are then listed
with the globals as `function.name` (those of an inlined `main` stay `main`'s own). Locals that are never in use at the
same time share an address, so one that is not in use may show another's value, and a variable the optimiser has no need
to keep is not listed or is not kept up to date. Build with `-O0` to see every variable where the source puts it.

`pic-objdump` of XC8 lists the ELF file's sections, symbols and code:

```
pic-objdump -t main.elf          # the symbols
pic-objdump -D main.elf          # the code, disassembled, with the bytes of each instruction
```

## 7.6 Libraries and object files

There are none. The functions of the built-in headers are C source compiled with the program (chapter 9), and a program is
always all its source files (section 5.15). `pic-as` assembles one file.

## 7.7 The PIC16

A PIC16 program is assembled and linked by `pic-as` as in section 7.1, with one more option:

| Option | Why |
|---|---|
| `-Wno-2092` | in a program of more than one 2K-word page, a `call` or `goto` keeps only the 11 low bits of its target, on purpose: the `movlp` before it has set the rest in `PCLATH`. `pic-as` would report each as a fixup overflow |

The code section is absolute as on the PIC18 (section 6.7). The hex file, which counts in bytes, holds each 14-bit word in
two bytes, low byte first, so a word address is doubled: the code at word 0 is at byte 0, and the configuration words, at
word 8007h on, are at byte 1000Eh on. For the PIC16F18345 program of section 5.9.8, the hex file ends:

```
:020000040001F9
:08000E008C3FF33FFF3FFF3F71
:00000001FF
```

The first record sets the upper address to 0001h; the second gives `CONFIG1` to `CONFIG4`, 3F8Ch, 3FF3h, 3FFFh and 3FFFh, as
the `CONFIG` lines of the assembly file say (section 6.7).

The map file has no symbols of the program, since the PIC16 file declares none `GLOBAL` (section 6.7), and the classes of
banked RAM it lists (`BANK0` ...) are empty, because the compiler places every object itself. The other files are those of
section 7.5.

## 7.8 The dsPIC33

A dsPIC33 program is assembled and linked by the `xc-dsc-gcc` driver of MPLAB XC-DSC (found as section 4.7.1 says), and its
ELF file converted to a hex file by `xc-dsc-bin2hex`:

```
xc-dsc-gcc -mcpu=33CK64MC105 -mdfp=PACK/xc16 -nostartfiles -nodefaultlibs
           -Wl,-T,PACK/xc16/support/dsPIC33C/gld/p33CK64MC105.gld,-Map=NAME.map,--no-check-sections
           -o NAME.elf NAME.S -lc99-pic30-elf -lgcc
xc-dsc-bin2hex -a -mdfp=PACK/xc16 NAME.elf
```

| Option | Why |
|---|---|
| `-mcpu=`, `-mdfp=` | the part, and the `xc16` folder of its device pack (section 4.7.2) |
| `-nostartfiles`, `-nodefaultlibs` | XC-DSC's own start-up code and libraries are not linked: the start-up code is the compiler's (section 6.8) |
| `-Wl,-T,...gld` | the linker script of the part, from the device pack: the memory of the part, the interrupt vector table, and the addresses of the configuration registers |
| `-Wl,-Map=` | the map file, beside the hex file |
| `-Wl,--no-check-sections` | the program's RAM is given by address (`.equ`) rather than in sections, which the linker would otherwise report as overlapping its own |
| `-lc99-pic30-elf -lgcc` | the soft-float routines of XC-DSC, for a program that uses `float`; only the routines it calls are linked |
| `xc-dsc-bin2hex -a` | writes `NAME.hex` from `NAME.elf`, every section included |

With assembly modules (section 5.12.4), the modules follow `NAME.S` and the `-I` and `-D` options given to `cpic` are passed
on. The linker places `.text` and each configuration section where the script says, and puts the address of each interrupt
routine, found by its symbol (`__T1Interrupt`), in the vector table; an entry with no routine of its own gets `__DefaultInterrupt`: the program's, when it has a routine of
that name (section 5.9.9), otherwise the one the linker supplies.

The files written are `NAME.elf`, `NAME.map` and `NAME.hex` (section 4.4.2). What the tools print is passed on with `xc-dsc:` in
front when it is an error or a warning (section 4.5.3).
