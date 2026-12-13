# 3. How Tos

Part of the [cpic C Compiler User's Guide](../MANUAL.md).

This chapter answers the questions that come up when a program is first written, built and made to work. The questions are
those of chapter 3 of the XC8 user's guide, in its order, so that someone who knows that guide finds them here; questions
that have no meaning for `cpic` say so and say what to do instead. Each answer is short and points to the section that tells
the whole story.

## 3.1 Installing and Running the Compiler

### 3.1.1 What do I need?

| Item | Used for | How `cpic` finds it |
|---|---|---|
| The `cpic` program | the compiler | built from its source (section 3.1.2); put `target/release` on `PATH`, or copy `cpic` to a folder on it |
| MPLAB XC8 (for `pic-as`), optional for the PIC18 and PIC16 | assembling and linking; without it, `cpic` writes the hex file itself (section 4.6.14) | section 4.7.1. Version 4.00 is the one tested |
| The device pack of the part | `pic-as`'s data for the part, and Microchip's own C headers | section 4.7.2. MPLAB X installs packs in `~/.mchp_packs/Microchip` |

The compiler needs neither XC8 nor a pack to check a program and write its assembly (`-S`). The descriptions of the parts are
built into it.

### 3.1.2 How do I build the compiler?

`cpic` is written in Rust. With the Rust tools installed (`rustup`, then `cargo`), in the compiler's source folder:

```
cargo build --release          # writes target/release/cpic
```

### 3.1.3 How do I run the test suite?

```
cargo test --release --workspace --no-fail-fast
```

The execution tests compile programs, run them in the PIC18 simulator `basil-sim`, and check the values they compute. When
MPLAB XC8 is installed they also build each program with XC8 and check that both programs compute the same values. The tests
look for their tools as follows:

| Variable | Meaning |
|---|---|
| `CPIC_SIM` | the simulator; by default the `picsim` folder beside the compiler's folder |
| `CPIC_ALLOW_NO_SIM=1` | let the execution tests pass when there is no simulator (otherwise they fail) |
| `CPIC_XC8`, `CPIC_ORACLE_DFP` | the `xc8-cc` and the device pack used for the comparison |
| `CPIC_ALLOW_NO_PACKS=1` | skip the test that compares `<cpic.h>` with Microchip's headers when the packs are not installed |
| `CPIC_FUZZ_ROUNDS=n`, `CPIC_FUZZ_SEED=s` | more rounds of the randomised arithmetic tests, from seed `s` |
| `CPIC_ROBUST_ROUNDS=n` | more rounds of the randomised tests of malformed input |

The examples of this guide are compiled by the test `tests/manual.rs` (section 1.1.3).

### 3.1.4 Can I install more than one version of the compiler?

Yes. `cpic` is one program with everything it needs built in, so two versions are two files: name each by its path, or keep
each in its own folder. Nothing is installed elsewhere. The settings file (section 4.7.4) is shared, but it names only the
Microchip tools.

## 3.2 Invoking the Compiler

### 3.2.1 How do I compile from within MPLAB X IDE?

`cpic` has no plug-in for MPLAB X. Build from the command line, from a makefile, or from an editor such as VS Code (section
4.8); then program the hex file with MPLAB X IPE, or open the ELF file in MPLAB X to debug or simulate (section 7.5).

### 3.2.2 How do I compile on the command line?

Name every source file of the program and the part:

```
cpic main.c uart.c --device 18F27Q10 -o build/app.hex
```

Chapter 4 describes the command line, and section 4.6 every option, each with an example.

### 3.2.3 How do I compile using a make utility?

Give all the source files to one `cpic` command; the program is always compiled as a whole, so there are no object files for
`make` to keep up to date. Section 4.8 has a makefile.

### 3.2.4 How can I tell which compiler my source is being built with?

`cpic` defines `__CPIC__`; XC8 defines `__XC8`. Source shared by both compilers can test them:

```c
#if defined(__CPIC__)
#define COMPILER "cpic"
#elif defined(__XC8)
#define COMPILER "xc8"
#endif
const char compiler[] = COMPILER;
```

`<xc.h>`, which `cpic` accepts for source written for XC8, defines `__XC8` too (section 5.2.1), so test `__CPIC__` first.

### 3.2.5 How do I build libraries?

`cpic` does not build or use libraries. A set of functions you use in several programs is kept as source: a `.c` file and its
header, named on the command line of each program that uses it. Only the functions a program calls take space in it, so
nothing is lost (section 5.15).

### 3.2.6 How do I know what options are available and what they do?

`cpic --help` lists them. Section 4.6 describes each one with an example.

### 3.2.7 What is different about a debug build?

There is no separate debug build: the code is the same however it is to be used. Every build writes the ELF file a
debugger reads (section 7.5). To follow the code statement by statement in a debugger, build with `-O0`, which keeps each
statement's code where it is (section 4.6.10).

## 3.3 Writing Source Code

### 3.3.1 C Language Specifics

#### 3.3.1.1 When should I cast expressions?

When the type C would use is not the one you mean. On the PIC18 `int` has 16 bits, so arithmetic on `int` and narrower types
is done in 16 bits (section 5.5.1); a product or a shift that needs more must be made wider *before* the operation:

<!-- check: results ok:1 done:1; expect ok=1 done=1 -->
```c
volatile unsigned char ok, done;
volatile unsigned int a = 1000, b = 1000;

int main(void)
{
    unsigned long wrong = a * b;                  /* 16-bit product: 1000000 mod 65536 = 16960 */
    unsigned long right = (unsigned long)a * b;   /* 32-bit product: 1000000 */
    ok = (wrong == 16960) && (right == 1000000UL);
    done = 1;
    return 0;
}
```

A cast also says that a narrowing conversion is meant, which silences nothing (there is no warning for it) but tells the
reader.

#### 3.3.1.2 Can implicit type conversions change the results of my expressions?

Yes, as in any C. Two cases matter most on an 8-bit part:

* **Unsigned and signed compared.** `-1 < 1u` is false: both become `unsigned int`, and `-1` is 65535. The compiler does not
  warn about a comparison of a signed and an unsigned integer, so keep them apart.
* **Promotion of narrow types.** `unsigned char` operands become `int` before arithmetic, so `(unsigned char)~x` is needed to
  compare the inverse of an `unsigned char`: `~x` alone is an `int` with the high byte set.

<!-- check: results ok:1 done:1; expect ok=1 done=1 -->
```c
volatile unsigned char x = 0x0F, ok, done;

int main(void)
{
    ok = (~x != 0xF0)                     /* ~x is the int 0xFFF0 */
      && ((unsigned char)~x == 0xF0)
      && !(-1 < 1u);
    done = 1;
    return 0;
}
```

Section 5.5.1 gives the rules in full.

#### 3.3.1.3 How do I enter non-English characters into my program?

The source is read as UTF-8. Characters outside ASCII may be written in string literals and character constants, and in
comments. In a plain string they are stored as their UTF-8 bytes; `u"..."` stores UTF-16 and `U"..."` UTF-32 (section
5.3.12). Identifiers are ASCII (and `$`), with no universal character names.

<!-- check: results ok:1 done:1; expect ok=1 done=1 -->
```c
#include <string.h>
volatile unsigned char ok, done;
const char degree[] = "25 °C";          /* ° is two bytes in UTF-8 */

int main(void)
{
    ok = strlen(degree) == 6 && sizeof(u"é") == 4;
    done = 1;
    return 0;
}
```

#### 3.3.1.4 How can I use a variable defined in another source file?

Declare it `extern` in a header that both files include, and define it, once, in one file:

<!-- check: file counter.h -->
```c
/* counter.h */
extern volatile unsigned int ticks;
void tick(void);
```

<!-- check: file counter.c; with counter.h -->
```c
/* counter.c */
#include "counter.h"
volatile unsigned int ticks;            /* the one definition */
void tick(void) { ticks++; }
```

<!-- check: with counter.h counter.c; results ticks:2 done:1; expect ticks=3 done=1 -->
```c
/* main.c */
#include "counter.h"
volatile unsigned char done;
int main(void)
{
    tick(); tick(); tick();
    done = 1;
    return 0;
}
```

```
cpic main.c counter.c --device 18F27Q10
```

`int x;` in two files is two definitions and an error (`E-REDECL`), as section 5.15 explains.

#### 3.3.1.5 How can I use a function defined in another source file?

The same way: its prototype in a header, its definition in one `.c` file, and that file on the command line. `tick` above is
such a function. A function used only in its own file should be `static`, so that its name cannot clash with another file's.

### 3.3.2 Device-Specific Features

#### 3.3.2.1 How do I set the configuration bits?

With `#pragma config`, naming each setting as the data sheet names it (section 5.2.4). For the PIC18F27Q10, to run from the
internal oscillator at 64 MHz with the watchdog off:

```c
#pragma config FEXTOSC = OFF            /* no external oscillator */
#pragma config RSTOSC = HFINTOSC_64MHZ  /* HFINTOSC, HFFRQ = 64 MHz, CDIV = 1:1 */
#pragma config WDTE = OFF               /* watchdog off */
```

(DS40002043F 4.7: `RSTOSC` = 000 selects HFINTOSC at 64 MHz with no division, `FEXTOSC` = 100 no external oscillator, `WDTE`
= 00 the watchdog off.) Every configuration register is then written: the ones you name with your values, the others with
their defaults.

#### 3.3.2.2 How do I use the device's ID locations?

Write them with `#pragma config IDLOC0 = 0x1234` (section 5.2.4.3). To read them in the program, declare them `const` at their
address, which is in program memory (section 5.4.4):

<!-- check: results id:2 done:1; expect id=4660 done=1 -->
```c
#pragma config IDLOC0 = 0x1234
const unsigned int idloc0 __at(0x200000);
volatile unsigned int id;
volatile unsigned char done;

int main(void)
{
    id = idloc0;                        /* read by a table read */
    done = 1;
    return 0;
}
```

#### 3.3.2.3 How do I determine the cause of a reset?

Read the reset flags at the start of `main`, before anything else changes them, and set them again for the next reset. On the
PIC18F27Q10 they are in `PCON0` (DS40002043F 9.14.2): `POR` and `BOR` read 0 after a power-on or brown-out reset, `RMCLR`
after the MCLR pin, `RWDT` after the watchdog, `RI` after a `RESET` instruction, and `STKOVF` reads 1 after a stack overflow.

```c
#include <cpic.h>
volatile unsigned char cause;           /* 1 power-on, 2 MCLR, 3 watchdog, 4 RESET, 5 stack overflow */

int main(void)
{
    if (!PCON0bits.POR)          cause = 1;
    else if (PCON0bits.STKOVF)   cause = 5;
    else if (!PCON0bits.RWDT)    cause = 3;
    else if (!PCON0bits.RI)      cause = 4;
    else if (!PCON0bits.RMCLR)   cause = 2;
    PCON0 = 0x3F;                       /* STKOVF, STKUNF clear; the others set (no reset yet) */
    for (;;)
        ;
}
```

A recursion deeper than the software stack executes `RESET` (section 5.7.3), which clears `RI`; on the PIC18F27Q10 and the
PIC18-Q41 it first sets `STKOVF` (DS40002214G 14.13.2 has the same `PCON0`), so both flags tell. The registers and bits differ between parts: the K22 parts have the flags in `RCON` (`RI`, `TO`, `PD`,
`POR`, `BOR`) and `STKPTR` (`STKFUL`, `STKUNF`) (DS40001412H register 4-1 and table 4-4); look them up in the data sheet of
yours.

#### 3.3.2.4 How do I access SFRs?

Include `<cpic.h>` and use the register's name, or a bit through the `bits` structure of the register (section 5.2.3):

```c
#include <cpic.h>
int main(void)
{
    TRISB = 0x00;               /* the whole register */
    LATBbits.LATB3 = 1;         /* one bit */
    TRISAbits.TRISA0 = 1;
    ANSELAbits.ANSELA0 = 0;     /* RA0 digital: ANSELA resets to analog, which reads 0 (DS40002043F 16.5.16) */
    while (!PORTAbits.RA0)      /* wait for RA0 to go high */
        ;
    return 0;
}
```

The compiler writes the bank selection and uses single-bit instructions (`bsf`, `bcf`, `btfss`) for a bit.

#### 3.3.2.5 How do I find the names used for SFRs and bits?

They are the names of the data sheet: the register names of its register summary, and the bit names of each register's
description. `<cpic.h>` declares them as Microchip's own device header does (`<pic18f27q10.h>` in the device pack), so that
header, or the assembly `cpic` writes, can be searched for a name. A field of several bits has a name for the field and one for
each bit: `T0CON1bits.T0CKPS` and `T0CON1bits.T0CKPS0`.

### 3.3.3 Memory Allocation

#### 3.3.3.1 How do I position variables at an address I nominate?

With `__at(address)` (section 5.4.5). The compiler then keeps that RAM for the variable, does not clear it at start-up, and
gives nothing else that address:

```c
volatile unsigned char shared[16] __at(0x500);
```

#### 3.3.3.2 How do I place a variable into a unique section?

`cpic` has no sections to name (`__section` is ignored, with a warning): it places every object itself. Use `__at` for a fixed
address.

#### 3.3.3.3 How do I position a variable in an address range?

Not supported. Use `__at` for a fixed address, or let the compiler place it.

#### 3.3.3.4 How do I position functions at an address I nominate?

Not supported: a function is placed by the compiler, after the vectors. The program always starts at 000000h, and interrupt
routines at their vectors (section 5.9).

#### 3.3.3.5 How do I place variables in program memory?

Make them `const` and give them their values: a `const` array, or a `const` object with static storage, is kept in program
memory and read with table reads (section 5.4.3). A pointer to it is a `const T *`.

```c
const unsigned char sine[8] = { 128, 218, 255, 218, 128, 37, 0, 37 };
unsigned char sample(unsigned char i) { return sine[i & 7]; }
```

#### 3.3.3.6 to 3.3.3.7 How do I place a function into a section or an address range?

Not supported (section 3.3.3.4).

#### 3.3.3.8 How do I stop the compiler from using certain memory locations?

Place an object there with `__at`: the compiler keeps the RAM an `__at` object covers for that object alone. To reserve RAM
that nothing in C uses, for example a buffer that a bootloader leaves in place, declare an array there:

```c
volatile unsigned char reserved_by_boot[32] __at(0x100);   /* 0x100 to 0x11F: not used by the compiler */
```

### 3.3.4 Variables

#### 3.3.4.1 Why are my floating-point results not quite what I expected?

`float`, `double` and `long double` are all 32-bit IEEE 754 single precision, with 24 bits of significand: about seven
decimal digits (section 5.3.2). A decimal fraction such as 0.1 has no exact binary form, so it is held to the nearest of
these values, and sums of such values drift. Compare with a tolerance, not with `==`; count in integers (tenths, milliseconds)
where the value must be exact.

<!-- check: results ok:1 done:1; expect ok=1 done=1 -->
```c
volatile unsigned char ok, done;
volatile float tenth = 0.1f;

int main(void)
{
    float s = 0;
    for (int i = 0; i < 10; i++)
        s += tenth;
    ok = (s != 1.0f) && (s > 0.9999f && s < 1.0001f);   /* close to 1, but not 1 */
    done = 1;
    return 0;
}
```

#### 3.3.4.2 How can I access individual bits of a variable?

With a mask (`flags |= 1u << 3`, `if (flags & 0x08)`), or with a union of the variable and a structure of one-bit fields, as
`<cpic.h>` does for registers. A one-bit field is set and cleared with `bsf` and `bcf`, and tested with `btfss`:

<!-- check: results ok:1 done:1; expect ok=1 done=1 -->
```c
volatile unsigned char ok, done;

typedef union {
    unsigned char all;
    struct {
        unsigned ready : 1;     /* bit 0 */
        unsigned error : 1;     /* bit 1 */
        unsigned       : 5;
        unsigned busy  : 1;     /* bit 7 */
    };
} status_t;

status_t st;

int main(void)
{
    st.ready = 1;
    st.busy = 1;
    ok = st.all == 0x81 && !st.error;
    done = 1;
    return 0;
}
```

The bit layout is described in section 5.3.7.

### 3.3.5 Functions

#### 3.3.5.1 What is the optimum size for functions?

There is no fixed size. A call costs a `call` or `rcall` and a return (four cycles) and a level of the return stack, plus the
copying of the arguments. A function called from one place only is inlined by the optimiser, so it costs nothing as a function
(section 5.13). Split code into functions where that makes it clearer, and let the compiler join it again.

#### 3.3.5.2 How do I stop an unused function being removed?

A function that nothing calls cannot run, so the compiler leaves it out, with every function only it calls. A function that is
called only from inline assembly (`asm("call C_f")`) is kept: the compiler finds the name in the assembly.

#### 3.3.5.3 How do I make a function inline?

The compiler decides: it inlines a function that is called from one place (section 5.13). The `inline` keyword is accepted and
does not change that decision (section 5.8.6).

### 3.3.6 Interrupts

#### 3.3.6.1 How do I use interrupts in C?

Write a function `void __interrupt() name(void)`, enable the interrupt sources you want and the global enable, and keep the
variables the routine shares with `main` `volatile` (section 5.9). On the PIC18F27Q10, Timer0 every 4 ms at 64 MHz:

<!-- check: results ticks:1 done:1; expect ticks=3 done=1 -->
```c
#include <cpic.h>
#pragma config FEXTOSC = OFF, RSTOSC = HFINTOSC_64MHZ, WDTE = OFF

volatile unsigned char ticks, done;

void __interrupt() isr(void)
{
    if (PIR0bits.TMR0IF) {
        PIR0bits.TMR0IF = 0;
        ticks++;
    }
}

int main(void)
{
    T0CON1 = 0x48;              /* T0CS = 010 FOSC/4, T0ASYNC = 0, T0CKPS = 1000 1:256 */
    TMR0H = 249;                /* 8-bit mode: count 0 to 249, 250 counts: 16 MHz / 256 / 250 = 250 Hz */
    T0CON0 = 0x80;              /* T0EN = 1, 8-bit, postscaler 1:1 */
    PIE0bits.TMR0IE = 1;
    INTCONbits.PEIE = 1;
    ei();                       /* GIE = 1 */
    while (ticks < 3)
        ;
    done = 1;
    return 0;
}
```

(DS40002043F 19.6.1 and 19.6.2 for `T0CON0` and `T0CON1`, table 19-1 for the clock source, 15.13 for `PIR0` and `PIE0`.)

### 3.3.7 Assembly Code

#### 3.3.7.1 How should I combine assembly and C code?

With `asm("...")` statements in a C function, or with assembly modules named on the command line (section 5.12).

#### 3.3.7.2 What do I need other than instructions in an assembly source file?

An assembly module includes `<xc.inc>`, declares `GLOBAL` the routines it defines and the C objects it names, puts its code
and data in relocatable `PSECT`s, and ends with `END` (section 5.12.4).

#### 3.3.7.3 How do I access C objects from assembly code?

By their assembly names: `C_name` for a file-scope object or a function, `C_function__name` for a local or parameter
(section 6.3). The compiler places objects in any bank, so select the bank first and use the banked form:

```c
volatile unsigned char counter;

void bump(void)
{
    asm("banksel C_counter");
    asm("incf BANKMASK(C_counter), f, b");
}
```

Make the object `volatile`: the compiler does not read the assembly to see what it changes.

#### 3.3.7.4 How can I access SFRs from within assembly code?

By the names of the data sheet, which `pic-as` knows from the device pack: `asm("bsf LATB, 0, c")` for a register in the
Access Bank, `banksel` and `, b` for one outside it.

#### 3.3.7.5 What things must I manage when writing assembly code?

The bank (`BSR`): the compiler does not know an `asm` statement changed it, so the bank selection must be made in the
assembly and is not trusted afterwards. W, `STATUS`, the FSRs and the table pointer are not kept across an `asm` statement
by the compiler, but the assembly may not change the compiler's own scratch bytes (`__A` to `__D`) or `FSR2` in a program with
recursion. Section 5.12 lists the rules.

## 3.4 Getting My Application to Do What I Want

### 3.4.1 What can cause glitches on output ports?

Writing an output pin through `PORTx`: a write to a port is a read-modify-write of the levels on the pins, so a pin whose level
is not yet the one written (because of its load, or because it is an input) can be written back wrong (DS40002043F chapter
16). Write outputs through `LATx`, which holds the value written, and read inputs through `PORTx`:

```c
#include <cpic.h>
int main(void)
{
    TRISB = 0x00;
    LATBbits.LATB0 = 1;          /* not PORTBbits.RB0 = 1 */
    LATBbits.LATB1 = 1;
    return 0;
}
```

A variable that the main line and an interrupt routine both change can also glitch: see section 3.4.6.

### 3.4.2 Where am I allowed to manually link psects?

`cpic` places all code and data itself and has no option to place a section (chapter 7).

### 3.4.3 How do I link bootloaders and downloadable applications?

Not supported: the program always starts at 000000h, with its interrupt vectors at 000008h and 000018h, and there is no
option to move it. A bootloader's RAM can be kept free with `__at` (section 3.3.3.8).

### 3.4.4 What do I need to do when compiling to use a debugger?

Nothing: the ELF file is always written (section 7.5). `-O0` makes the code easier to follow line by line. A debugger reserves
some memory of its own on many parts; the compiler does not know of it, so leave room if your debugger needs it.

### 3.4.5 How can I have code executed straight after reset?

The start-up code (section 5.10) runs before `main` and only clears RAM and gives variables their initial values; it does
not touch the device. Put code that can wait for it at the start of `main`. Code that cannot, such as setting a pin before a
long initialisation, goes in a `powerup` routine written in assembly, which reset reaches first (section 5.10.3).

### 3.4.6 How do I share data between interrupt and main-line code?

Make the shared variables `volatile`. A variable wider than a byte is read and written a byte at a time, so the main line can
read half an old value and half a new one; read it with interrupts off:

```c
#include <cpic.h>
volatile unsigned int ms;          /* counted up by an interrupt routine */

unsigned int now(void)
{
    unsigned int t;
    di();
    t = ms;
    ei();
    return t;
}
```

`di()` is written so that an interrupt arriving at the moment it runs cannot leave the bit set (section 5.9.6). A function
called from both an interrupt routine and the main line is copied (section 5.9.4). Where the code may run with interrupts
already off, use `di_save(s)` and `ei_restore(s)` (section 9.7.5): `ei()` would turn them on.

### 3.4.7 How can I prevent misuse of my code?

Set the code-protection configuration bits. On the PIC18F27Q10 they are `CP` (program memory) and `CPD` (data EEPROM), bits 0
and 1 of `CONFIG5L`, protecting when 0 (DS40002043F 4.7):

```c
#pragma config CP = ON, CPD = ON
```

The compiler accepts the settings the part has and refuses others with the nearest names.

### 3.4.8 How do I use `printf` to send text to a peripheral?

Define `void putch(char c)`; `printf` and `puts` call it for each character (section 9.6). For EUSART1 of the PIC18F27Q10,
set up as its chapter in the data sheet describes:

```c
#include <cpic.h>
#include <stdio.h>

void putch(char c)
{
    while (!PIR3bits.TX1IF)     /* TX1IF = 1: TX1REG is empty (DS40002043F 15.13.5) */
        ;
    TX1REG = c;
}

void report(int t)
{
    printf("t=%d\r\n", t);
}
```

`putch` may as well write to a display or to a buffer.

Plain conversions such as `%d`, `%u`, `%s` and `%04x` use small routines; a width padded with spaces, a flag such as `+` or
`#`, and `%f` bring in larger ones (section 9.6.4).

### 3.4.9 How do I set up the oscillator in my code?

The oscillator a part starts with is set by its configuration bits (section 3.3.2.1); the program may then change it through
the oscillator registers, as the data sheet describes. Tell the compiler the frequency the program runs at for the delays, with
`#define _XTAL_FREQ 64000000` (section 5.2.9): it is not read from the configuration.

### 3.4.10 How do I place variables in external program memory?

The PIC18 parts `cpic` supports have no external memory bus.

### 3.4.11 How can I implement a delay in my code?

With `__delay_ms(n)` and `__delay_us(n)` of `<cpic.h>`, after defining `_XTAL_FREQ` (section 5.2.9). A constant delay is
exact to the instruction cycle; an interrupt during it makes it longer. `_delay(n)` waits `n` instruction cycles, with no
`_XTAL_FREQ` (section 9.7.11).

```c
#include <cpic.h>
#define _XTAL_FREQ 64000000

int main(void)
{
    TRISBbits.TRISB0 = 0;
    for (;;) {
        LATBbits.LATB0 ^= 1;
        __delay_ms(500);
    }
}
```

### 3.4.12 How can I rotate a variable?

Write it in C: `x = (unsigned char)((x << 1) | (x >> 7))`. The compiler computes it with shifts, which is correct; it does not
yet use the rotate instructions (`rlncf`, `rrncf`) for it. Where the speed matters, an `asm` statement can use them
(section 3.3.7.3).

### 3.4.13 How can I stop variables being cleared at startup?

Declare them `__persistent` (section 5.3.14), or place them with `__at`: neither kind is cleared or initialised at start-up,
so it keeps its value over a reset that does not remove power (section 5.10).

```c
volatile unsigned int boots __at(0x300);      /* counts resets that keep the power on */
int main(void)
{
    boots++;
    return 0;
}
```

Its value after power-on is whatever the RAM holds: check it, for example together with a second copy or a known pattern.

### 3.4.14 How do I use data EEPROM?

On a mid-range part, declare the objects `__eeprom` (section 5.4.6), or read and write bytes with `eeprom_read` and
`eeprom_write` (section 9.7.12):

<!-- check: results r:1 done:1; device 16F18076; expect r=6 done=1 -->
```c
#include <xc.h>
__EEPROM_DATA(5, 0, 0, 0, 0, 0, 0, 0);     /* programmed into EEPROM with the program */
volatile unsigned char r, done;

int main(void)
{
    eeprom_write(1, eeprom_read(0) + 1);
    r = eeprom_read(1);
    done = 1;
    return 0;
}
```

On the PIC18 there are no library functions, as in XC8; use the registers. `__EEPROM_DATA` gives the initial contents there
too. On the PIC18F27Q10 the data EEPROM (the data flash memory, DFM)
is at 310000h and is read by putting the address in `NVMADR` and setting `RD`; the byte is in `NVMDAT` at the next
instruction (DS40002043F 12.3.1):

```c
#include <cpic.h>

unsigned char eeprom_read(unsigned char addr)
{
    NVMADRU = 0x31;             /* 310000h: the start of the DFM */
    NVMADRH = 0x00;
    NVMADRL = addr;
    NVMCON1bits.RD = 1;
    return NVMDAT;
}
```

Writing needs the unlock sequence of DS40002043F 12.1.2 and 12.3.2, with interrupts off. The K22 parts have other registers
(`EEADR`, `EECON1`, `EECON2`; DS40001412H chapter 7).

### 3.4.15 How do I do mathematics without `float`?

`<math.h>` is there (section 9.9), but its functions take hundreds to thousands of words and thousands of cycles. Most of what a PIC18 program computes
needs none of it:

* **Scaling** a reading to units is a multiplication and a division in integers wide enough for the product. With a 10-bit ADC
  and a 3.3 V reference, `(unsigned long)adc * 3300 / 1023` is millivolts, with no `float` and no rounding surprise.
* **Fixed point** keeps fractions as integers with an agreed scale: a temperature in hundredths of a degree is an `int`, and
  `printf("%d.%02d", t / 100, t % 100)` prints it (for a non-negative `t`).
* **Square roots, logarithms and trigonometry** are usually a table in program memory, indexed and interpolated, or a short
  integer routine, such as this square root:

<!-- check: results ok:1 done:1; expect ok=1 done=1 -->
```c
volatile unsigned char ok, done;
volatile unsigned int adc = 512;

/* the largest r with r * r <= n */
static unsigned int isqrt(unsigned long n)
{
    unsigned long r = 0, bit = 1ul << 30;
    while (bit > n)
        bit >>= 2;
    while (bit) {
        if (n >= r + bit) {
            n -= r + bit;
            r = (r >> 1) + bit;
        } else {
            r >>= 1;
        }
        bit >>= 2;
    }
    return (unsigned int)r;
}

int main(void)
{
    unsigned int mv = (unsigned long)adc * 3300 / 1023;    /* 1651 */
    ok = mv == 1651 && isqrt(1000000ul) == 1000 && isqrt(99) == 9 && isqrt(4294967295ul) == 65535;
    done = 1;
    return 0;
}
```

`float` arithmetic is there when it is wanted (section 5.3.2): `+`, `-`, `*` and `/` are correctly rounded, at the price of a
program memory and time: a program that adds, subtracts, multiplies and divides `float` values
takes about 1700 words (3.4 KB) for the routines that do it.

## 3.5 Understanding the Compilation Process

### 3.5.1 How can I make my code smaller?

* Use the narrowest type that holds the value: `unsigned char` arithmetic is a quarter of `long`.
* Use unsigned types where the value cannot be negative: division, shifts and comparisons are shorter.
* Avoid `float`, `long long`, `printf` with `%f`, and division by variables where integers or shifts do: each brings in
  library code (section 5.3.2).
* Use `const` for tables, which then take program memory instead of RAM and start-up code.
* `--report` shows the words of each function (chapter 8): start with the largest.

### 3.5.2 How can I reduce RAM usage?

* Make tables `const` (section 3.3.3.5).
* Keep variables local: the locals of functions that are never active together share RAM (section 5.4.2), a global never
  does.
* Avoid recursion, or limit its stack with `--stack-size` (section 5.7.3).
* `--report` lists every object in RAM with its size.

### 3.5.3 How can I make my code faster?

Use 8-bit types, avoid division and floating point, keep hot variables few (the compiler puts the most used in the Access
Bank, where no bank selection is needed), and avoid `volatile` where it is not needed: every access to a `volatile` object
is made as written. `--report` gives a static cycle count for each function.

### 3.5.4 How can I speed up programming times?

Program only the memory the program uses; most programming tools do this from the hex file. `cpic` writes only the program's
own words, the configuration words and the ID locations into the hex file.

### 3.5.5 How does the compiler place everything in memory?

Code from 000000h: a jump to the start-up code, the interrupt routines at their vectors, the start-up code and `main`, then
the other functions and the `const` tables. RAM: the most used objects in the Access Bank, the rest in banked RAM, the
frames of functions that cannot be active together overlaid, and the software stack and the VLA pool, when there are any, in
what is left (section 5.4).

### 3.5.6 How can I make my interrupt routine faster?

Keep it short: set a flag or copy a value, and do the work in the main line. Every function the routine calls adds the
registers and the scratch bytes the routine must save to its entry and exit (section 5.9.5). Avoid `long` and `float`
arithmetic in it.

### 3.5.7 How big can C variables be?

An object must fit in the RAM the compiler can use (3359 bytes on the PIC18F27Q10); it may cross banks. A `const` table may be
as large as program memory. `sizeof` and array indices are 16-bit (`size_t` is `unsigned int`), so no object is larger than
65535 bytes.

### 3.5.8 How do I use the RAM banks on my device?

You do not: the compiler places every object and selects every bank. An object may cross a bank boundary.

### 3.5.9 How do I use linear memory?

Linear memory is a feature of the enhanced mid-range PIC16 parts; the PIC18 addresses its whole RAM with the FSRs. On both the
compiler uses the FSRs for arrays and pointers (on the PIC16 through linear memory), so a program does not choose.

### 3.5.10 What devices are supported by the compiler?

Those of section 2.1.1. `cpic --device X` with any other name lists them.

### 3.5.11 How do I know what code the compiler is producing?

Read the listing beside the hex file (`main.lst`), which has each C line above its instructions. The assembly file itself
(`main.S`) is kept with `--save-temps`, or written by `-S`, which stops there. Chapter 6 explains its layout and
names.

### 3.5.12 How can I tell how big a function is?

`--report` lists each function with its words and a static cycle count (chapter 8).

### 3.5.13 How do I know which resources are used by each function?

`--report` lists, for each object in RAM, the function it belongs to (its parameters, locals, result and temporaries are named
`C_function__name`), and the stack depth is checked against the part (section 5.7.1).

### 3.5.14 How do I find where variables and functions have been positioned?

The RAM table of `--report`, and the listing, which gives the RAM map and the address of every function and instruction
(section 4.6.19); the map file has the code sections (section 7.4).

### 3.5.15 Why are some objects positioned into memory that I reserved?

They are not: memory taken with `__at` is used by no other object (section 3.3.3.8). An object you place yourself over a
special function register or over another `__at` object is the same memory, as you wrote.

### 3.5.16 How do I know how much memory is still available?

The summary at the end of every build gives the program memory and RAM used and the totals (section 4.4.1). A program with
recursion shows its software stack in the RAM line; build with `--stack-size` to see what the rest needs.

### 3.5.17 How do I use library files in my project?

There are no library files: name the source files on the command line (section 3.2.5).

### 3.5.18 What optimizations are employed by the compiler?

Section 5.13 lists them.

### 3.5.19 Why do I get out-of-memory errors when I select a debugger?

`cpic` does not set memory aside for a debugger. If yours needs some, leave it free with `__at` (RAM) or keep the program
smaller than the part.

### 3.5.20 How do I know which stack model a function uses?

Every function uses fixed RAM for its variables (its frame), except a recursive one, which also saves them on the software
stack around each call that can come back to it (section 5.7). The assembly file says `; Sub/Function name` for each, and
`--report` shows the software stack as `__SWSTK`.

### 3.5.21 How do I know what value has been programmed in the configuration bits or ID locations?

The assembly file starts with a `CONFIG` line for each configuration register with the byte written, and the hex file holds
them at 300000h (section 7.3).

### 3.5.22 How do I stop my project's checksum from changing?

Build with the same source, compiler, options and `SOURCE_DATE_EPOCH` (if the program uses `__DATE__` or `__TIME__`): `cpic`
writes the same output for the same input, also when it runs its trial builds in parallel.

## 3.6 Fixing Code That Does Not Work

### 3.6.1 How do I find out what a warning or error message means?

Look its code up in chapter 10. Each code has an example, what it means and what to do.

### 3.6.2 How do I find the code that caused compiler errors or warnings?

The message gives the file, line and column, and shows the line with the place marked (section 4.5.1). A message without a
position comes from the driver or the back end (section 10.2).

### 3.6.3 How can I stop spurious warnings from being produced?

Say what you mean in the source: a cast for a conversion that is meant, `(void)` before a call whose result is not wanted, a
`u` suffix on an unsigned constant. There is no option to turn a warning off.

### 3.6.4 Why can't I even blink an LED?

* **The configuration.** Without `#pragma config` the part runs as its configuration words left it: on a new PIC18F27Q10 that
  is the external oscillator (`RSTOSC` = 111) and, depending on `WDTE`, the watchdog may reset the part. Set both (section
  3.3.2.1).
* **The pin.** Clear its `TRIS` bit to make it an output, and on parts with analog inputs clear its `ANSEL` bit if it is read.
* **The write.** Write `LATx`, not `PORTx` (section 3.4.1).
* **The delay.** A loop with nothing in it may take no time at all after optimisation, or a time you do not expect; use
  `__delay_ms` (section 3.4.11).

### 3.6.5 How do I know if the hardware stack has overflowed?

The compiler checks the deepest chain of calls, including an interrupt, against the return stack of the part, and refuses a
program that could overflow it (section 5.7.1). A recursion deeper than the software stack resets the part, with `STKOVF` set
on the parts that have it in `PCON0` (section 3.3.2.3).

### 3.6.6 How do I fix "out of data RAM"?

`cpic: error: out of data RAM placing C_buf (4000 bytes)` says the program's objects do not fit. Make tables `const`, make
variables local, use narrower types, or limit the software stack (section 3.5.2).

### 3.6.7 How do I fix a "can't generate code" error?

`cpic` has no such error. A message that starts `internal:` is a fault of the compiler: please report it with the source.

### 3.6.8 How do I fix a fixup overflow error?

The compiler chooses the form of every branch and call, so `pic-as` should report none. If it does, please report it with
the source.

### 3.6.9 What can cause corrupted variables and code failure when using interrupts?

* A variable shared with the main line that is not `volatile`, or a multi-byte one read without disabling interrupts (section
  3.4.6).
* A bit-field or a bit of a register changed by both: each change is a read-modify-write of the whole byte, so a change made by
  the interrupt routine between the read and the write is lost.
* `printf` used from both sides: its routines share their state (section 9.6).
