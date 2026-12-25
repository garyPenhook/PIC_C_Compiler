# Changelog

## Unreleased

* `char`, `signed char` and `unsigned char` are now three types, as are `short` and `int`, and `float`, `double` and `long double`.
  Their representation and the code generated are unchanged. What changes:
  * A mismatch that compiled silently is warned about: pointers (`W-PTR-TYPE`, `W-PTR-CMP`) and declarations of one name
    (`W-REDECL-TYPE`).
  * **`_Generic` tells them apart, which can change what a program selects:** a `short` no longer takes an `int:` association,
    nor a plain `char` an `unsigned char:` one. An association list may now name all of them.
* `float _Complex`, `double _Complex` and `long double _Complex` are three types in the same way. `<complex.h>` has the
  standard's signatures for them, `CMPLX` and `CMPLXL` give the wider two, and `<tgmath.h>` follows the type of a complex
  argument, for `creal`, `cimag`, `carg`, `conj` and `cproj` as well. On the dsPIC33 those five can take more RAM for a
  computed argument (40 bytes in one test program); the code is the same.
* A cast converts a function pointer to a pointer to another function type and back, as C allows; it was refused. Without
  a cast it still is.
* The library has the standard's floating types: `sqrt` returns `double` and `sqrtf` `float`, and so for `<math.h>`, the real
  parts of `<complex.h>`, `atof`, `strtod`, `wcstod`, `double_t` and the results of `<tgmath.h>`. The code generated is the
  same. A program that uses much of `<complex.h>` can differ by a few bytes, since the new declarations move objects in RAM
  (32 bytes in 22638 in one test program).
* `= {}` in C99 and C11 is warned about (`W-C23`).
* An `inline` function with external linkage that uses a `static` name is warned about (`W-INLINE`).

## 0.31.0

* Smaller code with `-Os` (the default), measured on the benchmarks: all PIC16 builds together 15948 to 15519 words, all PIC18
  builds 31940 to 31072 bytes, and none larger. `bench.c` goes from 2944 to 2737 words and from 5134 to 4808 bytes, `large.c` from
  4748 to 4662 words and from 8396 to 8026 bytes, `q41_bus.c` from 1480 to 1404 bytes. What changed:
  * PIC18 and PIC16: copies, sums and comparisons of 16-bit and wider values are rows of the same instruction on neighbouring
    bytes. Where it saves flash, such rows become calls of one routine that is given the addresses in `FSR0` and `FSR1`.
  * PIC18 and PIC16: routines, or parts of one, that end in the same instructions share that ending.
  * PIC16: the compiler knows which bank is selected after a call and at the start of a routine, and leaves out the selections
    that this makes unnecessary. Variables are placed in the bank of the registers they are used with.
  * **This costs speed where wide values are worked on:** `bench.c` takes 19% more cycles on the 18F27Q10 and 10% more on the
    16F18076. `-O2`, which builds for speed, does not use the new calls and is as fast as before.
  * Compile time is up by a quarter to a half for large programs.
* `--report`: the cycles "with calls" of a routine include the code of another routine that it jumps to, which was left out.

## 0.30.0

* Smaller code, measured on the benchmarks and eleven new programs for six more parts (`benchmarks/periph`): all PIC16 builds
  together 16712 to 15948 words, all PIC18 builds 32702 to 31940 bytes, and none larger. `bench.c` on the 16F18076 goes from
  3289 to 2944 words, `large.c` from 4920 to 4748 (18F27Q10: 8680 to 8396 bytes). What changed:
  * PIC18 and PIC16: a constant table that holds the addresses of variables, `static const struct item menu[] = { { "Hour",
    &hour }, ... };` or `static uint8_t *const spots[] = { &a, &b };`, is kept in program memory. It took RAM, and code to
    fill it at start-up. A menu program goes from 1288 to 1024 bytes. The table stays in RAM in a program that makes a data
    pointer or a number of a pointer to `const`, `(struct item *)p`, or names the table in `asm`.
  * PIC18 and PIC16: repeated code is shared in more than one way and the smallest program is kept. A loop that ends at a
    power of two, or at zero, tests one bit. A routine whose result always goes to the same variable builds it there. `*p++` as an
    argument, or as the place for the result of a call, needs no copy of the pointer.
  * PIC16: `a[i] op= x` changes the element where it is; array elements and results of calls are compared where they are;
    `x >>= 1` of a wide or `volatile` variable is done in place; shorter shifts by a variable count and `switch` chains.
  * PIC18: the address of a table element is added up in the table pointer; a shared block that is too far from its callers is
    put back into them.
  * Compile time is about the same, but a very large PIC18 program takes longer (a test of 31 Kbytes 47 seconds, from 37).
* Fixed: `a[i] op= x`, `a[i]++` and a store to a bit-field of `a[i]` read a `volatile` index twice, so an interrupt between the two
  could make the statement read one element and write another. On the PIC18 `a[i] = a[i] + x` read it once, where the program
  has two reads.
* Fixed on the PIC16: a value handed from the parameter of one routine to that of another could be lost when the two share a
  byte of RAM, `y = f(x); g(y);` with `f` and `g` both put in place of their calls.

## 0.29.1

* Smaller code for array elements on the PIC18. `bitbang.c` goes from 864 to 808 bytes, `bench.c` from 5176 to 5148;
  `large.c` is 6 bytes larger (8674 to 8680). What changed:
  * The address of an element is added up in `FSR0`, not in RAM and then copied there: 12 bytes for a 16-bit index, where it
    took 24.
  * A constant in an index goes into the address of the array, `s[i + 1]`, where the sum would need 16 bits.
  * In `a[i].g = c ? x : y` the address is worked out at the store, not kept in RAM while the value is chosen; for a
    `volatile` index only the index is kept. This also helps the PIC16 (`bitbang.c` 448 to 441 words, `bench.c` 3301 to 3289).

## 0.29.0

* Smaller code, measured on five more peripheral programs (`benchmarks/periph`: EEPROM log, power stage, meter, software
  protocols, front panel). The nine programs together: 18F27Q10 6318 to 6184 bytes, 16F18076 3898 to 3753 words. Most of it
  is in `nvm_log.c`, 790 to 692 bytes and 495 to 412 words. `large.c` is 18 bytes larger on the PIC18 (8656 to 8674) and 13
  words smaller on the PIC16. What changed:
  * A pointer that only ever holds the address of one object, `uint8_t *p = (uint8_t *)&cfg;`, or a parameter that is always
    given the same local of `main`, is not kept: the object is used by name, and a null test of its address is decided.
  * `NOP()`, `CLRWDT()` and `SLEEP()` no longer keep other optimisations off the program.
  * PIC16: a 16 or 32-bit unsigned value is compared with a constant where it is; a byte that a routine returns is taken from
    `WREG`; an index into a table that lies in one 256-word page needs no carry.
  * PIC18 and PIC16: shorter instructions for a choice between two constants, a 16-bit step by one, and single-bit masks; on
    the PIC18 also for `a * k + b` and for a structure member reached through a pointer.

## 0.28.0

* Smaller code for programs that drive peripherals, measured on four new programs that set up and use the ports, timers,
  ADC, comparator, PWM, EUSART, I2C and SPI (`benchmarks/periph`): 18F27Q10 2514 to 2398 bytes, 16F18076 1607 to 1469 words.
  `large.c` is 40 bytes and 44 words smaller, `bench.c` 78 bytes and 8 words. What changed:
  * A value stored in one bit, `LATB0 = RB4`, `EN = x > 5`, `LATB1 ^= 1`, is a test and a set or clear, or a toggle; it is
    no longer made as 0 or 1 first.
  * PIC16: a pointer that may point to data or to program memory takes two bytes, and a read through it makes no choice
    between the two at run time.
  * PIC18: the upper byte of the table pointer is cleared once at start-up, not at each read of a table, in a program below
    64 Kbytes that reads named tables only and has no `asm` that could change it, and an index into a table of
    at most 256 bytes needs no carry. Programs with interrupt handlers now also get the shorter table addresses that
    others had.
  * A byte shifted right in a wider expression, `t[v >> 4]`, is shifted as a byte.
  * PIC18 and PIC16: shorter instructions for `x ^ 0xFF`, for a shift or a swap of a variable, for the next case of a
    `switch`, and on the PIC16 for two bytes joined in a word.
* Fixed on the PIC18: a constant wider than a byte worked out in the scratch registers could reserve one byte of them only,
  and its upper byte was then written over a variable.

## 0.27.1

* Smaller code where the value of an assignment through a stepped pointer is used, `while ((*d++ = *s++))`: the value is not
  read back through the pointer. The loop is 8 bytes shorter on the PIC18 (24 for 16-bit values), 5 words on the PIC16 (8)
  and 4 on the dsPIC33; `strcpy` and `strcat` gain from it.

## 0.27.0

* Smaller PIC16 programs of more than one 2K-word page: the page bits are now followed through programs that use pointers, a
  `switch` with a jump table or a 32-bit signed division, where every `call` used to select its page. A program with a
  pointer that may reach `PCLATH` (its own address, or one made from a number, not from a name) still does so.
  16F18076: `bench.c` 3599 to 3319 words, `large.c` 5382 to 4980.
* Smaller code for an index masked to a byte, `buf[head & 15]`: the index is worked in a byte. On the PIC18 18 to 28 bytes
  a statement, and `bench.c` 5288 to 5258 bytes.
* Smaller PIC16 programs with initialised arrays and structures: where it is shorter, the initial values are copied from one
  table in program memory at start-up, as on the PIC18, instead of stored one by one. 40 different bytes take about 54 words
  where they took 80.
* Smaller PIC18 programs with initialised single variables: their values are copied from the same table as those of arrays,
  where that is shorter. Twelve 16-bit variables take 44 bytes less, and the table pointer is loaded once for all of it.
* Smaller code for a byte stored through a pointer, `*p++ = v + 1`: the value no longer goes through a temporary in RAM. 4
  bytes a store on the PIC18, also for `*d++ = *s++`, and 2 or 3 words on the PIC16.
* Smaller code on the dsPIC33, about 10%: offsets and indexes are added by the instruction that reads or writes, second
  operands are worked out in their own register, and a store no longer saves its value on the stack. `large.c` 3502 to
  3152 words, `bench.c` 2347 to 2093.
* Fixed on the dsPIC33: a variable with an initial value lost it when the program's data reached past address 0x2000 (about
  4 Kbytes of data) and the variable lay there; the value was written to a wrong address.

## 0.26.0

* `-std=c23`: `auto a = 1, b = 2;` (the types must agree); bit-fields of `_BitInt` type; a structure defined again in an inner scope with the same members is the same type for pointer conversions (6.2.7); `__has_include`, `__has_c_attribute` and `__has_embed` may come out of a macro that `#if` expands.
* `-std=c23`: `constexpr` compound literals, `(constexpr T[]){...}` and `&(constexpr struct S){...}`. The literal is `const`, each scalar in it must be a constant that its type holds exactly, and it is static at file scope or with `static`. `constexpr` in a cast or `sizeof` is an error.

## 0.25.0

* `-std=c23`: `constexpr` arrays and structures. Each scalar in the initialiser must be a constant that its type holds exactly (`E-CONST` otherwise, also for a bit-field), and `s.m` of a `constexpr` structure is a constant: an array size, a `case`, a `static_assert`. An array element is not, as in C23. `constexpr` compound literals are still refused.

## 0.24.0

* Floating constants are rounded once: a decimal one went through binary64 first and could be an ulp off near a midpoint (`16777217.0000000000000001`). Hexadecimal floating constants (`0x1.8p3`) are accepted.

## 0.23.0

* dsPIC33: parameters of a routine take part in the register allocation too: the caller stores an argument straight into the callee's register. Not for a routine whose address is taken or that an `Asm` block names, and not for a variable that carries a result. `thermostat.c` 589 to 587 words, `large.c` 3517 to 3502.

## 0.22.0

* dsPIC33: up to four byte or word locals of a routine (not parameters) live in `W10..W13`, the most used first. A routine takes the
  registers that no routine it can reach uses, so nothing is saved and a call leaves them as they were; a routine a handler can
  reach, a recursive one, and a program with `Save` or `setjmp` take none. Compares, sums and logic of such locals use the register
  as an operand. `thermostat.c` 608 to 589 words, `large.c` 3616 to 3517, `kernels.c` 143 to 137.
* dsPIC33: no second `return` after a body that ends in one, and a conditional `bra` over a `bra` is one inverted branch. `thermostat.c` 624 to 608 words.
* Smaller code (items 5, 9, 10 and 11 of `docs/FLASH_OPPORTUNITIES.md`): the PIC16 start-up does not reload FSR0 for a clear
  run that starts where the last stopped; a 16- or 32-bit value tested against zero on the PIC16 is ORed in W with one branch;
  the PIC18 moves routines and shared blocks next to their callers when the image gets smaller (`outline::place_near_callers`);
  a byte masked with a wide value (`g & (1 << (i & 7))`) is worked in a byte; a 32-bit value joined from bytes
  (`a << 24 | b << 16 | c << 8 | d`) is stored a byte at a time; a temporary only read as a byte is one byte;
  `Copy` statements get their indexes narrowed. 18F27Q10: `large.c` 8992 to 8698 bytes, `bench.c` 5352 to 5288;
  16F18076: `bench.c` 3703 to 3647 words, `large.c` 5435 to 5382.
* PIC18 parts of more than 64 KB: the program is also built with two-byte pointers into program memory, and that build is kept
  when the whole image lies below 64 KB, nothing is placed above 0xFFFF and it is smaller (not when assembly modules are linked).
  18F27Q10: `textproto.c` -44 bytes, `large.c` -52.
* PIC16: the outliner (shared `__PLn` blocks) now runs on the enhanced mid-range core, as on the PIC18. A call is priced at one
  and at two words, and a result is kept only when the whole image, with its paging, is smaller. 16F18076: `bench.c` 4082 to
  3703 words, `large.c` 6034 to 5435; on the 16F18345 `thermostat.c` is 61 words smaller, `fixmath.c` 44, `textproto.c` 32.
* Smaller code (see `docs/FLASH_OPPORTUNITIES.md`, items 3, 6, 7 and 8): a `switch` on a byte that is not a plain variable
  (a `volatile`, a register, `*p`) is compared and, when dense, jumped through as a byte; case labels no longer split the
  routine for the peephole passes; the PIC18 outliner is run with a call priced at one and at two words and the smaller image is
  kept; a PIC18 multiply of a zero-extended 16-bit value by a constant skips the bytes known to be zero; the PIC16 drops a
  `movlb` that is followed only by accesses to common RAM and core registers before the next `movlb`.
  `bench.c` is 77 words smaller on the 16F18076, `thermostat.c` 36 bytes on the 18F45K22.

## 0.21.0

* `<stdckdint.h>` (C23 7.20): `ckd_add`, `ckd_sub` and `ckd_mul` for any integer types, with each argument evaluated once. In C over
  `typeof` and `_Generic`, so no builtin: the arithmetic is done in 16, 32 or 64 bits as the operand and result sizes need.
  `-std=c23` only.
* `-std=c23`: the `*_WIDTH` macros of `<limits.h>` (`CHAR_WIDTH` to `ULLONG_WIDTH`, `BOOL_WIDTH`) and `<stdint.h>` (`INT8_WIDTH`
  to `INTMAX_WIDTH`, `PTRDIFF_WIDTH`, `SIZE_WIDTH`, `WCHAR_WIDTH` and the rest); `__STDC_VERSION_<HEADER>_H__` (202311L) in
  the thirteen headers that have one; `FLT_NORM_MAX`, `DBL_NORM_MAX`, `LDBL_NORM_MAX` and `FLT_IS_IEC_60559` (0, as a result
  too small is zero, not subnormal) in `<float.h>`. `FLT_SNAN` is not defined: there is no signalling NaN.
* `-std=c23`: `memchr`, `strchr`, `strpbrk`, `strrchr` and `strstr` return a pointer to a plain object for a plain argument and
  a pointer to `const` for a `const` one, so `char *p = strchr(buf, 'x');` needs no cast. They are macros over the functions,
  which `(strchr)` and `&strchr` still name; the argument is evaluated once. `memchr` tells the scalar pointer types apart; a
  pointer to a structure or a `volatile` object keeps the `const` result. Under C99 and C11 they return `const` as before.
* `<stdlib.h>`: `memalignment` (C23), the largest power of two that divides an address (0 for a null pointer, at most 0x8000).
  `<stddef.h>`: `unreachable()` under `-std=c23`; reaching it stops the program in a loop, as `abort` does.
* `<string.h>`: `memccpy` and `memset_explicit` (C23), both required of a freestanding implementation. `memset_explicit` stores
  through a volatile pointer, so the stores stay when the buffer is not read again.
* `<stdbit.h>` (C23 7.18), in C: the fourteen operations (`stdc_leading_zeros` to `stdc_bit_ceil`) for `unsigned char`, `int`,
  `long` and `long long` (`_uc`, `_us`, `_ui`, `_ul`, `_ull`), the type-generic macros (`short` and `int` are one type to
  the compiler, so both pick `_ui`), `__STDC_VERSION_STDBIT_H__` and `__STDC_ENDIAN_*__`. An unused function costs nothing.
  Bit-precise integers are not selected by the macros.
* `-std=c23`: `[[deprecated]]` and `[[nodiscard]]`, with or without a message. A use of a deprecated function or object gives
  `W-DEPRECATED`; a call of a `nodiscard` function whose result is dropped gives `W-NODISCARD` (`(void)f();` is not warned about).
  `__has_c_attribute` says 201904L and 202003L. On types, `typedef`s, members and enumerators they are still ignored.
* `-std=c23`: bit-precise integers, `_BitInt(N)` and `unsigned _BitInt(N)` for N up to 32 (`BITINT_MAXWIDTH` is 32, below the 64
  C23 asks), and the constants `5wb` and `5uwb`. They are not promoted, wrap at N bits, are types of their own for `_Generic`, and take
  1 to 4 bytes. ADR 0013. A wider one is `E-UNSUPPORTED`.
* `-std=c23`: `constexpr` objects of an integer, `bool`, floating or pointer type. The object is `const`, its value is a constant
  (an array size, a `case`, an enumerator), and an initialiser that the type cannot hold exactly is `E-CONST`. A `constexpr`
  array, structure or compound literal is refused for now.
* `-std=c23`: an enumeration may name its type, `enum e : unsigned char { ... }` (also `enum e : short;` and a later definition,
  and an anonymous one). The enumeration and its constants have that type; a value that does not fit it is `E-CONST`. A plain
  enumeration with a value beyond 16 bits now has a 32-bit type, and so do its constants, instead of a truncated one and a warning.
* `-std=c23`: `auto` with no type takes the type of its initialiser, after lvalue conversion (an array becomes a pointer, the
  top-level qualifiers go): `auto x = 3L;`, `static auto y = 1;`, `for (auto i = 0; ...)`. One plain name per declaration, with a
  single initialiser expression; `auto *p`, `auto a = 1, b = 2;`, `auto x;` and `auto x = {1};` are refused.
* `-std=c23`: `typeof` and `typeof_unqual`, of a type name or of an expression, which is not evaluated. `typeof` keeps the
  qualifiers of an object and `typeof_unqual` drops them; the type of a function is the function's own. A variable length array
  type is refused (`E-UNSUPPORTED`).
* `-std=c23`: attributes `[[...]]` are read wherever C23 allows them, with `__name__` spellings, `prefix::name` and arguments. `noreturn`
  is applied; the rest, standard or not, are ignored. `__has_c_attribute` gives 202202L, 201904L and 201910L for `noreturn`,
  `maybe_unused` and `fallthrough`, and 0 for the others.
* `-std=c23`: a string literal with the prefix `u8` is an array of `char8_t` (`unsigned char`), as is one joined to it, so with
  `-fsigned-char` it is no longer an array of `char`. Under C11 it is still `char[]`.
* Identifiers may hold letters beyond ASCII, written as UTF-8 or as universal character names (`\u00e9`): `int π = 3;`. A name is
  one identifier however it is spelt. Letters and digits are those of `XID_Start` and `XID_Continue`. Before, such a character
  was an error; this holds under every `-std`. The program names things in ASCII, so `__func__` and the map file show `π`
  as `__u03C0_`. This adds the crate `unicode-ident`.
* `-std=c23`: a `struct` or `union` defined again in the same scope, with the same members, is the type already defined; with
  other members it is still an error. Under C11 any second definition is an error.
* `-std=c23`: a variable length array may be initialised with `{}`, which zeroes it. Any other initialiser is still an error.
* `-std=c23`: a compound literal may have the storage class `static` or `register`: `&(static int){ 0 }` is one object that keeps
  its value from visit to visit. In a cast, `sizeof` or any other type name a storage class is still an error.
* `-std=c23`: `va_start(ap)` with no second argument (one given is not used, and need not name a parameter), and a variadic
  function with no named parameter, `int f(...)`.
* `-std=c23`: `u8'a'`, a constant of type `char8_t` (`unsigned char`, named in `<uchar.h>`). A character that takes several UTF-8
  code units is an error. `u8""` is still `char[]`.
* `-std=c23`: `nullptr`, and `nullptr_t` in `<stddef.h>`, a type of its own: it converts to any pointer type and to `bool`, and a
  `_Generic` tells it from `void *`.
* `(void *)0`, and so `NULL`, converts to a function pointer; it was refused before, under every `-std`.
* `-std=c23`: digit separators (`1'000`, which `#` still spells as written), `int f()` meaning `int f(void)`, and a label before a
  declaration. Digit separators under C11 are an error rather than a stray quote.
* `-std=c23`: the preprocessor has `__has_include` and `__has_c_attribute` (which says 0 for every attribute, as none is
  supported yet), both found by `#ifdef` and `defined`, and `__VA_OPT__` in variadic macros. `#embed` with `limit`, `prefix`,
  `suffix` and `if_empty`, `__has_embed`, and `__STDC_EMBED_NOT_FOUND__`, `__STDC_EMBED_FOUND__`, `__STDC_EMBED_EMPTY__`.

## 0.20.0

* Added `<time.h>` (the program supplies `time` and `clock`), `<signal.h>`, `<fenv.h>`, `<wchar.h>` (without streams) and
  `<wctype.h>`.
* Added `<setjmp.h>`. `setjmp` in a recursive function, and `setjmp` or `longjmp` reached from an interrupt function,
  are refused.
* Added `_Complex` and `<complex.h>`, and `<tgmath.h>` now chooses the complex functions for complex arguments.
  `__STDC_NO_COMPLEX__` is no longer defined.

## 0.19.3

* New warning (`W-AT`) for an address the part does not have, which built silently before: an `__at` object where there
  is no RAM or register, a `const __at` object past the end of program memory, and a dereferenced constant data address
  with nothing there.
* PIC18 with at most 64 KB of program memory: a `const` object placed with `__at` above 0xFFFF (the ID locations, a
  configuration word) was read from ordinary flash, because the pointer to it was shortened to two bytes. A program
  that uses such an address now keeps its pointers at three bytes.
* PIC18 K22: `#pragma config IDLOCn` wrote a 16-bit word at 200000h + 2n, but these parts have eight one-byte ID
  locations, so every location after the first landed in the wrong byte. It now writes the byte at 200000h + n, and an
  `n` the part does not have is an error (also on the Q41, which has 32).

## 0.19.2

* PIC18 and PIC16: a signed `/` or `%` by a power of two, of a value that cannot be negative (`(i + 1) % 8` for a byte
  `i`), is made unsigned, and a remainder by a power of two up to 256 is a mask of the low byte. PIC16: unsigned `/` and
  `%` by a power of two are a shift and a mask, as on the PIC18, without a call of a division routine.
  `benchmarks/size/thermostat.c` goes from 1108 to 991 words on the PIC16F18345 and from 1758 to 1682 bytes on the
  PIC18F45K22.
* Pointers to array elements. PIC18 and PIC16: an index scaled by the element size is worked out in one byte where the
  product fits one. PIC16: a multiply by 3, 5, 6, 9, 10 or 12 is two shifts and an add also when an operand is an
  expression; a field at a fixed offset is read with fewer words; and the pointer register is stepped from one field
  to the next rather than loaded again. `thermostat.c` is now 958 words and 1680 bytes.
* Fewer copies. PIC16: a 16- or 32-bit value read through a pointer or index goes straight to its destination, and an
  ordered compare reads a variable where it is (of a signed one only the top byte is copied). PIC18 and PIC16: a value
  read into the only argument of a call no longer passes through a temporary. `thermostat.c` is 932 words and 1672 bytes,
  `fixmath.c` on the PIC16F18345 441 words (from 457).
* PIC18 and PIC16: the old value of `x++` or `x--`, read once, is no longer copied aside (`while (n--)`, `*p++`,
  `crc ^= *p++`), and a `?:` inside a `?:` returned as a narrower type writes its result directly. `kernels.c` goes from
  142 to 126 words and from 250 to 220 bytes.
* PIC18: fields of a structure reached through a pointer are accessed by stepping FSR0, without loading the pointer
  again for each, and `*(p + k)` with a constant `k` adds it to FSR0 directly. `thermostat.c` is 1642 bytes (from 1672).
* PIC18 and PIC16: a temporary area that no instruction uses no longer takes RAM. On the PIC16F18345 `fixmath.c` needs
  42 bytes (from 50) and `thermostat.c` 159 (from 165).
* PIC18 and PIC16: a temporary or local that no instruction uses takes no RAM either, and the address of a constant table,
  or a pointer read from one, is made at the width it is used at, so no scratch bytes are kept for upper bytes that go
  nowhere. `textproto.c` needs 49 bytes (from 55) on the PIC16F18345, where it is 392 words (from 399), and 44 (from 48)
  on the PIC18F45K22; `thermostat.c` needs 157 and 159 bytes.

## 0.19.1

* PIC18: an access through a pointer (`*p`, `p->field`) loads the pointer straight into FSR0, and adds the field's offset
  there, without first copying it through the scratch registers. It saves 4 words an access: `p->field` at every
  optimisation level, `*p` with `-O0`. On the PIC18F27Q10, `benchmarks/large/large.c` is 1050 bytes smaller with `-O0` and
  404 bytes with `-O2`, and `benchmarks/bench.c` is 104 bytes smaller with `-O0`.

## 0.19.0

* `-std=c23`, the first step of C23 support: `__STDC_VERSION__` is `202311L`, and `bool`, `true`, `false`, `alignas`,
  `alignof`, `static_assert` and `thread_local` are keywords. `constexpr`, `nullptr`, `typeof`, `typeof_unqual` and `_BitInt`
  are reserved and refused. Nothing else of C23 comes with it; C11 is still the default and is unchanged.
* Variably modified types (C99 6.7.5.2): any array dimension may be found at run time, in variable length arrays, pointers
  (`int (*p)[n]`), typedefs, casts and parameters (`int a[n][m]`). Before, only the first dimension of an automatic array
  could vary. `[*]` and a missing inner size in a function definition are now errors. A program without such types compiles
  to the same code; one with variable length arrays compiles to somewhat different code.
* PIC18 and PIC16: where a condition keeps a sum of bytes in a byte (`i + 1` inside `i < n`), an array index or a factor
  of a product made of it is worked out in one byte. On the PIC18F27Q10 `benchmarks/bench.c` is 54 bytes smaller and takes
  2% fewer cycles (with `-O2`, 176 bytes and 3%). `benchmarks/large/large.c` is 24 bytes smaller and takes 2% more cycles,
  because the shared routines of the size optimisation now also reach into the division routine.

## 0.18.0

* New: `<assert.h>`, with `assert` and `static_assert`. A failed assertion writes the file, line, function and expression
  through `putch` and stops the program.
* PIC18: `pow` takes about 40% fewer cycles, with the same results. Other functions of `<math.h>` that need the error of a
  product get it the same faster way; a program using `sin`, `cos` or `tan` is 24 bytes larger.

## 0.17.0

* The comments of the C source are copied into the assembly file and the listing, above the instructions they belong to
  (PIC18 and PIC16). The code is unchanged.

## 0.16.0

* A build keeps the assembly file, `NAME.S`, beside the hex file. Before, it was removed unless `--save-temps` or `-S`
  was given. A program written all in assembly is unchanged: its sources are the assembly.

## 0.15.0

* Optimised builds (all but `-O0`) leave out data nothing reads: `const` tables and strings that the code never reaches,
  and local and `static` variables that are written and never read. Other variables are kept, as a debugger or a
  programming tool may read them. A read of a fixed element of a `const` table is the value itself. Reads of `volatile` objects and registers, and calls, still happen. A
  table placed with `__at`, or named by assembly, stays. A variable that is left out cannot be watched in a debugger.
* Fixed: a `volatile` variable, or a `volatile` member of a structure, was not read when the value went unused.

## 0.14.0

* The built-in assembler warns when an operand marked for the PIC18's access bank is at an address the access bank does
  not reach. Before, it used another address and said nothing.
* A program all in assembly has a listing, `NAME.lst`, and the program memory and RAM used are printed.
* New in the built-in assembler: `DDW`, `DABS`, `RADIX`, `WARN`, `MESSG`, `INCLUDE`, `LINE`, `FILE` and the `ovrld`
  section flag. The `with` flag, which it used to ignore, is now an error.
* Fixed: RAM above a section placed by `-Wl,-p` is filled first, as `pic-as` fills it.

## 0.13.0

* **The built-in assembler is now the default** for the PIC18 and PIC16: MPLAB XC8 is not needed, and an installed one is
  no longer run. To assemble with `pic-as`, name it with `--pic-as`, `CPIC_PICAS` or the settings file.
* New: `<cpic_eeprom.h>` gives `eeprom_read` and `eeprom_write`, so that no program needs `<xc.h>` for them. `<xc.h>`
  remains, for source written for XC8.

## 0.12.0

* A program can be written all in assembly: with no C file, the `.s`/`.S` files are assembled and linked alone, with no
  start-up code added (PIC18 and PIC16, with `pic-as` or the built-in assembler). The manual's Appendix E, section E.4,
  has a complete program with an interrupt handler.
* New: `-Wl,-pNAME=ADDRESS` places a section at an address, for reset and interrupt vectors.
* The manual's C examples include `<cpic.h>` unless they use something that only `<xc.h>` has.

## 0.11.1

* No change to the compiler. The test suite removes its scratch folders when a test program passes, so it no longer
  fills the temporary directory; after a failure they are kept.

## 0.11.0

* The built-in assembler (`--builtin-assembler`, or when no `pic-as` is found) now builds programs with assembly modules,
  and takes `banksel`, `pagesel`, `fcall`, `ljmp`, sections, macros, conditional assembly, the preprocessor in modules
  the one-bit names of `<xc.inc>` (`bsf LATB0`) and `config setting = value`. The test suite compares its hex files with
  `pic-as`'s. The manual's new Appendix E describes it completely.
* Fixed: where a part has two settings of one name (`FOSC = RC` on the PIC18F46K22 and its family), `#pragma config`
  took the first and XC8 takes the second, so the configuration byte differed.

## 0.10.3

* Fixed: a block-scope `extern` (or function declaration) for a name that an earlier file-scope enumeration constant or
  `typedef` has was refused. It is legal C: it names the program's object or function, and the constant or type is still
  what the rest of the file sees. (One declared after the block's `extern` is still refused.)
* Fixed: an initialised block-scope `extern` and a `static` function declaration in a block, which C does not allow, were
  accepted. Each is now `E-DECL`.

## 0.10.2

* Fixed: a block-scope `extern` declaration or function declaration was accepted for a name the block already had without
  linkage (a local object, a parameter, a `typedef` or an enumeration constant), and after `int t; extern int t;` the name
  meant the file-scope object. It is now `E-REDECL`.
* A block-scope `extern` for the name of a file-scope enumeration constant, which C allows, is refused with `E-REDECL`
  rather than a misleading `E-UNDEF`.

## 0.10.1

* Fixed: some names declared twice in one scope were accepted: a `typedef` repeated for another type, or naming what is
  already an object, a function or an enumeration constant; an object after an enumeration constant of its name; and two
  parameters of one name. Each is now `E-REDECL`. A `typedef` repeated for the same type is still accepted (C11).
* Still accepted, though C does not allow it: a `typedef` repeated for a type the compiler holds the same way (`int` and
  `short`, `float` and `double`, a pointer with and without `restrict`); a clash with an object placed with `__at` above
  data memory; and some clashes with a block-scope `extern` or function declaration.

## 0.10.0

`<math.h>` is smaller and faster. On the PIC18F27Q10, cycles a call and bytes of flash added, before and now:

| | cycles | bytes |
|---|---|---|
| `sqrt` | 3379 to 1880 | 730 to 614 |
| `exp` | 5719 to 4834 | 4246 to 2626 |
| `sin` | 7811 to 4155 | 6164 to 3702 |
| `cos` | 7760 to 4213 | 6050 to 3668 |
| `tan` | 11192 to 7502 | 6472 to 4040 |
| `pow` | 37622 to 36655 | 8340 to 7204 |

`sin`, `cos` and `tan` of arguments below 4096 use a short argument reduction; larger ones, and those very close to a
multiple of pi/2, use the full one. The limits on the errors are unchanged.

## 0.9.0

* Every build writes the listing, `NAME.lst`. A build leaves `NAME.hex`, `.elf`, `.map` and `.lst`.
* `.S`, `.sym`, `.cmf` and `.hxl` are kept only with `--save-temps` (or `-save-temps`); those an earlier build left are
  removed, so that a simulator does not take symbols from them.
* Fixed: 0.8.0 left the `;SYM` comments out of the `.S` file, which simulator tools read. Only the `#line` marks are left out.
* Fixed: when the built-in assembler failed, the line numbers it gave did not match the `.S` file.

## 0.8.0

* `--lst` writes a listing, `NAME.lst`: each C line above its instructions, with their addresses (on the dsPIC33, made by
  `xc-dsc-objdump`).
* The `.S` file that is kept no longer holds the `#line` marks and `;SYM` comments. The assembler still gets them, so the
  debug information is unchanged.

## 0.7.0

XC8 language extensions.

* `__bit` objects at file scope and `static`, packed eight to a byte, and functions that return `__bit`.
* `__rom` and `__ram` pointer-target qualifiers, checked as XC8 checks them.
* A `const` object with an initialiser may be placed with `__at` in program memory (PIC18, PIC16).
* `_delay(cycles)`.
* `__EEPROM_DATA` (PIC18, PIC16 with data EEPROM); `eeprom_read`, `eeprom_write` and `__eeprom` objects (PIC16 with data
  EEPROM).
* A `powerup` routine in an assembly module runs after reset, before the start-up code, as with XC8.
* `_EEPROMSIZE` is defined.
* The user's guide (revision Q) describes all of these, with reference entries for `_delay`, `eeprom_read`,
  `eeprom_write` and `__EEPROM_DATA` in chapter 9.
* Fixed: on the PIC16 a `const` object placed with `__at` read data memory instead of program memory.

## 0.6.0
* A structure or union read through a pointer to `const` can be assigned, passed, returned, given to `?:` and used in an
  initialiser (`*d = *s;` with `const struct p *s`). It was refused (`E-UNSUPPORTED`).
* `<string.h>` has `strspn`, `strcspn`, `strpbrk`, `strtok`, `strcoll`, `strxfrm` and `strerror`; `<stdlib.h>` has
  `strtoll`, `strtoull`, `atoll`, `llabs`, `lldiv`, `strtof`, `strtod`, `atof` and `_Exit`.
* `<inttypes.h>`, `<locale.h>` and `<tgmath.h>`; `malloc`, `calloc`, `realloc` and `free` in `<stdlib.h>`, with a heap of
  `_CPIC_HEAP_SIZE` bytes (256 by default).
* A function chosen by `_Generic` is called directly. One that returned a structure or a `long long` was refused.
* A string literal that only an unused function reads takes no flash.
* dsPIC33: a function that nothing calls takes no flash. Every function of an included header was emitted, so a program
  including `<string.h>` and `<stdlib.h>` was thousands of words larger than it needed to be. The variables of such a
  function take no RAM either.

## 0.5.1
* dsPIC33: an array of pointers or of `__uint24`, whose every other element starts at an odd address, could be read or
  written with a word move there, which raises an address error trap: a program that did so restarted over and over. Words
  are now moved byte by byte where the address may be odd; a program with such an array is a little larger for it.

## 0.5.0
* `const` structures, unions and `float`s with constant initialisers are in program memory and take no RAM, as integer
  tables already did; on the PIC18 and PIC16 so are structures of strings and functions, such as a command table (one
  declared `extern` and used before its definition is compiled stays in RAM). Such an
  object is no longer listed among the debugger's variables, and giving its address to a pointer to non-`const` is now
  refused where it was a warning. A program that reads strings from such a table can be a little larger: `benchmarks/large`
  takes 35 bytes less RAM and 20 bytes more flash (40 with `-O2`), with the same results.
* `snprintf`, `vsnprintf`, `vsprintf` and `vprintf`; `%zu`, `%td` and `%jd` in `printf` formats.
* `di_save(s)` and `ei_restore(s)` in `<cpic.h>`: a section without interrupts that leaves the enable as it found it.
* `#elifdef` and `#elifndef` are honoured. Before, one inside a skipped group was passed over, which compiled the `#else`
  group without a message.

## 0.4.2
* `float` addition, subtraction, multiplication and division on the PIC18 and PIC16 are assembly routines that take their
  operands in the scratch registers, in place of the C of `include/__float.h`. The results are bit for bit what they were,
  except which NaN comes back from adding two NaNs. On the PIC18F27Q10, in flash added and cycles a call: `x + y` from
  1358 bytes and 628 cycles to 386 and 132, `x * y` from 1350 and 1270 to 384 and 181, `x / y` from 934 and 1104 to 300
  and 621 (XC8 -Os: 654 and 238, 606 and 455, 504 and 1261). The PIC16 has no multiplier, and there the product takes a
  loop of 24 steps. The `<math.h>` functions gain as well: `logf` went from 4850 bytes to 2936 and takes about a quarter of
  the cycles. The dsPIC33 keeps the C routines.

## 0.4.1
* A loop counter that is read after its loop (`for (i = 0; i < 10; i++) ...; use(i);`, or the same written as a `while`) is kept in a
  byte when its exit value fits one, and so is a `long` counter read by byte (`(uint8_t)i`, `i >> 8`): both took the full width before.
  A compare of such a byte with a constant is made on the byte. The counter must still be the routine's own variable, written
  only by constants and by loops that test it first against a constant, and never have its address taken.
* `a[i] = p[i]` into a small local array (2 to 4 byte elements) reads through FSR0 and writes `movff POSTINC0, PLUSW1`, and a
  value loaded through a pointer is stored from the statement that stores it, instead of going through a temporary: the copy
  loop of a 5-element `int` array is 14 words smaller on the PIC18, and `ring_cmd` 26 words (1432 to 1380 bytes, XC8 -Os 1396).

## 0.4.0
* An index scaled by the element size inside a `for` loop over a byte with constant bounds (`a[i]` over `int` elements, `i` up to
  127) is worked out in a byte, and a temporary holding such an index is read where it is used, up to two statements on, so
  the store takes the indexed form: `a[i] = v[i]` over `int`s is 8 words smaller on the PIC18.
* A bit test that jumps over a jump (`btfss` / `bra L1` / `bra L2` / `L1:`) becomes the opposite test with the one jump, as the
  source-line comment and statement marker between the two jumps no longer hide the pair: a word less each time (`if (c < 0) break;`).
* `x = c ? a : b` writes `x` from each arm instead of building the value in a temporary and copying it: two words less for a
  16-bit pointer or integer.
* `&array + index` on the PIC18 adds the array's address to the index as two immediates (`movlw low(a)` / `addwf`, `movlw high(a)` /
  `addwfc`) in place of staging the address in a temporary first: 4 words less at each use, 52 bytes in a 1.5 KB program.
* A loop counter wider than a byte (`int i`, `unsigned`, `size_t`) is kept in a byte when its loop has a constant start and
  limit that a byte holds: `for (i = 0; i < 10; i++)` with an `int` counter takes the code of one with an
  `unsigned char`, 28 bytes less on the PIC18F27Q10. The counter must be the routine's own variable, used only by such
  loops and read as a whole, and its loop must be a `for` whose value after the loop nothing reads. PIC18 and PIC16.
* `memset`, `memcpy` and `memmove` index their arguments in place of walking pointers. A call with the address of an object
  and a constant size reaches the object directly and counts in a byte: `memset(buf, 0, 10)` went from 84 to 38 bytes of
  flash and `memcpy(a, b, 16)` from 118 to 72 (PIC18F27Q10, XC8 -Os: 88 and 104). A call with a run-time size is a few
  bytes smaller too. `x | 0` and `x ^ 0` fold away, which is what lets a pointer to a data object that went through the
  generic-pointer form reach the object.
* Smaller start-up code for initialised arrays and structures on the PIC18: where it is shorter, their initial values are
  kept in program memory and copied by a loop, in place of a `movlw` and `movwf` for each byte. A 64-byte table went from
  302 to 128 bytes of flash on the PIC18F27Q10 (XC8 -Os: 140). A table that is mostly zeros or `0xFF`, or too short to
  pay for the loop, is still stored byte by byte.
* A byte divided by a constant of 1 to 255 (`a / 10`, `a % 10` on an `unsigned char`, which C widens to `int`) is
  divided on bytes, in place of the 16-bit signed divide with its routines of some 55 words. `a % 10` went from 136 to 28
  bytes of flash on the PIC18F27Q10; `benchmarks/size/fixmath.c` is 118 bytes smaller on the PIC18F45K22 and 47 words on
  the PIC16F18345. PIC18, PIC16 and dsPIC33.
* Faster shifts on the PIC18, in every build. A constant shift of a widened byte (an index such as `i * 8` or `y >> 3`)
  or of one remaining byte uses a rotate and a mask, or one `mullw`, in place of a loop. A shift by a count known only at
  run time moves whole bytes first, so at most seven bit passes remain. With `-O2`, more 16 and 32-bit constant shifts
  are written out. On the PIC18F27Q10 `benchmarks/large/large.c` takes 15% fewer cycles and 86 bytes less flash;
  `benchmarks/bench.c` takes 3% fewer cycles and 54 bytes more, for the byte steps in the shift routines it uses.
* `-O2` now builds for speed (PIC18 and PIC16): repeated instruction runs stay inline instead of becoming shared routines,
  and more code is written out. On the PIC18F27Q10 `benchmarks/bench.c` takes 48% fewer cycles and 14% more flash, and
  `benchmarks/large/large.c` 21% fewer cycles and 24% more flash. Before, `-O2` was accepted and did nothing. A build
  with no option, `-Os` or `-O1` is unchanged, and the last `-O` option now counts (`-O0 -Os` used to stay at `-O0`).
* Much smaller `printf` and `sprintf` for plain conversions: `%d %i %u %x %X` with no flags and no width (or padded with
  zeros alone), and `%c %s` with no width, call routines of their own that need no division and no buffer. A program that
  has no `sprintf` and uses no count of a `printf` also passes each character straight to `putch`. On the PIC18F27Q10 a
  program that prints one `unsigned int` with `%u` went from 640 bytes of flash and 64 of RAM to 160 and 15. Sizes compared
  with XC8 and examples are in section 9.6.4 of the manual. The small numeric routines are for the PIC18 and PIC16; the dsPIC33 does not use
  them. A program that has both a plain and a padded conversion of one kind (`%d` and `%5d`) carries both routines and
  can be somewhat larger than before.

## 0.3.0
* The `.elf` file maps the code to the lines of the C source, with `pic-as`, the built-in assembler and XC-DSC alike, and
  describes the globals, parameters and locals with their C types, so that PicSim shows the source and the variables.
  The hex file does not change. Before, the lines were those of the generated assembly and there were no variables.

## 0.2.0
* `cpic --version` prints the version.
* A built-in assembler for the PIC18 and the enhanced mid-range PIC16: `cpic` can write the hex file without `pic-as` or
  a device pack, with `--builtin-assembler`, and does so by itself when no `pic-as` is found. The hex file is byte for
  byte the one `pic-as` makes (`tests/hexasm.rs` compares them for every part). It also writes the `.elf`, `.sym` and
  `.map` files a debugger uses. It does
  not link assembly modules; inline assembly it cannot read is an error that names the line.
* The PIC16 parts no longer define `__PIC18__`: each part defines the macro of its own family, `__PIC18__`, `__PIC16__`
  or `__dsPIC33__`, and the architecture macro MPLAB XC8 v4.00 defines for it, `_PIC18`, `_PIC14E` (the 32-bank
  PIC16F183xx) or `_PIC14EX` (the 64-bank PIC16 parts). On the PIC16, `<xc.h>` defines `__PICC__` and `__PICCPRO__`
  in place of `__PICC18__`, as XC8 does. Checked part by part against `xc8-cc -E`; `tests/cli.rs` holds the test.
* `<xc.h>` defines the version macro XC8 v4.00 defines, `__XC8_VERSION` (40000: the version times 10000), and `__XC`
  (1), in place of `_XC8_VERSION` (4000), which XC8 does not define. Source that tested `_XC8_VERSION` should test
  `__XC8_VERSION`.
* The user's guide is revision F: a notice, a revision history (chapter 13), a glossary (Appendix C), an option summary,
  the PIC16 and dsPIC33 in the chapters on register usage, interrupts, the generated assembly, linking and the build
  summary, and a reference entry for each macro of `<cpic.h>`.
* `<math.h>` (every function and macro of C99 7.12, `float` precision) and `<errno.h>`, on the PIC18, the PIC16 and the
  dsPIC33. A function the program does not call takes no space; the errors are listed in section 9.9 of the manual, and
  `tests/mathlib.rs` measures them and compares the simulated results with the host's bit for bit.
* A division of constants that gives a NaN, such as `0.0f / 0.0f`, is a constant expression (it was `E-CONST`).
* Smaller enhanced mid-range PIC16 code, now below XC8 `-Os` on every program of `benchmarks/size` (PIC16F18345: kernels
  206 to 163 words, XC8 175; textproto 506 to 416, XC8 440):
  * An element of an array, or of a constant table, of at most 256 bytes chosen at run time is reached with the low byte
    of its offset alone: a 16-bit, signed or computed index (`items[i].value`, `names[idx]` with an `int8_t`, `i * 3`)
    is no longer worked out in 16 bits. FSRnH is the object's own high byte when the object lies inside one 256-byte
    block of the FSR's addresses; otherwise the carry goes to it. An index outside the object is undefined in C and
    then reaches another byte (docs/DIALECT.md).
  * A signed compare with a constant is the sign bit against 0 (`x < 0` is one `btfsc`), one byte after `xorlw 0x80`,
    and a wider value by its sign and then an unsigned subtract from the constant's first non-zero byte; a byte
    promoted to `int` is compared as a byte when the constant fits. `x <= 127` of a `signed char` variable needs no code.
  * A branch to a branch goes straight to the second one's target, as on the PIC18.
  * `movwf X` / `movf X, f` after an instruction that set Z from the value (`moviw`, `andlw`, `movf m, w` ...) drops the
    second test.
  * `d[n++] = '0' + v % 10; v /= 10;` shares one division between the remainder and the quotient, as two adjacent
    statements already did.
  * Start-up clears two runs of banked RAM at most 16 bytes apart with one loop, the bytes between included, unless one
    of them belongs to a `__persistent` or `__at` object. The result no longer depends on where the layout happens to
    leave a temporary between two arrays.
* Fixed, wrong code in optimised PIC16 builds: a condition that ends in a bit test of `WREG`, used as a value, loaded the
  0 before the test (no such test was generated before the signed compares above).
* `tests/c/signed_const_cmp.c` is checked against host-compiled values: XC-DSC answers `(int8_t)(x / 2 + 1)` against 0
  inconsistently (for x = -128, `< 0` and `>= 0` both hold), and XC8 gets an `int8_t` against 300 wrong on the PIC16.
* Smaller PIC18 code: a value built in a scratch register or in an inlined routine's result and then copied with `movff`
  into a byte outside the Access Bank is built in that byte (`movwf D, b`), where BSR already selects its bank all along.
  The same goes for a `volatile` byte when the copy follows its only store (a result that is written once and not read,
  such as `res[1] = crc32(...)`). `benchmarks/bench.c` went from 5702 to 5686 bytes; it now also runs in the simulator
  (`tests/c/bench.c`) and must leave the host build's results.
* Smaller PIC18 code: a binary operation whose left operand is an array element (or a variable, a widening, a sum with a
  constant) and whose right operand is any expression with no call works the right one out first and moves it to `__B`
  through `__A`: four copies, not eight through a temporary. `benchmarks/bench.c` went from 5748 to 5712 bytes. A left operand
  that is a sum with a variable, or a product of two bytes (`ma[i * 6 + k]`), counts too: 5712 to 5702.
* Smaller code on every target: a read through a `const T *` tests whether the address is in data or program memory, and
  keeps both reads. Where every value that can reach the pointer variable is a data address, or every one is a program
  address (a RAM buffer passed to a routine, a string literal passed to another), the test and the unused read are now
  dropped. A program of UART, SPI, ADC and timer code on the DSPIC33CK64MC105 went from 534 to 460 words. A program that
  declares `__int24` is left as it was, and so is a pointer that raw `asm` names, that is a global, or that a routine
  entered from outside the call graph (a handler, an address taken) can set.
* Smaller PIC18 code: `p[i]` with a pointer variable and a 16-bit index variable adds the two straight into FSR0, six
  words instead of eight and no use of `__A0:__A1`.
* Fixed, wrong output: a `putch` that itself calls `sprintf` (with text only: a conversion of a number makes the formatting
  routines recursive, which is refused) left the outer `printf` writing into that buffer and counting from zero. The
  destination and the count are now put back after each call of `putch`.
* Fixed, wrong code in optimised enhanced mid-range PIC16 builds: the stores to a routine's `Result` were deleted when its
  bytes lay where the parameter of the next call is (`(long)half(6.0f)` gave the previous value), because the copy between
  them is of a byte to itself and nothing then read the `Result` under its own name. This was why a routine's result could
  not share its callee's on that family (`float2` on the 16F15386 and 16F18076); it does now.
* The PIC16 code generator now refuses, as the PIC18 and dsPIC33 ones do, a routine that an interrupt routine and the
  main line both reach if copying it did not separate them. (None is known to get that far.)
* Fixed, wrong output: `printf` and `sprintf` could evaluate an argument after part of the text had been written. A
  function in an argument that used `sprintf` (a recursive call included) sent the rest of the text to its own buffer, and
  `printf` could print what `putch` had changed. An argument of `sprintf` that read the buffer saw the new text. The
  arguments are now all evaluated first, which takes a little more flash and RAM.
* The address of a local of a recursive function is now also refused (`E-UNSUPPORTED`) where it is stored in a global or
  through a pointer, by the function or by one it calls, or comes back in a structure result. These were compiled without
  a message, and a later level could read its own object instead. The check is cautious and refuses some correct
  programs too (section 5.7.3).
* Smaller and faster code with optimisation on: a pointer parameter that every call sets to the same object is replaced
  by the object; `a[n++] = x` no longer copies `n` first; the low byte of a 16-bit variable shifted right by 4 to 7 is
  made from its two bytes (PIC18 and PIC16); `if (a & b)` of two 8-bit values is an 8-bit test; a `for` loop that never
  reads its counter counts down with `decfsz`; and a loop counter used again by a loop with a variable limit no longer
  stops the other loops over it from being optimised.
* A string literal among the variable arguments can now be taken with `va_arg` of `char *`: it gets a copy in RAM, as one
  given to a `char *` does. It was an error or a warning.
* `__func__` is now a `const char` array, as in C, not a string literal: `_Generic` sees `const char *`, giving it to a
  `char *` is warned about, and it can no longer initialise an array (`char s[] = __func__;`).
* A variable length array is now given back by a `goto` that leaves its block or goes back to before its declaration,
  and one declared in a `for` when the loop ends. Such loops took more of the pool on every pass until the part reset.
* `%s` of 256 characters or more no longer hangs `printf` and `sprintf`.
* A `goto` to a label inside a branch that a constant condition skips (`if (0) { here: ... }`) no longer fails to link
  on the PIC18 and the dsPIC33.
* A string literal may be given to a `char *`, as C allows: it then gets a copy in RAM (section 5.3.8.5). Written
  directly this was an error; through `?:` it was only warned about, and the pointer read the wrong memory.
* The address of a local of a recursive function passed into a call that can come back to that function is now refused
  (`E-UNSUPPORTED`). It was compiled without a message, and the next level read and wrote its own object instead.
* Fixed, wrong code in optimised builds: a function that returns its own parameter (`return p;`) could be called without
  the argument, and return an old value.
* Fixed, wrong code in optimised PIC18 builds: arithmetic after a read from a `const` table (`-tab[k]` of a `long`) could
  take the table's address for 0 in its carries.
* Fixed, wrong code in optimised PIC18 builds: a bank selection could be removed after a call of a function whose code is
  split among others (`printf`), so that a variable of another bank was read or written.
* Fixed: `#pragma push_macro` and `pop_macro` were ignored without a message, so a macro kept the definition given in
  between. They now save and restore it, in the `_Pragma` form too.
* Fixed: `_Pragma("once")` was ignored, and a macro argument named more than once in the body was expanded each time, so
  `__COUNTER__` in it gave different numbers.
* Variable arguments: a pointer to an object is now passed as a generic pointer (3 bytes; ADR 0006), and `va_arg` of a
  pointer to a non-`const` object converts it back, so `const` need not match between the call and `va_arg`. Fixed: a
  string literal taken with `va_arg(ap, char *)`, or a `char *` taken as `const char *`, read the wrong bytes with no
  diagnostic. A program-memory address that `va_arg` takes as a data pointer is now an error or a warning (section 5.8.5).
  This changes the layout of the variable arguments: a program that takes a pointer argument with `va_arg` of an integer
  type (undefined in C) now reads the wrong bytes.
* Fixed, dsPIC33: a variable argument after one of an odd size (`f(n, "abc", 5)`) was read at an odd address, which traps.
  Each variable argument now takes a whole number of words.
* Fixed: a data address read from a `volatile` object or returned by a call and converted to a generic pointer
  (`const char *g = vp;`) was read twice.
* A size benchmark against XC8 and SDCC (benchmarks/size, tools/size-bench).
* The optimiser now runs on the C program (it was built but never called, though section 5.13 of the manual describes it):
  constants are propagated through arguments and results, calls made from one place are folded in, and a counted `for`
  loop whose counter nothing reads afterwards becomes a counting loop (no entry jump, an equality test at the end, or a
  `decfsz` count). On a 3,000-word test program of 16 pieces of firmware code the image is 5% smaller (6412 to 6078 bytes)
  and 3% faster, and the results are unchanged. `-O0` still turns it off. The enhanced mid-range PIC16 does not yet share a
  routine's `Result` with its callee's (`float2` on the 16F15386 and 16F18076 gives a wrong value when it does).
* Fixed, enhanced mid-range PIC16: the routines an interrupt routine calls share RAM with nothing, as on the PIC18. They
  could share it with the main line's locals, so an interrupt in the middle of a loop could change its counter.
* The dsPIC33: the six parts of the dsPIC33CK64MC105 family build and run (section 2.1.8); `irq(SOURCE)` names an interrupt
  source, `_Alignas(2)` is honoured, and assembly modules are linked with the program.
  The dsPIC33CK64MC105 builds and runs. Assembled and linked with `xc-dsc-gcc`. Structures and
  `_Alignof` follow XC-DSC's alignment on this part. Reads through pointers into program memory, `__at` objects in RAM,
  `__persistent`, handlers named after the interrupt source or trap, `ei()` and `di()` work. Tests: `tests/dspic.rs`, with
  XC-DSC as the oracle. Fixed on the way: a constant stored in a bit took its truth, not its lowest bit; the stack could
  start at an odd address.
* The enhanced mid-range PIC16: all 67 PIC16F/PIC16LF parts with a description (13xxx, 15xxx, 17xxx, 18xxx families) are accepted.
  Interrupts (one vector), `__at` objects (their RAM is reserved), `__persistent`, pointers to program memory, `#pragma config`
  and assembly modules work as on the PIC18; section 2.1.7.
* Fixed: a comparison of a data pointer with a pointer that may point to either memory compared only the low bytes of the
  data pointer, so `memmove` of overlapping buffers could copy in the wrong direction.
* Fixed: label addresses written in the `.S` listing (and sizes in `--report`) were wrong after a `GLOBAL` or `EXTRN` line,
  and after a label with an instruction on the same line, in inline assembly.
* The vector table of the PIC18-Q41: `__interrupt(irq(...), base(...))`, with `default`, the source-number parameter, several
  tables and any number of routines per priority.
* A function that an interrupt routine shares with the main line, or two routines share, is now copied for each routine, as
  XC8 does, instead of refused: also the `float`, `long long` and `printf` routines.
* Fixed: a variadic function whose only named parameter is one byte lost its variable arguments when optimised.
* Assembly modules (`.s`, `.S`, `.asm`, `.as`) on the command line are assembled and linked with the program: a routine
  labelled `_name:` is the C function `void name(void)`, and modules name C objects `C_name`.
* `printf` and `sprintf` take `%e`, `%E`, `%g`, `%G`, `%p`, and `*` for a width or a precision.
* XC8's `__persistent` is supported: such an object is not cleared at start-up. `__near`, `__far` and `__bank(n)` are
  accepted and ignored, as XC8 does by default; `__section` is ignored with a warning (`W-SECTION`).
* The user's guide is rewritten after the MPLAB XC8 user's guide, chapter for chapter: preface, overview, a How To chapter,
  the driver with an example command line for every option, the C language, the generated assembly, assembling and linking,
  the build output, the library (every header and function), messages, the implementation-defined behaviour of C99 annex
  J.3, and the differences from XC8, with the tutorial and the decision records as appendices. Every C example is compiled,
  and most are run, by `tests/manual.rs`. `docs/MANUAL.md` is now the front page and contents.
* `#pragma config`: once one setting is given, every configuration register is written, the ones not named with their
  default from the device pack, so `pic-as` no longer warns for each.
* `<stdlib.h>` has `div`, `ldiv`, `div_t` and `ldiv_t`.
* A value assigned to a `__bit` keeps its lowest bit, as in XC8 (it was taken as `_Bool`); a constant other than 0 and 1 warns.
* `__at` may be written before the name as well as after the declarator. A `const` object placed with `__at` is in program
  memory and read with table reads. In RAM, an object placed with `__at` has its bytes reserved (no other object, frame or
  stack is put on them), is not cleared at start-up, and can be indexed; one at address 0 is warned about (`W-AT`). A refused
  `__at` declaration is one error, not one followed by "not declared" for each use.
* `--help` lists `-funsigned-char`, `-O1`, `-O2`, `-Os` and `-h`. A device name may start with `PIC` in any case, and an
  unknown one is answered with the list of parts that have a description.
* An unsigned division by a constant power of two is a shift, and the remainder a mask, instead of a call of the division
  routine.
* The program's labels and RAM objects are `GLOBAL` in the assembly, so they are in the ELF file and the map's symbol table.
* `float`, `long long` or `printf` work in both an interrupt routine and the main line is one error that says which, instead
  of one error for each internal routine.
* `printf` takes the `hh` length modifier, and warns (`W-PRINTF`) when an integer argument is wider than its conversion takes
  or a `float` is given to an integer conversion. A program that uses only `sprintf` no longer has to define `putch`.
* An assembly file named on the command line is refused plainly (a `.S` file was read as C).
* A delay by a variable count at a clock that is not a whole number of cycles per unit is `E-DELAY`, at the call, from the
  front end.
* Taking the address of a 256th function is refused (`E-UNSUPPORTED`); the pointer, one byte, would have read as null.
* The message for a structure used as a number says what a structure can do; it named a milestone and said a structure
  could not be passed or returned, which it can.
* `DIALECT.md` rows for pointers, `__at`, `__bit` and `#pragma config` are brought up to date, with the XC8 guide's sections,
  and a row for the `printf` length modifiers is added.
* Fixed: an object whose address is taken could be placed at data address 0 (the K22's Access Bank starts there), so a
  pointer to it was a null pointer.
* A `const` object placed with `__at` is in program memory whatever its address, so `const unsigned char x __at(0xF81)` now
  names a byte of program memory, not the register at F81h: declare registers `volatile` without `const`. Its address is a
  constant and may initialise a static pointer. A later definition that gives it a value, an object that would run past
  3FFFFFh, and such a declaration of a name that is a typedef or a function are refused.
* On the PIC18-Q41, objects may be placed with `__at` above 0xFFF, where its RAM goes on (its data addresses are 14 bits);
  they were taken as outside data memory. On every part, an object placed with `__at` that would run past the end of data
  memory is refused.
* Fixed: a `movff` naming an address above 0xFFF as a number with an offset (`0x1480+1`, a byte of an object placed with
  `__at` on the Q41) stayed `movff`, whose 12-bit operand reached the wrong byte; it is now `movffl`.
* `printf` refuses `h` and `l` together in one conversion (`%hld`); the `W-PRINTF` message names `h` and `hh` and says how
  many bits `%hh` prints.
* The interrupt message for `printf` routines says "`printf` or `sprintf` formatting", since `sprintf` uses them too.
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
