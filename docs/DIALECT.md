# cpic dialect (ADR 0007)

Everything the C standard leaves open, and what `cpic` does. Changing a row needs an ADR.
Each row names its source and its test. "Oracle" means the fact was checked on 2026-12-01 by compiling a
`_Static_assert` with the installed MPLAB XC8 v4.00 (`xc8-cc -mcpu=18F27Q10 -std=c99`), which accepted it.
The XC8 user's guide is not installed on this machine; where a row says **TO VERIFY** the guide is the source still to read.

| Topic | Choice | Source | Test |
|---|---|---|---|
| `char`, `short`, `int`, `long` | 8, 16, 16, 32 bits | C99 5.2.4.2.1 allows it; oracle | `tests/c/dialect.c` |
| `long long` | 64 bits, two words, arithmetic by a library (ADR 0005); a shift count of 64 or more gives 0 (all ones for `>>` of a negative value), division by zero gives all ones with the remainder equal to the dividend; a 64-bit access is not atomic | C99 requires ≥ 64; oracle | `tests/llfuzz.rs`, `tests/c/ll.c` |
| `float`, `double`, `long double` | all 32-bit IEEE binary32, round to nearest even, denormals read as zero; arithmetic by a library | oracle | `tests/floatfuzz.rs`, `tests/c/float.c` |
| Plain `char` | **unsigned** (`-fsigned-char` flips it) | oracle: `(char)-1 > 0` holds; `limits.h` of the XC8 library switches on `'\0'-1 > 0` | `tests/c/dialect.c` |
| Pointers | 16-bit data, not in M2 | oracle | — |
| Integer promotion | operands narrower than `int` become `int` (16-bit signed) | C99 6.3.1.1 | `tests/c/arith.c` |
| Usual arithmetic conversions | C99 6.3.1.8 on the widths 16 and 32 | C99; oracle (`-1 < 1u` is false) | `tests/c/arith.c` |
| Comparison and logical results | type `int`, value 0 or 1 | C99 6.5.8; oracle | `tests/c/arith.c` |
| Integer literal type | first of `int`, `long` (decimal); `int`, `unsigned int`, `long`, `unsigned long` (hex/octal) that fits | C99 6.4.4.1; oracle | `tests/front.rs::literal_types` |
| Signed overflow | wraps (two's complement); the optimiser may not assume otherwise | C99 leaves it undefined, so this is legal | `tests/c/arith.c` |
| Right shift of a negative value | arithmetic | oracle: `-1 >> 1 == -1` | `tests/c/arith.c` |
| Shift count ≥ width or negative | the count is taken as an unsigned 8-bit value; a count of the width or more gives 0 (for `>>` of a negative value, all ones); never traps. A constant count outside `0..width-1` gets a warning | C99 6.5.7p3 leaves it undefined | `tests/c/shifts.c` |
| Division or remainder by zero | quotient all ones, remainder = dividend, no trap; a constant zero divisor is an error in a constant expression and a warning elsewhere | ABI §3; C99 leaves it undefined (ADR 0007) | `tests/c/arith.c` |
| `INT_MIN / -1` | wraps to `INT_MIN` | undefined in C99 | `tests/c/arith.c` |
| Bit-fields | at most 8 bits, taken from the low bit of a byte upwards and never across a byte boundary (a field that does not fit starts the next byte); only unsigned: a plain or `signed` `int` field is unsigned; a field reads as `unsigned char` (`_Bool` for a `_Bool` field); `:0` ends the byte; an unnamed field takes its bits and is no member; the address of a field and `sizeof` of one are errors. A one-bit field of an object addressed directly is a single `bsf`/`bcf`; any other store is a read-modify-write of its byte, which an interrupt that changes the same byte can interleave with | XC8 DS-50002737L 5.3.5.2 and 11.10 | `tests/c/bitfields.c` |
| Evaluation order | operands are evaluated left to right; an assignment, `++`/`--`, `?:` or `&&`/`||` with side effects on the right of a binary operator makes the left operand be read first. Calls inside an expression run where the back end puts them (unspecified in C) | C99 6.5p3 leaves it unspecified | `tests/c/order.c` |
| `main` | `int main(void)` or `void main(void)`; its return value is discarded and the program then halts; `__STDC_HOSTED__` is 0 | freestanding, C99 4p6; oracle | `tests/c/blink.c` |
| Recursion depth | a recursive routine keeps its frame and its return address on the software stack (ADR 0008), so the depth is bounded by RAM, not by the 31-level hardware stack. The stack takes the RAM the program leaves free (`--stack-size N` fixes it). A call that would overflow it sets PCON0.STKOVF and executes RESET, as a hardware-stack overflow does with STVREN set. The compiler cannot prove the depth of a recursive routine | ADR 0008; DS40002043F p.93, p.110-112 | `tests/c/recursion.c`, `tests/c/stack_overflow.c` |
| Static storage | zero-initialised at start-up, then initialised | C99 6.7.8p10 | `tests/c/init.c` |
| Automatic variables | not zeroed: reading one before it is written is undefined, as the standard says | C99 6.7.8p10 | — |
| Device registers | until `xc.h` compiles (M4), an identifier that is not declared and names a special function register of the target is that register, `volatile unsigned char` (`unsigned int` for the joined pairs such as `FSR0`) | PLAN §3 | `tests/c/blink.c` |
| Names in the assembly | `C_<name>` for a global or function, `C_<function>__<name>` for a local; the report and the simulator use these | ABI §4 | `tests/exec.rs` |
| Preprocessor integers | 64-bit (`intmax_t`/`uintmax_t` of the translation, C99 6.10.1p4) | C99 | `src/pp.rs::tests::pp_arithmetic` |
| Standard selection | `-std=c99` or `-std=c11` (default `c11`); `__STDC_VERSION__` is `199901L` or `201112L` | C99 6.10.8, C11 6.10.8 | `tests/front.rs::std_macros` |
| `__at(addr)` | after a file-scope declarator: the object is at that data address, not allocated, not initialisable; above 0xFFF (configuration, ID) it is declared but unreadable | what `pic18f27q10.h` writes; oracle (`tests/c/at.c` agrees with xc8-cc). **TO VERIFY** in the user's guide for the corners | `tests/c/at.c`, `tests/front.rs::at_bit_and_uint24` |
| `__bit` | only with `__at(byte*8+bit)`; reads and converts like `_Bool` | same; oracle | `tests/c/at.c` |
| `__int24`, `__uint24` | 24-bit integers; `int` conversions and arithmetic are the usual ones at 24 bits | same; oracle | `tests/c/at.c` |
| `__interrupt()` | single vector at 0008h; with a priority named, `high_priority` at 0008h and `low_priority` at 0018h, IPEN set at start-up; no priority = high when another routine names one; one routine per vector; `void f(void)` only; not callable; may call functions, but a function reached from it is not also used by the main line or another routine | XC8 DS-50002737L 5.8.1.1, 5.9.1.1-5.9.1.2; DS40002043F 15.1-15.3 | `tests/c/isr1.c`, `tests/c/isr.c`, `tests/c/isr_calls.c`, `tests/front.rs::interrupt_routines` |
| `#pragma config` | `setting = value` (device-description name first, then a number) and `register = number`; only the registers named are written, from their default; other pragmas ignored | XC8 DS-50002737L 5.2.4 | `tests/c/config.c`, `tests/front.rs::config_pragma` |
| Pointer to function | one byte holding the number of the function (1.., 0 is null); a call goes through a dispatcher per signature that tests the number and calls the function directly; no conversion to an integer, an address or another function type; at most 255 address-taken functions; `sizeof` is 1 (XC8: 2 or 3) | design choice: exact call graph for the shared back end (PLAN G4) | `tests/c/fnptr.c`, `tests/c/fnptr_rec.c`, `tests/front.rs::function_pointers` |
| `_Generic` | the controlling expression is converted as an operand (qualifiers dropped, array and function become pointers) and is not evaluated; the chosen expression is the only one lowered. `char`/`unsigned char`, `short`/`int` and `float`/`double`/`long double` are one type each, so an association list naming two of a pair is `E-GENERIC` and a `short` expression selects `int:` | C11 6.5.1.1; this type system (`CTy`) | `tests/c/generic.c`, `tests/front.rs::generic_selection_is_checked`. The installed XC8 stops with "unknown expression type" on any `_Generic`, so there is no oracle |
| Compound literals | a block-scope one is an automatic object initialised each time the expression is evaluated; a file-scope one is static; a `const` one made of constants is in program memory | C99 6.5.2.5 | `tests/c/complit.c` |
| `_Alignas`, `_Alignof` | every type has alignment 1, `max_align_t` would be 1; `_Alignas(0)`, `(1)` and `(type)` are accepted and have no effect; a larger power of two is an extended alignment this target does not support (C11 6.2.8p4 allows refusing it) | C11 6.2.8, 6.7.5; the data layout has no alignment | `tests/front.rs::alignas_is_checked` |
| `wchar_t`, `char16_t`, `char32_t` | `long` (32 bits, signed, as XC8's `wchar_t`), `unsigned int` (UTF-16 units), `unsigned long` (code points). A source character is read as UTF-8; a `u` literal outside the BMP is a surrogate pair, a `u` character constant must be one unit. `u8` string literals are the UTF-8 bytes of a narrow string; `u8'x'` is C23 and refused | C11 6.4.4.4, 6.4.5, 7.28; oracle (`sizeof(wchar_t) == 4`, signed) | `tests/c/wide.c` |
| Variable length arrays | automatic objects with one run-time first dimension, taken from a pool of 256 bytes (`--vla-size`) used as a stack, given back at the end of the block and at `break`, `continue`, `return`; too large a size resets the part; not in code an interrupt routine can reach | ADR 0010; C11 makes VLAs optional, and `__STDC_NO_VLA__` stays 1 | `tests/c/vla.c`, `vla_pool.c`, `vla_trap.c`, `vla_trap_long.c` |
| `<string.h>` search results | `memchr`, `strchr`, `strrchr`, `strstr` return `const` pointers (C returns `void *` / `char *`), so a result inside program memory stays a valid generic pointer; assigning it to a non-const pointer warns (`W-PTR-QUAL`) | ADR 0003 | `tests/c/string.c` |

## Not decided here
* The pointer conversion rule between data and program memory (gate T3, ADR 0003).
* `__persistent`, `__eeprom`, `__interrupt(__base/__irq/__flags)`: M5, later.
