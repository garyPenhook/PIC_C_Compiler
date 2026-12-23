# 8. Reading the Build Output

Part of the [cpic C Compiler User's Guide](../MANUAL.md).

XC8's utilities, which chapter 8 of its guide describes, are not part of `cpic`; in their place this chapter describes
what the compiler itself tells you about the program it built.

A build tells you how big the program is in three places: the **summary** printed at the end of every build, the **report** that
`--report` adds, and the files written beside the hex file. This chapter explains each line, using the program of
[tutorial lesson 5](tutorial.md#a5-lesson-5-structures-tables-function-pointers-and-recursion) (Appendix A.5), built with

```
cpic examples/tutorial/lesson5_data.c --device 18F27Q10 --stack-size 64 --report -o data.hex
```

## 8.1 The summary

The last lines of every successful build:

```
cpic: examples/tutorial/lesson5_data.c -> data.hex (324 words)
PIC18F27Q10:
  Flash █░░░░░░░░░░░░░░░░░░░░░░░     648 / 131072 bytes  (0.5%)
  RAM   █░░░░░░░░░░░░░░░░░░░░░░░     121 / 3359 bytes  (3.6%)
```

| Line | Meaning |
|---|---|
| `... -> data.hex (324 words)` | the source, the hex file written, and the program size in **words**. A PIC18 instruction word is 2 bytes, and most instructions are one word (a few, such as `movff`, `call` and `goto`, are two) |
| `Flash` | program memory used and available. 324 words are 648 bytes. "Flash" is the program memory of the device; it also holds `const` tables and string literals |
| `RAM` | data memory used and the usable general-purpose RAM of the device. Objects that the compiler has overlaid are counted once. The special function registers are not part of it |
| the bar | 24 cells, filled in proportion; the colour is turned off when the output is not a terminal or `NO_COLOR` is set |

With `-S` the build stops after the assembly, and the last line is `cpic: wrote NAME.S (N words)`; there is no summary.

**On the PIC16 and the dsPIC33** the `Flash` line counts in words, since program memory is addressed in words there: an
instruction is one 14-bit word on the PIC16, and one 24-bit word (two for a few, such as `call` and `goto`) on the dsPIC33.
For the PIC16F18345 program of section 5.9.8:

```
cpic: c16.c -> c16.hex (12 words)
PIC16F18345:
  Flash █░░░░░░░░░░░░░░░░░░░░░░░      12 / 8192 words  (0.1%)
  RAM   █░░░░░░░░░░░░░░░░░░░░░░░       1 / 1024 bytes  (0.1%)
```

The first line of `--report` (section 8.2.1) gives a size in bytes beside the words on every family; it is twice the words,
which is the PIC18's count, and on the PIC16 and dsPIC33 the figure in words is the one to read. The dsPIC33 report gives the
words of each routine and every object in RAM, but no cycle counts.

A program with recursion shows almost all the RAM used when `--stack-size` is not given, because the software stack is given
all the RAM that is left (section 5.7.3). With `--stack-size 64` the stack is 64 bytes, as in this report.

## 8.2 The report (`--report`)

`--report` prints two lists before the summary: the program memory by routine, and the data memory by object.

### 8.2.1 Program memory

```
Program: 324 words (648 bytes); cycles are static: each instruction once, a call or a jump adds the code it goes to, a counter loop with a constant count counts every pass, any other loop one pass; not a run time
     123 words  (start-up and program body)  [129..130 cycles, 696..721 with calls, 3 loops counted once, recursive]
                 loop _L1: 4..5 cycles a pass, count unknown
      24 words  C_add  [26..27 cycles, 1 loop counted once]
                 loop _L2: 5..6 cycles a pass, count unknown
     116 words  C_gcd  [118..120 cycles, 443..461 with calls, recursive]
      34 words  __icall0  [36..38 cycles]
      23 words  __div2  [325..341 cycles]
                 loop _L10: 16 passes, 319..335 cycles in all
       4 words  (string literals and constant tables)
```

**The first line** gives the total in words and bytes and says how the cycle figures are made (below).

**One line for each routine**, in the form

```
  <words>  words  <name>  [<cycles>, <cycles with calls>, <notes>]
```

* **words** the size of the routine in words. The list may include more words than the sum of the routines you wrote, because of
  the routines the compiler adds, and the entry "(shared code blocks)" when the compiler has found code that several routines have
  in common and made it one subroutine.
* **name** a function of your program is `C_` followed by its name (`C_gcd`). `(start-up and program body)` is the start-up
  code and `main`, which are one block (`main` is placed in line, after the start-up code). Names with two underscores are
  routines the compiler made:

  | Name | What it is |
  |---|---|
  | `__icall0`, `__icall1`, ... | the dispatcher for calls through function pointers of one signature (section 5.3.8.4) |
  | `__mul2`, `__div2`, ... | multiplication and division helpers (`__div2` also gives the remainder of `%`); the digit is the operand width in bytes. They are added when you use `*`, `/` or `%` on values that are not constants or powers of two |
  | `__PLn` | a shared piece of code, called from several places to save space (pointer-address arithmetic, sign extension, ...) |
  | `__ROWn`, `__ROWn_h` | a shared row of instructions for the bytes of a wide value (a copy, a sum, a comparison), called with the addresses in `FSR0` and `FSR1` |
  | `C___pf_u16`, `C___pf_lit`, ... | the routines that `printf`, `sprintf` and `snprintf` formats expand into (they are ordinary C functions of `<stdio.h>`, so they have the `C_` prefix; section 9.6.3) |
  | `(string literals and constant tables)` | not code: the program memory taken by `const` tables and strings read through `const char *` |

* **cycles** are *instruction cycles*, the unit the processor executes at (four oscillator clocks each, so 16 million a second
  at 64 MHz; section 5.2.9). The figure is `a..b`: `a` is the cost of the straight-line path where no conditional branch is
  taken, `b` the cost of the path where every conditional branch is taken (a taken branch costs one cycle more than one that
  falls through, and a skip that skips costs more). When the two are equal only one number is printed. The cycle counts of each
  instruction are the ones in the device's data sheet instruction-set tables.
* **with calls** the same, with the cost of every routine called added, and of the code in another routine that this one jumps to
  (routines that end in the same instructions share that ending). Printed only when the routine calls others or jumps into one.
* **loops counted once** the number of loops the figure counts a single pass of, because the number of passes is not known to
  the compiler. The figure is therefore **not a run time** and not a worst case; it is a measure of the code between loops.
  A loop with a constant count (the counting loops that `__delay_ms` makes, a `for (i = 0; i < 10; i++)`) is counted for every
  pass.
* **recursive** the routine can call itself, so the figure covers one level.
* **N not counted** (when present) the number of instructions whose cost the compiler does not know; they are left out.

**One line for each loop**, indented below its routine:

```
                 loop _L10: 16 passes, 319..335 cycles in all
                 loop _L1: 4..5 cycles a pass, count unknown
```

The label is the one in the assembly (`-S`), so you can find the loop. "16 passes, 319..335 cycles in all" is a loop with a known
count; "4..5 cycles a pass, count unknown" is a loop whose passes the compiler could not count, as in the start-up code's
clear-RAM loop here.

**How to use it.** To make a program smaller, look at the largest routines and at the helpers: a `__div2` that is 23 words
may be replaceable by a shift. To make a loop faster, look at its cycles a pass. To check a timing, use a constant counting loop
and the report's cycle total, or the simulator, which counts cycles exactly (`stop: Halt cycles: N`).

### 8.2.2 Data memory

```
Data RAM:
  0x000    2  __A
  0x002    2  __B
  0x004    2  __C
  0x006    1  __D
  0x007    2  C_add__RET ((result address))
  0x007    2  C_gcd__b (b)
  0x007    2  __icall0__a0 (arg)
  0x009    4  C_main__q (q)
  0x00D    4  C_add__a (a)
  0x00D    2  C_gcd__a (a)
  ...
  0x01D    2  C_ops (ops)
  ...
  0x02D   12  C_res (res)
  0x060   64  __SWSTK
  total 121 bytes (overlaid objects share addresses)
```

Each line is: **address** (hexadecimal, in data memory), **size in bytes**, and the object's **assembly name** with the C name
in brackets.

* `__A`, `__B`, `__C`, `__D` are the compiler's scratch registers, at the bottom of the access bank. Arithmetic, comparisons and
  the helper routines use them; they are not preserved across calls.
* `C_name` is a global or `static` object of the program (`C_ops`, `C_res`). `C_func__name` is a parameter or local of a function
  (`C_gcd__a` is `a` of `gcd`). `C_func__RESULT` is where a function leaves its return value; `C_func__RET` (above, as `(result
  address)`) is the hidden pointer a structure result is written through. `C_func__Tn` and `__TMP` are temporaries made while
  compiling an expression.
* **Several objects at one address** is overlaying: they belong to functions that are never active at the same time (here `C_add__RET`,
  `C_gcd__b` and `__icall0__a0` all share `0x007`), so one set of bytes serves them all. This is what the whole-program build
  makes possible, and what the `total` line counts once. It is also why a variable of a function does not keep its value
  between calls unless it is `static`.
* `C_STRRAM`, listed as `((string literal copy))`, is the RAM copy of a string literal that the program uses as a `char *`
  (section 5.3.8.5), one for each such literal. If you did not mean to spend the RAM, declare the pointer `const char *`.
* `__SWSTK` is the software stack (section 5.7.3); its size is the `--stack-size` you gave, or all the RAM left.
* `total N bytes` is the RAM used, which is the figure the summary shows.

The list is sorted by address. Addresses are chosen by the compiler to put the most used objects in the access bank (the part of
RAM that instructions reach without selecting a bank), and may change from build to build when the program changes.

## 8.3 The files

For `-o NAME.hex` the compiler writes the files of section 4.4.2. Three of them tell you about the program:

| File | Content | Described in |
|---|---|---|
| `NAME.lst` | the listing: each C line above its instructions, with their addresses | section 4.6.19 |
| `NAME.S` | the assembly the compiler wrote: the address of each object, the code, and the address of each routine | chapter 6 |
| `NAME.hex` | the program, the configuration words and the ID locations, in Intel HEX | section 7.3 |
| `NAME.map` | the map written by `pic-as`'s linker, with the program's symbols and their addresses | section 7.4 |

A simulator given the ELF file finds the program's variables by their C names. To have them also by their assembly names
(`C_count`), keep `NAME.S` beside the hex file with `--save-temps`.

`--ir` prints the intermediate representation to the standard output before the back end runs. It is a debugging aid for the
compiler's own developers and for bug reports: it shows each function's statements in the form the shared back end takes.
