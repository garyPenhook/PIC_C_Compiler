# 9. Library Functions

Part of the [cpic C Compiler User's Guide](../MANUAL.md).

This chapter describes every header that `cpic` provides and every function and macro in them. Chapter 9 of the XC8 guide
covers the same ground for XC8's library, which is larger (chapter 12 lists what XC8 has and `cpic` does not).

## 9.1 Using the Library

The headers are built into the compiler: `#include <string.h>` finds them without an `-I` option (the search order is in
section 4.7.3). The functions are written in C, as `static` functions in the headers, and are compiled with the program, so:

* a function the program does not call takes no space, and one it calls is compiled for the part, optimised with the program,
  and may be inlined;
* there are no library files, and nothing to link;
* the source of each function is in the header, in the `include` folder beside the compiler, and is the final word on what it
  does;
* the functions are in the program once, however many files include the header (section 5.15).

Two rules of the compiler apply to the library functions as to any function:

* A function called both from an interrupt routine and from the main line is copied (section 5.9.4).
* Pointer parameters that are `const` (`const char *`, `const void *`) are generic pointers, which reach RAM and program
  memory (section 5.3.8): `strlen("text")`, `memcpy(buf, table, n)` with `table` in program memory, and `strcmp(name, "OK")` all
  work. Pointers that are written through (the destination of `strcpy`, `memset`) point into RAM.

## 9.2 Headers

| Header | Contents | Section |
|---|---|---|
| `<cpic.h>` | the part's registers, `ei`, `di`, `di_save`, `ei_restore`, `NOP`, `CLRWDT`, `SLEEP`, `RESET`, `__delay_ms`, `__delay_us`, `_delay`, and the data EEPROM (`__EEPROM_DATA`, `_EEPROMSIZE`) | 9.7.1 to 9.7.9, 9.7.11 to 9.7.13 |
| `<cpic_eeprom.h>` | `<cpic.h>` and, on the mid-range parts, `eeprom_read` and `eeprom_write` | 9.7.12 |
| `<xc.h>` | for source written for XC8: `<cpic_eeprom.h>` and the macros by which such code knows its compiler | 9.7.10 |
| `<ctype.h>` | character classes and case | 9.3 |
| `<string.h>` | strings and blocks of memory | 9.4 |
| `<stdlib.h>` | numbers to and from text, `abs`, `div`, `rand`, `qsort`, `bsearch`, the heap, `exit` | 9.5 |
| `<stdio.h>` | `printf`, `sprintf`, `putchar`, `puts`, through `putch` | 9.6 |
| `<math.h>` | mathematics on `float` | 9.9 |
| `<errno.h>` | the error number | 9.9 |
| `<inttypes.h>` | `printf` formats for the types of `<stdint.h>`, and functions on `intmax_t` | 9.8.7 |
| `<locale.h>` | the "C" locale | 9.8.8 |
| `<tgmath.h>` | type-generic mathematics | 9.8.9 |
| `<stdarg.h>` | variable arguments | 9.8.1 |
| `<stddef.h>` | `size_t`, `ptrdiff_t`, `wchar_t`, `NULL`, `offsetof`, `max_align_t` | 9.8.2 |
| `<stdint.h>` | integer types of given widths, and their limits | 9.8.3 |
| `<limits.h>` | the limits of the integer types | 9.8.4 |
| `<float.h>` | the characteristics of the floating types | 9.8.5 |
| `<stdbool.h>` | `bool`, `true`, `false` | 9.8.6 |
| `<iso646.h>` | `and`, `or`, `not` and the other alternative spellings | 9.8.6 |
| `<stdbit.h>` | C23: counting and testing bits (`stdc_count_ones` and the rest) | 9.8.11 |
| `<stdckdint.h>` | C23: `ckd_add`, `ckd_sub`, `ckd_mul`, arithmetic that reports overflow | 9.8.13 |
| `<stdalign.h>`, `<stdnoreturn.h>` | `alignas`, `alignof`, `noreturn` | 9.8.6 |
| `<uchar.h>` | `char16_t`, `char32_t` | 9.8.6 |
| `<assert.h>` | `assert`, `static_assert` | 9.8.10 |
| `<time.h>` | calendar time; the program supplies the clock | 9.10.1 |
| `<signal.h>` | `signal`, `raise` | 9.10.2 |
| `<fenv.h>` | the floating-point environment, of which there is one | 9.10.3 |
| `<wchar.h>` | wide strings and their conversions | 9.10.4 |
| `<wctype.h>` | classes and case of wide characters | 9.10.4 |
| `<setjmp.h>` | `setjmp`, `longjmp` | 9.10.5 |
| `<complex.h>` | complex numbers | 9.10.6 |

These are all the headers C99, C11 and C23 ask of a *freestanding* implementation, which is what `cpic` is (C99 4p6), and the
parts of `<ctype.h>`, `<string.h>`, `<stdlib.h>`, `<stdio.h>`, `<math.h>` and `<errno.h>` that make sense on a PIC18 with no
operating system, with `<assert.h>`, `<inttypes.h>`, `<locale.h>` and `<tgmath.h>`.

## 9.3 `<ctype.h>`

<!-- check: skip -->
```c
int isdigit(int c);    int isxdigit(int c);   int isalpha(int c);    int isalnum(int c);
int isupper(int c);    int islower(int c);    int isspace(int c);    int isblank(int c);
int iscntrl(int c);    int isprint(int c);    int isgraph(int c);    int ispunct(int c);
int toupper(int c);    int tolower(int c);
```

The classes are those of the "C" locale, for the ASCII characters (C99 7.4.1). Each function returns non-zero (1) when `c` is
in its class and 0 when it is not; a value outside 0 to 127 is in no class.

| Function | True for |
|---|---|
| `isdigit` | `'0'` to `'9'` |
| `isxdigit` | the digits, `'A'` to `'F'` and `'a'` to `'f'` |
| `isupper`, `islower` | `'A'` to `'Z'`; `'a'` to `'z'` |
| `isalpha`, `isalnum` | the letters; the letters and digits |
| `isspace` | space, and `'\t' '\n' '\v' '\f' '\r'` (9 to 13) |
| `isblank` | space and `'\t'` |
| `iscntrl` | 0 to 31, and 127 |
| `isprint`, `isgraph` | 32 to 126; 33 to 126 |
| `ispunct` | the printing characters that are not space, letters or digits |

`toupper` returns the upper-case letter for a lower-case one and `c` for anything else; `tolower` the opposite.

## 9.4 `<string.h>`

All the functions take and return `size_t` counts, which are 16 bits (section 5.3.1).

### 9.4.1 Copying

<!-- check: skip -->
```c
void *memcpy(void *d, const void *s, size_t n);
void *memmove(void *d, const void *s, size_t n);
char *strcpy(char *d, const char *s);
char *strncpy(char *d, const char *s, size_t n);
char *strcat(char *d, const char *s);
char *strncat(char *d, const char *s, size_t n);
```

* `memcpy` copies `n` bytes from `s` to `d`. The blocks may not overlap.
* `memmove` copies `n` bytes from `s` to `d`; the blocks may overlap. Both blocks in RAM are compared by address; a source in
  program memory never overlaps.
* `strcpy` copies the string `s`, with its terminating 0, to `d`.
* `strncpy` copies at most `n` characters of `s` to `d` and, if `s` is shorter, fills the rest of the `n` with 0. If `s` has `n`
  or more characters, `d` is not terminated.
* `strcat` copies `s`, with its 0, to the end of the string in `d`.
* `strncat` copies at most `n` characters of `s` to the end of the string in `d`, and always adds a 0.

Each returns `d`.

C23 adds `memccpy`, under every `-std`:

<!-- check: skip -->
```c
void *memccpy(void *d, const void *s, int c, size_t n);
```

`memccpy` copies bytes from `s` to `d` up to and including the first byte equal to `(unsigned char)c`, but at most `n`. It
returns a pointer to the byte after the copied `c` in `d`, or a null pointer if `c` was not among the first `n` bytes.

### 9.4.2 Comparing

<!-- check: skip -->
```c
int memcmp(const void *a, const void *b, size_t n);
int strcmp(const char *a, const char *b);
int strncmp(const char *a, const char *b, size_t n);
```

Each compares as `unsigned char` values and returns -1, 0 or 1: -1 when the first difference has the smaller byte in `a`, 0 when
there is no difference (in `n` bytes, in the strings, or in the first `n` characters), 1 otherwise. C asks only for a negative
or positive value; a program should test the sign, not compare with -1.

### 9.4.3 Searching

<!-- check: skip -->
```c
const void *memchr(const void *s, int c, size_t n);
const char *strchr(const char *s, int c);
const char *strrchr(const char *s, int c);
const char *strstr(const char *h, const char *n);
size_t strlen(const char *s);
```

* `memchr` returns a pointer to the first byte of the `n` at `s` that equals `(unsigned char)c`, or a null pointer.
* `strchr` returns a pointer to the first `c` in the string `s`, or a null pointer. `c` may be 0, which finds the terminator.
* `strrchr` returns a pointer to the last `c` in `s`, or a null pointer.
* `strstr` returns a pointer to the first place where the string `n` occurs in `h`, `h` itself when `n` is empty, or a null
  pointer.
* `strlen` returns the number of characters before the terminating 0.

**The search functions return pointers to `const` (under C99 and C11).** C99 has them return `char *` and `void *`, which would let a program write
through a pointer into a string literal. Here the string may be in program memory (section 5.3.12), so they return `const char
*` and `const void *`, which reach both memories. Assign the result to a `const` pointer; to change the character found in an
array of your own, use its index. Under `-std=c23` `memchr`, `strchr`, `strpbrk`, `strrchr` and `strstr` are macros over
these functions that keep the `const` of the argument (C23 7.26.5): a plain `char *` argument gives a plain `char *` result,
so `char *p = strchr(buf, 'x');` needs no cast, and a `const` argument gives a pointer to `const`. `(strchr)` and `&strchr`
still name the function. The argument is evaluated once. `memchr` tells the scalar pointer types apart; for a pointer to a
structure or a `volatile` object the result keeps `const`.

<!-- check: results ok:1 done:1; expect ok=1 done=1 -->
```c
#include <string.h>
volatile unsigned char ok, done;
char line[] = "key=value";

int main(void)
{
    const char *eq = strchr(line, '=');
    if (eq)
        line[eq - line] = 0;            /* line is now "key" */
    ok = strcmp(line, "key") == 0 && strcmp(eq + 1, "value") == 0
         && strstr("a needle here", "needle") != 0 && strrchr("a/b/c", '/')[1] == 'c';
    done = 1;
    return 0;
}
```

### 9.4.4 Filling

<!-- check: skip -->
```c
void *memset(void *d, int c, size_t n);
```

Stores `(unsigned char)c` in each of the `n` bytes at `d`, and returns `d`.

C23 adds `memset_explicit`, under every `-std`:

<!-- check: skip -->
```c
void memset_explicit(void *d, int c, size_t n);
```

It stores like `memset`, through a volatile pointer, so the stores stay when the buffer is not read again: use it to clear a
key or a password. It returns nothing.

### 9.4.5 Spans, tokens and the locale functions

<!-- check: skip -->
```c
size_t strspn(const char *s, const char *set);
size_t strcspn(const char *s, const char *set);
const char *strpbrk(const char *s, const char *set);
char *strtok(char *s, const char *delim);
int strcoll(const char *a, const char *b);
size_t strxfrm(char *d, const char *s, size_t n);
const char *strerror(int e);
```

They are those of C99 7.21. `strspn` and `strcspn` give the length of the start of `s` made only of characters in, or not
in, `set`, and `strpbrk` points to the first character of `s` that is in `set`. `strtok` splits a string in RAM into
tokens, writing a zero after each; it keeps its place between calls, so two strings cannot be split at the same time, and
not in both an interrupt routine and the main line. There is only the "C" locale, so `strcoll` compares as `strcmp` does
and `strxfrm` copies. `strerror` names the values of `<errno.h>`.

## 9.5 `<stdlib.h>`

<!-- check: skip -->
```c
#define EXIT_SUCCESS 0
#define EXIT_FAILURE 1
#define RAND_MAX 32767
typedef struct { int quot; int rem; } div_t;
typedef struct { long quot; long rem; } ldiv_t;
typedef struct { long long quot; long long rem; } lldiv_t;
```

`<stdlib.h>` includes `<stddef.h>` and `<ctype.h>`.

C23 adds `size_t memalignment(const void *p)`: the largest power of two that divides the address `p`, which is 0 for a null
pointer and at most 0x8000. It is a function of the address the linker gave the object, so a program uses it as a test.

### 9.5.1 Arithmetic

<!-- check: skip -->
```c
int abs(int x);
long labs(long x);
div_t div(int n, int d);
ldiv_t ldiv(long n, long d);
```

* `abs` and `labs` return the magnitude of `x`. The magnitude of `INT_MIN` and `LONG_MIN` cannot be represented: the result is
  the same value.
* `div` and `ldiv` return the quotient, rounded towards zero, and the remainder, which has the sign of the dividend, so that
  `quot * d + rem == n` (C99 7.20.6.2). A divisor of 0 gives the results of section 5.5.3.

`llabs` and `lldiv` are the same for `long long`.

### 9.5.2 Converting text to numbers

<!-- check: skip -->
```c
long strtol(const char *s, char **end, int base);
unsigned long strtoul(const char *s, char **end, int base);
int atoi(const char *s);
long atol(const char *s);
```

`strtol` and `strtoul` read a number from the string `s`, as C99 7.20.1.4 describes:

1. white space (`isspace`) is skipped, then a `+` or `-`;
2. with `base` 0, a `0x` or `0X` prefix means base 16, a leading `0` base 8, and otherwise base 10; with `base` 16 a `0x`
   prefix is allowed;
3. the digits of `base` (2 to 36; letters `a` to `z`, in either case, are 10 to 35) are read for as long as there are some.

The result is the value read, negated if there was a `-`. When it does not fit, `strtol` returns `LONG_MAX` or `LONG_MIN` and
`strtoul` returns `ULONG_MAX`; `errno` is not set. When there are no digits, the result is 0.

When `end` is not null, `*end` is set to the character after the last digit, or to `s` when there were none. **A `char *`
cannot point into program memory**, so for a string there `*end` is set to a null pointer. Pass a `const char **` for `end`
instead and it is set in either memory: the macros `strtol` and `strtoul` choose the form from the type of `end`.

`atoi(s)` is `(int)strtol(s, NULL, 10)` and `atol(s)` is `strtol(s, NULL, 10)`.

<!-- check: results ok:1 done:1; expect ok=1 done=1 -->
```c
#include <stdlib.h>
volatile unsigned char ok, done;

int main(void)
{
    const char *rest;
    long a = strtol("  -1234xyz", NULL, 10);
    unsigned long b = strtoul("0x1F", NULL, 0);
    long c = strtol("777 left", &rest, 8);         /* rest points at " left", in program memory */
    long d = strtol("99999999999", NULL, 10);      /* too large: LONG_MAX */
    ok = a == -1234 && b == 31 && c == 511 && *rest == ' ' && d == 2147483647L && atoi("42") == 42;
    done = 1;
    return 0;
}
```

`strtoll`, `strtoull` and `atoll` are the same for `long long`.

<!-- check: skip -->
```c
float strtof(const char *s, char **end);
double strtod(const char *s, char **end);    /* double is float */
double atof(const char *s);
```

These read a decimal or hexadecimal floating-point number, `inf`, `infinity` or `nan` (C99 7.20.1.3). The value is the
nearest `float`; a decimal number within about one part in 10^15 of the middle of two values may round either way. A result
too large is an infinity and one too small for a normal number is zero, and either sets `errno` to `ERANGE`. As with
`strtol`, pass a `const char **` as `end` for a string in program memory. The arithmetic is done in 64 bits, so these take
some flash, and more cycles the larger the exponent is.

### 9.5.3 Converting numbers to text

<!-- check: skip -->
```c
char *itoa(char *buf, int v, int base);
char *utoa(char *buf, unsigned int v, int base);
char *ltoa(char *buf, long v, int base);
char *ultoa(char *buf, unsigned long v, int base);
```

These are not C99 functions; XC8 has them, with these parameters. Each writes the digits of `v` in `base` (2 to 36, lower-case
letters above 9) to `buf`, with a terminating 0, and returns `buf`. `itoa` and `ltoa` write a `-` for a negative value in base
10; in another base they write the bits of the value as unsigned (`itoa(buf, -1, 16)` is `"ffff"`). `buf` must have room for 33
characters in base 2, 12 for a `long` in base 10.

<!-- check: results ok:1 done:1; expect ok=1 done=1 -->
```c
#include <stdlib.h>
#include <string.h>
volatile unsigned char ok, done;
char buf[34];

int main(void)
{
    ok = strcmp(itoa(buf, -42, 10), "-42") == 0;
    ok = ok && strcmp(itoa(buf, -1, 16), "ffff") == 0;
    ok = ok && strcmp(ultoa(buf, 4000000000ul, 10), "4000000000") == 0;
    ok = ok && strcmp(utoa(buf, 5, 2), "101") == 0;
    done = 1;
    return 0;
}
```

### 9.5.4 Random numbers

<!-- check: skip -->
```c
int rand(void);
void srand(unsigned int seed);
```

`rand` returns the next of a sequence of numbers from 0 to `RAND_MAX` (32767). It is the generator C99 7.20.2.2 gives as an
example, with 32 bits of state: the first values after `srand(1)`, or with no `srand`, are 16838, 5758, 10113. `srand(seed)`
starts the sequence again from `seed`. XC8's `rand` gives a different sequence.

### 9.5.5 Sorting and searching

<!-- check: skip -->
```c
void qsort(void *base, size_t n, size_t size, int (*cmp)(const void *, const void *));
const void *bsearch(const void *key, const void *base, size_t n, size_t size,
                    int (*cmp)(const void *, const void *));
```

* `qsort` sorts the `n` elements of `size` bytes at `base` in RAM into the order `cmp` gives: `cmp(a, b)` returns a negative
  value when `*a` comes before `*b`, 0 when they are equal, a positive value when it comes after. It is an insertion sort: it
  uses no memory beyond its frame and is stable, and it takes time in proportion to `n` squared, which is small for the arrays
  a PIC18 holds.
* `bsearch` returns a pointer to an element of the sorted array at `base` that `cmp(key, element)` says is equal, or a null
  pointer. It returns `const void *`, as the search functions of `<string.h>` do (section 9.4.3); the array may be in program
  memory.

<!-- check: results ok:1 done:1; expect ok=1 done=1 -->
```c
#include <stdlib.h>
volatile unsigned char ok, done;
int v[6] = { 40, -3, 7, 7, 100, 0 };

static int by_value(const void *a, const void *b)
{
    int x = *(const int *)a, y = *(const int *)b;
    return (x > y) - (x < y);
}

int main(void)
{
    int key = 40;
    const int *at;
    qsort(v, 6, sizeof v[0], by_value);
    at = bsearch(&key, v, 6, sizeof v[0], by_value);
    ok = v[0] == -3 && v[1] == 0 && v[5] == 100 && at == &v[4];
    done = 1;
    return 0;
}
```

### 9.5.6 Ending the program

<!-- check: skip -->
```c
void exit(int status);
void abort(void);
```

Both stop the program in a loop that does nothing; `status` is not used. Interrupts that are enabled still run, and the
watchdog, if it is on, resets the part. There are no files to close. `_Exit` does the same as `exit`; `atexit`, `getenv` and `system` are not provided.

### 9.5.7 The heap

<!-- check: skip -->
```c
void *malloc(size_t n);
void *calloc(size_t count, size_t size);
void *realloc(void *p, size_t n);
void free(void *p);
```

The heap is `_CPIC_HEAP_SIZE` bytes of RAM, 256 unless the macro is defined before `<stdlib.h>` is included or with `-D`.
A program that calls none of these functions has no heap. Each block takes two bytes more than it was asked for, and an odd
size is rounded up. `malloc` returns a null pointer when no free block is large enough; neighbouring free blocks are joined
as the heap is searched. `calloc` clears the block and returns a null pointer when `count * size` does not fit in a
`size_t`. `realloc` grows a block where it is when what follows is free, and otherwise moves it; with a size of zero it
frees the block. The functions are not reentrant: do not use the heap both in an interrupt routine and in the main line.

<!-- check: results ok:1 done:1; expect ok=1 -->
```c
#define _CPIC_HEAP_SIZE 64
#include <stdlib.h>

volatile char ok, done;

int main(void)
{
    int *v = malloc(8 * sizeof *v);
    if (v) {
        v[7] = 7;
        ok = v[7] == 7;
        free(v);
    }
    done = 1;
    return 0;
}
```

## 9.6 `<stdio.h>`

<!-- check: skip -->
```c
#define EOF (-1)
void putch(char c);                         /* written by the program */
int printf(const char *format, ...);
int sprintf(char *buf, const char *format, ...);
int snprintf(char *buf, size_t size, const char *format, ...);
int vprintf(const char *format, va_list ap);
int vsprintf(char *buf, const char *format, va_list ap);
int vsnprintf(char *buf, size_t size, const char *format, va_list ap);
int putchar(int c);
int puts(const char *s);
```

### 9.6.1 `putch`

The output functions write each character by calling `putch`, which the program defines, as with XC8: to send it to a UART, an
LCD, or a buffer. Section 3.4.4 has a `putch` for the PIC18F27Q10's UART. A program that calls `printf`, `putchar` or `puts`
must define `putch` (`E-UNDEF`), as must one that calls `vprintf`; one that only writes to buffers need not.

### 9.6.2 `putchar` and `puts`

`putchar(c)` writes `(char)c` and returns `c`. `puts(s)` writes the string `s` and a `'\n'`, and returns 0.

### 9.6.3 `printf`, `sprintf` and `snprintf`

`printf` writes the format with each conversion replaced by its argument, through `putch`. `sprintf` writes the same characters
to `buf` instead, with a terminating 0. Both return the number of characters written (without the 0).

`snprintf` stores at most `size - 1` characters and then the 0, and returns the number the whole text has, so a result of
`size` or more says that it was cut. With a `size` of 0 nothing is stored and `buf` may be a null pointer. A program that
calls `snprintf` or `vsnprintf` checks the room left as each character is stored, `sprintf`'s included.

**They are not ordinary functions.** The format must be a string literal (`E-PRINTF`). The compiler reads it when it compiles
the call and turns the call into a sequence of calls of small routines (one for each piece of text and each conversion), so
that a program that never prints a `long` or a `float` carries no code for them, and a mistake in the format is found when the
program is compiled ([ADR 0006](../adr/0006-printf-and-varargs.md)). So `printf`, `sprintf` and `snprintf` have no address;
for a format known only when the program runs, see section 9.6.5. Plain conversions have routines of their own, much smaller than the others (section 9.6.4).

A conversion is `%`, then any of the flags, then a width, a precision, a length, and the conversion character:

| Part | Meaning |
|---|---|
| flag `-` | left-justify in the width (pad on the right) |
| flag `0` | pad with zeros on the left instead of spaces (numbers) |
| flag `+` | write `+` before a non-negative signed number |
| flag space | write a space before a non-negative signed number |
| flag `#` | `0x`/`0X` before a non-zero `%x`/`%X`, `0` before `%o`; a `.` always for `%f` |
| width | the least number of characters, padded with spaces (or zeros): 0 to 255, or `*` |
| `.`precision | for `%f` and `%e` the digits after the point, for `%g` the significant digits (0 counts as 1): 0 to 9 (default 6), or `.*` |
| `hh` | the argument is printed as converted to `signed char` or `unsigned char` |
| `h` | the argument is printed as converted to `short` (16 bits, the same as `int`) |
| `l` | the argument is a `long` (32 bits) |
| `ll`, `j` | the argument is a `long long` (64 bits) |
| `z`, `t` | the argument is a `size_t` or a `ptrdiff_t` (16 bits) |

One length modifier at most is given: `h` and `l` together (`%hld`) are refused (`E-PRINTF`). An integer argument wider than
the conversion takes, such as a `long` for `%d`, is printed cut to the conversion's width and warned about (`W-PRINTF`).

| Conversion | Argument | Writes |
|---|---|---|
| `%d`, `%i` | `int` | a signed decimal number |
| `%u` | `unsigned int` | an unsigned decimal number |
| `%o` | `unsigned int` | an unsigned octal number |
| `%x`, `%X` | `unsigned int` | an unsigned hexadecimal number, with `abcdef` or `ABCDEF` |
| `%c` | `int` | the character |
| `%s` | `const char *` | the characters of the string, which may be in RAM or program memory |
| `%f`, `%F` | `float` or `double` | `[-]ddd.dddddd`, rounded to the precision; `inf` and `nan` for infinities and NaNs |
| `%e`, `%E` | `float` or `double` | `[-]d.dddddde±dd`, rounded to the precision; `E` writes `E`, `INF` and `NAN` |
| `%g`, `%G` | `float` or `double` | as `%f` where the decimal exponent is at least -4 and below the precision, else as `%e`; zeros at the end are left out unless `#` is given |
| `%p` | a pointer to an object | the address as `0x` and hexadecimal (a null pointer is `0x0`); the only flag it takes is `-` |
| `%%` | none | `%` |

The arguments are converted to the type the conversion takes, as for an assignment. An integer argument wider than the
conversion takes is printed cut short, and the compiler warns (`W-PRINTF`): give `%ld` a `long`. A `*` takes an `int`
argument before the value's, read when the program runs: a negative width is the `-` flag with the positive width, a negative
precision is as if none were given, and a width over 255 or a precision over 9 is taken as 255 or 9. `%a` and `%n` are refused
(`E-UNSUPPORTED`), as are a precision on another conversion than `%f`, `%e` and `%g`, and a different number of conversions
(each `*` counting as one) and arguments (`E-PRINTF`).

<!-- check: results ok:1 done:1; expect ok=1 done=1 -->
```c
#include <stdio.h>
#include <string.h>
volatile unsigned char ok, done;
volatile float volts = 3.3f;
volatile long count = 123456L;
char line[48];

int main(void)
{
    int n = sprintf(line, "%-5s|%5d|%05u|%#x|%.2f|%ld|%c%%", "ab", -42, 7u, 255, volts, count, 'z');
    ok = strcmp(line, "ab   |  -42|00007|0xff|3.30|123456|z%") == 0 && n == 37;
    done = 1;
    return 0;
}
```

As in a call of a function, every argument is evaluated before anything is written.

The floating conversions are done from the exact binary value of the `float`. A program may use `printf` or `sprintf` both in an
interrupt routine and in the main line: the routines and their state are copied (section 5.9.4).

### 9.6.4 Plain conversions: the small routines

Most programs print numbers with no padding, or padded with zeros to a fixed number of digits. For these conversions the
compiler calls small routines that need no division and no buffer. Nothing has to be changed or switched on: write `printf`
or `sprintf` as usual, and the form of each conversion selects the routine.

| Conversion | Uses the small routine when | Examples | Otherwise, for instance |
|---|---|---|---|
| `%d`, `%i`, `%ld` | it has no flag and no width | `%d`, `%ld` | `%5d`, `%03d`, `%+d` |
| `%u`, `%lu` | it has no flag and no width, or only the `0` flag and a width up to 5 (`%lu`: 10) | `%u`, `%02u`, `%05u`, `%010lu` | `%5u`, `%-5u`, `%06u` |
| `%x`, `%X`, `%lx`, `%lX` | it has no flag and no width, or only the `0` flag and a width up to 4 (`long`: 8) | `%x`, `%02X`, `%04x`, `%08lX` | `%4x`, `%#x`, `%06x` |
| `%c`, `%s` | it has no width | `%c`, `%s` | `%8s`, `%-3c` |

The `h` and `hh` lengths do not change this. A `*` width, `%o`, `%p`, `%lld`, `%llu`, `%llx` and the floating conversions
always use the general routines. On the dsPIC33 the numeric conversions always use the general routines too: its code
generator keeps routines that nothing calls, so further ones would make every program larger. Each conversion is judged on its own: `"%u %5u"` uses a small routine for the first and the
general one for the second, and the program then carries both.

**Where the characters go.** In a program that has no `sprintf` and never uses the value `printf` returns, each character is
passed straight to `putch`: no code or RAM is spent on a destination buffer or a count. This applies to every conversion,
small or not.

#### Size, compared with MPLAB XC8

Each figure is a whole program for the PIC18F27Q10: `putch` for EUSART1 and a loop that prints one `volatile` variable,
followed by `"\r\n"`. Flash and RAM are in bytes, as each compiler reports them, for `cpic` as described here and for MPLAB
XC8 v4.00 with `-Os` and with `-O2`. `cpic` is run with no optimisation option, which
builds for size.

| In the loop | `cpic` flash | `cpic` RAM | XC8 `-Os` flash | XC8 `-Os` RAM | XC8 `-O2` flash | XC8 `-O2` RAM |
|---|---|---|---|---|---|---|
| `putch(v)` (no `printf`) | 30 | 2 | 42 | 3 | 42 | 3 |
| `printf("%x\r\n", v)` | 142 | 16 | 492 | 64 | 612 | 70 |
| `printf("%u\r\n", v)` | 160 | 15 | 642 | 63 | 766 | 69 |
| `printf("%d\r\n", v)` | 176 | 17 | 788 | 64 | 914 | 70 |
| `printf("%lu\r\n", v)` | 238 | 25 | 874 | 72 | 1022 | 77 |
| `printf("%5u\r\n", v)` (general routine) | 500 | 53 | 984 | 88 | 1144 | 90 |
| `printf("%.2f\r\n", v)` (general routine) | 1568 | 139 | 5188 | 215 | 6746 | 216 |

The program of the `%u` row is:

```c
#include <cpic.h>
#include <stdio.h>

void putch(char c)
{
    while (!PIR3bits.TX1IF)
        ;
    TX1REG = c;
}

volatile unsigned int v;

int main(void)
{
    for (;;)
        printf("%u\r\n", v);
}
```

The same source builds with both compilers, with `<xc.h>` in place of `<cpic.h>` for XC8 (`cpic file.c --device 18F27Q10`, and
`xc8-cc -mcpu=18F27Q10 -Os -std=c99 file.c`). A larger program shares some routines with its own code, so the cost of adding
`printf` to it differs a little from these figures.

#### Examples

Identifiers, counts and register dumps need only the small routines:

<!-- check: results ok:1 done:1; expect ok=1 done=1 -->
```c
#include <stdio.h>
#include <string.h>
volatile unsigned char ok, done;
volatile unsigned int id = 0x2A, count = 40000u;
volatile int offset = -7;
volatile unsigned long uptime = 86400UL;
char line[48];

int main(void)
{
    sprintf(line, "id=%04X n=%u d=%d t=%lu %s%c", id, count, offset, uptime, "ok", '!');
    ok = strcmp(line, "id=002A n=40000 d=-7 t=86400 ok!") == 0;
    done = 1;
    return 0;
}
```

A clock or a date uses zeros to keep its fields two digits wide:

<!-- check: results ok:1 done:1; expect ok=1 done=1 -->
```c
#include <stdio.h>
#include <string.h>
volatile unsigned char ok, done;
volatile unsigned char hours = 9, minutes = 5, seconds = 0;
char line[12];

int main(void)
{
    sprintf(line, "%02u:%02u:%02u", hours, minutes, seconds);
    ok = strcmp(line, "09:05:00") == 0;
    done = 1;
    return 0;
}
```

A reading with decimals needs no `float` if it is kept in a smaller unit, such as millivolts or tenths of a degree. Print the
whole part and the fraction as two integers, the fraction padded with zeros. A negative value needs its sign written first,
because `-5 / 10` is 0, which has no sign:

<!-- check: results ok:1 done:1; expect ok=1 done=1 -->
```c
#include <stdio.h>
#include <string.h>
volatile unsigned char ok, done;
volatile unsigned int millivolts = 3047;
volatile int tenths = -5;          /* -0.5 degrees */
static char out[32];
static unsigned char pos;

void putch(char c)
{
    if (pos < sizeof out - 1)
        out[pos++] = c;
}

static void print_tenths(int t)
{
    if (t < 0) {
        putchar('-');
        t = -t;
    }
    printf("%u.%u C", t / 10, t % 10);
}

int main(void)
{
    unsigned int mv = millivolts;
    printf("%u.%03u V ", mv / 1000, mv % 1000);
    print_tenths(tenths);
    ok = strcmp(out, "3.047 V -0.5 C") == 0;
    done = 1;
    return 0;
}
```

#### Keeping a program small

* Write `%u` and `%d` in place of a padded width such as `%5u` where columns do not matter, and `%04x` or `%02u` (zero
  padding) where they do.
* Print readings as two integers, as above, in place of `%f`.
* Use `puts` for fixed text that ends in a new line: it needs none of the `printf` routines.
* Print with `printf`, and keep `sprintf` for text that really has to be built in memory.

### 9.6.5 `vprintf`, `vsprintf` and `vsnprintf`

These take a `va_list`, so that a function of your own can format its variable arguments. Unlike `printf`, they are
functions that read the format while the program runs. They take the conversions, flags, widths and lengths of section
9.6.3, and a precision on integers and strings as well. Differences:

* Mistakes in the format are not found when the program is compiled.
* `ll`, `j`, `%a` and `%n` are not provided: from the first of them on, the rest of the format is written as it stands and no
  more arguments are taken.
* `%f`, `%e` and `%g` are included only when the program passes a `float` to some variadic function. The other conversions
  are all linked together, so a program that uses one of these functions carries all of them: use `printf`, `sprintf` or
  `snprintf` where the format is a literal.

<!-- check: results ok:1 done:1; expect ok=1 done=1 -->
```c
#include <stdarg.h>
#include <stdio.h>
#include <string.h>
volatile unsigned char ok, done;
volatile int channel = 3;
char line[16];

static int message(const char *format, ...)
{
    va_list ap;
    int n;
    va_start(ap, format);
    n = vsnprintf(line, sizeof line, format, ap);
    va_end(ap);
    return n;
}

int main(void)
{
    int n = message("channel %d is %s", channel, "not ready");   /* cut to 15 characters */
    ok = n == 22 && strcmp(line, "channel 3 is no") == 0;
    done = 1;
    return 0;
}
```

### 9.6.6 Not provided

There is no input (`scanf`, `getchar`, `gets`) and there are no files (`FILE`, `fopen`, `fprintf`, `stdout`).

## 9.7 `<cpic.h>` and `<xc.h>`

`<cpic.h>` declares the special function registers of the part named with `--device`, written from the compiler's description
of the part (section 5.2.3): each register as a `volatile unsigned char` at its address (`PORTB`, `T0CON0`), with its bits as a
structure (`PORTBbits.RB0`, `T0CON0bits.T0EN`), and the registers of two or three bytes as `unsigned int` or `__uint24`
(`TMR1`, `TBLPTR`). On the dsPIC33 each register is 16 bits. It also defines the macros of sections 9.7.1 to 9.7.9, which
are described here in the form of the XC8 guide's chapter 9: the synopsis, what the macro does on each family, an example,
and where to read more.

*Table 9-1. The macros of `<cpic.h>`.*

| Macro | Effect | Section |
|---|---|---|
| `CLRWDT()` | clears the watchdog timer | 9.7.1 |
| `__delay_ms(n)` | waits `n` milliseconds | 9.7.2 |
| `__delay_us(n)` | waits `n` microseconds | 9.7.3 |
| `di()` | disables interrupts | 9.7.4 |
| `di_save(s)`, `ei_restore(s)` | disables interrupts, then puts the enable back as it was | 9.7.5 |
| `ei()` | enables interrupts | 9.7.6 |
| `NOP()` | one instruction that does nothing | 9.7.7 |
| `RESET()` | resets the device | 9.7.8 |
| `SLEEP()` | enters Sleep mode | 9.7.9 |
| `_delay(n)` | waits `n` instruction cycles | 9.7.11 |
| `eeprom_read(a)`, `eeprom_write(a, v)` | reads and writes a byte of data EEPROM (`<cpic_eeprom.h>`, mid-range) | 9.7.12 |
| `__EEPROM_DATA(...)` | initial data for data EEPROM | 9.7.13 |

`<xc.h>` includes `<cpic.h>` and, on the PIC18 and PIC16, defines the macros by which source written for XC8 knows its
compiler (section 9.7.10).

### 9.7.1 `CLRWDT`

**Synopsis**

<!-- check: skip -->
```c
#include <cpic.h>
void CLRWDT(void);
```

**Description**

Executes one `clrwdt` instruction, which clears the watchdog timer. A program that runs with the watchdog
enabled (`WDTE` in the configuration words of the PIC18 and PIC16, `FWDTEN` on the dsPIC33; section 5.2.4) must call it more
often than the watchdog period, or the device resets. The macro is an inline assembly statement (section 5.12.1): it takes
one instruction and no call.

**Example**

```c
#include <cpic.h>
#pragma config WDTE = ON

static void poll_inputs(void) { /* ... */ }

int main(void)
{
    for (;;) {
        poll_inputs();
        CLRWDT();                     /* well inside the watchdog period */
    }
}
```

**See also**

Section 5.2.4 (configuration bits), section 3.3.2.3 (finding the cause of a reset), `SLEEP` (9.7.9).

### 9.7.2 `__delay_ms`

**Synopsis**

<!-- check: skip -->
```c
#define _XTAL_FREQ 64000000     /* the clock in Hz, defined before the first call */
#include <cpic.h>
void __delay_ms(n);
```

**Description**

Waits `n` milliseconds by executing instructions that do nothing useful (a busy wait). The compiler computes the number of
instruction cycles from `_XTAL_FREQ`, which the program defines as the oscillator frequency in hertz, a whole number from
1 MHz to 100 MHz. An instruction cycle is four clock periods on the PIC18 and PIC16, and two on the dsPIC33, where the
instruction clock is half the oscillator frequency (DS70005399D 9.2).

* With a constant `n`, of any size, the delay is exact to the cycle.
* With a variable `n`, which must be of 8 or 16 bits, the delay is a loop of one millisecond a pass.
* An interrupt taken during the delay lengthens it by the time the routine takes.
* `_XTAL_FREQ` is what the program says; the compiler does not check it against the oscillator configuration.

A missing or out-of-range `_XTAL_FREQ` is `E-DELAY` (chapter 10).

**Example**

```c
#define _XTAL_FREQ 64000000
#include <cpic.h>

int main(void)
{
    TRISBbits.TRISB0 = 0;
    for (;;) {
        LATBbits.LATB0 ^= 1;
        __delay_ms(500);              /* 1 Hz blink at 64 MHz */
    }
}
```

**See also**

`__delay_us` (9.7.3), section 5.2.9 (delays), section 3.4.11 (implementing a delay).

### 9.7.3 `__delay_us`

**Synopsis**

<!-- check: skip -->
```c
#define _XTAL_FREQ 64000000
#include <cpic.h>
void __delay_us(n);
```

**Description**

Waits `n` microseconds, as `__delay_ms` (section 9.7.2) waits milliseconds. A variable `n` needs a clock at which one
microsecond is a whole number of instruction cycles (section 5.2.9; at 64 MHz on the PIC18, 16 cycles a microsecond). A
delay shorter than the instructions that set it up is not possible with a variable `n`; use a constant for short, exact
delays.

**Example**

<!-- check: nomain -->
```c
#define _XTAL_FREQ 64000000
#include <cpic.h>

void strobe(void)
{
    LATCbits.LATC2 = 1;
    __delay_us(10);                   /* a 10 us pulse: 160 cycles at 64 MHz */
    LATCbits.LATC2 = 0;
}

int main(void) { TRISCbits.TRISC2 = 0; strobe(); for (;;) ; }
```

**See also**

`__delay_ms` (9.7.2), section 5.2.9.

### 9.7.4 `di`

**Synopsis**

<!-- check: skip -->
```c
#include <cpic.h>
void di(void);
```

**Description**

Disables interrupts by clearing the global interrupt enable bit:

| Family | Bit cleared |
|---|---|
| PIC18F27Q10, PIC18(L)F2x/4xK22 | `INTCONbits.GIE` (with priorities, `GIEH`, which holds off both priorities), until it reads back clear |
| PIC18-Q41 | `INTCON0bits.GIE` |
| PIC16 | `INTCONbits.GIE` |
| dsPIC33 | `INTCON2bits.GIE`; traps still occur (DS70005399D Register 7-4) |

On the PIC18F27Q10 and the K22 parts, an interrupt that arrives while the bit is being cleared can still be taken, and its
`retfie` sets the bit again; `di()` therefore clears it until it stays clear (section 5.9.6). Use `di()` rather than writing the
bit, so that the code is right on every part. A program may define its own `di` before including `<cpic.h>`; the header then
leaves it alone.

**Example**

<!-- check: nomain -->
```c
#include <cpic.h>
volatile unsigned int ticks;          /* counted by an interrupt routine */

void __interrupt() isr(void)
{
    PIR0bits.TMR0IF = 0;
    ticks++;
}

unsigned int read_ticks(void)
{
    unsigned int t;
    di();                             /* the two bytes must come from the same count */
    t = ticks;
    ei();
    return t;
}

int main(void) { for (;;) (void)read_ticks(); }
```

**See also**

`ei` (9.7.6), section 5.9.6 (enabling interrupts), section 3.4.6 (sharing data with an interrupt routine).

### 9.7.5 `di_save` and `ei_restore`

**Synopsis**

<!-- check: skip -->
```c
#include <cpic.h>
void di_save(unsigned char s);      /* a macro: s is assigned */
void ei_restore(unsigned char s);
```

**Description**

`di_save(s)` keeps the global interrupt enable in `s` and then does what `di()` does; `ei_restore(s)` does what `ei()` does
only if the enable was set. A function that uses the pair may be called with interrupts on or off, from the main line or
from an interrupt routine, and sections may be nested. `di()` followed by `ei()` turns interrupts on even where they were
off before. Objects shared with an interrupt routine are still declared `volatile`. A program may define its own `di_save`
and `ei_restore` before including `<cpic.h>`.

**Example**

<!-- check: nomain -->
```c
#include <cpic.h>
volatile unsigned long total;

void add(unsigned int n)
{
    unsigned char s;
    di_save(s);
    total += n;
    ei_restore(s);
}

int main(void) { for (;;) add(1); }
```

**See also**

`di` (9.7.4), section 3.4.6 (sharing data with an interrupt routine).

### 9.7.6 `ei`

**Synopsis**

<!-- check: skip -->
```c
#include <cpic.h>
void ei(void);
```

**Description**

Enables interrupts by setting the global interrupt enable bit that `di()` clears (section 9.7.4): `GIE`, or `GIEH` when the
program uses two priorities, on the PIC18; `GIE` on the PIC16; `GIE` of `INTCON2` on the dsPIC33. Each source must also be
enabled by its own bit (`PIEx` on the PIC18 and PIC16, `IECx` on the dsPIC33), and, on the PIC18F27Q10 and the K22 parts in
compatibility mode, the peripheral enable `PEIE`; the program sets those. On the dsPIC33 `GIE` is already set after reset
(section 5.9.9).

**Example**

<!-- check: nomain -->
```c
#include <cpic.h>
volatile unsigned char ticks;

void __interrupt() isr(void)
{
    PIR0bits.TMR0IF = 0;
    ticks++;
}

int main(void)
{
    T0CON1 = 0x40;                    /* T0CS = 010: Fosc/4 (DS40002043F table 19-1) */
    T0CON0bits.T0EN = 1;
    PIE0bits.TMR0IE = 1;              /* the source */
    ei();                             /* and the global enable */
    for (;;) ;
}
```

**See also**

`di` (9.7.4), section 5.9 (interrupts), Appendix A.3 (a timer interrupt).

### 9.7.7 `NOP`

**Synopsis**

<!-- check: skip -->
```c
#include <cpic.h>
void NOP(void);
```

**Description**

Executes one `nop` instruction: one instruction cycle in which nothing changes. Use it for a delay of a cycle or two, for a
place to put a debugger breakpoint, or to give a peripheral time between two writes that its data sheet says must not be
back to back. The optimiser does not remove it.

**Example**

<!-- check: nomain -->
```c
#include <cpic.h>
void settle(void)
{
    ADCON0bits.ADON = 1;
    NOP();                            /* one cycle before the next access */
    NOP();
}
int main(void) { settle(); for (;;) ; }
```

**See also**

`__delay_us` (9.7.3), section 5.12.1 (inline assembly).

### 9.7.8 `RESET`

**Synopsis**

<!-- check: skip -->
```c
#include <cpic.h>
void RESET(void);
```

**Description**

Executes the `reset` instruction, which resets the device as a reset from the `MCLR` pin does, except that the data sheet's
reset-cause bits record it as a `RESET` instruction (`RI` of `PCON0` is cleared on the PIC18F27Q10, DS40002043F 9.14.2). Nothing after it runs. The start-up
code runs again, so objects are cleared and given their initial values, except those that are `__persistent` (section
5.10.2).

**Example**

<!-- check: nomain -->
```c
#include <cpic.h>
static void fatal(void)
{
    RESET();                          /* start again from a known state */
}
int main(void)
{
    if (PORTAbits.RA0)
        fatal();
    for (;;) ;
}
```

**See also**

Section 3.3.2.3 (finding the cause of a reset), section 3.4.13 (objects that are not cleared at start-up).

### 9.7.9 `SLEEP`

**Synopsis**

<!-- check: skip -->
```c
#include <cpic.h>
void SLEEP(void);
```

**Description**

Executes the `sleep` instruction, which stops the instruction clock until an enabled interrupt source, the watchdog or a reset
wakes the device. On waking by an interrupt with interrupts enabled, the device first runs the instruction after `sleep`,
then the interrupt routine; with interrupts disabled it simply goes on after `sleep` (DS40002519D 12.7). What keeps running
during Sleep, and what can wake the part, is in the power-saving chapter of its data sheet.

**Example**

<!-- check: nomain -->
```c
#include <cpic.h>
int main(void)
{
    PIE0bits.INT0IE = 1;              /* an enabled interrupt source wakes the part */
    for (;;) {
        SLEEP();
        NOP();                        /* the instruction after sleep always runs first */
    }
}
```

**See also**

`CLRWDT` (9.7.1), `ei` (9.7.6).

### 9.7.10 `<xc.h>`

`<xc.h>` is for source written for MPLAB XC8, which includes it to reach the registers. It includes `<cpic.h>` and, on the
PIC18 and PIC16, defines:

| Macro | Value | Why |
|---|---|---|
| `__XC` | 1 | source tests it to know it is built by an MPLAB XC compiler |
| `__XC8` | 1 | source tests it to know it is built for a PIC by XC8 |
| `__PICC18__` | 1, on a PIC18 | source tests it to know the part is a PIC18 |
| `__PICC__`, `__PICCPRO__` | 1, on a PIC16 | source tests them to know the part is a PIC10, PIC12, PIC14 or PIC16 |
| `__XC8_VERSION` | 40000 | the XC8 version that `cpic` follows, 4.00, times 10000, as XC8 writes it (v4.01.02 would be 40102) |

These are the macros XC8 v4.00 defines for the same parts (DS-50002737L table 5-16). The architecture macros `_PIC18`,
`_PIC14E` and `_PIC14EX`, which XC8 also defines, `cpic` defines without `<xc.h>` (section 4.6.18). On the dsPIC33 `<xc.h>`
defines none of them. A program written for `cpic` should include `<cpic.h>` and test `__CPIC__` (section
4.6.18).

On the mid-range parts with data EEPROM it also gives XC8's names `eeprom_read`, `eeprom_write`, `EEPROM_READ` and
`EEPROM_WRITE` (section 9.7.12).

### 9.7.11 `_delay`

**Synopsis**

<!-- check: skip -->
```c
#include <cpic.h>
void _delay(unsigned long n);
```

**Description**

Waits exactly `n` instruction cycles, as XC8's built-in of the name does (DS-50002737L 9.2.9). `n` is a constant from 0 to
50463240; a variable or a larger value is `E-DELAY`. An instruction cycle is four clock periods on the PIC18 and PIC16 and two
on the dsPIC33. No `_XTAL_FREQ` is needed. An interrupt during the delay makes it longer by the interrupt's time, and the
watchdog is not cleared.

**Example**

<!-- check: nomain -->
```c
#include <cpic.h>
int main(void)
{
    LATBbits.LATB0 = 1;
    _delay(16);                       /* 16 instruction cycles */
    LATBbits.LATB0 = 0;
    for (;;) ;
}
```

**See also**

`__delay_ms` (9.7.2), `__delay_us` (9.7.3), section 5.2.9 (delays).

### 9.7.12 `eeprom_read`, `eeprom_write`

**Synopsis**

<!-- check: skip -->
```c
#include <cpic_eeprom.h>
unsigned char eeprom_read(unsigned char address);
void eeprom_write(unsigned char address, unsigned char value);
EEPROM_READ(address)
EEPROM_WRITE(address, value)
```

**Description**

Read and write one byte of data EEPROM, on the mid-range (PIC16) parts that have it. `address` counts from 0 to
`_EEPROMSIZE - 1`. Each call first waits for a write in progress to finish. `eeprom_write` returns once the write has started:
a byte takes typically 5 ms and at most 7 ms on the PIC16F18076 (DS40002325C 41.3.5). Interrupts are off for the unlock
sequence only, and the interrupt enable is then put back as it was. An interrupt routine and the main line share the registers
that address the EEPROM, so disable interrupts around a call in the main line when a routine also uses the EEPROM.

On the PIC18 these functions do not exist, as in XC8; section 3.4.14 shows the registers. A program with functions of its own
by these names includes `<cpic.h>` and not this header.

**Example**

<!-- check: nomain; device 16F18076 -->
```c
#include <cpic_eeprom.h>
int main(void)
{
    unsigned char starts = eeprom_read(0);
    eeprom_write(0, starts + 1);      /* counts the starts of the device */
    for (;;) ;
}
```

**See also**

`__EEPROM_DATA` (9.7.13), section 5.4.6 (`__eeprom` objects).

### 9.7.13 `__EEPROM_DATA`

**Synopsis**

<!-- check: skip -->
```c
#include <cpic.h>
__EEPROM_DATA(a, b, c, d, e, f, g, h);
```

**Description**

At file scope, puts eight bytes into the hex file as initial data EEPROM contents, after the EEPROM objects and data already
placed, as XC8's macro does (DS-50002737L 9.2.8). It needs a part with data EEPROM, PIC18 or PIC16. The bytes are set when the
device is programmed, not when it starts. The arguments are constants; a shorter list must be filled out with zeros.

**Example**

<!-- check: nomain -->
```c
#include <cpic.h>
__EEPROM_DATA('c', 'p', 'i', 'c', 1, 0, 0, 0);
int main(void) { for (;;) ; }
```

**See also**

Section 5.4.6, section 3.4.14 (using data EEPROM).

## 9.8 Types and Limits

### 9.8.1 `<stdarg.h>`

`va_list`, `va_start(ap, last)`, `va_arg(ap, T)`, `va_copy(dst, src)` and `va_end(ap)`, as section 5.8.5 describes. `va_list` is
`unsigned char *`. `T` in `va_arg` must be a promoted type: `int`, not `char` or `short`; `double`, not `float` (which is the
same type here, so `float` is allowed).

### 9.8.2 `<stddef.h>`

| Name | Definition |
|---|---|
| `size_t` | `unsigned int` (16 bits) |
| `ptrdiff_t` | `int` (16 bits) |
| `wchar_t` | `long` (32 bits): the type of `L'x'` and of the elements of `L"x"`, as in XC8 |
| `max_align_t` | `char` (C11): nothing is aligned to more than a byte |
| `NULL` | `((void *)0)` |
| `offsetof(type, member)` | the offset in bytes of `member` in the structure `type` |
| `nullptr_t` | C23: the type of `nullptr`, 16 bits wide |
| `unreachable()` | C23 (`-std=c23`): marks a point the program cannot reach. Reaching it stops the program in a loop, as `abort` does |

### 9.8.3 `<stdint.h>`

| Types | Width |
|---|---|
| `int8_t`, `uint8_t`, `int_least8_t`, `uint_least8_t`, `int_fast8_t`, `uint_fast8_t` | 8 |
| `int16_t`, `uint16_t` and the `least` and `fast` types of 16 bits | 16 |
| `int32_t`, `uint32_t` and the `least` and `fast` types of 32 bits | 32 |
| `int64_t`, `uint64_t` and the `least` and `fast` types of 64 bits | 64 |
| `intmax_t`, `uintmax_t` | 64 |
| `intptr_t`, `uintptr_t` | 16 |

`intptr_t` holds a `void *`, which is 16 bits (section 5.3.8), but not a pointer to `const`, which is 24. There is no 24-bit type
in `<stdint.h>`: use `__int24` and `__uint24` (section 5.3.1). The limits (`INT8_MIN` ... `UINTMAX_MAX`, `INTPTR_MIN`,
`PTRDIFF_MAX`, `SIZE_MAX` = 65535, `WCHAR_MIN`, `WCHAR_MAX`, `WINT_MIN`, `WINT_MAX`, `SIG_ATOMIC_MIN`, `SIG_ATOMIC_MAX`) and the
constant macros (`INT8_C` ... `UINTMAX_C`) are those of C99 7.18 for these widths.

Under `-std=c23` the widths themselves are macros too (C23 7.22.2): `INT8_WIDTH`, `INT16_WIDTH`, `INT32_WIDTH`, `INT64_WIDTH`,
the `INT_LEAST` and `INT_FAST` forms of each, `INTPTR_WIDTH` and `PTRDIFF_WIDTH` and `SIZE_WIDTH` (16), `INTMAX_WIDTH` (64),
`WCHAR_WIDTH` (32), `WINT_WIDTH` (16) and `SIG_ATOMIC_WIDTH` (8).

### 9.8.4 `<limits.h>`

| Macro | Value |
|---|---|
| `CHAR_BIT` | 8 |
| `SCHAR_MIN`, `SCHAR_MAX`, `UCHAR_MAX` | -128, 127, 255 |
| `CHAR_MIN`, `CHAR_MAX` | 0, 255 (`char` is unsigned); -128, 127 with `-fsigned-char` |
| `MB_LEN_MAX` | 1 |
| `SHRT_MIN`, `SHRT_MAX`, `USHRT_MAX` | -32768, 32767, 65535 |
| `INT_MIN`, `INT_MAX`, `UINT_MAX` | -32768, 32767, 65535 |
| `LONG_MIN`, `LONG_MAX`, `ULONG_MAX` | -2147483648, 2147483647, 4294967295 |
| `LLONG_MIN`, `LLONG_MAX`, `ULLONG_MAX` | -2<sup>63</sup>, 2<sup>63</sup>-1, 2<sup>64</sup>-1 |
| `CHAR_WIDTH`, `SCHAR_WIDTH`, `UCHAR_WIDTH` (C23) | 8 |
| `SHRT_WIDTH`, `USHRT_WIDTH`, `INT_WIDTH`, `UINT_WIDTH` (C23) | 16 |
| `LONG_WIDTH`, `ULONG_WIDTH` (C23) | 32 |
| `LLONG_WIDTH`, `ULLONG_WIDTH` (C23) | 64 |
| `BOOL_WIDTH` (C23) | 1 |
| `BITINT_MAXWIDTH` (C23) | 32: the widest `_BitInt` (Appendix F), where C23 asks at least 64 |

The `_WIDTH` macros and `BITINT_MAXWIDTH` exist under `-std=c23` only, so a C11 program may use those names for its own.
### 9.8.5 `<float.h>`

`float`, `double` and `long double` are all IEEE 754 single precision (section 5.3.2), so the `DBL_` and `LDBL_` values are the
`FLT_` ones:

| Macro | Value |
|---|---|
| `FLT_RADIX` | 2 |
| `FLT_MANT_DIG` | 24 |
| `FLT_DIG` | 6 |
| `FLT_EPSILON` | 1.1920928955078125e-07 |
| `FLT_MIN` | 1.17549435082228750797e-38 |
| `FLT_MAX` | 3.40282346638528859812e+38 |
| `FLT_MIN_EXP`, `FLT_MAX_EXP` | -125, 128 |
| `FLT_MIN_10_EXP`, `FLT_MAX_10_EXP` | -37, 38 |
| `FLT_ROUNDS` | 1 (to nearest) |
| `FLT_EVAL_METHOD` | 0 (each operation in its own type) |
| `DECIMAL_DIG`, and in C11 `FLT_DECIMAL_DIG` | 9 |
| `FLT_HAS_SUBNORM` (C11) | 0: there are no subnormal numbers, so `FLT_TRUE_MIN` is `FLT_MIN` |

Under `-std=c23` `<float.h>` adds `FLT_NORM_MAX` (and the `DBL_` and `LDBL_` forms), which is `FLT_MAX` since there are no
subnormal numbers, and `FLT_IS_IEC_60559`, which is 0: the format is IEC 60559 binary32, but a result too small is zero, not
subnormal. `FLT_SNAN` and its relatives are not defined, as there is no signalling NaN.

C asks a little more of `double` than single precision gives (`DBL_DIG` of at least 10); XC8's `double` is single precision
too.

### 9.8.6 The small headers

* `<stdbool.h>`: `bool` (`_Bool`), `true` (1), `false` (0), `__bool_true_false_are_defined`.
* `<iso646.h>`: `and` `and_eq` `bitand` `bitor` `compl` `not` `not_eq` `or` `or_eq` `xor` `xor_eq`.
* `<stdalign.h>`: `alignas` and `alignof` (C11); every alignment is 1 on the PIC18 and PIC16, and `alignas` with more than 1 is refused (section 5.1.3); the dsPIC33 also has alignment 2 (section 2.1.8).
* `<stdnoreturn.h>`: `noreturn` (C11).
* `<uchar.h>`: `char16_t` (`unsigned int`) and `char32_t` (`unsigned long`), the types of `u'x'` and `U'x'` (C11). The conversion
  functions `mbrtoc16` and the others are not provided.

### 9.8.7 `<inttypes.h>`

It includes `<stdint.h>` and adds the format macros of C99 7.8 and four functions on `intmax_t`, which is `long long`.

<!-- check: skip -->
```c
typedef struct { intmax_t quot; intmax_t rem; } imaxdiv_t;
intmax_t imaxabs(intmax_t x);
imaxdiv_t imaxdiv(intmax_t n, intmax_t d);
intmax_t strtoimax(const char *s, char **end, int base);
uintmax_t strtoumax(const char *s, char **end, int base);
```

`imaxabs`, `imaxdiv`, `strtoimax` and `strtoumax` behave as `llabs`, `lldiv`, `strtoll` and `strtoull` (sections 9.5.1 and
9.5.2); as with those, pass a `const char **` as `end` for a string in program memory.

The format macros are `PRId`, `PRIi`, `PRIo`, `PRIu`, `PRIx` and `PRIX`, each followed by `8`, `16`, `32`, `64`,
`LEAST8` to `LEAST64`, `FAST8` to `FAST64`, `MAX` or `PTR`. Those of 64 bits and `MAX` need `ll` or `j`, which `printf`,
`sprintf` and `snprintf` convert and `vprintf`, `vsprintf` and `vsnprintf` do not (section 9.6.5). There are no `SCN`
macros, as there is no `scanf`.

<!-- check: results ok:1 done:1; expect ok=1 -->
```c
#include <inttypes.h>
#include <stdio.h>
#include <string.h>

volatile char ok, done;
volatile int32_t count = -100000L;

int main(void)
{
    char text[16];
    snprintf(text, sizeof text, "n=%" PRId32, (int32_t)count);
    ok = strcmp(text, "n=-100000") == 0 && imaxabs(-5000000000LL) == 5000000000LL;
    done = 1;
    return 0;
}
```

### 9.8.8 `<locale.h>`

<!-- check: skip -->
```c
char *setlocale(int category, const char *locale);
struct lconv *localeconv(void);
```

There is one locale, "C". The categories are `LC_ALL`, `LC_COLLATE`, `LC_CTYPE`, `LC_MONETARY`, `LC_NUMERIC` and `LC_TIME`.
`setlocale` returns `"C"` when `locale` is `"C"`, `""` or a null pointer (which asks for the locale in use), and a null
pointer for any other name or category. `localeconv` returns a `struct lconv` with `decimal_point` `"."`, the other strings
empty and every `char` member 255 (`CHAR_MAX`: not available), as C99 7.11.2.1 says of the "C" locale.

<!-- check: results ok:1 done:1; expect ok=1 -->
```c
#include <locale.h>

volatile char ok, done;

int main(void)
{
    ok = setlocale(LC_ALL, "") != 0 && setlocale(LC_ALL, "de_DE") == 0 && localeconv()->decimal_point[0] == '.';
    done = 1;
    return 0;
}
```

### 9.8.9 `<tgmath.h>`

It includes `<math.h>` (section 9.9) and `<complex.h>` (section 9.10.6). `float`, `double` and `long double` share one
representation here, so there is one real and one complex form of each function, and the macros choose between those two:
`sqrt(x)` is `csqrt(x)` for a complex `x` and the `sqrt` of `<math.h>` otherwise. The result has the type of the
arguments, as C has it: `sqrt` of a `float` is a `float`, of a `double` or an integer a `double`, of a `float _Complex` a
`float _Complex`. `fabs` of a complex number is `cabs`. `creal`, `cimag`, `carg`, `conj` and `cproj` follow the type of
their argument too.

<!-- check: results ok:1 done:1; expect ok=1 -->
```c
#include <tgmath.h>

volatile char ok, done;
volatile int n = 25;

int main(void)
{
    ok = sqrt(n) == 5.0f;
    done = 1;
    return 0;
}
```

### 9.8.10 `<assert.h>`

<!-- check: skip -->
```c
void assert(scalar expression);
static_assert(constant-expression, "message");
```

`assert(e)` does nothing when `e` is non-zero. When it is zero it writes `file:line: function: e -- assertion failed` and a
new line through `putch`, which the program defines as it does for `<stdio.h>` (section 9.6), and then stops as `abort`
does (section 9.5.6): a loop that does nothing, from which a watchdog, if it is on, resets the part. With `NDEBUG` defined
where the header is included, `assert` is `((void)0)` and `e` is not evaluated; each inclusion follows `NDEBUG` as it is
then. The file name and the text of the expression take program memory in every assertion. `static_assert` is
`_Static_assert` (C11 7.2).

<!-- check: results ok:1 done:1; expect ok=1 -->
```c
#include <assert.h>

volatile char ok, done;
volatile int level = 3;

void putch(char c) { (void)c; }

int main(void)
{
    assert(level < 10);
    ok = 1;
    done = 1;
    return 0;
}
```

### 9.8.11 `<stdbit.h>`

C23, in C, written for the `<stdbit.h>` of 7.18. The fourteen operations exist for `unsigned char` (`_uc`), `unsigned short`
(`_us`), `unsigned int` (`_ui`), `unsigned long` (`_ul`) and `unsigned long long` (`_ull`):

| Operation | Result |
|---|---|
| `stdc_leading_zeros`, `stdc_leading_ones`, `stdc_trailing_zeros`, `stdc_trailing_ones` | the count of zero or one bits at the top or bottom |
| `stdc_first_leading_zero`, `stdc_first_leading_one`, `stdc_first_trailing_zero`, `stdc_first_trailing_one` | the 1-based place of that bit, 0 if there is none |
| `stdc_count_zeros`, `stdc_count_ones` | the number of zero or one bits |
| `stdc_has_single_bit` | whether exactly one bit is set |
| `stdc_bit_width` | the number of bits needed for the value, 0 for 0 |
| `stdc_bit_floor`, `stdc_bit_ceil` | the largest power of two not above, and the smallest not below, the value |

`stdc_count_ones_ul(x)` is the function; `stdc_count_ones(x)` picks the one for the type of `x`. `short` and `int` are one
type to the compiler, so both pick `_ui`. The macros do not take a `_BitInt`. The header also defines
`__STDC_ENDIAN_LITTLE__`, `__STDC_ENDIAN_BIG__` and `__STDC_ENDIAN_NATIVE__` (little). A function nothing calls costs no
program memory.

### 9.8.12 `__STDC_VERSION_<HEADER>_H__`

Under `-std=c23` each of `<assert.h>`, `<fenv.h>`, `<float.h>`, `<inttypes.h>`, `<limits.h>`, `<math.h>`, `<stdarg.h>`,
`<stdbit.h>`, `<stdckdint.h>`, `<stddef.h>`, `<stdint.h>`, `<stdlib.h>`, `<string.h>`, `<tgmath.h>` and `<time.h>` defines
`__STDC_VERSION_<NAME>_H__` as `202311L`, for instance `__STDC_VERSION_LIMITS_H__` (C23 7.1.2).

### 9.8.13 `<stdckdint.h>`

C23 7.20, under `-std=c23` only (the header is an error under C11, which has no `typeof`). `ckd_add(&r, a, b)`, `ckd_sub` and
`ckd_mul` store the exact result of the operation in `r`, wrapped to the type of `*r`, and return `true` if the exact result
did not fit. The operands and the result may be any integer types but `bool`, plain `char` and the bit-precise ones, of
any mixture of signs and sizes. Each argument is evaluated once. It is written in C: the operands become a sign and a
magnitude in the narrowest of 16, 32 and 64 bits that holds the three types, so a program using only `int` and `char` has no
64-bit code in it, and a program that calls none of them pays nothing.

## 9.9 `<math.h>` and `<errno.h>`

`<math.h>` has the functions and macros of C99 7.12. `float`, `double` and `long double` share one representation here, so
`sin`, `sinf` and `sinl` run the same code, and so with every other name; each has the types C gives it. A call of `sinf`
or `sinl` is a macro for a call of `sin` and adds nothing to it; `&sinf` names a function of its own. `float_t` is `float`
and `double_t` is `double`.

| Group | Functions |
|---|---|
| trigonometry | `sin` `cos` `tan` `asin` `acos` `atan` `atan2` |
| hyperbolic | `sinh` `cosh` `tanh` `asinh` `acosh` `atanh` |
| exponentials and logarithms | `exp` `exp2` `expm1` `log` `log2` `log10` `log1p` `logb` `ilogb` `frexp` `ldexp` `scalbn` `scalbln` `modf` |
| powers and roots | `pow` `sqrt` `cbrt` `hypot` |
| error and gamma | `erf` `erfc` `tgamma` `lgamma` |
| rounding | `ceil` `floor` `trunc` `round` `rint` `nearbyint` `lround` `lrint` `llround` `llrint` |
| remainders | `fmod` `remainder` `remquo` |
| the rest | `fabs` `copysign` `nan` `nextafter` `nexttoward` `fdim` `fmax` `fmin` `fma` |
| macros | `fpclassify` `isfinite` `isinf` `isnan` `isnormal` `signbit` `isgreater` `isgreaterequal` `isless` `islessequal` `islessgreater` `isunordered`; `INFINITY` `NAN` `HUGE_VAL` `HUGE_VALF` `HUGE_VALL` |

**Errors.** `math_errhandling` is `MATH_ERRNO`: there are no floating-point exception flags. `<errno.h>` declares `errno`, one
`int` for the whole program, interrupt routines included, and `EDOM`, `ERANGE` and `EILSEQ`. A function sets `errno` to
`EDOM` and returns a NaN for an argument outside its domain (`sqrt(-1.0f)`, `log(-1.0f)`, `fmod(x, 0.0f)`); it sets `ERANGE`
and returns an infinity at a pole or on overflow, and `ERANGE` and zero on underflow. No function sets `errno` to 0.

**No subnormal numbers.** As in all the arithmetic (section 5.3.2), a subnormal argument is read as zero and a result too small
to be normal is zero, so `nextafter(0.0f, 1.0f)` is `FLT_MIN`, and `fpclassify` never answers `FP_SUBNORMAL`.

**Accuracy**, as the largest error in units of the last place of the result:

| Functions | Error |
|---|---|
| the rounding functions, `fmod`, `remainder`, `remquo`, `nextafter`, `fma`, `fmax`, `fmin`, `copysign`, `frexp`, `modf`, `scalbn` | exact (`fma` rounded once) |
| `sqrt`, `cbrt`, `hypot`, `fdim` | 0.5: correctly rounded in the cases tested |
| `exp`, `exp2`, `log`, `log2`, `log10`, `log1p`, `pow` | at most 1 |
| `erfc` | at most 6 |
| `lgamma` | at most 10; left of -2, where it crosses zero repeatedly, 10 units of 2<sup>-24</sup> where the result is below 1 |
| the others | at most 3.5 |

The figures are measured by `tests/mathlib.rs`, which compiles the header on the host and compares it with double precision,
and checks that the program built for the part computes the same bits.

**Cost.** A function the program does not call takes no space. A function does take `float` arithmetic, so the sizes are
large: on the PIC18F27Q10, a program that calls only `sqrtf` is about 340 words, one that calls only `expf` about 1,300,
`logf` 1,500, `sinf` 1,900 and `powf` 3,600, the arithmetic routines included and shared between the functions. A program
that calls many of them may not fit a smaller part. Of the functions measured, a call takes from about 2,000 instruction cycles (`sqrt`) to
about 37,000 (`pow`). Measured next to XC8 v4.00 with `-Os` (`tools/float-bench/float_bench.py`, 32 arguments), `sqrt`,
`exp`, `log`, `log10`, `pow`, `sin`, `cos` and `tan` each take less flash and less time, and the results of `sin`, `cos`
and `tan` are far more accurate. An argument of `sin`, `cos` or `tan` of 4096 or more, or very close to a multiple of
pi/2, takes a longer route: several times as long, and as accurate.

<!-- check: results ok:1 done:1; expect ok=1 done=1 -->
```c
#include <math.h>
#include <errno.h>
volatile unsigned char ok, done;
volatile float x = 2.0f, minus = -1.0f;

int main(void)
{
    float root = sqrtf(x);
    int near = fabsf(root * root - 2.0f) < 1e-6f;
    float none = sqrtf(minus);
    ok = near && isnan(none) && errno == EDOM && lroundf(10.0f * root) == 14;
    done = 1;
    return 0;
}
```

## 9.10 Time, Signals, the Environment, Wide Characters, Jumps and Complex Numbers

### 9.10.1 `<time.h>`

<!-- check: skip -->
```c
time_t time(time_t *t);                    /* the program defines these three */
clock_t clock(void);
int timespec_get(struct timespec *ts, int base);
double difftime(time_t end, time_t start);
time_t mktime(struct tm *tp);
struct tm *gmtime(const time_t *t);
struct tm *localtime(const time_t *t);
char *asctime(const struct tm *tp);
char *ctime(const time_t *t);
size_t strftime(char *s, size_t max, const char *format, const struct tm *tp);
```

The part has no clock. A program that calls `time` or `clock` defines it, from a timer or a real-time clock, as it defines
`putch`; a call without a definition is `E-UNDEF`. `CLOCKS_PER_SEC` is 1000000, as in XC8, unless the program defines it
before the header.

`time_t` is `unsigned long`, the seconds since 1970-01-01 00:00:00, so it reaches the year 2106. There is one time zone:
`localtime` is `gmtime`, `tm_isdst` is 0, and `%z` and `%Z` of `strftime` write nothing. `mktime` puts fields that are out
of range right, and returns `(time_t)-1` for a time that does not fit. `gmtime`, `localtime`, `asctime` and `ctime` return
static storage.

### 9.10.2 `<signal.h>`

<!-- check: skip -->
```c
void (*signal(int sig, void (*handler)(int)))(int);
int raise(int sig);
```

The signals are `SIGABRT`, `SIGFPE`, `SIGILL`, `SIGINT`, `SIGSEGV` and `SIGTERM`. Nothing on the part sends one (its events
are interrupts, section 5.9): a handler runs when the program calls `raise`, or `abort` for `SIGABRT`. A handler stays in
place after it is called. The default action of every signal is to stop, as `abort` does. `abort` raises the signal in a
file that includes this header; in another file it only stops, and so does a failed `assert`.

### 9.10.3 `<fenv.h>`

Arithmetic rounds to nearest and raises no exception. There is therefore no exception macro, and `FE_TONEAREST` is the only
rounding direction. The functions of C99 7.6 are there for code that calls them: `fetestexcept` returns 0, and `fesetround`
fails for any other direction.

### 9.10.4 `<wchar.h>` and `<wctype.h>`

`wchar_t` is 32 bits (section 5.3.8.5), and `wint_t` is `unsigned int`. There is the "C" locale only: a byte is the wide
character of the same value, a character above 255 cannot be converted (`EILSEQ`), and only the characters of `<ctype.h>`
have a class or another case.

`<wchar.h>` has the copying, comparing and searching functions (`wcs...` and `wmem...`; as in `<string.h>`, a search returns
a `const` pointer), the conversions `btowc`, `wctob`, `mbsinit`, `mbrlen`, `mbrtowc`, `wcrtomb`, `mbsrtowcs` and
`wcsrtombs`, `wcstol`, `wcstoul`, `wcstoll`, `wcstoull`, `wcstof` and `wcstod`, `wcsftime`, and `putwchar`. The number
functions read the white space and then at most 63 characters. The other wide input and output functions work on streams,
which there are none of, and are not provided.

`<wctype.h>` has all of C99 7.25.

### 9.10.5 `<setjmp.h>`

`setjmp(env)` records where it is in `env` and gives 0; `longjmp(env, value)`, called later from that function or one it
calls, returns from that `setjmp` again, which now gives `value`, or 1 when `value` is 0. A `jmp_buf` holds the two stack
positions and the return address, six bytes. The interrupt enable is left as it was. Declare a local that is changed
between the two calls `volatile`, as C requires (C99 7.13.2.1). A `longjmp` to a `jmp_buf` whose function has returned
is undefined.

Two uses are refused with `E-UNSUPPORTED`: `setjmp` in a recursive function, and either of them in an interrupt function
or one it calls. `longjmp` may leave a recursion.

<!-- check: results ok:1 done:1; expect ok=1 -->
```c
#include <setjmp.h>

volatile char ok, done;
static jmp_buf failed;

static void check(int n)
{
    if (n > 3)
        longjmp(failed, n);
}

int main(void)
{
    volatile int i = 0;
    int why = setjmp(failed);
    if (why == 0)
        for (;;)
            check(++i);
    ok = why == 4 && i == 4;
    done = 1;
    return 0;
}
```

### 9.10.6 `<complex.h>`

`float _Complex` is eight bytes, the real part first. `double _Complex` and `long double _Complex` are other types with the
same representation: the diagnostics and `_Generic` tell the three apart, and the code is the same. They have `+ - * /`,
`==`, `!=`, `!`, `?:` and compound assignment, and an operation gives the type of the higher rank. A real operand stays
real, so `z * 2.0f` multiplies the two parts and nothing else. Converting a real number gives a zero imaginary part;
converting a complex number to a real type keeps the real part.

The header has `complex`, `I`, `_Complex_I`, `CMPLX`, `CMPLXF`, `CMPLXL` and the functions of C99 7.3: `creal`, `cimag`,
`cabs`, `carg`, `conj`, `cproj`, `cexp`, `clog`, `csqrt`, `cpow`, `csin`, `ccos`, `ctan`, `casin`, `cacos`, `catan`,
`csinh`, `ccosh`, `ctanh`, `casinh`, `cacosh`, `catanh`. The plain names take and give `double _Complex` or `double`, and
those ending in `f` and `l` the `float` and `long double` ones, running the same code. `CMPLXF(x, y)`, `CMPLX` and
`CMPLXL` make the three types; `I` is a `float _Complex`. It includes
`<math.h>`, which does the work, so it declares those names too. `CMPLX` and `I` are constants, and may initialise a
static object.

* A `const` complex object is kept in RAM, as a `long long` is.
* The address of a function that takes or returns a complex number cannot be taken, as with structures.
* `printf` has no format for a complex number: print `creal(z)` and `cimag(z)`.
* There is no `_Imaginary`.
* The functions are large. A program that uses all of them does not fit a part with 16K words of program memory.

<!-- check: results ok:1 done:1; expect ok=1 -->
```c
#include <complex.h>

volatile char ok, done;
volatile float x = 3.0f, y = 4.0f;

int main(void)
{
    float complex z = CMPLX(x, y);
    ok = cabs(z) == 5.0f && z * conj(z) == 25.0f;
    done = 1;
    return 0;
}
```

## 9.11 Index

| Name | Header | Section |
|---|---|---|
| `abort` | `<stdlib.h>` | 9.5.6 |
| `abs` | `<stdlib.h>` | 9.5.1 |
| `assert`, `static_assert` | `<assert.h>` | 9.8.10 |
| `ckd_add`, `ckd_sub`, `ckd_mul` | `<stdckdint.h>` | 9.8.13 |
| `atof`, `atoi`, `atol`, `atoll` | `<stdlib.h>` | 9.5.2 |
| `bsearch` | `<stdlib.h>` | 9.5.5 |
| `CLRWDT` | `<cpic.h>` | 9.7.1 |
| `_delay` | `<cpic.h>` | 9.7.11, 5.2.9 |
| `eeprom_read`, `eeprom_write`, `EEPROM_READ`, `EEPROM_WRITE` | `<cpic_eeprom.h>` | 9.7.12, 5.4.6 |
| `__EEPROM_DATA`, `_EEPROMSIZE` | `<cpic.h>` | 9.7.13, 5.4.6 |
| `di`, `ei` | `<cpic.h>` | 9.7.4, 9.7.6, 5.9.6 |
| `di_save`, `ei_restore` | `<cpic.h>` | 9.7.5 |
| `div`, `ldiv`, `lldiv` | `<stdlib.h>` | 9.5.1 |
| `__delay_ms`, `__delay_us` | `<cpic.h>` | 9.7.2, 9.7.3, 5.2.9 |
| `exit` | `<stdlib.h>` | 9.5.6 |
| `isalnum` ... `isxdigit` | `<ctype.h>` | 9.3 |
| `itoa`, `ltoa`, `utoa`, `ultoa` | `<stdlib.h>` | 9.5.3 |
| `labs`, `llabs` | `<stdlib.h>` | 9.5.1 |
| `acos` ... `trunc`, `errno` | `<math.h>`, `<errno.h>` | 9.9 |
| `imaxabs`, `imaxdiv`, `strtoimax`, `strtoumax`, the `PRI` macros | `<inttypes.h>` | 9.8.7 |
| `malloc`, `calloc`, `realloc`, `free` | `<stdlib.h>` | 9.5.7 |
| `memalignment` | `<stdlib.h>` | 9.5 |
| `memccpy` | `<string.h>` | 9.4.1 |
| `memchr`, `memcmp`, `memcpy`, `memmove`, `memset` | `<string.h>` | 9.4 |
| `memset_explicit` | `<string.h>` | 9.4.4 |
| `setlocale`, `localeconv` | `<locale.h>` | 9.8.8 |
| `NOP` | `<cpic.h>` | 9.7.7 |
| `offsetof` | `<stddef.h>` | 9.8.2 |
| `printf` | `<stdio.h>` | 9.6.3 |
| `putch` | written by the program | 9.6.1 |
| `putchar`, `puts` | `<stdio.h>` | 9.6.2 |
| `qsort` | `<stdlib.h>` | 9.5.5 |
| `rand`, `srand` | `<stdlib.h>` | 9.5.4 |
| `RESET`, `SLEEP` | `<cpic.h>` | 9.7.8, 9.7.9 |
| `snprintf`, `sprintf` | `<stdio.h>` | 9.6.3 |
| `signal`, `raise` | `<signal.h>` | 9.10.2 |
| `stdc_count_ones`, `stdc_bit_width` and the other `stdc_` operations | `<stdbit.h>` | 9.8.11 |
| `strftime`, `mktime`, `gmtime`, `localtime`, `asctime`, `ctime`, `difftime` | `<time.h>` | 9.10.1 |
| `strcat`, `strncat`, `strcpy`, `strncpy` | `<string.h>` | 9.4.1 |
| `strchr`, `strrchr`, `strstr`, `strlen` | `<string.h>` | 9.4.3 |
| `strcmp`, `strncmp` | `<string.h>` | 9.4.2 |
| `strcoll`, `strcspn`, `strerror`, `strpbrk`, `strspn`, `strtok`, `strxfrm` | `<string.h>` | 9.4.5 |
| `strtof`, `strtod`, `strtol`, `strtoll`, `strtoul`, `strtoull` | `<stdlib.h>` | 9.5.2 |
| `tolower`, `toupper` | `<ctype.h>` | 9.3 |
| `unreachable` | `<stddef.h>` | 9.8.2 |
| `va_arg`, `va_copy`, `va_end`, `va_start` | `<stdarg.h>` | 9.8.1, 5.8.5 |
| `vprintf`, `vsnprintf`, `vsprintf` | `<stdio.h>` | 9.6.5 |
| `setjmp`, `longjmp` | `<setjmp.h>` | 9.10.5 |
| `cabs` ... `ctanh`, `creal`, `cimag`, `CMPLX`, `I` | `<complex.h>` | 9.10.6 |
