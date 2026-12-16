# 11. Implementation-Defined Behavior

Part of the [cpic C Compiler User's Guide](../MANUAL.md).

C leaves some behaviour to each implementation, which must document its choice. This chapter does that for every item of C99
annex J.3, in its order and with its numbering, as chapter 11 of the XC8 guide does for XC8. Where a choice is the same as XC8's,
the item says so; where it is not, chapter 12 lists it too. Each item was checked against the compiler, by the test named in
`docs/DIALECT.md` or by an example in this guide.

## 11.1 Translation (J.3.1)

**How a diagnostic is identified (3.10, 5.1.1.3).** Each diagnostic is one line `file:line:column: error[CODE]: text` (or
`warning[CODE]`), then the source line with the place marked, then any notes and help lines (section 4.5). The codes are listed in
chapter 10. A diagnostic of the driver, or one with no place in the source, is `cpic: error: text`.

**Whether each nonempty sequence of white-space characters other than new-line is retained or replaced by one space in
translation phase 3 (5.1.1.2).** It is kept, which the program cannot observe: in the one place white space can show, the `#`
operator, a sequence becomes one space as C requires.

## 11.2 Environment (J.3.2)

**The mapping between physical source file multibyte characters and the source character set (5.1.1.2).** Source files are read
as UTF-8. A byte order mark at the start of a file is passed over. Characters outside ASCII may appear in comments, character
constants and string literals (section 5.3.12), and not in identifiers.

**The name and type of the function called at program startup in a freestanding environment (5.1.2.1).** `main`, as `int
main(void)` or `void main(void)` (section 5.10.1).

**The effect of program termination in a freestanding environment (5.1.2.1).** When `main` returns, or `exit` or `abort` is
called, the program loops doing nothing; enabled interrupts still run (sections 5.10.4, 9.5.6).

**An alternative manner in which the main function may be defined (5.1.2.2.1).** `void main(void)`.

**The values given to the strings pointed to by the `argv` argument to `main` (5.1.2.2.1); what constitutes an interactive device
(5.1.2.3); the set of signals, their semantics, and their default handling (7.14); signal values other than `SIGFPE`, `SIGILL`,
`SIGSEGV` (7.14); signals for which the equivalent of `signal(sig, SIG_IGN)` is executed at program startup (7.14.1.1); the set of
environment names and the method for altering the environment list used by the `getenv` function (7.20.4.5); the manner of
execution of the string by the `system` function (7.20.4.6).** Not applicable: `main` has no parameters, there are no
interactive devices, no `getenv` and no `system`; `<signal.h>` has the six signals of the standard, none of them ignored at
start-up (section 9.10.2).

## 11.3 Identifiers (J.3.3)

**Which additional multibyte characters may appear in identifiers and their correspondence to universal character names
(6.4.2).** Only `$`, which may appear anywhere a letter may. A universal character name in an identifier is refused
(`E-SYNTAX`).

**The number of significant initial characters in an identifier (5.2.4.1, 6.4.2).** All of them, in both internal and external
identifiers. Upper and lower case are different.

## 11.4 Characters (J.3.4)

**The number of bits in a byte (3.6).** 8.

**The values of the members of the execution character set (5.2.1).** ASCII.

**The unique value of the member of the execution character set produced for each of the standard alphabetic escape sequences
(5.2.2).** `\a` 7, `\b` 8, `\t` 9, `\n` 10, `\v` 11, `\f` 12, `\r` 13.

**The value of a `char` object into which has been stored any character other than a member of the basic execution character
set (6.2.5).** The value stored, from 0 to 255 (`char` is unsigned).

**Which of `signed char` or `unsigned char` has the same range, representation, and behavior as "plain" `char` (6.2.5, 6.3.1.1).**
`unsigned char`, as in XC8. With `-fsigned-char`, `signed char` (section 4.6.5).

**The mapping of members of the source character set (in character constants and string literals) to members of the execution
character set (6.4.4.4, 5.1.1.2).** A character of the source is written as its UTF-8 bytes; the characters of ASCII are
themselves.

**The value of an integer character constant containing more than one character or containing a character or escape sequence
that does not map to a single-byte execution character (6.4.4.4).** The characters' bytes taken as a big-endian number, the
first character in the highest byte, kept to the low 16 bits (the width of `int`): `'ab'` is 0x6162. The compiler warns
(`W-MULTICHAR`). A character of more than one UTF-8 byte is such a constant.

**The value of a wide character constant containing more than one multibyte character, or containing a multibyte character or
escape sequence not represented in the extended execution character set (6.4.4.4).** The value of the last character: `L'ab'`
is `L'b'`. The compiler warns (`W-MULTICHAR`).

**The current locale used to convert a wide character constant consisting of a single multibyte character that maps to a member
of the extended execution character set into a corresponding wide character code (6.4.4.4).** There are no locales: the UTF-8
character is decoded to its code point, which is the value of an `L` or `U` constant; a `u` constant is its UTF-16 unit.

**The current locale used to convert a wide string literal into corresponding wide character codes (6.4.5).** The same: an `L` or
`U` literal holds code points, a `u` literal UTF-16 units, with a surrogate pair for a code point above FFFFh.

**The value of a string literal containing a multibyte character or escape sequence not represented in the execution character
set (6.4.5).** A multibyte character is its UTF-8 bytes; an escape sequence `\xhh` or `\ooo` is the byte it gives.

## 11.5 Integers (J.3.5)

**Any extended integer types that exist in the implementation (6.2.5).** `__int24` and `__uint24`, 24 bits (section 5.3.1). Their
rank is between `int` and `long`.

**Whether signed integer types are represented using sign and magnitude, two's complement, or ones' complement, and whether the
extraordinary value is a trap representation or an ordinary value (6.2.6.2).** Two's complement. The value with the sign bit
set and the others clear is an ordinary value (`INT_MIN`).

**The rank of any extended integer type relative to another extended integer type with the same precision (6.3.1.1).** There is
none with the same precision.

**The result of, or the signal raised by, converting an integer to a signed integer type when the value cannot be represented in
an object of that type (6.3.1.3).** The value is reduced modulo 2<sup>N</sup>, N being the width of the type: the low bits are
kept. `(signed char)300` is 44, `(int)40000L` is -25536. No signal is raised.

**The results of some bitwise operations on signed integers (6.5).** They operate on the two's complement bits. `>>` of a
negative value is an arithmetic shift, which copies the sign bit, as in XC8: `-16 >> 2` is -4.

## 11.6 Floating Point (J.3.6)

`float`, `double` and `long double` are all the IEEE 754 single-precision format (section 5.3.2), as in XC8.

**The accuracy of the floating-point operations and of the library functions in `<math.h>` and `<complex.h>` that return
floating-point results (5.2.4.2.2).** Addition, subtraction, multiplication and division are correctly rounded: the result is the
exact result rounded to the format. The errors of the functions of `<math.h>` are given in section 9.9. Complex
multiplication and division, and the functions of `<complex.h>`, are sequences of these operations and functions, so they
are not correctly rounded; their errors have not been measured, and may be large near a branch point or where the parts of
a result differ greatly in size.

**The accuracy of the conversions between floating-point internal representations and string representations performed by the
library functions in `<stdio.h>`, `<stdlib.h>` and `<wchar.h>` (5.2.4.2.2).** `printf`'s `%f` writes the value rounded to the
precision given; the digits beyond the about 7 significant digits a `float` holds are those of its exact binary value. A
decimal floating constant in the source is converted correctly rounded. `strtod` and `atof` give the nearest `float`, except
that a number within about one part in 10^15 of the middle of two values may round either way (section 9.5.2).

**The rounding behaviors characterized by non-standard values of `FLT_ROUNDS` (5.2.4.2.2).** `FLT_ROUNDS` is 1, to nearest.

**The evaluation methods characterized by non-standard negative values of `FLT_EVAL_METHOD` (5.2.4.2.2).** `FLT_EVAL_METHOD` is 0.

**The direction of rounding when an integer is converted to a floating-point number that cannot exactly represent the original
value (6.3.1.4).** To nearest, ties to even: `(float)16777217L` is 16777216.

**The direction of rounding when a floating-point number is converted to a narrower floating-point number (6.3.1.5).** There is
no narrower format.

**How the nearest representable value or the larger or smaller representable value immediately adjacent to the nearest
representable value is chosen for certain floating constants (6.4.4.2).** The nearest, ties to even.

**Whether and how floating expressions are contracted when not disallowed by the `FP_CONTRACT` pragma (6.5).** They are not
contracted: each operation is rounded. The pragma is ignored.

**The default state for the `FENV_ACCESS` pragma (7.6.1); additional floating-point exceptions, rounding modes, environments, and
classifications, and their macro names (7.6, 7.12); the default state for the `FP_CONTRACT` pragma (7.12.2); whether the
"inexact" floating-point exception can be raised when the rounded result actually does equal the mathematical result in an IEC
60559 conformant implementation (F.9); whether the "underflow" (and "inexact") floating-point exception can be raised when a
result is tiny but not inexact in an IEC 60559 conformant implementation (F.9).** There is no floating-point environment
to change (`<fenv.h>`, section 9.10.3): there are no exceptions and one rounding mode, and the pragmas are ignored. The implementation does not claim IEC
60559 (`__STDC_IEC_559__` is not defined), because a result too small to be a normal number is 0: there are no subnormal
numbers.

Two conversions the standard leaves undefined behave this way, and the program should not rely on them:

* A floating value too large for a `long` converts to `LONG_MAX` or `LONG_MIN`; to a narrower signed type, to the low bits of
  that `long` (`(int)40000.0f` is -25536).
* A negative floating value converted to an unsigned type gives 0.

## 11.7 Arrays and Pointers (J.3.7)

**The result of converting a pointer to an integer or vice versa (6.3.2.3).** A data pointer (16 bits) converts to and from an
integer as the address in RAM: `(unsigned int)&x` is the address of `x`, as the map and `--report` show it. A pointer to
`const` (24 bits; section 5.3.8) converts to the address in program memory for an object there, and to 800000h plus the
address for an object in RAM. A conversion to a narrower integer keeps the low bits; from an integer, the value is the
pointer's bits. A function pointer cannot be converted to or from an integer (`E-TYPE`; section 5.3.8.4).

**The size of the result of subtracting two pointers to elements of the same array (6.5.6).** `ptrdiff_t`, which is `int` (16
bits).

## 11.8 Hints (J.3.8)

**The extent to which suggestions made by using the `register` storage-class specifier are effective (6.7.1).** None: the
compiler places every object itself. The address of a `register` object still may not be taken (`E-LVALUE`; section 5.4.7).

**The extent to which suggestions made by using the `inline` function specifier are effective (6.7.4).** None: the compiler
decides what to inline (section 5.8.6).

## 11.9 Structures, Unions, Enumerations, and Bit-Fields (J.3.9)

**Whether a "plain" `int` bit-field is treated as a `signed int` bit-field or as an `unsigned int` bit-field (6.7.2, 6.7.2.1).**
Unsigned, as in XC8.

**Allowable bit-field types other than `_Bool`, `signed int`, and `unsigned int` (6.7.2.1).** Every integer type and
enumeration: `char`, `short`, `long`, `long long`, `__int24`, each signed or unsigned. A field may be as wide as its type (XC8
allows at most 8 bits).

**Whether a bit-field can straddle a storage-unit boundary (6.7.2.1).** The unit is a byte. A field of at most 8 bits never
straddles one: when it does not fit in what is left of a byte, it starts the next byte. A wider field starts a byte and takes
the bytes it needs.

**The order of allocation of bit-fields within a unit (6.7.2.1).** From the least significant bit upwards (section 5.3.7).

**The alignment of non-bit-field members of structures (6.7.2.1).** One byte on the PIC18 and PIC16: there is no padding between members or at the end. On the dsPIC33 a member of two bytes or more is on an even address, and the structure is padded to suit (section 2.1.8).

**The integer type compatible with each enumerated type (6.7.2.2).** The first of `unsigned char`, `signed char`, `unsigned
int`, `int` that holds all its constants, as in XC8 (section 5.3.10).

## 11.10 Qualifiers (J.3.10)

**What constitutes an access to an object that has volatile-qualified type (6.7.3).** Each read and each write of the object in
the abstract machine: an expression that reads it reads every byte of it once, and an assignment writes every byte once. An
object wider than a byte is read or written one byte at a time, from the lowest byte. The optimiser does not remove, merge or
move these accesses (section 5.13). A compound assignment or `++` reads and then writes. A one-bit field of an object addressed
directly is changed with one `bsf` or `bcf`, which reads and writes the byte in one instruction.

## 11.11 Preprocessing Directives (J.3.11)

**The locations within `#pragma` directives where header name preprocessing tokens are recognized (6.4, 6.4.7).** None.

**How sequences in both forms of header names are mapped to headers or external source file names (6.4.7).** The characters
between the delimiters are a file name, relative to each folder searched (section 4.7.3), as the operating system reads a path:
`/` separates folders.

**Whether the value of a character constant in a constant expression that controls conditional inclusion matches the value of
the same character constant in the execution character set (6.10.1).** It does.

**Whether the value of a single-character character constant in a constant expression that controls conditional inclusion may
have a negative value (6.10.1).** No: `char` is unsigned, so `'\xff'` is 255 (and -1 with `-fsigned-char`).

**The places that are searched for an included `< >` delimited header, and how the places are specified or the header is
identified (6.10.2).** The folders given with `-I`, in order, then the compiler's own headers (section 4.7.3).

**How the named source file is searched for in an included `" "` delimited header (6.10.2).** The folder of the file that has the
`#include`, then as for `< >`.

**The method by which preprocessing tokens (possibly resulting from macro expansion) in a `#include` directive are combined into a
header name (6.10.2).** The tokens are expanded, and must then be a string literal, or `<`, the tokens of a name, and `>`; the
spellings of the tokens between `<` and `>` are joined with no white space between them.

**The nesting limit for `#include` processing (6.10.2).** 100 levels: a source file may include a file that includes another,
and so on, 100 files deep (C99 asks at least 15). A deeper nesting, such as a header that includes itself without a guard, is
`E-PP`.

**Whether the `#` operator inserts a `\` character before the `\` character that begins a universal character name in a
character constant or string literal (6.10.3.2).** Yes.

**The behavior on each recognized non-`STDC` `#pragma` directive (6.10.6).** `#pragma config` sets configuration bits (section
5.2.4) and `#pragma once` includes a file once (section 5.14.4). Other pragmas are ignored.

**The definitions for `__DATE__` and `__TIME__` when respectively, the date and time of translation are not available
(6.10.8).** They are always available: the time the compilation started, in UTC, or the time `SOURCE_DATE_EPOCH` gives (section
5.14.3).

## 11.12 Library Functions (J.3.12)

`cpic` is a freestanding implementation; its library (chapter 9) has none of the hosted functions whose behaviour annex J.3.12
asks about, except these:

**The null pointer constant to which the macro `NULL` expands (7.17).** `((void *)0)`.

**The sign of the result of `strcmp`, `strncmp` and `memcmp` when they compare bytes (7.21.4).** The bytes are compared as
`unsigned char`, and the result is -1, 0 or 1 (section 9.4.2).

**Whether the functions in `<stdlib.h>` that convert numbers set `errno` on a range error (7.20.1).** They do not; the
result is the largest or smallest value of the type (section 9.5.2).

**The termination status returned to the host environment by `abort`, `exit` and `_Exit` (7.20.4).** There is no host: the
program stops (section 9.5.6).

## 11.13 Architecture (J.3.13)

**The values or expressions assigned to the macros specified in the headers `<float.h>`, `<limits.h>`, and `<stdint.h>`
(5.2.4.2, 7.18.2, 7.18.3).** Sections 9.8.3 to 9.8.5.

**The number, order, and encoding of bytes in any object (when not explicitly specified in this International Standard)
(6.2.6.1).** An object of more than one byte is stored least significant byte first (little endian), at increasing
addresses. Integers are two's complement; floating values are IEEE 754 single precision; a data pointer is two bytes of RAM
address, a pointer to `const` three bytes (section 11.7), and a function pointer one byte holding the function's number
(section 5.3.8.4). A `_Bool` is one byte, 0 or 1.

**The value of the result of the `sizeof` operator (6.5.3.4).** In bytes:

| Type | `sizeof` |
|---|---|
| `_Bool`, `char`, `signed char`, `unsigned char` | 1 |
| `short`, `int` and their unsigned types | 2 |
| `__int24`, `__uint24` | 3 |
| `long`, `unsigned long`, `float`, `double`, `long double` | 4 |
| `long long`, `unsigned long long` | 8 |
| a pointer to an object in RAM (`char *`, `void *`) | 2 |
| a pointer to `const` (`const char *`, `const void *`) | 3 |
| a pointer to a function | 1 |
| an enumeration | 1 or 2 (section 11.9) |
| a structure | the sum of its members (no padding; the dsPIC33 pads, section 2.1.8) |

```c
_Static_assert(sizeof(_Bool) == 1 && sizeof(int) == 2 && sizeof(__uint24) == 3, "");
_Static_assert(sizeof(long double) == 4 && sizeof(long long) == 8, "");
_Static_assert(sizeof(void *) == 2 && sizeof(const void *) == 3 && sizeof(void (*)(void)) == 1, "");
_Static_assert(sizeof(struct { char c; long l; }) == 5, "no padding");
_Static_assert((signed char)300 == 44 && -16 >> 2 == -4 && '\xff' == 255, "");
```
