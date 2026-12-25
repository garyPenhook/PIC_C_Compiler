# 5. C Language Features

Part of the [cpic C Compiler User's Guide](../MANUAL.md).

This chapter describes the C that `cpic` accepts and what it becomes on the device: the types and their sizes, where objects
are placed, how functions are called, how interrupts are written, what runs before `main`, and the preprocessor. Its sections
are those of chapter 5 of the XC8 user's guide, in the same order.

## 5.1 C Standard Compliance

### 5.1.1 The standards

`cpic` compiles C99 (ISO/IEC 9899:1999) and C11 (ISO/IEC 9899:2011) as a *freestanding implementation* (C99 4p6): a program
starts at `main`, and the library is the freestanding headers with much of the hosted library besides (chapter 9). The
standard is chosen with `-std=` (section 4.6.2); C11 is the default and stays the default; `-std=c23` adds most of C23's language, and Appendix F lists, feature by feature, what is supported of C11 and of C23. [`CONFORMANCE.md`](../CONFORMANCE.md) goes through the
standard clause by clause, with the tests that check each.

The whole language is supported, with the exceptions of section 5.1.3. In particular, these are all supported, each in its
section of this chapter: every integer type up to `long long` (64 bits); `float` and `double` (32-bit IEEE 754); `_Complex`; structures
and unions, by value, as parameters, results and in assignment; bit-fields as wide as their type; pointers to data, to
program memory and to functions; recursion; variadic functions with `<stdarg.h>`; variable length arrays; compound literals;
designated initialisers; flexible array members; `_Generic`, `_Static_assert`, `_Alignof`, `_Noreturn`, anonymous structures
and unions; wide and Unicode string literals.

### 5.1.2 Features accepted that change nothing

| Feature | Why |
|---|---|
| `restrict` | a promise the compiler does not use |
| `inline` | the optimiser decides what to inline (section 5.8.6) |
| `_Noreturn`, `<stdnoreturn.h>` | checked for nothing; a `_Noreturn` function that returns simply returns |
| `register` | only its rule that the address of such an object cannot be taken (section 5.4.7) |
| `_Alignas(1)`, `_Alignas(0)`, `_Alignas(type)` | every type has alignment 1 on the PIC18 and PIC16, so these change nothing; for the dsPIC33 see section 2.1.8 |
| `static` and qualifiers in an array parameter, `int a[static 4]` | the qualifiers are the pointer's own; `static` is a promise the compiler does not check |
| `#pragma` other than `config`, `once`, `push_macro` and `pop_macro` | ignored, as C99 6.10.6 allows (section 5.14.4) |

### 5.1.3 Features refused

A feature that is not supported is refused with a message that says what is missing, usually `E-UNSUPPORTED`; it is never
compiled as something else.

| Feature | Notes |
|---|---|
| `_Imaginary` | optional in C99 and C11; `_Complex` is provided (section 9.10.6) |
| `_Atomic`, `_Thread_local`, `<threads.h>` | `__STDC_NO_ATOMICS__`, `__STDC_NO_THREADS__` are 1 |
| `_Alignas` of more than 1 | data is never aligned |
| Hexadecimal floating constants, `0x1.8p3` | Supported |
| `_BitInt(N)` of more than 32 bits (C23) | Appendix F |
| A call through a pointer to a variadic function | |
| K&R parameter lists, `int f(a, b) int a, b; {...}` | a `()` declaration means "parameters not given", as in C99 |
| A `case` label inside a statement nested in the `switch`'s body (Duff's device) | |
| XC8's `__reentrant`, `__nonreentrant`, and `__attribute__` other than `interrupt` | section 5.3.14 |

<!-- check: error E-UNSUPPORTED -->
```c
_Atomic int x;
```

### 5.1.4 Implementation-defined behaviour

What the standard leaves to the implementation is listed, item by item, in chapter 11.

## 5.2 Device-Related Features

### 5.2.1 Device support

The parts are those of section 2.1.1, chosen with `--device`. `#include <cpic.h>` declares the registers of that part
(section 5.2.3). For source written for XC8, `#include <xc.h>` is `<cpic.h>` and also defines `__XC`, `__XC8`, `__XC8_VERSION` (`40000`)
and `__PICC18__` (PIC18) or `__PICC__` (PIC16), so that such source compiles unchanged where it uses only what `cpic` supports
(section 9.7.10).

### 5.2.2 Instruction set support

The compiler writes the standard PIC18 instruction set only. The extended instruction set changes the meaning of Access Bank
addresses below 60h, which the compiler's code uses, so `#pragma config XINST = ON` is refused (section 5.2.4.4).

### 5.2.3 Device header file: `<cpic.h>`

`<cpic.h>` declares, for the part named with `--device`:

* every special function register, as a `volatile` object placed with `__at` at its address: `PORTB`, `TRISB`, `T0CON0`;
* the registers of two or three bytes as one object of that size as well: `TMR1` (16 bits), `NVMADR` (24 bits);
* each register's named bits and fields, as a structure of bit-fields in a union, with the name `REGbits`:
  `LATBbits.LATB0`, `T0CON1bits.T0CKPS` (a 4-bit field), `T0CON1bits.T0CKPS0` (its bit 0);
* the macros of Microchip's header: `_T0CON1_T0CKPS_POSN`, `_T0CON1_T0CKPS_MASK`, `_T0CON1_T0CKPS_SIZE`,
  `_T0CON1_T0CKPS_LENGTH`, `IDLOC0_ADDRESS`, `BANKMASK`, the `IRQ_` interrupt numbers of the PIC18-Q41;
* each bit whose name is unique in the part as a `__bit` object (section 5.3.4): `RB0`, `TMR0IF`;
* the macros of section 5.2.8 (`NOP()`, `ei()`, ...) and of section 5.2.9 (`__delay_ms`, `_delay`).

The compiler writes these declarations from its description of the part, with the names, addresses and types of Microchip's
device header for the part (`<pic18f27q10.h>` in the device pack); the test `tests/device_header.rs` compares the two for every
part. Not declared are the `const` program-memory objects of Microchip's header (`_CONFIG1L`, `_DIA_MUI`; section 5.2.5 shows
how to read those locations), the `_bit` operands for inline assembly (`ACC0_bit`), and `_DEPRECATED`.

```c
#include <cpic.h>

int main(void)
{
    TRISB = 0x00;                       /* a register */
    T0CON1bits.T0CKPS = 8;              /* a 4-bit field: 1:256 */
    LATBbits.LATB0 = 1;                 /* a bit, through the register's structure */
    RB1 = 0;                            /* a bit, by its own name (__bit) */
    TMR1 = 0x1234;                      /* TMR1H:TMR1L as one 16-bit register */
    return 0;
}
```

A program may include Microchip's own header for the part (`#include <pic18f27q10.h>`, found in the device pack) instead of,
or besides, `<cpic.h>`. Two files of one program, one with each header, disagree about the types of some `REGbits` and are
refused (`E-REDECL`): use one header throughout.

### 5.2.4 Configuration bit access

The configuration words are set with `#pragma config`, which takes one or more items separated by commas:

```c
#pragma config FEXTOSC = OFF, RSTOSC = HFINTOSC_64MHZ   /* settings, by name */
#pragma config WDTE = OFF
#pragma config WDTCPS = 0x0B                            /* a setting given as a number */
#pragma config CONFIG4H = 0xFF                          /* a whole register */
#pragma config IDLOC0 = 0x15, IDLOC1 = 0x1234           /* ID locations */
```

#### 5.2.4.1 Settings

`SETTING = VALUE` sets one field of a configuration register. The setting is named as the data sheet's configuration chapter
names it, and the value either by one of its names or as a number that fits the field, in decimal or `0x` hexadecimal. The
names of the values are those of Microchip's device pack, which also lists them in XC8's `docs/chips` folder; a name that is
not a value of the setting is refused with the list of its values:

<!-- check: error E-CONFIG -->
```c
#pragma config WDTE = MAYBE
```

<!-- check: output -->
```
example.c:1:1: error[E-CONFIG]: 'MAYBE' is not a value of WDTE (values: OFF, SWDTEN, NSLEEP, ON)
```

A setting the part does not have is refused with the nearest names:

<!-- check: error E-CONFIG -->
```c
#pragma config WDTEN = OFF
```

Names of settings and values are taken in any case. A name of a value wins over a number when both could be meant
(`WDTPS = 32` names the value `32` where the setting has one by that name).

#### 5.2.4.2 Whole registers

`REGISTER = NUMBER` sets all 8 bits of a configuration register, named as the device pack names it (`CONFIG1L` to `CONFIG6H`
on the PIC18F27Q10 and the K22 parts, `CONFIG1` to `CONFIG10` on the PIC18-Q41). A number that does not fit 8 bits is refused.
Settings given after it change its fields.

#### 5.2.4.3 ID locations

`IDLOCn = VALUE` sets the ID location `n`: on the Q10 and Q41 a 16-bit word at 200000h + 2n, on the K22 parts a byte at
200000h + n (`n` from 0 to 7). The value is decimal or `0x`
hexadecimal; a value that does not fit the location is cut to its low 8 or 16 bits with the warning `W-CONFIG`. Section 3.3.2.2 shows how
to read an ID location from the program.

#### 5.2.4.4 What is written, and the settings the compiler looks after

* A program without `#pragma config` writes no configuration word at all: the hex file has none, and the part keeps whatever
  it was programmed with before (on a new part, its defaults).
* Once one item is given, every configuration register is written: the registers named with the values given, starting from
  their defaults, and every other register with its default value from the device pack. This is what `pic-as` would do with a
  warning for each register not named; writing them here gives the same hex file without the warnings.
* In a program with an interrupt routine, on the PIC18-Q41, `MVECEN` is written without being asked: `ON` when the routines
  name their sources with `irq()` and so fill the vector table, `OFF` when they do not and so sit at the two fixed vectors
  (DS40002214G 11.3.3; section 5.9.3). The other setting is refused.
* `XINST = ON` is refused in every program (section 5.2.2).

<!-- check: error E-CONFIG; device 18F16Q41 -->
```c
#pragma config MVECEN = ON
void __interrupt() isr(void) { }
```

#### 5.2.4.5 Configuration in programs of several files

`#pragma config` lines belong to the whole program; put them in one file. Within a file a later line wins. Two files that give
one bit different values are refused (`E-CONFIG`); two files that give the same value, or set different bits, are accepted.

### 5.2.5 Program memory symbols

Locations above the code (the ID locations, the configuration words, and the device and revision IDs) are read from C by
declaring a `const` object at their address with `__at`. Such an object is in program memory and is read with table reads
(section 5.4.4):

<!-- check: results cfg:1 done:1; expect cfg=140 done=1 -->
```c
#pragma config FEXTOSC = OFF, RSTOSC = HFINTOSC_64MHZ
const unsigned char config1l __at(0x300000);    /* CONFIG1L (DS40002043F 4.7) */
volatile unsigned char cfg, done;

int main(void)
{
    cfg = config1l;             /* 0x8C: RSTOSC = 000, FEXTOSC = 100, bit 7 unprogrammed */
    done = 1;
    return 0;
}
```

On the PIC18F27Q10 the device ID is at 3FFFFEh and the revision ID at 3FFFFCh (DS40002043F table 11-1):
`const unsigned int device_id __at(0x3FFFFE);`. Not every location can be read by a table read on every part: on the
PIC18F27Q10 the data EEPROM, at 310000h, cannot (DS40002043F table 12-1; section 3.4.14 reads it).

### 5.2.6 Using SFRs from C code

With `<cpic.h>`, a register is an object of the program like any other, except that it is `volatile` and has a fixed address:
it may be read, written, have its address taken (`&PORTB`), be passed by address, and have its bits used through its
`bits` structure.

Without `<cpic.h>`, an identifier that is not declared and is the name of a special function register of the part is taken to
be that register, as a `volatile unsigned char`, or a `volatile unsigned int` for the registers of two bytes (`FSR0`, `TMR1`):

<!-- check: nomain -->
```c
int main(void)
{
    TRISB = 0;                  /* no header: TRISB is the register */
    LATB = 0x55;
    return 0;
}
```

#### 5.2.6.1 Registers the compiler uses

The compiler's code uses `WREG`, `STATUS`, `BSR`, `FSR0`, `FSR1`, `PRODL`, `PRODH`, `TBLPTR` and `TABLAT`, and `FSR2` in a
program with recursion (section 5.6). A C program may read and write them, but their values are not kept from one statement
to the next. The return stack registers (`TOS`, `STKPTR`) and `PCL`/`PCLATH`/`PCLATU` should not be written from C.

### 5.2.7 Bit instructions

A one-bit field, a `__bit` object, or a test of one bit with a constant mask is set, cleared and tested with the single-bit
instructions `bsf`, `bcf`, `btfss` and `btfsc`, also on registers outside the Access Bank (after a bank selection):

<!-- check: nomain -->
```c
#include <cpic.h>
int main(void)
{
    LATBbits.LATB0 = 1;
    if (PORTB & 0x02)
        LATBbits.LATB2 = 0;
    return 0;
}
```

<!-- check: listing -->
```asm
    bsf LATB, 0, c
    btfss PORTB, 1, c
```

A store of a variable into a one-bit field is a test and a set or clear; a field of several bits is changed with a
read-modify-write of its byte.

### 5.2.8 Special instructions

`<cpic.h>` gives one-instruction macros:

| Macro | Instruction | Does |
|---|---|---|
| `NOP()` | `nop` | nothing, one cycle |
| `CLRWDT()` | `clrwdt` | clears the watchdog timer |
| `SLEEP()` | `sleep` | enters Sleep (or Idle, as the part is set up) |
| `RESET()` | `reset` | a software reset |
| `ei()` | | sets the global interrupt enable: `INTCONbits.GIE`, or `INTCON0bits.GIE` on the PIC18-Q41 (GIEH with priorities) |
| `di()` | | clears it, and on the PIC18F27Q10 and K22 parts repeats until it reads clear (section 5.9.6) |
| `di_save(s)`, `ei_restore(s)` | | keep the enable in `s` and clear it, then set it again only if it was set (section 9.7.5) |

### 5.2.9 Delays

```c
#include <cpic.h>
#define _XTAL_FREQ 64000000          /* the clock, in Hz */

void pulse(unsigned char n)
{
    LATBbits.LATB0 = 1;
    __delay_us(25);                  /* a constant delay: exact */
    LATBbits.LATB0 = 0;
    __delay_ms(n);                   /* a variable delay: n milliseconds */
}
```

`__delay_ms(n)` and `__delay_us(n)` wait `n` milliseconds or microseconds at the clock frequency `_XTAL_FREQ`, which the program
defines before the call as a whole number of hertz from 1 MHz to 100 MHz. The compiler counts the instruction cycles of the
loop it writes, four clock periods each (section 2.1.5), so a constant delay is exact to the cycle. An interrupt during a delay
makes it longer by the interrupt's time.

* `n` may be a constant expression of any size, or a variable of 8 or 16 bits. A variable delay needs a clock at which one
  unit is a whole number of cycles (at 64 MHz, 16 cycles per microsecond: any whole number of MHz divisible by 4 works).
* `_XTAL_FREQ` is what you tell the compiler; it is not checked against the oscillator configuration. A floating-point value
  is refused: write `64000000`, not `64e6`.
* A delay with no `_XTAL_FREQ` defined, or with a value out of range, is `E-DELAY`. XC8's `_delay(n)` waits exactly `n`
  instruction cycles, a constant from 0 to 50463240; it needs no `_XTAL_FREQ`.

<!-- check: error E-DELAY -->
```c
#include <cpic.h>
#define _XTAL_FREQ 500000
void wait(void) { __delay_ms(1); }
```

## 5.3 Supported Data Types and Variables

### 5.3.1 Integer data types

| Type | Bits | Range | XC8 |
|---|---|---|---|
| `_Bool`, `bool` | 8 | 0, 1 | same |
| `char` | 8 | 0 to 255 (unsigned by default; −128 to 127 with `-fsigned-char`) | same |
| `signed char` | 8 | −128 to 127 | same |
| `unsigned char` | 8 | 0 to 255 | same |
| `short`, `int` | 16 | −32768 to 32767 | same |
| `unsigned short`, `unsigned int` | 16 | 0 to 65535 | same |
| `__int24`, `__uint24` | 24 | −8388608 to 8388607, 0 to 16777215 | same |
| `long` | 32 | −2147483648 to 2147483647 | same |
| `unsigned long` | 32 | 0 to 4294967295 | same |
| `long long` | 64 | −9223372036854775808 to 9223372036854775807 | same |
| `unsigned long long` | 64 | 0 to 18446744073709551615 | same |
| `__bit` | 1 | 0, 1 | same (section 5.3.4) |

Signed types are two's complement. Multi-byte values are stored with the least significant byte at the lowest address
(little-endian), in RAM and in program memory alike. `<stdint.h>` names the types of 8, 16, 32 and 64 bits (`int8_t` to
`uint64_t`, the `least` and `fast` types, `intptr_t`, `intmax_t`, and their limits); the 24-bit types have no `<stdint.h>`
name. `<limits.h>` gives the limits above.

Types of one size and signedness are still different types, as C has it: `char` is neither `signed char` nor `unsigned char`,
and `short` is not `int`. The code is the same whichever is used; `_Generic` tells them apart, and mixing pointers to two of
them is warned about (`W-PTR-TYPE`), as is declaring one name with two of them (`W-REDECL-TYPE`).

<!-- check: results ok:1 done:1; expect ok=1 done=1 -->
```c
#include <limits.h>
#include <stdint.h>
_Static_assert(sizeof(int) == 2 && sizeof(long) == 4 && sizeof(long long) == 8, "sizes");
_Static_assert(sizeof(__int24) == 3 && INT_MAX == 32767 && CHAR_MAX == 255, "limits");

volatile unsigned char ok, done;
uint32_t word = 0x11223344;

int main(void)
{
    const unsigned char *b = (const unsigned char *)&word;
    ok = b[0] == 0x44 && b[3] == 0x11;      /* little-endian */
    done = 1;
    return 0;
}
```

### 5.3.2 Floating-point data types

`float`, `double` and `long double` are distinct types with one representation: the 32-bit IEEE 754 binary32 format, with a sign bit, 8 bits of
exponent and 23 of fraction, as in XC8. `<float.h>` describes it (`FLT_DIG` 6, `FLT_EPSILON` about 1.19e−7, `FLT_MAX` about
3.40e38), with the `DBL_` and `LDBL_` macros equal to the `FLT_` ones.

| Property | `cpic` |
|---|---|
| Operations | `+ - * /`, the comparisons, `!`, `?:`, `++ --`, compound assignment, conversions to and from every integer type |
| Rounding | to nearest, ties to even |
| Infinities and NaNs | as IEEE 754; a NaN is unequal to everything, itself too |
| Subnormal numbers | read as zero; a result too small to be normal becomes a zero of the same sign |
| Conversion to an integer | towards zero; a NaN gives 0, a value out of range the nearest limit of the type (C leaves both undefined) |
| Constants | decimal (`1.5`, `2e3`, `0.5f`) and hexadecimal (`0x1.8p3`), folded at compile time and rounded once, to nearest even |
| Functions | `<math.h>` (section 9.9) |
| Not provided | floating-point exceptions and rounding modes (`<fenv.h>`, section 9.10.3), and `printf`'s `%a` |

A program that uses `float` or `double` gets a library of routines, added before its own source; a program that does not use
them does not see it, and a routine that is not called takes no space. The library is written in C, except that on the PIC18
and the enhanced mid-range PIC16 addition (and with it subtraction), multiplication and division are assembly. On the
PIC18F27Q10 an addition takes about 130 instruction cycles, a multiplication 180 and a division 620 (averages over 32 pairs
of operands), and each of the three routines is under 400 bytes. The library is checked bit for bit against the host's
single-precision arithmetic by the test `tests/floatfuzz.rs`.

<!-- check: results ok:1 done:1; expect ok=1 done=1 -->
```c
#include <float.h>
volatile unsigned char ok, done;
volatile float a = 7.5f, b = 2.0f, zero = 0.0f;

int main(void)
{
    float q = a / b;                            /* 3.75 */
    int i = (int)(a * 3);                       /* 22.5 cut towards zero: 22 */
    float inf = a / zero;
    ok = q == 3.75f && i == 22 && inf > FLT_MAX && sizeof(double) == 4;
    done = 1;
    return 0;
}
```

Floating point on an 8-bit core is slow (a division takes hundreds of cycles) and the library takes program memory: use
integers or fixed point where speed or size matter. `%`, shifts and the bit operators refuse a floating operand (`E-TYPE`).

### 5.3.3 64-bit integers

`long long` and `unsigned long long` have 64 bits. The PIC18 has no 64-bit arithmetic, so a 64-bit value is eight bytes, copied
like a structure, and its operators are routines in C that the compiler adds to a program that uses the type
([ADR 0005](../adr/0005-64-bit-integers.md)).

* Everything C allows on an integer works with them: arithmetic, bitwise and shift operators, comparisons, conversions to and
  from every integer and floating type, parameters and results (also of recursive functions), arrays and members,
  initialisers, `switch`, and `%lld`, `%llu`, `%llx` in `printf`.
* A shift by 64 or more gives 0 (all ones for `>>` of a negative value); a division by zero gives all ones and a remainder equal
  to the dividend, as for the other types (chapter 11).
* An operation is a call and some copying: a multiplication takes about as long as a 32-bit division, a division runs a loop of
  64 steps. Keep `long` where 32 bits are enough.
* An interrupt can change a 64-bit variable between the reads of its bytes. The routines are copied for an interrupt routine
  that uses them, like any function (section 5.9.4).
* A 64-bit bit-field, and a conversion between a 64-bit integer and a pointer, are refused (`E-TYPE`). A `const` 64-bit object
  is kept in RAM.

<!-- check: results ok:1 done:1; expect ok=1 done=1 -->
```c
volatile unsigned char ok, done;
volatile unsigned long long big = 0xFFFFFFFFull;

int main(void)
{
    unsigned long long sq = big * big;          /* 0xFFFFFFFE00000001 */
    ok = (sq >> 32) == 0xFFFFFFFEull && (unsigned long)sq == 1 && sq / big == big;
    done = 1;
    return 0;
}
```

### 5.3.4 Bit data types and variables

`__bit` is XC8's one-bit type: an object that holds 0 or 1. It is the type of a file-scope or `static` object, or what a function
returns. The compiler keeps eight such objects to a byte, clears them at start-up, and reads and writes them with the
single-bit instructions, so an interrupt routine and the main line may each use their own flags of one byte.

<!-- check: results r:1 done:1; expect r=2 done=1 -->
```c
volatile unsigned char r, done;
static __bit ready, busy;

static __bit odd(unsigned char n)
{
    return n;                   /* the lowest bit of n */
}

int main(void)
{
    ready = 1;                  /* bsf */
    busy = 6;                   /* the lowest bit of 6 is 0 */
    r = ready + busy + odd(7);  /* 1 + 0 + 1 */
    done = 1;
    return 0;
}
```

* A value assigned to a `__bit`, or returned as one, keeps its lowest bit: `busy = 6` clears it. A constant other than 0 and
  1 is warned about (`W-OVERFLOW`). (A `_Bool`, by contrast, is 1 for any value other than 0.)
* A `__bit` reads as an `unsigned char` of 0 or 1.
* As in XC8, it cannot be a parameter, an automatic variable, an array, a member or what a pointer points to, and it cannot
  be initialised: code sets it. A `__persistent __bit` keeps its value over a reset.

With `__at` a `__bit` names one bit of a byte in RAM or of a register, at a *bit address*: the byte's address times 8, plus
the bit's number (0 for the least significant):

<!-- check: results r:1 done:1; expect r=10 done=1 -->
```c
volatile unsigned char flags __at(0x050);
extern volatile __bit ready __at(0x050 * 8 + 3);    /* bit 3 of flags */
volatile unsigned char r, done;

int main(void)
{
    flags = 0;
    ready = 1;                  /* bsf 0x50, 3 */
    r = flags;                  /* 8 */
    ready = 6;
    r += ready + 2;             /* 8 + 0 + 2 */
    done = 1;
    return 0;
}
```

The `extern` is optional; with or without it, the object takes no storage of its own: it is the bit at that address. RAM given
to a `__bit` this way is kept from other objects (section 5.4.5). `<cpic.h>` declares the uniquely named bits of the part's
registers this way: `RB0`, `TMR0IF`, `GIE`.

### 5.3.5 Boolean type

`_Bool` (and `bool` of `<stdbool.h>`) takes a byte that holds 0 or 1: any non-zero value converted to it is 1.

<!-- check: results b:1 done:1; expect b=1 done=1 -->
```c
#include <stdbool.h>
volatile unsigned char b, done;
int main(void)
{
    bool x = 6;                 /* 1 */
    b = x;
    done = 1;
    return 0;
}
```

### 5.3.6 Structures and unions

* **Layout.** Members follow one another with no padding, in the order declared, as in XC8: `sizeof` a structure is the sum of
  its members' sizes, and `offsetof` a member the sum of those before it. A union is as large as its largest member, and all its
  members start at its first byte. The
  dsPIC33 pads as XC-DSC does, to keep words on even addresses (section 2.1.8).
* **Anonymous** structures and unions (C11) are members whose members are reached directly, as in the example of section
  3.3.4.2.
* **By value.** A structure may be assigned (`a = b`), passed as an argument, returned (`s = f();`, `f().x`), and be the value
  of `?:`, `=` and `,`. An argument may be at most 128 bytes and a result at most 255; a function that returns a structure may
  not be recursive, nor be called through a function pointer.
* **Initialisers** follow C99 6.7.8: nested braces, braces left out, `.member` and `[index]` designators, chained (`[1].x = 3`),
  string literals for `char` arrays, and an initialiser that is another structure (`struct S b = a;`).
* **`const`.** A `const` structure or union with constant initialisers is kept in program memory (section 5.3.13.1).
* **Flexible array member.** A last member `unsigned char data[];` adds nothing to `sizeof`, cannot be initialised, and is
  reached through a pointer to a larger object; such a structure may not be an array element or a member.

<!-- check: results ok:1 done:1; expect ok=1 done=1 -->
```c
#include <stddef.h>
volatile unsigned char ok, done;

struct msg {
    unsigned char kind;         /* offset 0 */
    unsigned int  id;           /* offset 1: no padding */
    long          value;        /* offset 3 */
};
_Static_assert(sizeof(struct msg) == 7 && offsetof(struct msg, value) == 3, "packed");

static struct msg make(unsigned char k, long v)
{
    struct msg m = { .kind = k, .value = v };   /* id is 0 */
    return m;
}

int main(void)
{
    struct msg a = make(2, -5), b;
    b = a;
    ok = b.kind == 2 && b.id == 0 && b.value == -5 && make(1, 9).value == 9;
    done = 1;
    return 0;
}
```

### 5.3.7 Bit-fields in structures

Bit-fields are laid out as in XC8 for fields of up to 8 bits, and `cpic` adds fields as wide as their type
([ADR 0012](../adr/0012-wide-and-signed-bit-fields.md)):

* **Fields of up to 8 bits** are allocated from the least significant bit of a byte upwards, and never cross a byte: a field
  that does not fit in what is left of the byte starts the next byte, and the rest of the byte is left unused.
* **Wider fields**, up to the width of their type (16 for `int`, 32 for `long`), start at a byte boundary and take the bytes
  they need, low byte first; the following field may use the rest of the last of those bytes.
* **An unnamed field** of some width leaves that many bits unused. A field of width 0 ends the current byte: the next field
  starts a new byte.
* **Signedness.** A field of plain `int` is unsigned, as in XC8. A field of any other type has that type's signedness, so
  `signed int s : 4` holds −8 to 7. (XC8 makes every field unsigned, with a warning for a signed one.)
* **Types.** A field may be of any integer type, `_Bool`, or an enumeration.
* **Reading.** A field of up to 8 bits reads as a `char` of its signedness, a field of up to 15 bits as `int`, and a wider
  field as its own type.
* A constant that does not fit a field is cut to it, with `W-OVERFLOW`. The address of a field and `sizeof` of a field are
  errors.

This structure:

```c
struct ctrl {
    unsigned mode  : 3;
    unsigned       : 2;         /* unused */
    unsigned on    : 1;
    unsigned level : 4;         /* does not fit the 2 bits left: starts byte 1 */
    unsigned count : 12;        /* wider than a byte: starts byte 2 */
    unsigned flag  : 1;         /* in the last byte of count */
};
```

is laid out in 4 bytes:

```
byte 0   bit 7  6   5   4   3   2   1   0
             -  -  on   -   -  [ mode  ]
byte 1   bit 7  6   5   4   3   2   1   0
             -  -   -   -  [   level   ]
byte 2   bit 7  6   5   4   3   2   1   0
            [         count 7..0        ]
byte 3   bit 7  6   5   4   3   2   1   0
             -  -   - flag [count 11..8 ]
```

and the program checks it:

<!-- check: results ok:1 done:1; expect ok=1 done=1 -->
```c
volatile unsigned char ok, done;

struct ctrl {
    unsigned mode  : 3;
    unsigned       : 2;
    unsigned on    : 1;
    unsigned level : 4;
    unsigned count : 12;
    unsigned flag  : 1;
};
_Static_assert(sizeof(struct ctrl) == 4, "four bytes");

union view { struct ctrl c; unsigned char b[4]; };

int main(void)
{
    union view v = { 0 };
    v.c.mode = 5;               /* byte 0 bits 0-2: 101 */
    v.c.on = 1;                 /* byte 0 bit 5 */
    v.c.level = 9;              /* byte 1 bits 0-3 */
    v.c.count = 0xABC;          /* byte 2 = 0xBC, byte 3 bits 0-3 = 0xA */
    v.c.flag = 1;               /* byte 3 bit 4 */
    ok = v.b[0] == 0x25 && v.b[1] == 0x09 && v.b[2] == 0xBC && v.b[3] == 0x1A;
    done = 1;
    return 0;
}
```

A field of width 0, and signed fields:

<!-- check: results ok:1 done:1; expect ok=1 done=1 -->
```c
volatile unsigned char ok, done;

struct s {
    unsigned a : 2;
    unsigned   : 0;             /* end the byte */
    unsigned b : 2;             /* byte 1, bits 0-1 */
    signed int t : 4;           /* signed: -8 to 7 */
    int u : 4;                  /* plain int: unsigned, 0 to 15 */
};
_Static_assert(sizeof(struct s) == 3, "three bytes");

int main(void)
{
    struct s x = { 0 };
    x.t = -3;
    x.u = 15;
    ok = x.t == -3 && x.u == 15 && x.t < 0;
    done = 1;
    return 0;
}
```

A store to a field is a read-modify-write of its bytes, shared with the fields beside it: an interrupt routine that changes a
field in the same bytes can have its change lost (section 5.9.7).

### 5.3.8 Pointer types

| Pointer | Size | Points to |
|---|---|---|
| `T *`, `void *` (data pointer) | 16 bits | an object in data memory |
| `const T *`, `const void *` (generic pointer) | 24 bits | an object in data memory or in program memory |
| pointer to function | 8 bits | a function, by its number |

<!-- check: nomain -->
```c
_Static_assert(sizeof(char *) == 2, "data pointer");
_Static_assert(sizeof(const char *) == 3, "generic pointer");
_Static_assert(sizeof(void (*)(void)) == 1, "function pointer");
int main(void) { return 0; }
```

#### 5.3.8.1 Data pointers

A pointer to a type that is not `const` holds the 12-bit data memory address, in 16 bits. It is followed with an FSR, so
any object in RAM and any special function register can be reached; `&PORTB` is such a pointer. The null pointer is 0, and no
object whose address is taken is placed at address 0 (an object you place there with `__at` is warned about, `W-AT`).

#### 5.3.8.2 Generic pointers to `const`

A pointer to a `const` type holds 24 bits: bit 23 set says the other bits are a data memory address, bit 23 clear says they are a
program memory address. A read through it tests the bit and uses an FSR or a table read. So one function can take a string from
program memory or from RAM:

<!-- check: results n:1 done:1; expect n=9 done=1 -->
```c
volatile unsigned char n, done;
const char in_rom[] = "flash";          /* program memory */
char in_ram[] = "ram!";                 /* RAM */

static unsigned char length(const char *s)
{
    unsigned char k = 0;
    while (*s++)
        k++;
    return k;
}

int main(void)
{
    n = length(in_rom) + length(in_ram);        /* 5 + 4 */
    done = 1;
    return 0;
}
```

A string literal is in program memory and is read there as a `const char *`; one given to a `char *` gets a copy in RAM
(section 5.3.8.5). Writing through a generic pointer is refused (it points to
`const`). Converting a generic pointer to a data pointer (a cast that drops `const`) gives the low 16 bits; it is meaningful only
when the pointer points to RAM.

#### 5.3.8.3 Conversions and qualifiers

Conversions between the kinds follow [ADR 0003](../adr/0003-pointer-kinds.md): a data pointer converts to a generic pointer
without a cast (adding `const`); `void *` converts to and from any data pointer; a null pointer constant converts to every
kind. A conversion that drops `const` or changes the signedness of the pointed-to type is warned about (`W-PTR-QUAL`,
`W-PTR-SIGN`), as is one between types that share a representation and are still different, such as `short` and `int` or
`char` and `unsigned char` (`W-PTR-TYPE`), and one between a pointer and an integer that is not a cast is warned about too
(`W-PTR-INT`).

<!-- check: warn W-PTR-QUAL -->
```c
const char *msg = "hi";
char *p;
void f(void) { p = msg; }
```

#### 5.3.8.4 Function pointers

A pointer to a function holds a number from 1 to 255 that names the function; 0 is the null pointer. A call through it goes to
a routine the compiler writes for the function type, which compares the number and calls the function directly. The
compiler therefore still sees every call a program can make, and works out the stack depth and the RAM that can be shared as
for direct calls.

* At most 255 functions may have their address taken.
* A cast converts a function pointer to a pointer to any other function type and back, and it still names the same
  function. So `void (*)(void)` can hold any of them, cast back before the call. A call through a type whose result or
  parameters do not match the function's, which C leaves undefined, calls nothing here, and its result is not set.
  Types that share a representation match.
* Without a cast the two types must be the same (`E-TYPE`).
* A function pointer cannot be converted to an integer or to a data pointer.
* `sizeof` a function pointer is 1 (XC8: 2 or 3).
* A function reached through a pointer from an interrupt routine and from the main line is copied, as for direct calls.

<!-- check: results r:2 done:1; expect r=12 done=1 -->
```c
volatile int r;
volatile unsigned char done;

static int twice(int x) { return 2 * x; }
static int square(int x) { return x * x; }
static int (*const ops[])(int) = { twice, square };

int main(void)
{
    r = ops[0](2) + ops[1](2) + ops[1](2);     /* 4 + 4 + 4 */
    done = 1;
    return 0;
}
```

#### 5.3.8.5 String literals as `char *`

C gives a string literal the type `char[]`, so `char *p = "yes";` is valid. A data pointer cannot reach program memory, so a
literal used this way gets a copy in RAM, filled at start-up, and the pointer is to that copy. This holds where the literal
is assigned, initialises an object, is passed to a parameter, returned or cast, whether it is written alone, moved along
(`"abc" + 1`) or chosen by `?:` from other literals, data pointers and null. A literal among the variable arguments of a
function that may take one with `va_arg` of a data pointer is copied too (section 5.8.5):

<!-- check: results r:3/1 done:1; expect r[0]=89 r[1]=101 r[2]=111 done=1 -->
```c
volatile unsigned char r[3], done, on = 1;
static char *answer = "yes";

static char first(char *s) { return s[0]; }

int main(void)
{
    char *p = on ? "no" : "maybe";
    answer[0] = 'Y';          /* the copy is in RAM */
    r[0] = answer[0];
    r[1] = answer[1];
    r[2] = first(p + 1);
    done = 1;
    return 0;
}
```

There is one copy of a literal however often it is used, and none of a literal only used as `const char *`. The copy takes
RAM for the whole run and program memory to fill it, and is listed as `(string literal copy)` (section 8.2.2): declare
`const char *` where the text is only read. C leaves writing to a literal undefined; here it changes the copy, which every
other use of that literal as `char *` sees, and not the one in program memory.

No copy serves in these cases:

* A pointer that already is `const char *` when it is converted: a variable, a parameter, a result, or `&"abc"[1]`.
* A `?:` one of whose arms is such a pointer, a `const` object, or a literal already moved along (`c ? "ab" + 1 : "cd"`).

These are warned about (`W-PTR-QUAL`), and an address in program memory is lost by the conversion: the pointer then reads the
wrong memory.

### 5.3.9 Variable length arrays

An automatic array whose first dimension is a run-time value takes its bytes from a pool of RAM and gives them back at the end
of its block ([ADR 0010](../adr/0010-variable-length-arrays.md)):

<!-- check: results s:2 done:1; expect s=14 done=1 -->
```c
volatile int s;
volatile unsigned char done;

static int sum(int n)
{
    int a[n], i, t = 0;
    for (i = 0; i < n; i++)
        a[i] = i;
    for (i = 0; i < n; i++)
        t += a[i];
    return t + sizeof a;        /* sizeof a is n * 2, found at run time */
}

int main(void)
{
    s = sum(4);                 /* 0+1+2+3 + 8 = 14 */
    done = 1;
    return 0;
}
```

* The pool is 256 bytes unless `--vla-size N` says otherwise; it exists only in a program that has such an array, and `--report`
  lists it as `__vla_pool`. It is used like a stack: the arrays of a function that calls another lie below the other's.
* Any dimension may vary: `int m[3][n]`, `int m[n][n]`. `sizeof a` and `sizeof(int[n])` are computed at run time.
* Such an array cannot be initialised, be `static` or `extern`, or be a member. A function an interrupt routine can reach may
  not declare one. `__STDC_NO_VLA__` stays 1, as the arrays are limited to the pool.
* An array that does not fit what is left of the pool resets the part, as a too-deep recursion does (section 5.7.3). Size the
  pool for the worst case.
* `break`, `continue`, `return` and the end of the block give the arrays back, and so does a `goto` that leaves the block or
  goes back to before the declaration. An array declared in the first clause of a `for` is given back when the loop ends.

A pointer, a typedef or a parameter may also have a size found at run time (C99 6.7.5.2, a *variably modified* type). These
take nothing from the pool:

<!-- check: results s:2 done:1; expect s=1214 done=1 -->
```c
volatile int s;
volatile unsigned char done;
int grid[3][4] = { { 1, 2, 3, 4 }, { 5, 6, 7, 8 }, { 9, 10, 11, 12 } };

static int column(int rows, int cols, int m[rows][cols], int c)
{
    int i, t = 0;
    for (i = 0; i < rows; i++)
        t += m[i][c];
    return t * 67 + sizeof m[0];    /* sizeof m[0] is cols * 2 */
}

int main(void)
{
    s = column(3, 4, grid, 1);      /* (2+6+10) * 67 + 8 */
    done = 1;
    return 0;
}
```

* The size is worked out once, where the declaration is reached (on entry to the function for a parameter), and stays what it
  was then. One past 65535 bytes resets the part.
* Only a name without linkage may have such a type, so not a file-scope or `extern` one; no `goto` or `switch` may jump past
  its declaration into its scope; it cannot be a member of a structure or union.

### 5.3.10 Enumerations

An enumeration has the smallest of `unsigned char`, `signed char`, `unsigned int` and `int` that holds all its constants, as in
XC8; its constants have type `int`. With `-std=c23` an enumeration may name its type, `enum colour : unsigned char { ... }`,
and then it and its constants have that type; and one with a value beyond 16 bits is `long` or `unsigned long` (Appendix F).

<!-- check: nomain -->
```c
enum colour { RED, GREEN, BLUE };               /* unsigned char */
enum offset { DOWN = -1, UP = 1 };              /* signed char */
enum span { WIDE = 1000 };                      /* unsigned int */
_Static_assert(sizeof(enum colour) == 1 && sizeof(enum offset) == 1 && sizeof(enum span) == 2, "sizes");
int main(void) { return 0; }
```

### 5.3.11 Integer and floating-point constants

An integer constant has the first type of C99 6.4.4.1's list that holds its value: `int`, `long`, `long long` for a decimal
constant without a suffix; the unsigned types as well for one in octal or hexadecimal. The suffixes are `u`, `l`, `ll` and
their combinations, in either case. Binary constants, `0b1011`, are accepted, as in XC8 and C23.

<!-- check: nomain -->
```c
_Static_assert(sizeof(32767) == 2 && sizeof(32768) == 4, "decimal: int, then long");
_Static_assert(sizeof(0xFFFF) == 2 && 0xFFFF > 0, "hexadecimal: unsigned int");
_Static_assert(0b1011 == 11 && sizeof(5000000000) == 8, "binary; long long");
int main(void) { return 0; }
```

A floating constant is decimal (`1.5`, `.5`, `2e-3`, `1.0f`). Without a suffix it is a `double`, which here is the same type as
`float`; the suffixes `f` and `l` are accepted.

### 5.3.12 Character and string constants

* A character constant `'a'` is an `int` with the value of the character. A multi-character constant `'ab'` is warned about
  (`W-MULTICHAR`); its value is the characters' values, the first in the high byte.
* The escapes of C are supported: `\n \t \r \a \b \f \v \\ \' \" \?`, octal `\0` to `\377`, hexadecimal `\x41`, and the
  universal character names `é` and `\U0001F600`.
* A string literal is an array of `char` in program memory, ended with a zero byte; used as a value it is a `const char *`. Two
  literals next to each other are joined. Characters outside ASCII are stored as their UTF-8 bytes; `u8"..."` says so explicitly.
* Wide and Unicode literals (C11): `L"..."` is an array of `wchar_t` (`long`, 32 bits, as in XC8), `u"..."` of `char16_t`
  (`unsigned int`, UTF-16), `U"..."` of `char32_t` (`unsigned long`, UTF-32). `L'x'`, `u'x'` and `U'x'` likewise. `<uchar.h>`
  has the two types and no conversion functions.

<!-- check: nomain -->
```c
#include <uchar.h>
_Static_assert(sizeof("abc") == 4, "a zero byte ends the literal");
_Static_assert(sizeof(u"é") == 4 && sizeof(U"😀") == 8 && sizeof(u8"é") == 3, "UTF-16, UTF-32, UTF-8");
const char16_t greek[] = u"αβγ";
int main(void) { return 0; }
```

### 5.3.13 Standard type qualifiers

#### 5.3.13.1 `const`

An object declared `const` cannot be changed by the program. Where it is kept depends on what it is:

| `const` object | Kept in |
|---|---|
| An object or array of an integer type (up to 32 bits, `_Bool` and enumerations too), `float` or `double`, or a structure or union made of these, initialised with constants and not `volatile` | program memory: read with table reads; it takes no RAM and no start-up code |
| A structure or union that also holds pointers, or an array of them, when every pointer in it is null, a function, a string literal, another object in program memory, or a global or `static` object in RAM | program memory on the PIC18 and PIC16; RAM on the dsPIC33 |
| A `static const` array of such pointers, as `uint8_t *const settings[] = { &hour, &minute };` | program memory on the PIC18 and PIC16; RAM on the dsPIC33 |
| Any other pointer or array of pointers, a 64-bit integer or anything that holds one, a structure with a `volatile` member, or an object with a value known only when the program runs | RAM, given its value at start-up or where it is declared |
| An automatic scalar, structure or union | RAM, like any local |
| An object placed with `__at` | program memory (section 5.4.4) |
| A string literal | program memory (section 5.3.12); also in RAM when it is used as a `char *` (section 5.3.8.5) |

A structure that holds pointers, declared `extern` before it is defined, stays in RAM when something uses it before the
definition is compiled (the source files are compiled in the order given): the declaration does not say what its pointers
will be. Declared and only then defined, as in a file that includes its own header, it is in program memory.

A pointer to an object in program memory must be a `const T *` (section 5.3.8.2): giving `&table[0]` to a `struct row *`
is refused where the table is in program memory. A table that holds addresses of objects in RAM may be read that way: when
the program makes a data pointer or a number of any pointer to `const`, `(struct row *)p`, or names the table in `asm`, such
tables stay in RAM.

<!-- check: results v:1 done:1; expect v=30 done=1 -->
```c
volatile unsigned char v, done;
const unsigned char table[4] = { 10, 20, 30, 40 };   /* program memory */

int main(void)
{
    const unsigned char *p = table;
    v = p[2];
    done = 1;
    return 0;
}
```

<!-- check: error E-LVALUE -->
```c
const unsigned char limit = 5;
void f(void) { limit = 6; }
```

#### 5.3.13.2 `volatile`

Every read and write of a `volatile` object is made, once, in the order the program says. Use it for a register, for an
object shared with an interrupt routine, and for an object changed by inline assembly. An object whose address is taken is
treated as `volatile` by every optimisation, whether or not it is declared so ([ADR 0009](../adr/0009-address-taken-is-volatile.md)).

`volatile` does not make an access indivisible: a variable wider than a byte is read and written a byte at a time
(section 5.9.7).

#### 5.3.13.3 `restrict`

Accepted, and not used by the optimiser.

### 5.3.14 Special type qualifiers of XC8

XC8 has qualifiers that say where an object goes:

| XC8 | Use in XC8 | In `cpic` |
|---|---|---|
| `__persistent` | an object not cleared at start-up | supported, for objects with static storage duration |
| `__near` | put an object in the Access Bank | accepted and ignored, as XC8 does without `-maddrqual`; the compiler puts the most used objects there |
| `__bank(n)` | put an object in a bank | accepted and ignored; the compiler chooses banks |
| `__far` | external memory | accepted and ignored |
| `__section("name")` | an object or function in a named section | ignored, with a warning (`W-SECTION`); use `__at` for a fixed address |
| `__eeprom` | an object in data EEPROM | supported on the mid-range parts that have EEPROM, as in XC8 (section 5.4.6) |
| `__rom`, `__ram` | where a pointer may point | checked (below) |
| `__reentrant`, `__nonreentrant` | the stack model of a function | refused; recursion is detected (section 5.7) |

A `__persistent` object keeps what it holds over a reset that does not remove power. After power-on it holds whatever the RAM
does, so a program checks it, for example against a known pattern in another persistent object. It must be a file-scope or
`static` object (`E-DECL` otherwise); one with an initial value is initialised at every start, and the qualifier is warned
about (`W-PERSISTENT`). It is written before the type or beside it, not after a `*`. The compiler treats such an object as
`volatile`.

<!-- check: results boots:1 done:1; expect boots=3 done=1 -->
```c
#include <cpic.h>
volatile unsigned char boots, done;
__persistent unsigned int magic;
__persistent unsigned char count;

int main(void)
{
    if (magic != 0xBEEF) {              /* after power-on */
        magic = 0xBEEF;
        count = 0;
    }
    if (++count < 3)
        asm("reset");
    boots = count;
    done = 1;
    return 0;
}
```

`__rom` and `__ram` say which memory a pointer's target is in, and giving such a pointer an address that is not known to be
there is an error, as in XC8. `__rom` implies `const`. They go with the pointed-to type (`const char __rom *p`), and do not
change the pointer's size: a `const T *` still takes 3 bytes. An address from a `const T *` that says neither is taken at its
word.

<!-- check: error E-TYPE -->
```c
int in_ram;
const int __rom *p;

int main(void)
{
    p = &in_ram;                /* not in program memory */
    return 0;
}
```

### 5.3.15 Storage classes and definitions

* `static`, `extern`, `auto` and no storage class work as in C. A local without `static` is automatic: it lives in the
  function's frame (section 5.7.2); with `static` it keeps its value between calls.
* `register` is accepted; taking the address of a `register` object is an error, as C says.
* Objects with static storage duration are zero at start-up, then given their initial values (section 5.10.2). Automatic objects
  are not cleared: one that is read before it is written holds whatever its RAM held.
* A file-scope declaration with no initialiser and no `extern` is a *tentative definition* (C99 6.9.2), and its type may be
  completed later in the file: `int a[];` takes the size a later declaration gives, or one element; `struct s x;` may come
  before `struct s` is defined, which it must be by the end of the file. With `static` the type must be complete at once.

<!-- check: results n:1 done:1; expect n=6 done=1 -->
```c
volatile unsigned char n, done;
int sizes[];                    /* completed below */

static unsigned char next(void)
{
    static unsigned char counter;       /* zero at start-up, kept between calls */
    return ++counter;
}

int sizes[3];

int main(void)
{
    next();
    next();
    n = next() + sizeof sizes / sizeof sizes[0];   /* 3 + 3 */
    done = 1;
    return 0;
}
```

### 5.3.16 Identifiers

Identifiers may hold letters, digits, `_` and `$`, and are significant over their whole length. Letters beyond ASCII are
allowed, as UTF-8 or as universal character names (`\u00e9`), under every `-std`; the compiler writes one as `__u00E9_` in
its assembly and diagnostics show it as written (Appendix F). The names `C_...` and `__...` are those of the compiler's assembly (section 6.3); a C identifier never
clashes with them, because every C name is given the prefix `C_`.

## 5.4 Memory Allocation and Access

### 5.4.1 Address spaces

The PIC18 has two address spaces (section 2.1): program memory, which holds the code, the constant tables, the configuration
words and the ID locations, and data memory, which holds the special function registers and the general-purpose RAM. A data
pointer reaches data memory; a generic pointer reaches both (section 5.3.8). The compiler places every object and every
function itself; there are no sections, no linker script and no placement options. `--report` shows where everything went
(chapter 8).

### 5.4.2 Objects in data memory

#### 5.4.2.1 Objects with static storage duration

Global objects and `static` locals each have their own RAM for the whole run. Their bytes are cleared at start-up, and an
object with an initial value is then given it (section 5.10.2).

#### 5.4.2.2 Objects with automatic storage duration: frames

There is no data stack: the parameters, locals, temporaries and result of each function are at fixed addresses, its *frame*.
Two functions that can never be active at the same time — neither calls the other, directly or through others, and an
interrupt routine is not one of them — may have their frames at the same addresses. The compiler works out which from the
whole program's call graph, so the RAM a program needs is that of its deepest chain of calls, not the sum of its functions.

#### 5.4.2.3 Which bank

The compiler gives each object a place in the Access Bank or in banked RAM. It counts the accesses to each object, weighting
those in loops, and puts the most used in the Access Bank, where an access needs no bank selection; an object larger than what
is left goes to banked RAM, and may cross from one bank to the next. A C program never selects a bank.

<!-- check: results ok:1 done:1; expect ok=1 done=1 -->
```c
volatile unsigned char ok, done;
unsigned char big[700];         /* larger than two banks: crosses them */

int main(void)
{
    unsigned int i;
    for (i = 0; i < sizeof big; i++)
        big[i] = (unsigned char)i;
    ok = big[699] == (unsigned char)699 && big[256] == 0;
    done = 1;
    return 0;
}
```

### 5.4.3 Objects in program memory

A `const` object of the types section 5.3.13.1 lists, that has a constant initialiser, is kept in program memory, as are
string literals. It is read with a table read: the address goes into
`TBLPTR` and `TBLRD*+` copies each byte into `TABLAT`. An object may be as large as program memory allows.

### 5.4.4 Absolute objects in program memory

A `const` object placed with `__at` is in program memory at that address, from 0 to 3FFFFFh, and is read with table reads
(section 5.2.5). It takes no space of its own: it names what is there, whether it is code, an ID location, a configuration
word or the device ID. It cannot be written (`E-LVALUE`), and an object that would extend beyond 3FFFFFh is refused
(`E-CONST`).

This holds whatever the address: `const unsigned char x __at(0xF81)` names the byte at F81h of program memory, not the
register at that data address. Declare a register `volatile`, without `const`, as `<cpic.h>` does.

Its address is a constant, so it may initialise a static pointer: `static const unsigned char *p = &cfg;`.

With an initial value the object is put there (XC8 DS-50002737L 5.4.4.2): the compiler writes its bytes into the hex file at
that address. On the PIC16 the address is a word address, and each byte takes a word. The address must lie past the program's
code, which starts at 0 (the summary gives its size), and two such objects must not overlap; both are errors. A table of
addresses of other objects cannot be placed, and the dsPIC33 has no initialised form.

<!-- check: results r:1 done:1; expect r=15 done=1 -->
```c
const unsigned char settings[] __at(0x800) = { 1, 5, 9 };
volatile unsigned char r, done;

int main(void)
{
    r = settings[0] + settings[1] + settings[2];
    done = 1;
    return 0;
}
```

<!-- check: results id:2 done:1; expect id=4660 done=1 -->
```c
#pragma config IDLOC0 = 0x1234
volatile unsigned int id;
volatile unsigned char done;
const unsigned int idloc __at(0x200000);

int main(void)
{
    id = idloc;
    done = 1;
    return 0;
}
```

### 5.4.5 Absolute objects in data memory

`__at(address)` places a file-scope object at that address in data memory. It may be written after the declarator, as in XC8,
or before the name:

```c
volatile unsigned char buffer[16] __at(0x300);
volatile unsigned int __at(0x310) counter;
```

* **Reserved.** In general-purpose RAM, the bytes of the object are kept for it: the compiler places no other object, no
  frame and no stack there. Two objects placed at the same address share it, as written.
* **Not cleared, not initialised.** Start-up code does not touch the object (section 5.10.2), so it keeps its value over a reset
  that keeps the power; an initialiser is refused (`E-DECL`).
* **Address 0.** An object placed at address 0 has an address equal to the null pointer, and is warned about (`W-AT`). XC8's
  guide gives the same advice (DS-50002737L 5.4.4.1).
* **Missing memory.** An address where the part has neither RAM nor a register is accepted, as XC8 accepts it, and is
  warned about (`W-AT`), as are a `const` object past the end of program memory and a dereferenced constant data address
  with nothing there.
* **Registers.** An object at the address of a special function register is that register; `<cpic.h>` declares the registers
  this way.
* **Where.** Only at file scope, and the whole object must be in data memory, which ends at 0xFFF on the PIC18F27Q10 and the
  K22 parts and at the last general-purpose byte on the PIC18-Q41, whose data addresses are 14 bits (DS40002214G figure 9-3);
  an object that would run past the end is refused (`E-CONST`). An address beyond data memory is accepted only for a `const`
  object (section 5.4.4); for any other object it is refused, with the hint to make it `const`.
* **Several files.** The fixed address goes on the declaration the files share (in the header); declarations of one object
  that give it different addresses are refused (`E-REDECL`).

<!-- check: warn W-AT -->
```c
volatile unsigned char first __at(0x000);
```

<!-- check: results kept:1 done:1; expect kept=4 done=1 -->
```c
volatile unsigned char keep[4] __at(0x080);
unsigned char work[200];        /* placed around keep, never on it */
volatile unsigned char kept, done;

int main(void)
{
    unsigned char i;
    for (i = 0; i < 4; i++)
        keep[i] = 0xA0 + i;
    for (i = 0; i < 200; i++)
        work[i] = 0;
    kept = 0;
    for (i = 0; i < 4; i++)
        kept += keep[i] == 0xA0 + i;
    done = 1;
    return 0;
}
```

### 5.4.6 Variables in EEPROM

On the mid-range parts that have data EEPROM, `__eeprom` puts an object with static storage duration there, as XC8 does
(DS-50002737L 5.4.5.1). The objects take the EEPROM from byte 0 in the order declared. Their initial values, zeros without an
initialiser, are written into the hex file, so they are set when the part is programmed, not at each start.

<!-- check: results r:1 done:1; device 16F18076; expect r=14 done=1 -->
```c
#include <cpic.h>

__eeprom unsigned char count = 3;
__eeprom unsigned int limit[2] = { 10, 20 };
volatile unsigned char r, done;

int main(void)
{
    count++;                    /* a read, then a write */
    r = count + limit[0];       /* 4 + 10 */
    done = 1;
    return 0;
}
```

* An object is read and written a number at a time: scalars, array elements and structure members, with `=`, the compound
  assignments, `++` and `--`. A whole structure, a bit-field, `&` and a pointer to EEPROM are refused (`E-UNSUPPORTED`).
* Each access calls `eeprom_read` or `eeprom_write` (below) for every byte, and keeps a copy of the object in RAM while it
  does. Copy a value used often into a variable. A write takes milliseconds, and the EEPROM wears out with writing.
* `<xc.h>` or `<cpic.h>` must be included.
* An initial value may hold integers up to 32 bits and `float`, not `long long` or addresses. An `extern __eeprom` array needs
  its length.

`eeprom_read(address)` and `eeprom_write(address, value)` come with `<cpic_eeprom.h>` on these parts, with the macros
`EEPROM_READ` and `EEPROM_WRITE` (a program with functions of its own by those names defines `_CPIC_NO_EEPROM_FUNCTIONS`
first). A write returns once it has started; the next read or write waits for it. Interrupts are off
for the unlock sequence only. An interrupt routine and the main line share the registers that address the EEPROM, so do not
use it from both without masking.

`__EEPROM_DATA(a, b, c, d, e, f, g, h)`, at file scope, puts eight bytes of initial data in the hex file, after those already
there, on any part with data EEPROM. `_EEPROMSIZE` is the number of bytes the part has. On the PIC18 there is no `__eeprom`
or `eeprom_read()`, as in XC8: read and write through the registers (section 3.4.14).

### 5.4.7 Variables in registers

`register` asks for nothing: the compiler decides which values stay in `WREG` or another register. Its one effect is that the
address of a `register` object cannot be taken:

<!-- check: error E-LVALUE -->
```c
int f(void)
{
    register int r = 1;
    int *p = &r;
    return *p;
}
```

### 5.4.8 Dynamic memory allocation

`<stdlib.h>` has `malloc`, `calloc`, `realloc` and `free` on a heap of `_CPIC_HEAP_SIZE` bytes (section 9.5.7). RAM is small,
and a heap can fragment: where the size is known at compile time, an object is better. A variable length array (section
5.3.9) gives storage whose size is known only at run time, for the life of a block.

### 5.4.9 Memory models

There are none to choose: data pointers are 16 bits, generic pointers 24 bits, and function pointers 8 bits in every program.

## 5.5 Operators and Statements

Every operator and statement of C is supported, with the one exception of a `case` label inside a statement nested in the body
of its `switch` (Duff's device), which is refused.

### 5.5.1 Integral promotion and the usual arithmetic conversions

They follow C99 6.3.1.1 and 6.3.1.8, with the sizes of section 5.3.1:

* An operand narrower than `int` (`char`, `short` is already `int`-sized, `_Bool`, a narrow bit-field, an enumeration) becomes
  `int`, which is 16 bits. So `unsigned char` arithmetic is done in 16 bits, and its result can exceed 255 until it is stored.
* Then, when the two operands differ, the narrower converts to the wider (16, 24, 32, 64 bits), and an unsigned operand makes
  the result unsigned if it is at least as wide as the signed one. `-1 < 1u` is therefore false, and `-1L < 1u` is true (the
  `unsigned int` fits in `long`).
* A `float` operand makes the operation floating-point.

The compiler keeps the result C asks for, but does the work in fewer bits where the result cannot differ: `a = b + c` with
three `unsigned char` objects is one 8-bit addition.

<!-- check: results ok:1 done:1; expect ok=1 done=1 -->
```c
volatile unsigned char ok, done;
volatile unsigned char x = 200, y = 100;

int main(void)
{
    unsigned int sum = x + y;           /* int arithmetic: 300 */
    unsigned char wrapped = x + y;      /* stored in 8 bits: 44 */
    ok = sum == 300 && wrapped == 44 && !(-1 < 1u) && (-1L < 1u);
    done = 1;
    return 0;
}
```

### 5.5.2 Rotation

C has no rotate operator. `(x << 1) | (x >> 7)` on an `unsigned char` computes a rotation correctly with shifts; the compiler
does not turn it into the rotate instructions `rlncf` and `rrncf`. See section 3.4.12.

### 5.5.3 Multiplication and division

An 8 × 8-bit product uses the hardware multiplier (`mulwf`, `mullw`, section 2.1.5); wider products are routines built on it,
added to the program when it needs them (`__mul2` and its relatives in the assembly). A multiplication by a constant power of
two is a shift. There is no divide instruction: division and `%` are routines (`__div2` and its relatives), except that an
unsigned division by a constant power of two is a shift, its remainder a mask, and a signed one a shift with a correction
for negative values; an unsigned 8-bit value divided by another constant uses a multiplication by its reciprocal.

Division by zero does not trap: the quotient is all ones and the remainder is the dividend (chapter 11). A constant division by
zero is warned about (`W-DIV0`). A signed quotient is rounded towards zero, and the remainder has the sign of the dividend, as
C99 requires.

### 5.5.4 Shift operators

`<<` and `>>` are done in the type of the promoted left operand. `>>` of a negative signed value is arithmetic (copies the sign
bit). A shift by a count of the width of the type or more gives 0, or all ones for `>>` of a negative value; a negative count
is treated as a large one. A constant count that is too large is warned about (`W-SHIFT`). A shift by a constant moves
whole bytes and then bits; a single byte is rotated and masked, and an 8-bit value widened to 16 bits and shifted left is
multiplied. The bits are written out or counted by a loop, whichever the program is built for (section 4.6.10). A shift by
a variable moves whole bytes while eight or more places are left, then loops over the bits.

<!-- check: results ok:1 done:1; expect ok=1 done=1 -->
```c
volatile unsigned char ok, done;
volatile int neg = -16;
volatile unsigned char n = 20;

int main(void)
{
    ok = (neg >> 2) == -4 && (neg >> n) == -1 && (1u << n) == 0;
    done = 1;
    return 0;
}
```

### 5.5.5 Switch statements

A `switch` is compiled as a chain of comparisons, in the order of the `case` labels, ending at `default` (or the end of the
`switch`). The controlling expression is promoted and compared in its type, as C says.

### 5.5.6 Order of evaluation

The operands of a binary operator, and the arguments of a call, are evaluated left to right. An operand with side effects
on the right makes the left operand be read first, so `a + f()` reads `a` before calling `f`. C leaves this order unspecified;
portable code should not depend on it.

### 5.5.7 Statements

`if`, `switch`, `while`, `do`, `for` (with a declaration in its first clause), `goto` and labels, `break`, `continue` and
`return` are all supported. A `goto` may jump into or out of blocks, but not past the declaration of a variably modified
name into its scope (C99 6.8.6.1).

## 5.6 Register Usage

The compiler's code uses the registers of the tables below as it needs them, without saving them for the C code around it.
Every other register belongs to the program: the compiler changes an SFR only where the C source writes to it, or where a
section of this guide says so: the start-up code (sections 5.9.3 and 5.10.2), the return addresses and the overflow check of
recursive functions (section 5.7.3), and `ei()` and `di()` (section 9.7).

### 5.6.1 PIC18

*Table 5-1. Registers used by the compiler on the PIC18.*

| Register | Use |
|---|---|
| `WREG` | arithmetic, passing an 8-bit argument and an 8-bit result (section 5.8) |
| `STATUS` | the results of comparisons |
| `BSR` | bank selection for each access to banked RAM |
| `FSR0`, `FSR1` | pointers, array indexing, block copies |
| `FSR2` | the software stack pointer, in a program with recursion (section 5.7.3) |
| `PRODL`, `PRODH` | the hardware multiplier |
| `TBLPTRL/H/U`, `TABLAT` | reading program memory |
| `__A`, `__B`, `__C`, `__D` | scratch bytes in the Access Bank, as many as the program needs, for the operands and results of wider operations |

An interrupt routine saves and restores those of them it uses (section 5.9.5). Inline assembly may use `WREG`, `STATUS`,
`BSR`, `PROD`, `TBLPTR`, `TABLAT` and `FSR0`/`FSR1` freely between C statements, but should not change the scratch bytes or,
in a program with recursion, `FSR2` (section 5.12.3).

### 5.6.2 PIC16

*Table 5-2. Registers used by the compiler on the enhanced mid-range PIC16.*

| Register | Use |
|---|---|
| `WREG` | arithmetic, and every value of 8 bits |
| `STATUS` | the results of comparisons and the carry of wider arithmetic |
| `BSR` | bank selection (`movlb`) before each direct access to banked RAM or an SFR |
| `FSR0` | pointers, array indexing, and objects larger than a bank, through linear data memory |
| `FSR1` | the source of block copies and string routines, and the pointer that walks a table in program memory |
| `PCLATH` | the upper bits of the address of a `call` or `goto` (`movlp`) in a program larger than one 2K-word page |
| `__A0` to `__A3` | the accumulator: a value of 16 to 32 bits |
| `__B0` ..., `__C0` ..., `__D0` ... | the second operand, the product or remainder, and the counter of the multiply, divide and shift routines |
| `__SSP` | the software stack pointer, in a program with recursion (section 5.7.3) |

The scratch bytes and `__SSP` are in common RAM (70h to 7Fh), which every bank shows, so the code reaches them without a
bank selection whatever `BSR` holds. The program's own objects are not put there when the scratch bytes need it all; a
program that needs few scratch bytes leaves the rest of common RAM to its most used objects. The core has no multiply
instruction: multiplication and division are routines (section 5.5.3).

### 5.6.3 dsPIC33

*Table 5-3. Registers used by the compiler on the dsPIC33.*

| Register | Use |
|---|---|
| `W0` | a value of 8 or 16 bits (a byte in the low byte); with `W1`, a value of 24 or 32 bits |
| `W2`, `W3` | the second operand; `W3` also the address of an indirect access |
| `W4` to `W7` | scratch for multiplication, division and the compiler's routines; `W4` also the address of an object above the first 8 KB of data space |
| `W8`, `W9` | the cursor and the room left of the string routines of `sprintf` |
| `W15` | the stack pointer: return addresses, saved registers and partial results go on the stack in RAM |
| `SPLIM` | set once by the start-up code to the last word of RAM (the stack pointer limit, DS70005399D table 3-1) |
| `SR`, `RCOUNT` | the flags, and the counter of `repeat` |
| `TBLPAG` | left at 0: the constant data are read with `tblrdl` in the first 64 KB of program memory |

`W10` to `W14` are not used by the compiler's code. An assembly module may change `W0` to `W7` and must keep the other
registers (section 2.1.8).

## 5.7 Stacks

### 5.7.1 Function return address stack

Each call takes a level of the processor's return stack (31 levels on the PIC18F27Q10 and the K22 parts, 127 on the PIC18-Q41,
16 on the PIC16; sections 2.1.4 and 2.1.7), and an interrupt takes one more. The compiler knows every call a program makes, including those through
function pointers, so it computes the deepest nesting: the deepest chain of calls from `main`, plus, for each interrupt
priority in use, the deepest chain from its routine. A program that could need more levels than the part has is refused:

```
cpic: the hardware return stack can need 33 levels but the device has 31
```

A recursive function uses one level of the return stack however deep it goes (section 5.7.3). Calls that are inlined take none.

On the dsPIC33 there is no return stack apart from data memory: a call pushes its return address on the stack in RAM that
`W15` points to, which starts above the program's objects and takes the rest of RAM (section 2.1.8). The depth of calls is
then limited by RAM, not by a count of levels, and the compiler does not check it.

### 5.7.2 Data stacks: frames

There is no stack for data: each function's parameters, locals, temporaries and result are in a *frame* at fixed addresses,
which the functions that cannot be active together share (section 5.4.2.2). This is what XC8 calls a *compiled stack*. Access to
a variable is a direct access to its address, with no pointer arithmetic, and `--report` shows the address of each.

Because a frame is at a fixed address, a function cannot have two calls active at once, which is why recursion is handled apart
(section 5.7.3), and why a function that an interrupt routine and the main line both call is copied (section 5.9.4).

### 5.7.3 The software stack for recursion

A function that can call itself, directly or through others, is *recursive*; the compiler finds every such function from the
call graph ([ADR 0008](../adr/0008-software-return-stack.md)). Each one:

* on entry, moves its return address from the top of the return stack to a software stack in RAM (so the return stack holds one
  level for it, whatever the depth);
* before a call that can come back to it, pushes its frame (its parameters, locals and temporaries that are still needed) onto
  the software stack, and pops them after;
* on return, moves the return address back and returns.

`FSR2` is the software stack pointer. While the return address is moved, interrupts are disabled for the few instructions
that change the return stack, as the data sheet asks (DS40002043F 11.1.2.1). The stack takes all the RAM the program leaves
free, so the summary of a program with recursion shows its RAM nearly full; `--stack-size N` gives it `N` bytes instead
(section 4.6.11). With assembly modules on the command line the free RAM is left to them, and the stack has its minimum of
levels unless `--stack-size` says otherwise (section 5.12.4).

<!-- check: results r:2 done:1; expect r=720 done=1 -->
```c
volatile unsigned int r;
volatile unsigned char done;

static unsigned int fact(unsigned char n)
{
    return n ? n * fact(n - 1) : 1;
}

int main(void)
{
    r = fact(6);
    done = 1;
    return 0;
}
```

**Overflow.** Each entry checks that a level fits. When it does not, the part is reset with the `RESET` instruction, as the
hardware stack overflow reset does; on the PIC18F27Q10 and the PIC18-Q41 the `STKOVF` bit of `PCON0` is set first, so the program
can tell after the reset (section 3.3.2.3). The compiler cannot know how deep a recursion goes: size the stack for the worst
case.

**Pointers to locals.** A local of a recursive function is in its frame, which the next call that comes back to the function
reuses; its old value is on the software stack until that call returns. So a pointer to a local of a recursive function is
not valid inside a call that can come back to the function. It may be used before and after such a call, and passed to
functions that do not come back and do not keep it. Passing it into such a call is refused (`E-UNSUPPORTED`), and so is
storing it outside the function's own variables (in a global, a `static`, or anything reached through a pointer), whether
the function does that itself or a function it calls: make the object `static` or global, or pass its value. The compiler
follows the address through the function's own variables, structure members, pointer arithmetic, the pointers and
structures functions return, and any number of pointers given to a function. It does not follow the order of the statements, so it also refuses some programs that
are correct: a called function that keeps even a number it reads through three or more pointers, a variable that ever held such an address (use a second variable), a store that is not used by a later
level, or `strtol` and `strtoul` given a local string (for no end pointer, use `atoi` or `atol`, or make the string
`static`). A function that returns a structure may not be recursive.

### 5.7.4 The pool of variable length arrays

Variable length arrays take their storage from a pool that is used like a stack (section 5.3.9). It is separate from the
software stack.

## 5.8 Functions

### 5.8.1 Function specifiers

| Specifier | Effect |
|---|---|
| `static` | the function is local to its file (section 5.15) |
| `inline` | none (section 5.8.6) |
| `_Noreturn` | none |
| `__interrupt(...)` | an interrupt routine (section 5.9) |
| `__reentrant`, `__nonreentrant`, `__attribute__((...))` | refused (section 5.3.14); `__attribute__((interrupt))` is the one attribute accepted |

### 5.8.2 Allocation of executable code

Functions are placed by the compiler in program memory after the vectors and the start-up code, in an order of its choosing; a
function that is never called is left out, with everything only it uses. A function is not limited in size, apart from the
program memory of the part. The compiler chooses the shortest call (`rcall`, which reaches "up to 1K from the current location", DS40002043F 38.1) or the long one (`call`)
for each call, and likewise for branches.

### 5.8.3 Function parameters

A parameter is a variable of the function's frame (`C_function__name`). The caller computes each argument and stores it there
before the call:

<!-- check: nomain -->
```c
volatile unsigned char k;
volatile unsigned int total;

static unsigned int scale(unsigned char v, unsigned char by)
{
    return v * by;
}

int main(void)
{
    total = scale(k, 10) + scale(k, 3);
    return 0;
}
```

<!-- check: listing -->
```asm
    movff C_k, C_scale__v
    movlw 0x0A
    movwf C_scale__by, c
    rcall C_scale
```

A function whose only parameter has 8 bits may take it in `WREG` instead: the caller loads `WREG` before the call, and the
function uses it from there, storing it in its frame only if it needs it later. Here the multiplication uses it directly:

<!-- check: nomain -->
```c
volatile unsigned char k;
volatile unsigned int total;

static unsigned int scale(unsigned char v)
{
    return v * 10u;
}

int main(void)
{
    total = scale(k) + scale(k + 1);
    return 0;
}
```

<!-- check: listing -->
```asm
    movf C_k, w, c
    rcall C_scale
C_scale:
    mullw 0x0A
```

Which functions take their parameter in `WREG` is the compiler's choice and may change; assembly that calls a C function
(section 5.12.3) should call one without parameters.

Arguments are converted to the parameter types, as for an assignment. A structure argument is copied into the parameter (up to
128 bytes). Arguments to a function without a prototype, and the variable arguments of a variadic function, get the default
argument promotions.

### 5.8.4 Function return values

A function's result is in the variable `C_function__RESULT` of its frame; an 8-bit result is also in `WREG` on return, and the
caller uses it from there. A structure result is copied out of `C_function__RESULT` by the caller (up to 255 bytes).

### 5.8.5 Variadic functions

A function may take variable arguments, read with `<stdarg.h>` ([ADR 0006](../adr/0006-printf-and-varargs.md)):

<!-- check: results s:2 done:1; expect s=60 done=1 -->
```c
#include <stdarg.h>
volatile int s;
volatile unsigned char done;

static int sum(int n, ...)
{
    va_list ap;
    int t = 0;
    va_start(ap, n);
    while (n--)
        t += va_arg(ap, int);
    va_end(ap);
    return t;
}

int main(void)
{
    s = sum(3, 10, 20, 30);
    done = 1;
    return 0;
}
```

* Each call stores its variable arguments, after the default argument promotions, in an area of the function: `char`, `short` and
  `_Bool` are passed as `int`, `float` as `double` (the same type here), an array as a pointer. `va_arg` takes the promoted type:
  `va_arg(ap, char)` is an error (`E-TYPE`).
* Integers of every size, `long long`, floating values, pointers and structures may be passed. The area is as large as the call
  that passes the most; its address is taken, so it is not optimised.
* A pointer to an object is passed as a pointer to `const` (3 bytes, section 5.3.8.2), which holds an address in data or program
  memory, and `va_arg` of a pointer to a non-`const` object converts it back. So a `char *` argument may be taken as
  `const char *` and the reverse. A data pointer cannot reach program memory. Which `va_arg` takes which argument is not
  known to the compiler, so it decides for each function. A string literal passed to a function that has a `va_arg` of a
  data pointer, or calls a function that has one and could be handed its `va_list` (a function without `...`, or one with a
  parameter of type `va_list` or `va_list *`), is passed as the address of a copy in RAM
  (section 5.3.8.5), whichever way that argument is taken. A `const` object, written as the argument, passed to a function
  whose every `va_arg` of a pointer takes a data pointer is an error (`E-TYPE`); any other pointer to `const` passed to a
  function with such a `va_arg`, or that hands its `va_list` to one, is warned about (`W-PTR-QUAL`), even when that argument
  is taken as `const`. Take `const char *` for strings: no RAM is spent on them then.
* Pointers take 3 bytes among the variable arguments (4 on the dsPIC33, where each argument takes whole words): taking a
  pointer argument with `va_arg` of an integer type, which C leaves undefined, reads the wrong bytes.
* A `va_list` may be passed to another function, `va_copy` copies one, and a variadic function may be recursive.
* A variadic function cannot be called through a function pointer (`E-UNSUPPORTED`).

`printf`, `sprintf` and `snprintf` are not variadic functions in this sense: each call is expanded when it is compiled
(section 9.6).

### 5.8.6 Inline functions

The compiler inlines a function that is called from one place: its code is put at the call, and its frame becomes part of the
caller's. It also makes a copy of a function for a constant argument when that makes the program smaller. The `inline` keyword
does not change these decisions; an `inline` definition without `extern` is still the function's one definition, as in C99
6.7.4.

### 5.8.7 Calling functions

`rcall` or `call` calls a function directly. A call through a function pointer calls a dispatcher routine the compiler writes
for each function type, which compares the pointer's number with those of the functions of that type whose address is taken,
and calls the one it names (section 5.3.8.4); a null or unknown number calls nothing.

### 5.8.8 What a function may not be

A function may not have a parameter of type `void` other than in `(void)`, nor return an array or a function.

## 5.9 Interrupts

### 5.9.1 Writing an interrupt routine

An interrupt routine is a function declared with `__interrupt()`:

```c
#include <cpic.h>
volatile unsigned char ticks;

void __interrupt() isr(void)
{
    if (PIR0bits.TMR0IF) {
        PIR0bits.TMR0IF = 0;
        ticks++;
    }
}
```

* It takes no parameters and returns nothing (`void name(void)`), cannot be `static`, and cannot be called from C: the
  hardware calls it (`E-ISR`).
* It must clear the flag of the source it handles, or the interrupt is taken again at once.
* With one routine and no priority named, the routine is at the vector at 000008h, and the part is used in its compatibility
  mode (`IPEN` clear): every enabled interrupt calls it (DS40002043F 15.1, DS40001412H 9.1).
* `__attribute__((interrupt))` written before a function is accepted as `__interrupt()`.

Section 3.3.6.1 has a complete program that sets up Timer0 and counts its interrupts.

### 5.9.2 Two priorities

`__interrupt(high_priority)` and `__interrupt(low_priority)` declare a routine for each priority:

```c
#include <cpic.h>
volatile unsigned char fast_count, slow_count;

void __interrupt(high_priority) fast(void) { fast_count++; }
void __interrupt(low_priority) slow(void) { slow_count++; }

int main(void)
{
    INTCONbits.GIEL = 1;        /* the low priority's own enable */
    ei();                       /* GIEH */
    for (;;)
        ;
}
```

* The high-priority routine is at 000008h and the low-priority one at 000018h (DS40002043F 15.2).
* The start-up code sets the priority enable bit `IPEN`, which is `INTCON` bit 5 on the PIC18F27Q10, `RCON` bit 7 on the K22
  parts and `INTCON0` bit 5 on the PIC18-Q41 (DS40002043F 15.13.1, DS40001412H register 4-1, DS40002214G 11.13.1).
* Each source is then high or low priority by its bit in the `IPRx` registers, which the program sets; a source whose bit is
  set is high priority. A high-priority interrupt can interrupt the low-priority routine.
* `ei()` sets `GIEH`. The low priority also needs `GIEL` set, once.
* A routine with no priority named, in a program where another routine names one, is the high-priority routine. There is one
  routine for each vector.

### 5.9.3 The PIC18-Q41 and its vector table

The PIC18-Q41 has a vectored interrupt controller: with the configuration bit `MVECEN` on (its unprogrammed state), each
source has a vector number, and the controller jumps through the entry of that number in a table in program memory
(DS40002214G 11.3, Table 11-2). A routine takes a place in the table by naming its sources with `irq()`, as in XC8
(DS-50002737L 5.9.1.4):

<!-- check: device 18F16Q41; results ticks:1 which:1 done:1; expect ticks=1 which=36 done=1 -->
```c
#include <cpic.h>
volatile unsigned char ticks, which = 99, done;

void __interrupt(irq(TMR0)) on_timer0(void)
{
    PIR3bits.TMR0IF = 0;
    ticks++;
}

void __interrupt(irq(TMR3, TMR2), low_priority) others(unsigned char source)
{
    if (source == IRQ_TMR3)
        PIR4bits.TMR3IF = 0;
    else
        PIR3bits.TMR2IF = 0;
    which = source;
}

int main(void)
{
    IPR4bits.TMR3IP = 0;          /* the priority of a source is set by the program */
    PIE3bits.TMR0IE = 1;
    PIE4bits.TMR3IE = 1;
    INTCON0bits.GIEL = 1;
    ei();
    PIR3bits.TMR0IF = 1;
    PIR4bits.TMR3IF = 1;
    while (!ticks || which == 99)
        ;
    done = 1;
    return 0;
}
```

* `irq()` (or `__irq()`) lists vector numbers: a name of the data sheet's list as `<cpic.h>` has it, with or without `IRQ_`
  (`TMR0` or `IRQ_TMR0`), or a constant. `default` stands for every vector of the table that no routine names. Two routines
  for one vector are refused (`E-ISR`).
* A routine with `irq()` may have one parameter of type `unsigned char`: the number of the source that called it, which the
  controller supplies (DS40002214G 11.7).
* Any number of routines may have the same priority. `low_priority` and `high_priority` choose the saved context and, once any
  routine names one, switch `IPEN` on; the priority a source actually has is its bit in the `IPRx` registers, which the program
  must set to match. At reset every source is high priority.
* When one routine of a program names `irq()`, every one must.
* `base()` (or `__base()`) gives the byte address of one or more tables the routine is put in: even, 8 or above, and the
  tables may not overlap (176 bytes each on this part). Without it the table is at 000008h, where `IVTBASE` points after
  reset. When the lowest table of the program is elsewhere, the start-up code writes its address to `IVTBASE`. To change
  tables at run time, disable interrupts and write `IVTBASEU`, `IVTBASEH` and `IVTBASEL`.
* The tables come first in program memory and the code after the last one, so the space below a table placed high up is not
  used.
* A vector that no routine names, in a table without a `default` routine, is left erased; an interrupt taken through it
  resets the part (DS40002214G 11.3.4).
* Each table entry leads to a `goto` to the routine, because the address in an entry must be a multiple of four. This adds two
  instruction cycles to the controller's latency.

Without `irq()` the routines are at the two fixed vectors, 000008h and 000018h, which is what the part does with the vector
table switched off, and the routine tests the flags to find the source, as on the other parts. XC8's `__flags()` (a table
made in software) is refused, as is `base()` without `irq()`.

### 5.9.4 Functions called from interrupt routines

An interrupt routine may call functions. The functions reached from a routine get frames that no function of the main line,
or of the other priority, shares, so an interrupt cannot overwrite the variables of a call that the main line is making.

A function reached from an interrupt routine *and* from the main line (or from both routines) is written more than once, as
XC8 does (DS-50002737L 5.9.7): each interrupt routine that shares it gets a copy of its own, with its own frame and labels
(`C_name_I0` for the first routine, `C_name_I1` for the second). This holds for every function: those of the standard headers,
the `float` and `long long` routines, `printf` and `sprintf` (whose formatting state is copied too), functions called through
pointers and recursive ones. The copies cost program memory and RAM, which `--report` shows.

What has static storage stays one object, as C says: a global, or a `static` local, that a copied function changes is the same
object in every copy, so it follows the rules for shared objects (section 5.9.7). `putch` is copied like any function; if it
writes to one device, the program decides who may use the device.

<!-- check: results r:2 done:1; expect r=42 done=1 -->
```c
volatile unsigned int r;
volatile unsigned char done;
static unsigned int twice(unsigned int x) { return x * 2; }
void __interrupt() isr(void) { r = twice(r); }
int main(void) { r = twice(21); done = 1; return 0; }
```

Two things stop a copy, and are refused (`E-UNSUPPORTED`): a label in the inline assembly of a shared function, which cannot be
written twice, and an assembly module's routine reached from an interrupt routine (section 5.12.4).

The integer arithmetic routines the compiler adds (section 5.5.3) are not copied: they keep their working values only in the
scratch bytes, which an interrupt routine saves and restores.

### 5.9.5 Context saving

`WREG`, `STATUS` and `BSR` are saved by the hardware in its shadow registers and restored by `retfie f`, so the routine
spends no code on them. The routine copies each other register and scratch byte it and the functions it calls use to RAM of
its own (`__ISV0` for the high priority), with `movff`: `PRODL`/`PRODH`, `FSR0`/`FSR1`, `TBLPTR`, `TABLAT`, and the bytes of
`__A` to `__D`. On exit it restores them in the opposite order. The shadow registers hold one set, so when a program has
both a high-priority and a low-priority routine, the low-priority one saves `WREG`, `STATUS` and `BSR` with `movff` (to
`__ISV1` for the low priority) and returns with a plain `retfie`: a high-priority interrupt that arrives meanwhile
overwrites the shadow set. Assembly in the program must not use `call ..., f` or `return f` (they use the same shadow
registers).

<!-- check: nomain -->
```c
#include <cpic.h>
volatile unsigned char ticks;
void __interrupt() isr(void)
{
    if (PIR0bits.TMR0IF) {
        PIR0bits.TMR0IF = 0;
        ticks++;
    }
}
int main(void) { for (;;) ; }
```

<!-- check: listing -->
```asm
    ORG 0x0008
__ISR_H:
C_isr:
    movlb 14
    btfss PIR0, 5, b
    bra __isr_end0
    bcf PIR0, 5, b
    incf C_ticks, f, c
__isr_end0:
    retfie f
```

### 5.9.6 Enabling interrupts

The program enables each source (its `PIEx` bit), the peripheral enable where the part has one (`PEIE` in compatibility mode on
the PIC18F27Q10 and the K22 parts), and the global enable with `ei()`. `di()` disables them all.

On the PIC18F27Q10 and the K22 parts, an interrupt that arrives while `GIE` is being cleared can still be taken, and its
`retfie` sets `GIE` again (DS40001412H 9.3: "RETFIE ... sets the GIE/GIEH bit"). `di()` therefore clears the bit until it reads
back clear: use it rather than `INTCONbits.GIE = 0`. Code that may run with interrupts already off uses `di_save` and
`ei_restore` (section 9.7.5), since `ei()` turns them on whatever they were. On the PIC18-Q41 one write is enough. `ei()` and `di()` act on `GIEH` when
priorities are used, which holds off both priorities.

### 5.9.7 Accessing objects from interrupt routines

* An object that an interrupt routine and the main line both use must be `volatile`, or the main line may keep it in a
  register, or not read it again in a loop.
* A multi-byte object is read and written a byte at a time. Read it with interrupts disabled (section 3.4.6), or read it twice
  until two reads agree.
* A bit-field, or a bit of a register, is changed by reading its byte, changing it and writing it back. If both sides change
  bits of the same byte, the main line must do so with interrupts disabled.

### 5.9.8 Interrupts on the PIC16

The enhanced mid-range PIC16 has one interrupt vector, at 0004h, and no priorities. A program has at most one interrupt
routine, written `__interrupt()` with nothing in the parentheses. The routine is placed at the vector itself, and the reset
vector holds a branch past it to the start-up code:

<!-- check: nomain; device 16F18345 -->
```c
#include <cpic.h>
#pragma config FEXTOSC = OFF, RSTOSC = HFINT32, WDTE = OFF
volatile unsigned char ticks;

void __interrupt() isr(void)
{
    if (PIR0bits.TMR0IF) {
        PIR0bits.TMR0IF = 0;
        ticks++;
    }
}

int main(void) { for (;;) ; }
```

<!-- check: listing -->
```asm
    ORG 0x0000
    bra __reset
    ORG 0x0004
__ISR_H:
C_isr:
    movlb 0
    btfss PIR0, 5
    bra __isr_end0
    bcf PIR0, 5
    incf C_ticks, f
__isr_end0:
    retfie
```

**Context saving.** On an interrupt the core itself copies `WREG`, `STATUS` (except its `TO` and `PD` bits), `BSR`, the
`FSR` registers and `PCLATH` into shadow registers, and `retfie` restores them (DS40002519D 12.9; DS40001795K 3.1). The routine
therefore saves only what the core does not: the scratch bytes of section 5.6.2 that it, or a function it calls, uses. It
copies them to a save area of its own, `__ISV0`, on entry, and back before `retfie`. The routine above uses none, and has no
prologue at all.

**What is refused.** Since there is one vector:

| Source | Result |
|---|---|
| `__interrupt(high_priority)`, `__interrupt(low_priority)` | an error: the core has no interrupt priorities |
| `__interrupt(irq(...))`, `__interrupt(base(...))` | `E-UNSUPPORTED`: the PIC16 has no vectored interrupt controller |
| a second `__interrupt` function | `E-ISR`: a second interrupt routine for the same vector |

<!-- check: nomain; device 16F18345; error E-ISR -->
```c
void __interrupt() first(void) { }
void __interrupt() second(void) { }
int main(void) { for (;;) ; }
```

**Enabling.** `ei()` and `di()` set and clear `INTCONbits.GIE` (section 9.7). Peripheral interrupts are enabled as the
interrupt chapter of the part's data sheet describes. Everything else in sections 5.9.4 and 5.9.7 (functions called from both
the routine and the main line, `volatile`, multi-byte objects) applies to the PIC16 unchanged; the return stack is 16 levels
deep, and the interrupt takes one of them (section 5.7.1).

### 5.9.9 Interrupts on the dsPIC33

The dsPIC33 has an interrupt vector table with an entry for each interrupt source and each trap. A routine takes the entry of
its source by its name, which is the name of the source's flag in the `IFSx` registers without the `IF` (`T1`, `U1RX`,
`INT0`) or the name of the trap (`AddressError`, `StackError`, `MathError`); `DefaultInterrupt` takes every entry that has no
routine of its own. XC-DSC's names, such as `_T1Interrupt`, are accepted too. To give the routine a name of your own, name the
source with `irq()` instead:

<!-- check: nomain; device dsPIC33CK64MC105; args -S -->
```c
#include <cpic.h>
volatile unsigned char ticks, frames;

void __interrupt() T1(void)                 /* Timer1 */
{
    IFS0bits.T1IF = 0;
    ticks++;
}

void __interrupt(irq(U1RX)) on_receive(void)
{
    IFS0bits.U1RXIF = 0;
    frames++;
}

int main(void)
{
    ei();
    for (;;) ;
}
```

<!-- check: listing -->
```asm
.global __T1Interrupt
__T1Interrupt:
push.d W0
push.d W2
push.d W4
push.d W6
push SR
push RCOUNT
pop RCOUNT
pop SR
pop.d W6
pop.d W4
pop.d W2
pop.d W0
retfie
```

Each routine is given the global symbol of its entry (`__T1Interrupt`, `__U1RXInterrupt`), and the linker script of the
device pack puts its address in the table (section 7.8). A name that is neither a source nor a trap of the part is an error,
which lists the forms allowed.

**Context saving.** The routine pushes `W0` to `W7`, `SR` and `RCOUNT` on the stack on entry and pops them before `retfie`;
`W8` and `W9` as well when it uses the string routines of `sprintf`. These are all the registers the compiler's code changes
(section 5.6.3).

**Priorities.** Each source has a priority level from 1 to 7 in its `IPCx` register, which the program sets; the compiler does
not change it. `high_priority` and `low_priority` are accepted, for source written for the PIC18, and change nothing. `irq()`
names exactly one source or trap, and `base()` is refused (`E-ISR`); the alternate interrupt vector table is not supported.

**Enabling.** `ei()` and `di()` set and clear `GIE`, bit 15 of `INTCON2` (section 9.7); each source is enabled by its bit in
the `IECx` registers. Unlike the PIC18 and PIC16, the dsPIC33 comes out of reset with `GIE` set (DS70005399D Register 7-4), so
a routine runs as soon as its `IECx` bit is set, as XC-DSC programs expect; the start-up code of a program that has an
interrupt routine sets `GIE` again, which changes nothing on the part. Call `di()` first if the sources must stay off until
the program has finished setting up.

## 5.10 Main, Runtime Startup and Reset

### 5.10.1 The `main` function

`main` is `int main(void)` or `void main(void)`; any other form is refused (`E-TYPE`), and a program without `main` is
`E-MAIN`. Its result is not used.

### 5.10.2 Runtime start-up code

The compiler writes the start-up code for each program, at the reset vector (or after a jump over the interrupt vectors). In
order, it:

1. sets `IPEN` when the program has two interrupt priorities (section 5.9.2), and sets `FSR2` to the software stack when the
   program has recursion;
2. clears the RAM of every object with static storage duration, with a loop for a long block and `clrf` for a few bytes;
3. gives the objects with an initial value their values, with `movlw` and `movwf` (address constants too). On the PIC18, the
   values of an array or structure with enough non-zero bytes are kept in program memory instead (one byte of flash for each
   byte of RAM, and a loop of 14 words) and copied by a loop of `tblrd*+` and `movff TABLAT, POSTINC0`: a table of 64
   non-zero bytes takes about 130 bytes of flash where the stores took 300;
4. calls or falls into `main`.

Objects placed with `__at` are neither cleared nor initialised (section 5.4.5). Automatic objects are not cleared. Nothing else
in the device is touched: the special function registers keep their reset values until the program changes them.

<!-- check: nomain -->
```c
unsigned char count;            /* cleared */
unsigned int limit = 1000;      /* cleared, then given 1000 */
int main(void) { return count + limit; }
```

<!-- check: listing -->
```asm
__reset:
    movlw 0xE8
    movwf C_limit, c
    movlw 0x03
    movwf C_limit+1, c
```

### 5.10.3 The powerup routine

Code that must run straight after reset, before the start-up code clears and initialises objects, goes in a `powerup` routine,
written in assembly as for XC8 (DS-50002737L 5.10.3; XC8's `pic/sources` folder has a template, `powerup.S`). It is an
assembly module (section 5.12.4) that defines the global label `powerup` in a section of its own and ends by `goto start`:

```asm
#include <xc.inc>
    GLOBAL powerup, start
    PSECT powerup,class=CODE,delta=1,reloc=2    ; on the PIC16: delta=2
powerup:
    nop
    goto start                                  ; on the PIC16, set PCLATH first (movlp start>>8)
    END
```

Reset goes to `powerup` when a module defines it; the interrupt vectors are where they were. Nothing is initialised yet, so
the routine must not rely on any object's value. There is no C form. Code that can wait for the start-up code goes at the
start of `main` (section 3.4.5).

### 5.10.4 When `main` returns

The program stops in a loop, `__halt: bra __halt`. Interrupts that are enabled still run. The watchdog, if it is on, will reset
the part.

## 5.11 Libraries

The standard headers and their functions are built into the compiler and are compiled with the program; only the functions the
program uses take space. Chapter 9 describes them. There are no library files to link, and no way to make one (section 3.2.5).

## 5.12 Mixing C and Assembly Code

### 5.12.1 Inline assembly

`asm("text");` in a function puts the line `text` into the assembly at that place; `\n` in the text separates lines, so one
statement may hold several instructions (`asm("movlw 55\nmovwf C_x, c")`). `__asm("...")` and `__asm__("...")` are the
same. The text is `pic-as` assembly (the language of the *MPLAB XC8 PIC Assembler User's Guide*): an instruction, a label, or
a directive.

```c
#include <cpic.h>
void pulse(void)
{
    LATBbits.LATB0 = 1;
    asm("nop");
    asm("nop");
    LATBbits.LATB0 = 0;
}
```

At file scope the only `asm` accepted is `asm("NAME equ VALUE");`, which Microchip's device headers use, and which is dropped.
Routines in files of their own are assembly modules (section 5.12.4).

### 5.12.2 Symbols

C names have the prefix `C_` in the assembly (section 6.3):

| C | Assembly |
|---|---|
| a file-scope object or a function `name` | `C_name` |
| a parameter or local `x` of function `f` | `C_f__x` |
| the result of `f` | `C_f__RESULT` |
| a `static` local `x` of `f` | `C_f__x` |
| a `static` object of another file with the same name as one here | `C_name` with `_2`, `_3`, ... added |

`pic-as` knows the names of the special function registers and their bits from the device pack (`LATB`, `INTCON`), and
`<xc.inc>`, which the assembly file includes, gives `BANKMASK` and the other macros of the assembler.

### 5.12.3 Rules for inline assembly

* **Banks.** The compiler may place an object in any bank. Select its bank with `banksel` and use the banked form:
  `asm("banksel C_x"); asm("movwf BANKMASK(C_x), b");`. After an `asm` statement, the compiler selects the bank again before
  its next banked access.
* **Registers.** `WREG`, `STATUS`, `BSR`, `PROD`, `TBLPTR`, `TABLAT`, `FSR0` and `FSR1` may be changed: the compiler keeps no
  value in them across an `asm` statement. Do not change the scratch bytes `__A` to `__D` in an expression's middle, nor `FSR2`
  in a program with recursion.
* **Objects.** The compiler does not read the assembly. An object that the assembly reads or writes must be `volatile`, so that
  the C code around it reads it again and writes it out.
* **Calls.** A function the assembly calls (`asm("call C_f")`) is kept in the program, but its frame and stack depth are not
  counted for that call: call only a function without parameters, from a function that has room on the return stack.
* **Branches.** Do not jump out of the `asm` statement to a C label.

### 5.12.4 Assembly modules

Files ending in `.s`, `.S`, `.asm` or `.as` named on the command line are assembled by `pic-as`, or by the built-in assembler
([Appendix E](assembler.md)), and linked with the program (`.S` files are preprocessed, with the `-I` and `-D` options given to
`cpic`):

```
cpic main.c fast.S --device 18F27Q10 -o main.hex
```

* **Routines.** A routine a module defines with the label `_name:`, and declares `GLOBAL _name`, is the C function declared
  `void name(void);`. It takes no parameters and gives no result (`E-UNSUPPORTED` otherwise): values pass in objects. It ends
  with `return`.
* **Objects.** A module names a C object `C_name` and declares it `GLOBAL` (section 5.12.2). An object a module names is kept,
  and is treated as `volatile`. Select its bank with `banksel` (section 5.12.3).
* **Its own memory.** Code and data go in relocatable sections (`PSECT name,class=CODE,reloc=2`, `PSECT udata_acs`,
  `PSECT udata_bank0`, ...), which the linker places clear of what the compiler has placed. Start-up does not promise to
  clear or initialise a module's RAM.
* **Registers.** As for inline assembly (section 5.12.3): `FSR2` must be preserved in a program with recursion, and so must the
  scratch bytes `__A` to `__D`.
* **Included files.** Files a module includes that are beside it or in a `-I` folder are read as part of it when the compiler
  looks for its labels and the C names it uses. Names that only a macro builds are not seen.
* **Limits.** A module cannot call a C function (`E-UNSUPPORTED`), and no interrupt routine can reach a module's code, by a
  call, through a pointer or by an instruction in `asm()`. The
  return-stack levels a module's routine uses for its own calls are not counted.
* **Names.** A module may not have the name of the output file (`main.s` beside `-o main.hex`, whose `main.S` the compiler
  writes), nor of another module.

The routine's own calling convention is `cpic`'s, not XC8's: a module written for XC8 that reads its parameters, or that
names C objects `_name`, has to be changed.

## 5.13 Optimizations

The optimiser is on unless `-O0` is given, and makes the program small unless `-O2` asks for speed (section 4.6.10). It works on the whole program, so its passes see across functions
and files:

* constant folding and propagation, also through function arguments and results, and across functions;
* removal of code that cannot run, of computations whose results are not used, and of stores whose value is never read;
* removal of functions and objects nothing uses: a local or `static` variable that is written and never read goes with its stores, and a
  `const` table or string that the code never reaches is not put in program memory (a read of a fixed element of one is
  the value itself);
* inlining of functions called from one place, and copies of a function for a constant argument where that makes the program
  smaller (section 5.8.6);
* overlaying of frames (section 5.4.2.2), and placement of the most used objects in the Access Bank (section 5.4.2.3);
* doing arithmetic in the narrowest width that gives the same result (section 5.5.1);
* choosing the shortest form of each branch and call, and removing redundant bank selections and pointer loads.

Some decisions are made by building the program more than one way and keeping the smaller (the *trial builds*, which
`CPIC_JOBS` runs in parallel, section 4.7.5).

The optimiser never removes or reorders an access to a `volatile` object, to an object whose address is taken, or to a
special function register ([ADR 0009](../adr/0009-address-taken-is-volatile.md)). A program that behaves differently with and
without `-O0` has found a fault in the compiler.

Data that is left out cannot be seen in a debugger or in the hex file. A variable declared outside a function without
`static` is always kept, so that a debugger can show what the program writes there. A `volatile` object, an object whose address is
taken and an object an assembly module names are always kept. To keep a `const` object that nothing reads, such as a
version string for a production tool, place it with `__at` (PIC18 and PIC16), or name it in assembly, as
`asm("GLOBAL C_version");` does; or build with `-O0`.

## 5.14 Preprocessing

### 5.14.1 Directives

All the directives of C99 are supported:

| Directive | Notes |
|---|---|
| `#include "file"`, `#include <file>`, `#include MACRO` | the search order is in section 4.7.3 |
| `#define`, `#undef` | object-like and function-like macros, variadic macros with `__VA_ARGS__`, `#` and `##`, and the GNU `, ## __VA_ARGS__` that drops the comma when there are no variable arguments |
| `#if`, `#ifdef`, `#ifndef`, `#elif`, `#else`, `#endif`, `defined` | integer arithmetic in `#if` is done in 64 bits |
| `#elifdef`, `#elifndef` | from C23, under `-std=c99` and `-std=c11` too |
| `#line N`, `#line N "file"` | sets what `__LINE__` and `__FILE__` give; messages still give the real place in the file |
| `#error text` | stops with `E-PP-ERROR` |
| `#warning text` | a warning `W-PP-WARNING` (C23, and XC8) |
| `#pragma`, `_Pragma("...")` | section 5.14.4 |

A macro redefined with a different body is warned about (`W-PP-REDEF`).

<!-- check: nomain -->
```c
#define STR(x) #x
#define XSTR(x) STR(x)
#define CAT(a, b) a##b
#define LOG(fmt, ...) log_line(fmt, ##__VA_ARGS__)
static void log_line(const char *f, ...) { (void)f; }
#line 100
_Static_assert(__LINE__ == 100, "#line sets __LINE__");
int CAT(main, ) (void)
{
    static const char version[] = XSTR(__STDC_VERSION__);   /* "201112L" */
    LOG("start");
    LOG("n=%d", 3);
    return sizeof version == 8 ? 0 : 1;
}
```

### 5.14.2 Predefined macros

The macros the compiler defines are listed in section 4.6.18. In a function, `__func__` is its name, as a `static const char`
array. It is not a string literal: its type is `const char *` in `_Generic`, it cannot initialise an array, and giving it to a
`char *` is warned about (`W-PTR-QUAL`), though the pointer gets a copy in RAM as it would for a literal (section 5.3.8.5).

### 5.14.3 `__DATE__` and `__TIME__`

`__DATE__` (`"Dec  4 2026"`) and `__TIME__` (`"14:05:09"`) are the date and time the compilation started, in UTC. When the
environment variable `SOURCE_DATE_EPOCH` holds a number of seconds since 1970-01-01 00:00 UTC, they give that moment instead,
so that a build can be repeated byte for byte. A value that is not a whole number from 0 to the end of the year 9999 is an
error (`E-PP`), so that a build is never silently not repeatable.

```
SOURCE_DATE_EPOCH=1764806400 cpic main.c --device 18F27Q10    # __DATE__ is "Dec  4 2025"
```

### 5.14.4 Pragma directives

| Pragma | Effect |
|---|---|
| `#pragma config ...` | configuration bits and ID locations (section 5.2.4) |
| `#pragma once` | the file is not included again |
| `#pragma push_macro("NAME")` | the definition of `NAME`, or that it has none, is saved |
| `#pragma pop_macro("NAME")` | the definition saved last for `NAME` comes back; without a saved one nothing changes |
| any other | ignored, as C99 6.10.6 allows |

`_Pragma("config WDTE = OFF")` is the same as the directive, as for every pragma above. XC8's `#pragma warning`, `#pragma intrinsic`, `#pragma
interrupt_level` and the rest are ignored.

### 5.14.5 Trigraphs and digraphs

Trigraphs are replaced, as C99 requires: `"??("` is `"["`. Write `"?\?("` to keep the three characters. A trigraph inside a
literal, or one that joins two lines (`??/` at the end of a line), is warned about (`W-TRIGRAPH`). The digraphs `<: :> <% %> %:
%:%:` are read as `[ ] { } # ##`.

<!-- check: warn W-TRIGRAPH -->
```c
const char q[] = "what??!";     /* "what|" */
_Static_assert(sizeof q == 6, "the trigraph is one character");
```

## 5.15 Linking Programs

A program of several source files is named on one command line:

```
cpic main.c uart.c lcd.c --device 18F27Q10 -o app.hex
```

Each file is a translation unit of its own, with its own macros, `static` names, structure tags and typedefs; names with
external linkage (functions and objects that are not `static`) are shared, as C says
([ADR 0011](../adr/0011-linkage-in-the-front-end.md)). There are no object files and no libraries: the files are compiled
together each time, so that frames are overlaid and unused functions removed across files, and `pic-as` assembles the one
assembly file that results.

* **One definition.** An object or function with external linkage is defined in one file. `int x;` in two files is two
  definitions and is refused (`E-REDECL`), also when one of them is preceded by `extern int x;`: write `extern int x;` in the
  header, and `int x;` in one file.
* **Agreement.** The declarations of one name in different files must agree; structures are compared member by member.
* **Undefined.** A name that is used and defined in no file is `E-UNDEF`.
* **`static`.** A `static` name of one file is unrelated to the same name in another file.
* **Built-in headers.** The functions of the built-in headers are in the program once, however many files include them.
* **Configuration.** `#pragma config` lines and `_XTAL_FREQ` belong to the program: put them in one file (section 5.2.4.5).
* **Fixed addresses.** `__at` goes on the declaration the files share (section 5.4.5).

<!-- check: file shared.h -->
```c
/* shared.h */
extern int level;
int bump(void);
```

<!-- check: file other.c; with shared.h -->
```c
/* other.c */
#include "shared.h"
static int calls;               /* not the calls of main.c */
int level = 10;
int bump(void) { calls++; return ++level; }
```

<!-- check: with shared.h other.c; results r:2 done:1; expect r=12 done=1 -->
```c
/* main.c */
#include "shared.h"
static int calls;               /* this file's own */
volatile int r;
volatile unsigned char done;

int main(void)
{
    bump();
    r = bump();
    calls = 5;
    done = 1;
    return 0;
}
```

<!-- check: file twice.c -->
```c
int x;
```

<!-- check: error E-REDECL; with twice.c -->
```c
int x;                          /* also defined in twice.c */
int main(void) { return x; }
```
