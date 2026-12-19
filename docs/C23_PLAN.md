# Plan: C23

The aim is C23 as a freestanding implementation, selected with `-std=c23`, on the three targets. C11 stays the default until
the whole of the plan is done, and a C99 or C11 program must compile to the same code as before.

The requirements below are from N3220, the public draft of ISO/IEC 9899:2024 (kept in `docs/standards/`, which is not in
the repository: <https://www.open-std.org/jtc1/sc22/wg14/www/docs/n3220.pdf>). Clause numbers are that draft's. Annex M.2
lists the changes from C17.

For how the features are meant to be used, with examples, see Jens Gustedt, *Modern C*, third edition (Manning, 2025),
which covers C23. The maintainer's copy is a personal one and is not in the repository. Where the book and N3220 differ,
N3220 decides. Sections that bear on this plan:

| Feature | *Modern C* |
|---|---|
| enumerations; `constexpr`; `_BitInt` | 5.6.2; 5.6.5; 5.7.7 |
| array length, VLAs | 6.1.3 |
| attributes; `unsequenced` and `reproducible` | 10.2; 16.3 |
| variadic macros, `__VA_OPT__` | 17.4, 17.5 |
| `typeof`, `auto` | 18.3 |

## `double` stays 32-bit: no claim of conformance

`<float.h>` must give `DBL_DIG` of at least 10 and `DBL_EPSILON` of at most 1E-9 (5.2.5.3.3). cpic's `double` is IEEE
single precision (as XC8's is), so `DBL_DIG` is 6. This was already so under C99 and C11, and `CONFORMANCE.md` records it.

Decided on 2026-12-14: there will be no 64-bit `double`. An 8-bit program rarely needs one, and scaled integers usually
serve better where `float` falls short, while it would take a second soft-float library, `<math.h>` and formatted output,
and twice the RAM for every value. cpic offers C23's features and does not claim to conform; the documentation says so.

## Where it stands

Probed on 2026-12-14 (cpic 0.18.0, PIC18F27Q10, one snippet a feature):

* **Accepted already:** `0b` constants, `{}` initialisers, `#elifdef`/`#elifndef`, `#warning`, a label at the end of a
  block, unnamed parameters, a large enumeration constant, `int f()` with no arguments, `int a[n]` as a parameter,
  `__STDC_UTF_16__`/`__STDC_UTF_32__`, `@ $` and backtick in literals.
* **Refused:** the rest of what follows. (`-std=c23` has been added since: step 1.)

## What a freestanding implementation must have (clause 4)

* The whole language, less the conditional features (6.10.10.4).
* `<float.h>`, `<iso646.h>`, `<limits.h>`, `<stdalign.h>`, `<stdarg.h>`, `<stdbit.h>`, `<stdbool.h>`, `<stddef.h>`,
  `<stdint.h>`, `<stdnoreturn.h>`.
* All of `<string.h>` except `strcoll`, `strdup`, `strerror`, `strndup`, `strtok`, `strxfrm`; and `memalignment` from
  `<stdlib.h>`. Of the required ones cpic lacks `memccpy` and `memset_explicit`.

`<stdckdint.h>`, `strdup`, `strndup`, `printf` and `<time.h>` are not asked of a freestanding implementation.

## Order of work

Each step ends with its tests and its row in `CONFORMANCE.md`. Size: S is a change in one file, M touches the parser and
the lowering, L reaches the back ends.

### 1. The switch: done

`-std=c23` sets `__STDC_VERSION__` to `202311L` and turns on the new keywords (6.4.1): `bool`, `true`, `false`, `alignas`,
`alignof`, `static_assert` and `thread_local` work as their older spellings do, and `constexpr`, `nullptr`, `typeof`,
`typeof_unqual` and `_BitInt` are refused as not supported until their steps. The headers that gave keywords as macros no
longer do. Left for step 3: the type of `true` is `bool` already, but `static_assert` still needs its message.

### 2. Preprocessor (M): done, bar one gap

Done under `-std=c23` only, so C11 is unchanged: `__has_include` (also found by `#ifdef` and `defined`), `__has_c_attribute`
(0 for every attribute until step 4.2), and `__VA_OPT__` with `#__VA_OPT__` and `##` next to it. Either operator may also come out of a macro that `#if` expands.
`#embed` and `__has_embed` take the four parameters (also as `__limit__` and so on; a vendor-prefixed one is refused, and
`__has_embed` says 0 for it). The file is searched for as `#include` does. It becomes one token per byte and per comma: a resource of 64 KB takes about 0.7 s to compile, so no direct path to the constant table is planned.

All of it is in `pp.rs` (6.10).

| Feature | Size |
|---|---|
| `__has_include`, `__has_c_attribute` | S, done |
| `__VA_OPT__` | S, done |
| `#embed` with `limit`, `prefix`, `suffix`, `if_empty`; `__has_embed`; `__STDC_EMBED_NOT_FOUND__`, `_FOUND__`, `_EMPTY__` | M, done |

`#embed` is worth having early on a microcontroller: fonts and tables go straight to program memory. Expanding it to a list
of constants is enough; a large file then wants a direct path to the constant table.

### 3. Small language changes (M)

| Feature | Note |
|---|---|
| digit separators `1'000` | `lex.rs`; done |
| `u8'a'` of type `char8_t`; `u8""` of `char8_t` | `char8_t` is `unsigned char`. Done: `u8'a'`, and a string with a `u8` prefix (also one joined to a plain one) is an array of `unsigned char` under C23, whatever plain `char` is; `char8_t` is in `<uchar.h>`. An array of either kind of character takes it as an initialiser |
| `nullptr`, `nullptr_t` | 6.3.2.4; done. `nullptr_t` is a type of its own (`CTy::nullptr_t`: a 16-bit pointer to a marker no program can name), so `_Generic` tells it from every pointer type (*Modern C* 18.3). It converts to any pointer type and to `bool`; nothing else converts to it; `?:` of it and a pointer gives the pointer. It takes no integer cast: 6.5.5 allows `nullptr_t` to be cast to `void`, `bool` and pointers only |
| `static_assert` with no message; `thread_local` | the message was optional already, done; `thread_local` stays refused (`__STDC_NO_THREADS__`) |
| a label before a declaration | parser; done |
| `void f(...)`; `va_start(ap)` | only the first argument of `va_start` is evaluated (7.16.1.4); ADR 0006: the argument area no longer follows a named parameter. Done, with `tests/c/conf23_varargs.c` run in the simulator (a `// std: c23` line in a test's header selects the standard) |
| `int f()` means `int f(void)` | a call with arguments is an error under C23; done |
| a storage class in a compound literal | `static`, `register`, `constexpr`. All done (*Modern C* 13.2, `tests/c/conf23_literals.c`); `constexpr` under step 4.6 |
| `int a[n] = {}` | the one initialiser a variable length array may have (6.7.11). Done: a loop that zeroes the bytes once their number is known (`tests/c/conf23_vla.c`) |
| the same tag declared again with the same members | 6.7.3.4, 6.2.7. Done in one scope: a second definition with the same members is the first type (a header read twice, a copied definition). Across scopes too: `struct S` defined again inside a function is a type of its own, but a pointer to it converts to and from a pointer to the outer one when the members are the same (6.2.7); with other members it is an error. `CTy::Agg` equality stays by definition, so `_Generic` still tells the two apart |
| identifiers with `XID_Start`/`XID_Continue` characters, as UTF-8 or `\u` | 6.4.3, UAX #31 (*Modern C* 9). Done in every `-std` (an implementation-defined extension before C23), with the `unicode-ident` crate for the two classes. `\u00e9` and `é` are one name. The compiler names things in ASCII, so the lexer writes such a character as `__u00E9_` (`__U0001D7D8_` above U+FFFF); diagnostics turn it back, but `__func__`, `#x` and the map file show the mangled form. Normalisation form C is not checked |

### 4. Types (L)

In this order, since each uses the one before.

1. **Variably modified types**: done (ADR 0010). Required in C23 even without variable length arrays.
2. **Attributes** `[[...]]` (M). Read everywhere 6.7.13.2 allows (before a declaration, statement or label; after a specifier, a `*`, a declarator's name, array brackets or parameters; after `struct`, `union` or `enum` and their tag; after an enumerator), with `__name__` spellings and arguments of balanced tokens. Applied: `noreturn`. Ignored, though `__has_c_attribute` says 201904L for `maybe_unused` and 201910L for `fallthrough`, as no diagnostic they would silence exists; 0 for `unsequenced`, `reproducible` and every prefixed name, which are read and ignored too. Done too: `deprecated` (`W-DEPRECATED` at a use of a function or object, 201904L) and `nodiscard` (`W-NODISCARD` at a discarded call, 202003L, not for `(void)f();`); on types, typedefs, members and enumerators they stay ignored. Original plan text: Parse them everywhere the grammar allows, `__name__` spellings too. Supporting any one is
   optional, and an unsupported one is ignored (6.7.13.1); `__has_c_attribute` must say which are supported. Start with
   `noreturn`, `nodiscard`, `deprecated`, `maybe_unused`, `fallthrough`; `reproducible` and `unsequenced`, which are of
   function types (6.7.13.8), may stay ignored.
3. **`typeof`, `typeof_unqual`** (S). Done: of a type name or an expression (unevaluated, so no call is counted); `typeof` keeps an object's qualifiers, `typeof_unqual` drops them. A variable length array type is refused.
4. **`auto`** type inference (S). Done: one plain name and an expression initialiser; the type is the initialiser's after lvalue conversion; it comes with `static`, `register` and `const`. `auto a = 1, b = 2;` is accepted when the types agree and an error when they differ.
5. **Enumerations**: a fixed type `enum e : uint8_t`, and the types of constants beyond `int` (6.7.3.3) (M). Done: the underlying type (any integer type, also an opaque `enum e : T;`), constants of that type, and a 32-bit type for a plain enumeration with a value beyond 16 bits (up to `UINT_MAX` of 32 bits). The size of a
   plain `enum` stays as DIALECT.md has it, if the clause allows it.
6. **`constexpr`** objects (M). Done for scalars (integer, `bool`, floating, null pointer): the value is recorded by declaration and a use is that constant; the initialiser must fit exactly. Arrays and structures too: every scalar in the initialiser must be a constant the type holds exactly (a bit-field too), brace elision and designators as usual (not a nested one such as `.a.b =`), and `s.m` of a structure is a constant (6.6) where an array element is not (`tests/c/conf23_constexpr_agg.c`). Compound literals too: `(constexpr T[]){...}` is a `const` object with the same checks, static at file scope or with `static`, so `&(constexpr struct S){...}` is an address constant (`tests/c/conf23_constexpr_lit.c`); its members are not folded to constants, only a named structure's are. `constexpr` anywhere else in a type name is an error.
7. **`_BitInt(N)`** (L). Done up to 32 bits, as a front-end tag over an ordinary integer (ADR 0013); bit-fields of the type too (at most N bits wide; a read of one is a `_BitInt` of its width, `tests/c/conf23_bitint_field.c`); open: `printf` `%wN`. Widths 33 to 64 are not planned: the targets are 8-bit (`BITINT_MAXWIDTH` is 32). Original plan: `BITINT_MAXWIDTH` is at least the width of `unsigned long long`, 64. It does not take part in the
   integer promotions (6.3.1.1), so the lowering needs its own conversion rules; widths that are not 8, 16, 24, 32 or 64
   need masking or sign extension after arithmetic. Check every back end. `wb`/`uwb` constants and bit-fields come with
   it. The largest single item: write an ADR first.

### 5. Library (M)

| Item | Required of freestanding? |
|---|---|
| `<stdbit.h>`: in C first, then builtins where the PIC18 does better | yes; done in C (`tests/c/conf23_stdbit.c`); no builtins yet; the generic macros skip `_BitInt` |
| `memccpy`, `memset_explicit` (which must survive the optimiser) | yes; done (`tests/c/conf23_string.c`) |
| `memchr`, `strchr`, `strpbrk`, `strrchr`, `strstr` keep the `const` of their argument (macros) | yes; done under `-std=c23` (`tests/c/conf23_strconst.c`); `memchr` of a structure pointer keeps `const` |
| `memalignment` | yes; done (`tests/c/conf23_memalign.c`) |
| `<stddef.h>`: `unreachable`, `nullptr_t` | yes; both done |
| `*_WIDTH` macros, `__STDC_VERSION_*_H__`, the new `<float.h>` macros | yes; done under `-std=c23` (`tests/c/conf23_widths.c`); `FLT_SNAN` is left undefined (no signalling NaN) and `FLT_IS_IEC_60559` is 0 (no subnormal results) |
| `<stdckdint.h>` (type-generic overflow tests) | no; done in C with `typeof` and `_Generic`, no builtin needed (`tests/c/conf23_ckdint.c`) |
| `strdup`, `strndup`, `printf` `%b` and `%wN`, `%wfN` | no |

### 6. Close (S)

Done: the C23 table in `CONFORMANCE.md`, the C23 rows of `DIALECT.md`, and release 0.21.0.

A C23 column in `CONFORMANCE.md`, the manual's language chapters, `DIALECT.md` for each implementation-defined choice
(clause 4 requires them documented), and a release.

## Not planned

Conditional features: decimal floating types, `_Complex`, atomics, threads, Annex F. Each keeps its `__STDC_NO_*__` macro
or leaves its feature macro undefined.

## Testing

* One program per step, `tests/c/conf23_*.c`, built with `-std=c23`, run in the simulator on all three targets.
* XC8 is no oracle for C23. Expected values come from the host's `gcc -std=c23` (GCC 16.2.0 here), with fixed-width types
  so that the host's 32-bit `int` does not change the answer.
* `tests/front.rs`: each new keyword is still an ordinary name under `-std=c11`.

## Decisions to take before starting

1. Decided 2026-12-17: C11 stays the default, always. `-std=c23` is never made the default.
2. Whether `_BitInt` is in the first release.
