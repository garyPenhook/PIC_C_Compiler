# Appendix A. Tutorial

Part of the [cpic C Compiler User's Guide](../MANUAL.md).

Five lessons take you from a blinking LED to a program that uses structures, tables in program memory, function pointers and
recursion. Every program is in [`examples/tutorial`](../../examples/tutorial) and is built and run by the test suite
(`tests/tutorial.rs`), so the figures in this chapter are what the compiler produces. All of them are for the PIC18F27Q10.

What you need: the compiler built (section 3.1), the device pack and `pic-as` found (section 4.7), and for the last three
lessons the simulator `basil-sim` (from the `picsim` folder next to this one). Lessons 1 to 3 can
also be put on a real part; the circuits are the plainest possible and the lessons say what they assume.

A note on numbers. Every register, bit and value in these lessons was read from the device's data sheet (DS40002043F) or from
the device header of the device pack, not remembered. When you adapt the programs to another part, read them again from that
part's data sheet.

---

## A.1 Lesson 1: blink an LED

**Goal.** Turn an output pin on and off, half a second each, for ever.

**Circuit.** An LED with a series resistor between pin RB0 and ground (or to the supply, if you invert the logic). Choose the
resistor for your LED and supply; the program does not depend on it.

**The program** (`examples/tutorial/lesson1_blink.c`):

```c
/* Tutorial 1: blink an LED on RB0 */
#include <cpic.h>

#pragma config FEXTOSC = OFF, RSTOSC = HFINTOSC_64MHZ, WDTE = OFF

#define _XTAL_FREQ 64000000

int main(void)
{
    TRISBbits.TRISB0 = 0;           /* RB0 is an output */
    for (;;) {
        LATBbits.LATB0 = 1;
        __delay_ms(500);
        LATBbits.LATB0 = 0;
        __delay_ms(500);
    }
}
```

**Line by line.**

* `#include <cpic.h>` makes the device's registers available: those of the part you chose with `--device`, which the compiler
  declares from its own device description. It also defines `__delay_ms`, `__delay_us`, `ei()` and `di()`.
  Without it, `TRISBbits` would not be declared.
* `#pragma config ...` writes the configuration words into the hex file. `FEXTOSC = OFF` says no external oscillator is used,
  `RSTOSC = HFINTOSC_64MHZ` starts the chip on its internal high-frequency oscillator at 64 MHz, `WDTE = OFF` leaves the
  watchdog timer off. The names and values are the ones of the device description; a wrong name is an error with the closest names
  suggested (`E-CONFIG`). Every setting you do not name keeps its default value from the device pack (section 5.2.4.4).
* `#define _XTAL_FREQ 64000000` tells the delay macros how fast the chip runs. **It does not set the clock**: that is the
  configuration above. If the two disagree the delays are wrong, and the compiler cannot notice.
* `TRISBbits.TRISB0 = 0;` clears bit 0 of `TRISB`. A 0 in a `TRIS` bit makes the pin an output, a 1 makes it an input. At reset
  every bit is 1, so every pin is an input until you change it.
* `for (;;)` is the forever loop. A program must not leave `main` on a microcontroller unless you want it to stop: when `main`
  returns, the compiler's start-up code halts the processor in a tight loop.
* `LATBbits.LATB0 = 1;` writes the output latch. Drive pins through `LAT` and read them through `PORT`. A write to `PORT`
  also ends in the latch, but the data sheet describes every port write as a read-modify-write that reads the pins first
  (DS40002043F 16.2.1), so writing `LAT` is the clearer and safer habit.
* `__delay_ms(500);` waits half a second. See section 5.2.9.

**Build.**

```
cpic examples/tutorial/lesson1_blink.c --device 18F27Q10 -o blink.hex
```

The compiler prints the size: 36 words of program memory (72 bytes) and 3 bytes of RAM.

**What the compiler made.** `--report -S` shows how the delay was built:

```
  36 words  (start-up and program body)  [16000005 cycles, 1 loop counted once]
```

and the assembly of the first half of the loop is

```
    bsf LATB, 0, c          ; LED on
    clrf __D0, c            ; nested counting loops: 256 x 256 x 39 + ...
    ...
    bcf LATB, 0, c          ; LED off
```

The two delays are counting loops, with no calls, and the compiler counts the instruction cycles of the loops exactly: 7,999,999
cycles in the long loop and a few instructions around it, so a 500 ms delay at an instruction clock of 16 MHz (a quarter of
the 64 MHz oscillator: one instruction cycle is four oscillator clocks) is 8,000,000 cycles as it should be. The 16,000,005 in
the report is the whole loop body: two delays and the writes to the latch.

**Things to try.**

* Change `500` to a variable (`volatile unsigned int ms = 500; __delay_ms(ms);`): a variable delay is accepted when it is 8
  or 16 bits wide and one unit is a whole number of instruction cycles at your `_XTAL_FREQ` (here a millisecond is 16,000
  cycles). Now set `_XTAL_FREQ` to 1000000 and use `__delay_us(ms)`: a microsecond is a quarter of an instruction cycle, and the
  compiler says `a variable delay needs a whole number (use a constant)`. A constant delay is always accepted.
* Replace the two `LATB` writes with `LATBbits.LATB0 ^= 1;` and compare the assembly (`-S`): the compiler tests the bit and
  then sets or clears it. A bit toggle on its own is a read, a test and a write, so it is not atomic against an interrupt that
  changes the same latch.

---

## A.2 Lesson 2: a button controls the LED

**Goal.** Read an input pin and copy it to an output.

**Circuit.** A push-button between RB1 and the supply with a resistor from RB1 to ground (a pull-down), and the LED of lesson 1 on
RB0. (The pins have optional weak pull-ups too, controlled by the `WPUB` register; this lesson does not use them.)

**The program** (`examples/tutorial/lesson2_button.c`):

```c
/* Tutorial 2: the LED on RB0 follows a button on RB1 */
#include <cpic.h>

#pragma config FEXTOSC = OFF, RSTOSC = HFINTOSC_64MHZ, WDTE = OFF

int main(void)
{
    ANSELBbits.ANSELB1 = 0;         /* digital input buffer on (the reset state is analog) */
    TRISBbits.TRISB1 = 1;           /* RB1 is an input */
    TRISBbits.TRISB0 = 0;           /* RB0 is an output */
    for (;;)
        LATBbits.LATB0 = PORTBbits.RB1;
}
```

**Line by line.**

* `ANSELBbits.ANSELB1 = 0;` is the line that beginners miss. After reset, the pins of this part are *analog*: the register
  `ANSELB` resets to all ones, and a one in an `ANSEL` bit turns the pin's digital input buffer off, so `PORTB` would read 0
  whatever the voltage on the pin. Clear the bit to read a digital input.
* `PORTBbits.RB1` is the level on the pin. `LATBbits.LATB0 = ...` copies it to the output latch of RB0.
* There is no delay: the loop runs as fast as it can, and the LED follows the button.

**Build and size.** 13 words (26 bytes), no RAM. The loop is a read, a test and a bit set or clear on the latch.

**What you learn here.** The compiler makes no assumptions about the state of a device after reset beyond what the data sheet
says, and it does not initialise peripheral registers for you. A peripheral is set up by your program, in `main`, before you
use it.

**Things to try.**

* Declare a `volatile unsigned char last;` and make the LED toggle only when the button goes from low to high.
* Read the whole port at once: `LATB = PORTB;` copies all eight pins. `volatile` is already part of every register
  declaration in `<cpic.h>`, so each access is really made.

---

## A.3 Lesson 3: a timer interrupt

**Goal.** Let a hardware timer interrupt the program regularly, count the interrupts, and show bit 4 of the count on RB0.

**The program** (`examples/tutorial/lesson3_timer.c`):

```c
#include <cpic.h>

#pragma config FEXTOSC = OFF, RSTOSC = HFINTOSC_64MHZ, WDTE = OFF

volatile unsigned int ticks;

void __interrupt() isr(void)
{
    if (PIR0bits.TMR0IF) {
        PIR0bits.TMR0IF = 0;        /* the flag is cleared by software */
        ticks++;
    }
}

int main(void)
{
    T0CON1 = 0x43;                  /* T0CS = 010 (FOSC/4), T0ASYNC = 0, T0CKPS = 0011 (1:8) */
    T0CON0 = 0x90;                  /* T0EN = 1, T016BIT = 1, T0OUTPS = 0000 (1:1) */
    PIR0bits.TMR0IF = 0;
    PIE0bits.TMR0IE = 1;
    INTCONbits.GIE = 1;
    TRISBbits.TRISB0 = 0;
    for (;;) {
        unsigned int t;
        di();
        t = ticks;
        ei();
        LATBbits.LATB0 = (t >> 4) & 1;
    }
}
```

**The timer.** Timer0 is configured by two registers (data sheet chapter 19):

| Register | Value | Meaning |
|---|---|---|
| `T0CON1` | `0x43` = `010 0 0011` | `T0CS = 010`: the clock is FOSC/4, the instruction clock. `T0ASYNC = 0`: synchronised to it. `T0CKPS = 0011`: prescaler 1:8 |
| `T0CON0` | `0x90` = `1 0 0 1 0000` | `T0EN = 1`: the timer runs. `T016BIT = 1`: a 16-bit counter. `T0OUTPS = 0000`: postscaler 1:1 |

In 16-bit mode `TMR0IF` is set each time the counter passes from `FFFFh` to `0000h`. At 64 MHz the instruction clock is 16 MHz;
divided by the prescaler of 8 the timer counts at 2 MHz, and 65,536 counts take 32.768 ms, which is 524,288 instruction cycles.
Change the prescaler or the postscaler and the period changes with it.

**The interrupt routine.**

* `void __interrupt() isr(void)` is the routine the processor runs at the interrupt vector. It takes no parameters and returns
  nothing. With one routine and no priority named, it sits at address 0008h and the priority-level interrupts are off
  (`IPEN = 0`). See section 5.9.2 for two priorities.
* The compiler saves and restores what the routine uses, and returns with `retfie`. You write no prologue.
* The data sheet says `TMR0IF` "must be cleared by software": taking the interrupt does not clear it, so the routine does, or
  the interrupt fires again at once. It is cleared before `ticks++`, so an overflow that happens during the routine is
  noticed and not lost.

**Enabling the interrupt.** Three things must all be true: the timer's flag can set (the timer runs), its enable bit is set
(`PIE0bits.TMR0IE = 1`), and the global enable is set (`INTCONbits.GIE = 1`). The data sheet notes that a flag is set when
its condition occurs whether or not it is enabled, so the program clears `TMR0IF` first, so that an old overflow does not
interrupt at the moment of enabling.

**Sharing `ticks`.** `ticks` is written by the interrupt routine and read by `main`, so it is `volatile`. It is also two bytes
wide, and the processor reads one byte at a time: if the interrupt came between the two byte reads, `main` could get the low
byte of one value and the high byte of another. The program reads it with interrupts off (`di(); ...; ei();`). This is the
pattern for any object wider than a byte that both sides use. (`di()` clears the enable until it stays clear, since an
interrupt arriving at that moment would set it again: section 5.9.6.) (A one-byte object can be read without it. A function that may also be called with interrupts off uses `di_save` and
`ei_restore` instead, section 9.7.5.)

**Build and size.** 61 words (122 bytes) and 10 bytes of RAM. (`--report` lists every object; two of the bytes are
`ticks`.)

**Run it.** The simulator models the timer, so you can check the count:

```
basil-sim lesson3_timer.hex --max-cycles 3000000 --dump C_ticks:2
```

prints `C_ticks = 5`. 3,000,000 cycles are 5.7 timer periods of 524,288 cycles, and the count is 5. The test suite does exactly
this.

**Things to try.**

* Make the interrupt routine toggle the LED itself (`LATBbits.LATB0 ^= 1;`) and take everything out of `main` but the setup and
  an empty `for (;;);`.
* Call a function from the interrupt routine. Then call the same function from `main` too, and find the two copies the
  compiler makes of it in the `--report` listing (section 5.9.4).

---

## A.4 Lesson 4: `printf`

**Goal.** Format numbers into text with `printf` and `sprintf`, and see where the text goes.

On a PIC, `printf` needs somewhere to send its characters. You supply that as a function named `putch`, which receives one
character. In a real program `putch` writes to a serial port; here it appends to a buffer in RAM so the lesson needs no
hardware, and you can read the buffer in the simulator.

**The program** (`examples/tutorial/lesson4_printf.c`):

```c
#include <stdio.h>

static char log[32];
static unsigned char at;

void putch(char c)
{
    if (at < sizeof log - 1)
        log[at++] = c;
}

volatile char out[32];
volatile int n[2];

int main(void)
{
    unsigned int volts = 3300;
    unsigned char i;
    n[0] = printf("V=%u.%02u mV=%u hex=%04X\n", volts / 1000, (volts % 1000) / 10, volts, volts);
    for (i = 0; i < 32; i++)
        out[i] = log[i];
    n[1] = sprintf(log, "[%5d|%-5d]", -42, 42);
    return 0;
}
```

**How it works.**

* `printf` is not a library function you link to. When its format is a string literal, the compiler takes the format apart
  while compiling: the text between the conversions becomes calls that send characters, and each conversion becomes a call of a
  small routine for that conversion (`%u` one routine, `%X` another, and so on). Only the routines your program uses are in the
  image. This is why the first argument must be a string literal. See section 9.6.3 and ADR 0006.
* `putch(char c)` is called once for each character. Define it with exactly that name and type.
* `%02u` means: unsigned decimal, at least two characters wide, padded with zeros. `%04X` is hexadecimal in capitals, four wide.
  `%5d` is a signed decimal, right-aligned in five columns; `%-5d` left-aligned.
* `printf` returns the number of characters written, `sprintf` the number stored (not counting the null it adds).
* The values `volts / 1000` and so on are `unsigned int` (16 bits). `%u` takes an `unsigned int`; for a `long` write `%lu`.
  Each argument is converted to the type its conversion takes, so a `long` given to `%u` silently keeps its low 16 bits.

**The result.** The text printed is

```
V=3.30 mV=3300 hex=0CE4
```

followed by a newline: 24 characters, which is what `printf` returned (`n[0] = 24`). The `sprintf` writes `[  -42|42   ]`, 13
characters (`n[1] = 13`).

**Size.** 544 words (1088 bytes) and 142 bytes of RAM: the routines for `%u`, `%X`, the padding code and the 32-byte buffers.
Take out the `sprintf` and the `%X` and the program is 439 words: the compiler includes only what the formats you wrote
need. That is the benefit of expanding the format at compile time.

**Run it.**

```
basil-sim lesson4_printf.hex --dump C_out:32,C_n:4
```

shows the 24 bytes of text in `C_out` and the two counts in `C_n`.

**Sending the text to a real serial port.** Replace the body of `putch` with the code that waits until the transmitter is ready
and writes the character to its transmit register. How to set up the port (baud rate generator, pin selection) is in the data
sheet's chapter for the serial port; the compiler needs nothing special for it.

---

## A.5 Lesson 5: structures, tables, function pointers and recursion

**Goal.** A tour of the features that make a larger program manageable. The program computes five values and leaves them in an
array, so the simulator can show them.

**The program** (`examples/tutorial/lesson5_data.c`):

```c
struct point { int x, y; };

static const unsigned char squares[8] = { 0, 1, 4, 9, 16, 25, 36, 49 };
static struct point origin = { 0, 0 };

static struct point add(struct point a, struct point b)
{
    struct point r = { a.x + b.x, a.y + b.y };
    return r;
}

static int twice(int v) { return v * 2; }
static int negate(int v) { return -v; }
static int (*ops[2])(int) = { twice, negate };

static unsigned int gcd(unsigned int a, unsigned int b)
{
    return b == 0 ? a : gcd(b, a % b);
}

volatile int res[6];

int main(void)
{
    struct point p = { 3, 4 }, q = add(p, origin);
    q = add(q, p);
    res[0] = q.x + q.y;             /* 14 */
    res[1] = squares[6];            /* 36 */
    res[2] = ops[0](21);            /* 42 */
    res[3] = ops[1](5);             /* -5 */
    res[4] = (int)gcd(84, 36);      /* 12 */
    return 0;
}
```

**Structures.** `struct point` has two `int` members and occupies four bytes: members are packed, with no padding. A structure may
be initialised with a brace list (`{ 3, 4 }`), passed by value (`add`), returned by value, copied with `=`, and have members
selected with `.`. Passing is by value: `add` gets copies, so changing `a` inside it would not change the caller's `p`. The
return value of `add(p, origin)` is a temporary that the compiler allocates in `main`.

**A table in program memory.** `static const unsigned char squares[8] = {...}` is not copied into RAM: the compiler places it in
program memory and reads it with table reads, which is why the program has 4 words under "(string literals and constant
tables)" in `--report`. Const tables cost no RAM, and neither do `const` structures (section 5.3.13). Reading `squares[6]`
is a table read, a few instructions.

**Function pointers.** `ops` is an array of two pointers to functions taking and returning `int`. The pointer holds a small
number that names the function, one byte each, so the array is 2 bytes (XC8 would use more). `ops[0](21)` calls through a
hidden routine, `__icall0` in the report, which checks the number and calls `twice` or `negate` directly. Because every call is
direct inside it, the compiler still knows the whole call graph and still shares RAM between functions that are not active
together. In the memory list `twice` and `negate` use the same address for `v` and for `Result`.

**Recursion.** `gcd` calls itself. A function that can call itself keeps its variables and return address on the software stack
(section 5.7.3). You do not write anything for it. Two things to know:

* The software stack takes the RAM that the rest of the program leaves free. A program with recursion therefore shows nearly all
  RAM used (97.9% for this program) unless you set `--stack-size`. Build with `--stack-size 64` and the stack is 64 bytes
  (the report lists `__SWSTK` as 64 bytes at 0x060) and the total RAM used is 121 bytes. Each level of `gcd(a, b)` needs
  its saved variables and a return address, and `gcd(84, 36)` goes three levels deep (84,36 then 36,12 then 12,0), so 64 bytes is
  ample for this example. For your own recursion, measure the depth you need, then add margin.
* The compiler cannot prove how deep a recursion goes. If the stack is too small the program resets, setting the stack-overflow
  flag, instead of running wild. Choose the size for the worst case.

**Build and run.**

```
cpic examples/tutorial/lesson5_data.c --device 18F27Q10 --stack-size 64 -o data.hex
basil-sim data.hex --dump C_res:12
```

gives `0E 00 24 00 2A 00 FB FF 0C 00 ...`: the values 14, 36, 42, -5 (`FFFB` in two's complement) and 12.

**Read the report.** `--report` for this program (see the [report format](report.md) for every column) shows the division helper
`__div2` for `a % b`, 23 words, at 325..341 cycles: 16 passes of a loop. Division and remainder of 16-bit numbers is not an
instruction on this processor; it is a helper routine that the compiler adds when you use `/` or `%` on non-constant values.
Using a shift or a mask instead, where you can, removes it.

---

## A.6 Where to go from here

* Chapter 3 answers the common questions, with an example for each.
* Chapter 5 describes every language feature, including the extensions of the target's compiler (`__at`, `__bit`,
  `__interrupt`, `#pragma config`): section 5.4 how memory is laid out, section 5.9 the interrupt rules.
* Chapter 9 describes the library.
* If the compiler says something you do not understand, look its code up in chapter 10.
* Chapter 8 explains how to read the size and cycle figures, so that you can make a program smaller or faster, measured,
  rather than guessed.
