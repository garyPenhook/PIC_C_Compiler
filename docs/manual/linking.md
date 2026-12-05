# 7. Assembling and Linking

Part of the [cpic C Compiler User's Guide](../MANUAL.md).

XC8 has its own linker, which chapter 7 of its guide describes: it places relocatable sections (*psects*) in memory classes
and joins object files and libraries. In `cpic` the compiler has placed everything before the assembler runs, so the linker of
`pic-as` has little to do. This chapter describes how `pic-as` is run, what it is given, and the files it writes.

## 7.1 How `pic-as` is run

After writing the assembly file, the compiler runs `pic-as` (found as section 4.7.1 says) with:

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
instruction is at the address the compiler computed (the `;SYM` comments of section 6.2 list them). The configuration words are
in the section `pic-as` makes for `CONFIG` lines. RAM has no section: every object is an `equ` at the address the compiler
chose. So there is nothing for the linker to place, and no linker options for it: the memory classes and ranges in the linker
command line of the map file are those `pic-as` sets up for the part, and are not used.

## 7.3 The hex file

The hex file is in Intel HEX format, with extended linear address records for the addresses above 64 KB. It holds:

| Addresses | Content |
|---|---|
| 000000h up | the code and constant tables, as one block |
| 200000h up | the ID locations given with `#pragma config IDLOCn` (section 5.2.4.3) |
| 300000h up | the configuration registers, when the program has `#pragma config` (section 5.2.4.4) |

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
| `NAME.elf` | the program in ELF, with the assembler's DWARF line information for `NAME.S` and the program's global symbols |
| `NAME.sym` | the linker's symbol file |
| `NAME.cmf` | the Cromwell map file, XC8's input for converting debugging formats |
| `NAME.hxl` | the log of Hexmate, which writes the hex file |

The ELF file can be loaded into the MPLAB X debugger or simulator as a prebuilt image. The debugger then shows the program's
functions and objects by their assembly names (`C_main`, `C_counter`) and steps through the assembly file. It does not show C
source lines: `cpic` does not write source-level debugging information.

`pic-objdump` of XC8 lists the ELF file's sections, symbols and code:

```
pic-objdump -t main.elf          # the symbols
pic-objdump -D main.elf          # the code, disassembled, with the bytes of each instruction
```

## 7.6 Libraries and object files

There are none. The functions of the built-in headers are C source compiled with the program (chapter 9), and a program is
always all its source files (section 5.15). `pic-as` assembles one file.
