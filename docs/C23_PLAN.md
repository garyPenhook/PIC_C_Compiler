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
* **Refused:** the rest of what follows. There is no `-std=c23`.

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

### 1. The switch (S)

* `Std::C23` in `pp.rs`, `-std=c23` in `main.rs`, `__STDC_VERSION__` of `202311L`.
* Hand the standard to the parser, which has none today.
* New keywords only under `-std=c23` (6.4.1), so that a C11 program may still name a variable `bool` or `typeof`:
  `alignas`, `alignof`, `bool`, `constexpr`, `false`, `nullptr`, `static_assert`, `thread_local`, `true`, `typeof`,
  `typeof_unqual`, `_BitInt`. The `_Alignas`-style spellings stay.
* The headers that define these as macros must not under C23.

### 2. Preprocessor (M)

All of it is in `pp.rs` (6.10).

| Feature | Size |
|---|---|
| `__has_include`, `__has_c_attribute` | S |
| `__VA_OPT__` | S |
| `#embed` with `limit`, `prefix`, `suffix`, `if_empty`; `__has_embed`; `__STDC_EMBED_NOT_FOUND__`, `_FOUND__`, `_EMPTY__` | M |

`#embed` is worth having early on a microcontroller: fonts and tables go straight to program memory. Expanding it to a list
of constants is enough; a large file then wants a direct path to the constant table.

### 3. Small language changes (M)

| Feature | Note |
|---|---|
| digit separators `1'000` | `lex.rs` |
| `u8'a'` of type `char8_t`; `u8""` of `char8_t` | `char8_t` is `unsigned char` |
| `true` and `false` of type `bool` | `_Generic` and `sizeof` see it |
| `nullptr`, `nullptr_t` | 6.3.2.4; converts to any pointer and to `bool` |
| `static_assert` with no message; `thread_local` | `thread_local` stays refused (`__STDC_NO_THREADS__`) |
| a label before a declaration | parser |
| `void f(...)`; `va_start(ap)` | only the first argument of `va_start` is evaluated (7.16.1.4); ADR 0006: the argument area no longer follows a named parameter |
| `int f()` means `int f(void)` | a call with arguments is an error under C23 |
| a storage class in a compound literal | `static`, `register`, `constexpr` |
| `int a[n] = {}` | the one initialiser a variable length array may have (6.7.11); refused today, as C11 requires |
| the same tag declared again with the same members | 6.2.7; refused today. Needs the compatibility rules |
| identifiers with `XID_Start`/`XID_Continue` characters, as UTF-8 or `\u` | 6.4.2; refused today. Needed by C99 as well |

### 4. Types (L)

In this order, since each uses the one before.

1. **Variably modified types**: done (ADR 0010). Required in C23 even without variable length arrays.
2. **Attributes** `[[...]]` (M). Parse them everywhere the grammar allows, `__name__` spellings too. Supporting any one is
   optional, and an unsupported one is ignored (6.7.13.1); `__has_c_attribute` must say which are supported. Start with
   `noreturn`, `nodiscard`, `deprecated`, `maybe_unused`, `fallthrough`; `reproducible` and `unsequenced`, which are of
   function types (6.7.13.8), may stay ignored.
3. **`typeof`, `typeof_unqual`** (S).
4. **`auto`** type inference (S).
5. **Enumerations**: a fixed type `enum e : uint8_t`, and the types of constants beyond `int` (6.7.3.3) (M). The size of a
   plain `enum` stays as DIALECT.md has it, if the clause allows it.
6. **`constexpr`** objects (M).
7. **`_BitInt(N)`** (L). `BITINT_MAXWIDTH` is at least the width of `unsigned long long`, 64. It does not take part in the
   integer promotions (6.3.1.1), so the lowering needs its own conversion rules; widths that are not 8, 16, 24, 32 or 64
   need masking or sign extension after arithmetic. Check every back end. `wb`/`uwb` constants and bit-fields come with
   it. The largest single item: write an ADR first.

### 5. Library (M)

| Item | Required of freestanding? |
|---|---|
| `<stdbit.h>`: in C first, then builtins where the PIC18 does better | yes |
| `memccpy`, `memset_explicit` (which must survive the optimiser) | yes |
| `memchr`, `strchr`, `strpbrk`, `strrchr`, `strstr` keep the `const` of their argument (macros) | yes |
| `memalignment` | yes |
| `<stddef.h>`: `unreachable`, `nullptr_t` | yes |
| `*_WIDTH` macros, `__STDC_VERSION_*_H__`, the new `<float.h>` macros | yes |
| `<stdckdint.h>` (type-generic overflow tests, needs a builtin) | no |
| `strdup`, `strndup`, `printf` `%b` and `%wN`, `%wfN` | no |

### 6. Close (S)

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

1. Whether `-std=c23` becomes the default when the plan is done.
2. Whether `_BitInt` is in the first release.
