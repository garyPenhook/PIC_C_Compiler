# Changelog

## Unreleased
* The last C99 items the conformance table listed as open are built:
  * `<float.h>`, for IEEE single precision (`double` and `long double` are the same, with no subnormals).
  * Variadic functions and `<stdarg.h>` (ADR 0006, amended): a call stores its variable arguments, promoted, in an area of the
    called function; `va_arg` checks that the type is a promoted one. Calls through a function pointer are refused.
  * Flexible array members.
  * Bit-fields as wide as their type, and signed bit-fields (ADR 0012). A field of up to 8 bits keeps XC8's layout and plain
    `int` fields stay unsigned; `signed int`, `signed char`, `short`, `long` and the other signed types now give signed fields.
  * `static` and qualifiers inside the brackets of an array parameter.
  * `__DATE__` and `__TIME__`, in UTC, or from `SOURCE_DATE_EPOCH` (a value that cannot be used is an error).
  * A comma operator in a constant expression is reported (`E-CONST`); in a function, an array size with one makes a variable
    length array, as the standard says.
* Fixed: `sizeof` of an enumeration constant was refused as not a variable.
* Fixed: a warning in the size of a variable length array was given twice.
* The manual said an enumeration has type `int`; it has the smallest character or `int` type that holds its constants, as in XC8.
* The conformance table was checked again, a program for each area (`tests/c/conf_*.c`), and corrected.
* Added what the check found missing: trigraphs (with `W-TRIGRAPH` where one changes a literal or joins two lines),
  `&` on a string literal and so on `__func__`, `__func__`, `_Static_assert` among the members of a structure, braces around
  the string that initialises a character array, `offsetof` with a subscript or as a constant in more places, `WINT_MIN`,
  `WINT_MAX` and `max_align_t`; a UTF-8 byte order mark is passed over.
* Fixed: `#` on a digraph gave the usual spelling instead of the one written; `1lL` was taken as a constant; `&` on a
  `register` object, `auto` or `register` at file scope, and a `goto` or `switch` into the scope of a variable length array were not reported; `_Atomic` and
  `_Imaginary` were syntax errors instead of being named as unsupported.
* Fixed: a variable length array in a function that an interrupt routine reaches through a function pointer or `printf` was
  not refused, though the array pool is shared with the main line.
* Fixed: `const T (*p)[n]` lost its `const`, so it could not point at a `const` array.
* Fixed: a program that included `<stdio.h>` and wrote nothing had to define `putch`.
* The manual builds as one PDF with cover, contents and bookmarks: `python3 tools/manual/build.py` (needs pandoc and
  WeasyPrint) writes `docs/cpic-users-guide.pdf`.
* A diagnostic on a very long source line shows the part around the place instead of the whole line.
* `#line` is carried out: `__LINE__` and `__FILE__` follow it (it was silently ignored).
* XC8's `__persistent`, `__eeprom`, `__near`, `__far`, `__section`, and `__DATE__`/`__TIME__`, are refused as not
  supported rather than as syntax errors or undeclared names; a delay without a usable `_XTAL_FREQ` is `E-DELAY`.
* Fixed: the message for a missing device pack named an option, `--packs`, that `cpic` does not have.
* The manual describes the settings file and `CPIC_PACKS`.
* Fixed: on the PIC18-Q41 a program with an interrupt routine did not turn the vector table off unless it said
  `#pragma config MVECEN = OFF`, so the routines at the fixed vectors were not what the part used. The compiler now writes
  it, and refuses `MVECEN = ON` in such a program.
* Fixed: `ei()` and `di()` did not compile on the PIC18-Q41, which has `INTCON0` in place of `INTCON`.
* Fixed: on the other parts `di()` could leave interrupts on, when one arrived as the bit was cleared; it now clears the
  bit until it stays clear (`di()` is a statement, no longer an expression).
* Fixed: `#pragma config XINST = ON` was accepted, although the generated code cannot run with it.
* Fixed: one mistake gave several errors: a refused declaration (`_Alignas(4) int x;`) also reported the name as not
  declared, a refused structure member left the structure "incomplete", and a `case` with a value that is not constant was
  also said to be outside a `switch`.
* Fixed: indexing an undeclared name (`x[0]`) reported it twice.
* Fixed: a structure or union defined again inside its own body (`struct s { struct s { int x; } in; };`) was accepted; it
  is `E-DECL`.
* `<cpic.h>`: the compiler's own header. It declares the registers of the part from the device description, so no header of
  the device pack is read. `<xc.h>` is now `<cpic.h>` with XC8's identifying macros.
* The device descriptions keep every view of a register's bits (`INTCONbits.GIEH`), and `tools/devgen`, which generates
  them from the device packs, is in this repository.
* No longer declared by `<xc.h>`: the `const` objects of program memory (`_CONFIG1Lbits`, `_DIA_MUI` and the like), which
  could not be read; the `_bit` operands of inline assembly, which never expanded; and `_DEPRECATED`. A program whose
  files include some `<xc.h>` and some the pack's header by name can now be refused (`E-REDECL`).
* Several source files on one command line, linked as C says (ADR 0011).
* Fixed: an array declared `extern` with no size and then defined without an initialiser (`extern int a[]; int a[4];`) was
  given no RAM, so that it overlapped other variables.
* Fixed: `extern int a[10]; int a[] = { 1 };` shrank the array to the initialiser; it keeps the declared size.
* Fixed: an `extern` object that was used and never defined became a variable of zeros; it is now `E-UNDEF`.
* A `const` table declared `extern` before its definition is now in program memory like any other (it was copied to RAM).
* Declarations that disagree about `const`, `volatile` or an array's size, and `static` after a declaration without it, are
  now `E-REDECL`.
* Fixed: a declaration refused with an error no longer also reports the name as used but never defined (`E-UNDEF`).
* Fixed: a file-scope array declared without a size and without `extern` (`int a[];`) was refused with `E-TYPE`; it is a
  tentative definition, completed by a later declaration or given one element.
* Fixed: a file-scope structure or union object declared before its type is defined (`struct s x; struct s { int v; };`)
  was refused with `E-TYPE`; the type has to be defined by the end of the file.
* Fixed: an object defined in two source files was accepted when the second one declared it `extern` first
  (`extern int x; int x;`), in one order of the files; it is `E-REDECL` in either.

## 0.1.0
* First version of `cpic` as a self-contained compiler: C99/C11 front end, its own back end and device loader, device
  descriptions built into the program.
* Fixed: optimised code could give wrong results where two routines' variables share RAM under different names (a `float`
  result carried into the next operation, for example). Some programs are a few words larger for it.
* Fixed: `strtol` and `strtoul` saturate on overflow, leave `end` at the start of a string without digits, and take a
  `const char **` end for strings in program memory.
* Fixed: `%f` rounds from the exact value; 64-bit programs written `long int long` or with large unsuffixed constants link;
  `long long` works as a `switch` subject, array index and pointer offset; structures from `?:`, `=` and `,` are usable;
  unsized arrays of structures may leave braces out; `(void)x` no longer warns.
* Fixed: a designator after elements with braces left out (`struct p t[4] = { 1, 2, [3] = 5 };`) hung the compiler.
* Fixed: a structure argument could receive a value written by a later argument; an initialiser such as `*p` was not taken
  as a structure when braces were left out; a negative index in an unsized array's initialiser is now `E-INIT`.
