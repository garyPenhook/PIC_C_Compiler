# Appendix F. C11 and C23 Support

Part of the [cpic C Compiler User's Guide](../MANUAL.md).

This appendix says, feature by feature, what the C11 and C23 standards ask and what `cpic` does about it. Section 5.1 gives
the summary and [`CONFORMANCE.md`](../CONFORMANCE.md) goes through C99 and C11 clause by clause; this is the place to look
when the question is "does `cpic` have *this* feature of *this* standard?". Every row was checked by compiling a program that
uses the feature, with `-std=c11` and with `-std=c23`, and the examples at the end are compiled by the test suite
(section 1.1.3).

The C11 text is ISO/IEC 9899:2011. For C23 the text is N3220, the public draft of ISO/IEC 9899:2024, with Jens Gustedt's
*Modern C* (third edition) for how each feature is meant to be used. The plan for the rest of C23 is
[`C23_PLAN.md`](../C23_PLAN.md).

| Status | Meaning |
|---|---|
| **Supported** | works as the standard says, within the limits of section F.5 |
| **Partly** | works for the cases the row names; the rest is said in the row |
| **Refused** | rejected with the diagnostic named; nothing is compiled as something else |
| **Not provided** | a library name that is not declared: using it is `E-DECL` or `E-UNDEF`, or the header is not found (`E-PP-INCLUDE`) |
| **Not claimed** | the standard asks for it, `cpic` does something close, and the difference is in the row |

## F.1 Choosing a standard

`-std=c99`, `-std=c11` and `-std=c23` select the standard (section 4.6.2). **C11 is the default and stays the default**: a
program is read as C23 only when it says `-std=c23`.

| | `-std=c99` | `-std=c11` (default) | `-std=c23` |
|---|---|---|---|
| `__STDC_VERSION__` | `199901L` | `201112L` | `202311L` |
| `__STDC_HOSTED__` | 0 | 0 | 0 |
| `__STDC_NO_ATOMICS__`, `__STDC_NO_THREADS__`, `__STDC_NO_VLA__` | not defined | 1 | 1 |
| `__STDC_UTF_16__`, `__STDC_UTF_32__` | not defined | 1 | 1 |
| `__STDC_EMBED_NOT_FOUND__`, `_FOUND__`, `_EMPTY__` | not defined | not defined | 0, 1, 2 |

C99 and C11 accept the same language, so the C11 keywords are accepted with `-std=c99` too. A feature that only C23 has is
read only with `-std=c23`, with three kinds of exception that this appendix marks "in every mode": a feature that had
been accepted as an extension before C23 and whose acceptance has not changed (binary constants, `#elifdef`, `#warning`,
`{}` as an initialiser, an unnamed parameter in a definition, a label at the end of a block, `_Static_assert` with no
message), `__VA_OPT__`-like additions that cannot change the meaning of a C11 program because C11 gave them none, and the
letters beyond ASCII in identifiers.

A program that builds under C11 builds the same under C23, except for these differences:

| What | C11 | C23 |
|---|---|---|
| `bool`, `true`, `false`, `alignas`, `alignof`, `static_assert`, `nullptr`, `typeof`, `typeof_unqual`, `constexpr` | ordinary names | keywords: a program that names something `bool` or `true` no longer builds |
| `int f();` | a function whose parameters are not given: `f(1)` is an error only because no prototype is in scope (`E-ARGS`) | a function with no parameters, as `int f(void);`; `f(1)` is an error |
| `<stdbool.h>`, `<stdalign.h>` | define `bool`, `true`, `false`, `alignas`, `alignof` as macros | define only `__bool_true_false_are_defined` and `__alignas_is_defined` and the like: the words are keywords |
| `true` in an `#if` | an identifier, so 0 | 1 |
| A second definition of a `struct` or `union` with the same tag in a scope | `E-DECL` | the same type, if its members are the same; the same holds in an inner scope: pointers to the two convert, and with other members it is an error |
| `va_start(ap, last)` | two arguments | `va_start(ap)` too; a second argument is not used |
| `1'000`, `u8'a'`, `[[attribute]]`, `#embed`, `__has_include`, `__VA_OPT__`, `(static int){0}`, `int a[n] = {}` | refused | accepted (sections F.3 to F.4) |
| `u8"..."` | `char[]` | `char8_t[]`, which is `unsigned char[]` |

## F.2 C11

Of the language that C11 added to C99, and of the library, this is what `cpic` has.

### F.2.1 The language of C11

| Feature (clause) | Status | Notes |
|---|---|---|
| `_Static_assert` (6.7.10) | Supported | at file scope, in a block and among the members of a structure; the message is optional here, as in C23 |
| `_Generic` (6.5.1.1) | Supported | `char` and `unsigned char` are one type, `short` and `int` are one, and `float`, `double` and `long double` are one (section 5.3), so two associations of such types are `E-GENERIC` |
| `_Alignas`, `_Alignof`, `<stdalign.h>` (6.7.5, 6.5.3.4) | Partly | `_Alignof` is 1 for every type on the PIC18; `_Alignas(0)`, `_Alignas(1)` and `_Alignas(type)` are accepted, and a larger alignment is `E-UNSUPPORTED`, since data is never aligned |
| `_Noreturn`, `<stdnoreturn.h>` (6.7.4) | Supported | accepted and not checked: a `_Noreturn` function that returns simply returns |
| Anonymous structures and unions (6.7.2.1) | Supported | |
| `_Atomic`, `<stdatomic.h>` (6.7.2.4, 7.17) | Refused | `E-UNSUPPORTED`; `__STDC_NO_ATOMICS__` is 1 |
| `_Thread_local`, `<threads.h>` (6.7.1, 7.26) | Refused | `E-UNSUPPORTED`; `__STDC_NO_THREADS__` is 1 |
| `u8""`, `u""`, `U""`, `u''`, `U''` (6.4.4.4, 6.4.5) | Supported | the elements of `u` and `U` are 2 and 4 bytes; `u8` is a narrow string; `u8'a'` needs C23 |
| `<uchar.h>` (7.28) | Partly | `char16_t` and `char32_t` only; `mbrtoc16`, `c16rtomb`, `mbrtoc32` and `c32rtomb` are not provided |
| `max_align_t` (7.19) | Supported | `char` |
| Complex arithmetic (7.3, 6.2.5) | Partly | `_Complex` of `float`, `double` and `long double`, which are one type; `CMPLX`; `<complex.h>` and `<tgmath.h>` for it. `_Imaginary` is `E-UNSUPPORTED` (it is optional) |
| Variable length arrays (6.7.6.2) | Supported | optional in C11, and supported with the limits of section 5.3.9; `__STDC_NO_VLA__` stays 1 because the arrays live in a pool |
| Anonymous `struct` in a `union`, `_Static_assert` in a structure | Supported | |
| `<stdio.h>` `gets` | Not provided | removed by C11 |
| `quick_exit`, `at_quick_exit`, `aligned_alloc` (7.22) | Not provided | |
| `timespec_get` (7.27.2.5) | Not provided | declared in `<time.h>` but not defined: a call is `E-UNDEF`; the program supplies the clock (section 9.10.1) |
| Annex K, bounds-checking interfaces | Not provided | `__STDC_LIB_EXT1__` is not defined |
| Annex F, G (IEEE 754, complex) | Not claimed | `double` is IEEE single precision (section 5.3.2), so `__STDC_IEC_559__` is not defined |

### F.2.2 What C99 had that C11 keeps

| Feature | Status | Notes |
|---|---|---|
| `long long` (64 bits), `unsigned long long`, `<stdint.h>` types | Supported | section 5.3.3 |
| `_Bool`, `<stdbool.h>` | Supported | |
| Compound literals, designated initialisers, flexible array members | Supported | |
| Variable length arrays and variably modified types | Supported | section 5.3.9 |
| `restrict`, `inline` | Supported | accepted; the optimiser decides what to inline (section 5.8.6) |
| `//` comments, declarations after statements, `for (int i = ...)` | Supported | |
| `__func__`, `_Pragma`, variadic macros, `__VA_ARGS__` | Supported | `, ## __VA_ARGS__` is accepted as well, as in GCC |
| `<complex.h>`, `<tgmath.h>`, `<fenv.h>`, `<inttypes.h>`, `<wchar.h>`, `<wctype.h>` | Supported | section 9.10 |
| `<setjmp.h>`, `<signal.h>`, `<time.h>`, `<locale.h>` | Supported | the "C" locale only |
| `printf` with `%lld`, `%a` | Partly | `%lld` yes; `%a` is `E-UNSUPPORTED` |
| Hexadecimal floating constants, `0x1.8p3` | Supported | rounded once to binary32; a constant without the `p` exponent is `E-SYNTAX` |
| Function pointers to a variadic function, called through the pointer | Refused | `E-UNSUPPORTED` |
| A `case` label inside a statement nested in the `switch` (Duff's device) | Refused | `E-UNSUPPORTED` |
| K&R function definitions `int f(a) int a; {...}` | Refused | `E-SYNTAX`; obsolescent since C89 and removed by C23 |
| `float` and `double` are the same single-precision type | Not claimed | `DBL_DIG` is 6 where the standard asks 10 (section 5.3.2) |

## F.3 C23: the language

### F.3.1 Keywords and types

| Feature (clause) | Status | Notes |
|---|---|---|
| `bool`, `true`, `false` (6.4.1, 6.4.4.5) | Supported | the type of `true` is `bool`; no header needed |
| `alignas`, `alignof`, `static_assert` as keywords (6.4.1) | Supported | the same as `_Alignas`, `_Alignof` and `_Static_assert` |
| `thread_local` (6.7.1) | Refused | `E-UNSUPPORTED`; threads are not provided |
| `nullptr`, `nullptr_t` (6.4.4.6, 7.21) | Supported | `nullptr_t` is a type of its own, 16 bits wide, in `<stddef.h>`. `nullptr` converts to any pointer type and to `bool`; nothing else converts to `nullptr_t`, and an explicit cast of it to an integer is not accepted. `_Generic` tells it from `void *` |
| `typeof`, `typeof_unqual` (6.7.3.6) | Partly | of a type name or an expression, which is not evaluated; usable wherever a type is, including casts, `sizeof`, `_Generic` and declarations in macros. `typeof` keeps the qualifiers of an object, `typeof_unqual` drops them; `typeof(f)` is the type of the function. A variable length array type is `E-UNSUPPORTED`. Under C11 both are ordinary names |
| `auto` as type inference (6.7.10) | Partly | `auto x = e;` takes the type of `e` after lvalue conversion: an array or function becomes a pointer, and top-level qualifiers are dropped. It comes with `static`, `register` and `const`, and works in a `for` and in a macro. Each name has a plain declarator and one expression initialiser, and one declaration may name several (`auto a = 1, b = 2;`) when their types agree: `auto a = 1, b = 2.0f;` is `E-DECL`. `auto *p`, `auto x;`, `auto x = {1};` and a parameter are `E-DECL` or `E-SYNTAX`. Under C11 it is `E-SYNTAX`: no implicit `int` |
| `constexpr` objects (6.7.2) | Partly | an object of an integer, `bool`, floating or pointer type, or an array or structure of them: `const`, internal linkage at file scope, and its value is a constant expression, so it sizes an array, labels a `case`, gives an enumerator its value and stands in `static_assert` (it is not seen by `#if`); its address can be taken. The initialiser must be a constant that the type holds exactly: `constexpr unsigned char c = 256;`, `constexpr unsigned u = 3.5;` and `constexpr float f = 16777217;` are `E-CONST`; a pointer may only be null. Goes with `static`, `register` and `auto` (`constexpr auto x = 1;`). An array or structure takes a braced initialiser (designators, brace elision, `{}` and a string for a `char` array as usual; a nested designator such as `.a.b =` is `E-UNSUPPORTED`) in which every scalar is such a constant, a bit-field member too: `constexpr unsigned char t[2] = {1, 256};` is `E-CONST`. `s.m` of a `constexpr` structure is a constant, so `int a[s.n];` and `case s.n:` work; an element of an array is not one, as in C23. `(constexpr T){...}` is a `const` compound literal with the same checks, static at file scope or with `static`, so `&(constexpr struct S){...}` is an address constant; `constexpr` in a cast or `sizeof` is `E-SYNTAX`. A `long long` or complex object is `E-UNSUPPORTED`; `volatile`, `extern`, `typedef`, a parameter and no initialiser are errors |
| `_BitInt(N)`, the `wb` and `uwb` suffixes (6.2.5.2, 6.4.4.1) | Partly | N from 1 (2 if signed) to 32: `BITINT_MAXWIDTH` in `<limits.h>` is 32, where C23 asks at least 64, and `_BitInt(33)` is `E-UNSUPPORTED`. It is held in 1, 2, 3 or 4 bytes, is never promoted, wraps at N bits, and is a type of its own for `_Generic`; of two operands the wider decides the type (a standard type of equal width wins). Works in arithmetic, shifts, comparisons, `++`, compound assignment, conversions, parameters, arrays, members, `switch`, `constexpr`, `auto`, `typeof`. `5wb` is the signed type just wide enough with its sign bit, `5uwb` the unsigned one. A bit-field of the type is at most N bits wide (`unsigned _BitInt(3) a : 3;`), and a read of it is a `_BitInt` of its own width; wider than N is `E-TYPE`. There is no `printf` conversion for it (ADR 0013) |
| `char8_t` (7.30) | Supported | `unsigned char`, in `<uchar.h>`; the type of `u8'a'` and of the elements of `u8""` |
| An enumeration with a fixed type, `enum E : unsigned char` (6.7.3.3) | Supported | any integer type except `bool`; also `enum E : T;` followed by the definition, and an anonymous enumeration. The enumeration and its constants have that type, and a value that does not fit it is `E-CONST`. A `: width` after a tag is still a bit-field |
| Enumeration constants that do not fit `int` (6.7.3.3) | Supported | under C23 a plain enumeration with a value beyond 16 bits is `long` (or `unsigned long`) and so are its constants, up to 4294967295; under C11 the value is cut to 16 bits with `W-OVERFLOW`. Otherwise the size is the smallest of the types of section 5.3.10 |
| Decimal floating types, `_Decimal32` (6.2.5) | Refused | `E-SYNTAX`; optional, and not planned |
| Variably modified types, now required (6.7.6.2) | Supported | section 5.3.9 |

### F.3.2 Constants and literals

| Feature (clause) | Status | Notes |
|---|---|---|
| Binary constants `0b101`, `0B101` (6.4.4.1) | Supported | in every mode |
| Digit separators `1'000'000`, `0x1'F` (6.4.4.1) | Supported | the separator is between two digits and is not part of the value; `#` stringifies a constant as written. Under C11 a separator is `E-LEX` |
| `u8'a'` (6.4.4.4) | Supported | type `char8_t`; a character that needs several UTF-8 units is `E-LEX` |
| `u8"..."` of type `char8_t[]` (6.4.5) | Supported | an array of `unsigned char`, as is a `u8` string joined to a plain one; with `-fsigned-char` it is not an array of `char` |
| Hexadecimal floating constants | Supported | as in C99 |
| Letters beyond ASCII in identifiers, as UTF-8 or `\u00e9` (6.4.3, UAX #31) | Supported | in every mode. The letters are those of `XID_Start` and `XID_Continue`, and a name has one meaning however it is spelt. The compiler names things in ASCII, so such a letter is `__u00E9_` in `__func__`, in `#x` and in the map file; diagnostics show it as written. Normalization Form C is not checked |

### F.3.3 Declarations

| Feature (clause) | Status | Notes |
|---|---|---|
| `{}` as an initialiser (6.7.11) | Supported | for every object, in every mode; `int a[n] = {}` for a variable length array needs C23 and is the only initialiser such an array may have |
| `int f()` is `int f(void)` (6.7.7.4) | Supported | `-std=c23` only |
| `void f(...)`, no named parameter (6.7.7.4) | Supported | `-std=c23` only; under C11 it is `E-DECL` |
| `va_start(ap)` with no second argument, and any second argument not used (7.16.1.4) | Supported | `-std=c23` only |
| An unnamed parameter in a function definition (6.9.1) | Supported | in every mode |
| A label before a declaration, or at the end of a block (6.8.2) | Supported | before a declaration under C23 only; at the end of a block in every mode |
| `static_assert` and `_Static_assert` with no message (6.7.11) | Supported | in every mode |
| A storage class in a compound literal, `(static int){0}` (6.5.3.6) | Partly | `static`, `register` and `constexpr` (see the `constexpr` row), alone or together. A `static` literal is one object that keeps its value from visit to visit; the address of a `register` one is refused (`E-LVALUE`). `extern`, `typedef`, `auto` and `thread_local` are `E-SYNTAX`. In a cast or `sizeof` a storage class is refused |
| A `struct` or `union` defined again with the same members (6.7.3.4, 6.2.7) | Partly | in the same scope it is the first type. Defined again in an inner scope it is a type of its own, but pointers to the two convert when the members are the same (`_Generic` still tells them apart) |
| Attributes `[[...]]` (6.7.13) | Partly | see section F.3.4 |

### F.3.4 Attributes

`[[...]]` is read everywhere C23 allows it: before a declaration, a statement or a label; after a type specifier, after a
`*`, after the name in a declarator, after array brackets and after a parameter list; after `struct`, `union` or `enum` and
after its tag; after an enumeration constant; and in a parameter. An attribute is `name`, `__name__`, `prefix::name` or
any of these with arguments in brackets that pair up, and `[[ ]]` may be empty. Only `noreturn`, `deprecated` and `nodiscard` do anything; every other
attribute is read and ignored, as 6.7.13.1 allows.

| Attribute | `__has_c_attribute` | What `cpic` does |
|---|---|---|
| `noreturn` | `202202L` | applied, as `_Noreturn` is |
| `maybe_unused` | `201904L` | nothing: no unused-name warning exists to silence |
| `fallthrough` | `201910L` | nothing: no fall-through warning exists to silence |
| `deprecated` | `201904L` | a use of a function or object warns, `W-DEPRECATED`, with the message if there is one; on a type, `typedef`, member or enumerator it is read and ignored |
| `nodiscard` | `202003L` | a call of a function as a statement warns, `W-NODISCARD`; `(void)f();` does not. On a type it is read and ignored |
| `unsequenced`, `reproducible` | 0 | read and ignored |
| any `prefix::name` (`gnu::unused`, ...) | 0 | read and ignored |

## F.4 C23: the preprocessor and the library

### F.4.1 The preprocessor

| Feature (clause) | Status | Notes |
|---|---|---|
| `#elifdef`, `#elifndef` (6.10.2) | Supported | in every mode |
| `#warning` (6.10.7) | Supported | `W-PP-WARNING`, in every mode |
| `__has_include("x")`, `__has_include(<x>)` (6.10.2) | Supported | also from a macro, and a macro that `#if` expands may produce it; found by `#ifdef` and `defined` |
| `__has_c_attribute` (6.10.2) | Supported | the values of section F.3.4 |
| `#embed` with `limit`, `prefix`, `suffix` and `if_empty` (6.10.3) | Supported | also as `__limit__` and so on. The file becomes a list of integer constants, one token per byte and per comma; a file of 64 KB takes about 0.7 s to compile. A parameter with a prefix, `vendor::name`, is refused |
| `__has_embed` and `__STDC_EMBED_NOT_FOUND__`, `_FOUND__`, `_EMPTY__` (6.10.3) | Supported | 0 for a missing file or a parameter not known, 2 for an empty resource, 1 otherwise |
| `__VA_OPT__` (6.10.5.4) | Supported | with `#__VA_OPT__(...)` and `##` next to it; only in a variadic macro |
| `true` and `false` in `#if` (6.10.2) | Supported | `true` is 1 |
| `#pragma STDC` lines | Supported | ignored |

### F.4.2 The library

| Feature (clause) | Status | Notes |
|---|---|---|
| `<stdbool.h>`, `<stdalign.h>` without macros for the keywords (7.18, 7.15) | Supported | `-std=c23` only |
| `<stddef.h>`: `nullptr_t` | Supported | |
| `<stddef.h>`: `unreachable` (7.21) | Supported | `-std=c23` only; a program that reaches it loops forever; `exec::conf23_memalign` |
| `<uchar.h>`: `char8_t` (7.30) | Supported | |
| `<stdbit.h>` (7.18) | Built in, in C: all operations for `unsigned char`, `short`/`int`, `long` and `long long`, and the type-generic macros (not for bit-precise integers) | `exec::conf23_stdbit` |
| `<stdckdint.h>` (7.20) | Supported | `-std=c23` only (the header is an error under C11); `ckd_add`, `ckd_sub`, `ckd_mul` for any integer types but `bool`, plain `char` and bit-precise ones, each argument evaluated once; written in C with `typeof` and `_Generic`, with the arithmetic done in 16, 32 or 64 bits as the operand and result sizes need; `exec::conf23_ckdint` |
| `<string.h>`: `memchr`, `strchr`, `strpbrk`, `strrchr`, `strstr` keep the `const` of the argument (7.26.5) | Supported | `-std=c23` only, as macros; `exec::conf23_strconst` |
| `<string.h>`: `memccpy`, `memset_explicit` | Supported, under every `-std` | `exec::conf23_string` |
| `<string.h>`: `strdup`, `strndup` | Not provided | Need the heap; not asked of a freestanding implementation |
| `<stdlib.h>`: `memalignment` | Supported | `exec::conf23_memalign` |
| `<stdlib.h>`: `free_sized`, `free_aligned_sized` | Not provided | |
| The `*_WIDTH` macros in `<limits.h>` and `<stdint.h>` (5.2.4.2.1, 7.22.2) | Supported | `-std=c23` only; `exec::conf23_widths` |
| `BITINT_MAXWIDTH` in `<limits.h>` (5.2.4.2.1) | Partly | 32, where C23 asks at least 64 |
| `<float.h>`: `FLT_NORM_MAX`, `FLT_IS_IEC_60559` and the other new macros (5.2.4.2.2) | Supported | `-std=c23` only. `FLT_IS_IEC_60559` is 0 (a result too small is zero, not subnormal); `FLT_SNAN` is not defined, as no signalling NaN exists |
| `<math.h>` of C23: `fmaximum`, `exp10`, `sinpi` and the rest | Not provided | |
| `printf` `%b`, `%B`, `%wN`, `%wfN` | Refused | `E-UNSUPPORTED` |
| `__STDC_VERSION_STDDEF_H__` and the like (7.1.2) | Supported | `202311L` in each of the headers the standard names that this library has, `-std=c23` only |

## F.5 What is not claimed

* **Conformance to C23 is not claimed.** `double` is IEEE single precision, so `<float.h>` gives `DBL_DIG` 6 where C23
  asks 10 (5.2.4.2.2); there is no 64-bit `double`. What `cpic` offers is the
  features of this appendix, no more.
* **The conditional features are not planned:** decimal floating types, `_Atomic`, threads, Annex F and Annex G's rules,
  Annex K.
* **`char` is unsigned**, and is the same type as `unsigned char` to `_Generic`, as in XC8 (section 5.3.1); choices like
  this are in chapter 11 and [`DIALECT.md`](../DIALECT.md).

## F.6 Examples

Each is built with `-std=c23`, so each is a program of the standard the title names.

A `bool`, `nullptr` and an attribute:

<!-- check: args -std=c23 -->
```c
#include <stddef.h>

[[maybe_unused]] static bool ready = true;
int *none = nullptr;
nullptr_t nothing = nullptr;

[[noreturn]] void stop(void) { for (;;) { } }

int main(void)
{
    if (none != nullptr || nothing || !ready)
        stop();
    return 0;
}
```

Digit separators, binary constants and `u8` literals:

<!-- check: args -std=c23; results ok:1 done:1; expect ok=1 done=1 -->
```c
#include <uchar.h>

volatile unsigned char ok, done;

int main(void)
{
    static const unsigned char tab[] = u8"é";
    const long big = 1'000'000L;
    const int mask = 0b1010'0101;
    char8_t a = u8'a';

    ok = big == 1000000L && mask == 0xA5 && a == 97 && sizeof tab == 3;
    done = 1;
    return 0;
}
```

Names that are not ASCII:

<!-- check: args -std=c23 -->
```c
int π = 3;
static int größe(int ä) { return ä * π; }

int main(void)
{
    return größe(2) - 6;
}
```

`#embed`, `__has_include` and `__VA_OPT__`. The program embeds the first four bytes of its own source file (which the test begins with `//`):

<!-- check: args -std=c23; results ok:1 done:1; expect ok=1 done=1 -->
```c
#if !__has_include("example.c") || __has_include("no-such-file.h")
#error "__has_include is wrong"
#endif

#define SUM(first, ...) (first __VA_OPT__(+ (__VA_ARGS__)))

static const unsigned char head[] = {
#embed "example.c" limit(4)
};

volatile unsigned char ok, done;

int main(void)
{
    ok = sizeof head == 4 && head[0] == '/' && head[1] == '/' && SUM(1) == 1 && SUM(1, 2) == 3;
    done = 1;
    return 0;
}
```

Variable arguments with no second argument to `va_start`, and a function that has only `...`:

<!-- check: args -std=c23 -->
```c
#include <stdarg.h>

static int first(...)
{
    va_list ap;
    va_start(ap);
    int v = va_arg(ap, int);
    va_end(ap);
    return v;
}

int main(void)
{
    return first(7) - 7;
}
```

A variable length array that starts zeroed, and a compound literal that keeps its value:

<!-- check: args -std=c23 -->
```c
static int zeroed(unsigned n)
{
    unsigned char a[n] = {};
    unsigned s = 0;
    for (unsigned i = 0; i < n; i++)
        s += a[i];
    return (int)s;
}

static int counter(void)
{
    int *p = &(static int){ 10 };
    return ++*p;
}

int main(void)
{
    return zeroed(5) + counter() - 11;
}
```

A structure defined twice, as a header included twice would:

<!-- check: args -std=c23 -->
```c
struct point { int x, y; };
struct point { int x, y; };

int main(void)
{
    struct point p = { 1, 2 };
    return p.x + p.y - 3;
}
```

`typeof` and `typeof_unqual`:

<!-- check: args -std=c23 -->
```c
#define SWAP(a, b) do { typeof(a) t_ = (a); (a) = (b); (b) = t_; } while (0)

const int fixed = 6;

int main(void)
{
    int x = 1, y = 2;
    typeof_unqual(fixed) copy = fixed;   /* an int that can be changed */
    typeof(fixed) *p = &fixed;           /* a pointer to const int */
    SWAP(x, y);
    copy++;
    return x + y + copy - 10 - (*p - 6);
}
```

`auto`:

<!-- check: args -std=c23 -->
```c
#define SWAP(X, Y) do { auto const p1 = &(X); auto const p2 = &(Y); auto tmp = *p1; *p1 = *p2; *p2 = tmp; } while (0)

int main(void)
{
    int x = 1, y = 2, sum = 0;
    auto big = 70000L;                   /* long */
    int table[3] = { 1, 2, 3 };
    auto first = table;                  /* int *, as an array becomes a pointer */
    SWAP(x, y);
    for (auto i = 0; i < 3; i++)
        sum += first[i];
    return x + y + sum - 9 - (int)(big - 70000L);
}
```

An enumeration with a type of its own:

<!-- check: args -std=c23 -->
```c
enum colour : unsigned char { RED, GREEN, BLUE = 200 };
enum address : long { LOW = 70000, HIGH = 140000 };
enum shade : short;                     /* declared first, defined later */
enum shade : short { DARK = -2, LIGHT = 2 };

_Static_assert(sizeof(enum colour) == 1 && sizeof(BLUE) == 1, "one byte");
_Static_assert(sizeof(enum address) == 4 && sizeof(HIGH) == 4, "four bytes");

int main(void)
{
    enum shade s = DARK;
    return s + 2 + (int)(HIGH - LOW - 70000L);
}
```

`constexpr`:

<!-- check: args -std=c23 -->
```c
constexpr int rows = 3;
constexpr unsigned char top = 255;
constexpr float half = 0.5f;
enum { cells = rows * 4 };

static char grid[rows][4];              /* a constant, so it sizes an array */

int main(void)
{
    switch (rows) {
    case 3: return sizeof grid - cells + (int)(half * 2) - 1 + (top - 255);
    default: return 1;
    }
}
```

Bit-precise integers:

<!-- check: args -std=c23; results ok:1 done:1; expect ok=1 done=1 -->
```c
#include <limits.h>

typedef unsigned _BitInt(3) u3;

volatile unsigned char ok, done;

int main(void)
{
    u3 a = 7;
    a = a + 1;                          /* not promoted: wraps at 3 bits */
    _BitInt(5) s = 15;
    s++;                                /* -16 */
    ok = a == 0 && s == -16 && sizeof(u3) == 1 && sizeof(300uwb) == 2 && BITINT_MAXWIDTH == 32
        && _Generic(a + a, u3: 1, default: 0);
    done = 1;
    return 0;
}
```

What is refused is refused with a message. A `_BitInt` wider than 32 bits:

<!-- check: args -std=c23; error E-UNSUPPORTED -->
```c
_BitInt(33) wide = 3;
```

Arrays, structures and compound literals:

<!-- check: args -std=c23 -->
```c
struct point { int x, y; };
constexpr struct point origin = { .y = 7 };
constexpr unsigned char ramp[4] = { 1, 2, 4, 8 };

static int cells[origin.y];             /* s.m of a constexpr structure is a constant */
static const struct point *const home = &(constexpr struct point){ 3, 4 };

int main(void)
{
    return sizeof cells / sizeof cells[0] - 7 + ramp[3] - 8 + home->x - 3;
}
```

A `constexpr` initialiser that the type cannot hold exactly:

<!-- check: args -std=c23; error E-CONST -->
```c
constexpr unsigned char too_big = 256;
```

A feature of C23 under C11 is an error:

<!-- check: error E-LEX -->
```c
int big = 1'000;
```
