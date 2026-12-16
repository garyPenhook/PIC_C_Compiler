# Size gaps against XC8: causes and fixes to make

Measured 2026-12-15 with cpic 0.19.1 and XC8 4.00 `-Os`, on PIC18F45K22 and PIC16F18345. Flash is in bytes on the
PIC18 and words on the PIC16; RAM is bytes.

## Fixed

2026-12-16: causes 1 and 2 (`opt/byte_range.rs`, `muldiv` in `codegen16/expr.rs`). `thermostat.c` is 991 words on the
PIC16F18345 (0.99x XC8) and 1682 bytes on the PIC18F45K22 (0.95x). The sections on them below, and the other numbers
here, are as measured before the fix.

2026-12-16, later: cause 3, and cause 5 on the PIC16 for one field after another. `thermostat.c` is 958 words and 1680
bytes. Cause 5 remains on the PIC18.

2026-12-16, cause 4 in part: reads through FSR, call arguments and ordered compares. `thermostat.c` is 932 words and 1672
bytes. The `crc16` copies remain.

2026-12-16, last: the `crc16` copies, cause 5 on the PIC18, and unused temporary areas in RAM. `thermostat.c` is 932
words and 1642 bytes; `kernels.c` 126 words and 220 bytes. RAM, cpic / XC8 `-Os`: kernels 77 / 76 (PIC16) and 76 / 74
(PIC18), fixmath 42 / 48 and 42 / 46, textproto 55 / 45 and 48 / 42, thermostat 159 / 175 and 161 / 176. Left: the
`isqrt` sum worked out again, and RAM in `textproto.c`: the scratch bytes are kept apart from the frames (9 bytes on the
PIC16F18345, of which `__A2`, `__A3` and `__C1` are named by no instruction).

2026-12-16, RAM in `textproto.c`: unused temporaries and locals take no RAM, and constant addresses are made at the width
used. RAM, cpic / XC8 `-Os`: textproto 49 / 45 (PIC16) and 44 / 42 (PIC18), thermostat 157 / 175 and 159 / 176. Left in
`textproto.c`: scratch bytes kept apart from the frames, and in `put_u16` two bytes of the remainder pair that are never
read (PIC16).

## Summary

Total flash is behind XC8 in one case: `thermostat.c` on the PIC16 (1108 words against 1000). RAM is behind on
`kernels.c` and `textproto.c` (both parts) and `fixmath.c` (PIC16).

| Order | Cause | Parts | Measured cost in `thermostat.c` |
|---|---|---|---|
| 1 | Signed `%` by a power of two, of a value that cannot be negative | PIC16, PIC18 | 97 words, 62 bytes |
| 2 | Unsigned `/` and `%` by a power of two not reduced | PIC16 | 19 words |
| 3 | Pointer to an array element, and its index multiply | PIC16 (and PIC18) | 36 words, 28 bytes |
| 4 | Values copied through scratch or temporaries | both | not measured in the program |
| 5 | Pointer register rebuilt for every structure field | PIC18, PIC16 | not measured separately |

Causes 1 to 3 were measured by rewriting the source so that the compiler has nothing to reduce, and building that with
cpic. The results are still those of the host build (`cc -DHOST`).

| `thermostat.c` | 16F18345 | 18F45K22 |
|---|---|---|
| as it is | 1108 | 1758 |
| `%` written as `&` (three places) | 1011 | 1696 |
| and `window_sum / WINDOW` written as `>> 3` | 992 | 1696 |
| and `records[k].field` instead of `r->field` in `cmd_dump` | 956 | 1668 |
| XC8 `-Os`, unchanged source | 1000 | 1764 |

## 1. Signed `%` by a power of two on a non-negative value

`(window_at + 1) % WINDOW`, `(head + 1) % LOG_SIZE` and `(uint8_t)(...) % LOG_SIZE` are `int` operations in C, but the
value is never negative, so each is an `&`.

| Statement (`uint8_t` operands) | 16F18345 | 18F45K22 |
|---|---|---|
| `o8 = (a8 + 1) % 8;` | 72 | 46 |
| `o8 = (a8 + 1) & 7;` | 7 | 14 |
| `o8 = (uint8_t)(a8 + b8) % 16;` | 25 | 16 |
| `o8 = (uint8_t)(a8 + b8) & 15;` | 8 | 16 |

* PIC16: calls `__sdiv2` (57 words) with a 16-bit operand set up at each site.
* PIC18: `mod_signed_pow2` (`crates/backend/src/codegen.rs`) emits the sign correction.
* XC8 gives the `%` and `&` forms the same size.

Fix: in the middle end (`crates/backend/src/opt.rs`, or the range analysis in `opt/byte_range.rs`), turn a signed `%`
or `/` whose left operand is known to be non-negative into the unsigned operation. Then fix 2 on the PIC16.

## 2. Unsigned `/` and `%` by a power of two (PIC16)

`muldiv` in `crates/backend/src/codegen16/expr.rs` reduces a signed `/` and a multiply, but has no unsigned case.
`gen_div` in `codegen.rs` (PIC18) has one.

| Statement | 16F18345 | 18F45K22 |
|---|---|---|
| `o16 = (uint16_t)i16 / 8u;` | 35 | 40 |
| `o16 = (uint16_t)i16 >> 3;` | 19 | 40 |
| `o32 = u32 / 8;` (`uint32_t`) | 56 (32-pass divide loop) | 64 |
| `o32 = u32 >> 3;` | 39 | 50 |
| `o32 = u32 % 8u;` | 56 | 56 |
| `o32 = u32 & 7u;` | 29 | 26 |
| `uint8_t t = a8; o8 = t % 16;` | 23 | 16 |

Fix: mirror the unsigned case of `gen_div` in the PIC16 `muldiv`.

The PIC18 does reduce these, but copies the value through `__A` first (64 against 50, 56 against 26): see 4.

## 3. Pointer to an array element (mostly PIC16)

`record_t *r = &records[i]; r->field = ...` against `records[i].field = ...`, with `uint8_t i`:

| Form | 16F18345 | 18F45K22 |
|---|---|---|
| pointer, index a variable | 39 | 52 |
| direct, index a variable | 24 | 52 |
| pointer, index `(i + 3) & 15` | 57 | 78 |
| direct, index `(i + 3) & 15` | 50 | 86 |

On the PIC16 two things add up:

* The pointer is stored in RAM, then loaded into FSR0 again before every field.
* The element size is 5. When the index is an expression, the multiply is a 16-bit shift-and-add loop (about 20 words,
  at each site), although the product fits in 8 bits. The inline two-shifts-and-add form in `muldiv` is used only when
  `fn_cheap` holds for the operand.

Fix: evaluate a non-cheap operand once into a temporary and use the two-shift form; narrow the multiply to 8 bits when
the index range allows; keep a pointer that is only used for field access in the FSR.

## 4. Copies through scratch and temporaries

Seen in the listings (`target/size-bench/cpic/<part>/*.lst` after a run):

* PIC16 16-bit load through FSR: the low byte (in `field_read`, both bytes) is parked in `__A0`/`__A1` and then
  copied to the destination (`to_tenths`, `field_read`).
* `cmd_dump`: `r->tick` goes `__A0` → temporary → parameter `v`.
* `isqrt` (`fixmath.c`): `v` is copied to `__A0..3` (8 words) before each compare and subtract, which could read `v`.
* Signed compares copy one operand to `__A` to flip its sign bit (`log_stats`, and `t > sp`).
* PIC18 `o32 = u32 % 8u;`: 4 `movff` in, mask, 4 `movff` out.

## 5. Pointer register rebuilt for every field

`r->tick = 1; r->temp = i16; r->mode = a8;`:

* PIC18: after the two `POSTINC0` writes of `tick`, FSR0 is reloaded and 2 added with
  `movlw`/`addwf`/`movlw`/`addwfc` (8 bytes), though it already pointed at `temp`; the same for `mode`.
* PIC16: FSR0 is reloaded from `r` (4 words) and advanced with `addfsr` for each field, where one load and
  `movwi k[FSR0]` would reach all three.

## RAM

| Program | Part | cpic | XC8 -Os | globals | beyond globals: cpic / XC8 |
|---|---|---|---|---|---|
| kernels | 16F18345 | 82 | 76 | 67 | 15 / 9 |
| kernels | 18F45K22 | 81 | 74 | 67 | 14 / 7 |
| fixmath | 16F18345 | 50 | 48 | 13 | 37 / 35 |
| fixmath | 18F45K22 | 42 | 46 | 13 | 29 / 33 |
| textproto | 16F18345 | 55 | 45 | 22 | 33 / 23 |
| textproto | 18F45K22 | 48 | 42 | 22 | 26 / 20 |
| thermostat | 16F18345 | 165 | 175 | 121 | 44 / 54 |
| thermostat | 18F45K22 | 161 | 176 | 121 | 40 / 55 |

The difference is all outside the globals. cpic keeps the helper scratch `__A`..`__D` (up to 14 bytes) apart from the
locals, and gives temporaries and `RESULT` slots their own entries. How much each of these costs has **not** been
isolated; that is the first step of a RAM fix (compare the `--report` RAM list with XC8's `.sym`).

## Not gaps

Do not "fix" these from a per-function comparison; the totals favour cpic.

* cpic inlines a routine used once, including division and multiply. `scale` in `fixmath.c` or `put_u16` in
  `textproto.c` look larger than XC8's, but XC8 adds a library routine (`___aldiv`, `___lwdiv` and `___lwmod`).
* Start-up code and data initialisation are smaller than XC8's on every program.
* `__sdiv4` for `/ 64` in `to_tenths`: the program already links it for `sum / count`.

## To check

* `textproto.c` on the PIC16: each entry of `names[]` takes 3 words in program memory, and `find_name` reads 2.

## How this was measured

`tools/size-bench/size_bench.py` builds both compilers. `tools/size-bench/attribute.py`, run after it, charges every word
of each hex file to a source function through cpic's `.lst` and XC8's `.cmf`. Each small statement above was built alone, as the body of
`main` followed by `for (;;);`, with these declarations:

```c
#include <stdint.h>
typedef struct { uint16_t tick; int16_t temp; uint8_t mode; } rec;
volatile uint32_t u32, o32;
volatile uint8_t a8, b8, i8, o8;
volatile int16_t i16, o16;
rec recs[16];
```

The pointer statements copy the index first (`uint8_t i = i8;`) and store `r->tick = 1;`. Sizes include start-up
code, so compare the two forms of a pair, not one size on its own.
