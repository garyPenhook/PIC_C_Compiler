// results: fail:2 count:2 done:2
// no-oracle
// expect: fail=0 count=9 done=1
// Functions run by both the main line and interrupt routines: each handler has a copy of its own, with its own frame
// (XC8 DS-50002737L 5.9.7). Static objects stay one object. `float` and `long long` arithmetic, `sprintf`, calls through
// pointers and recursion are copied too. The interrupts come while the main line is in the same functions.
#if defined(_18F23K22) || defined(_18F24K22) || defined(_18F25K22) || defined(_18F26K22) || defined(_18F43K22) || \
    defined(_18F44K22) || defined(_18F45K22) || defined(_18F46K22)
#pragma config WDTEN = OFF
#else
#pragma config WDTE = OFF         /* the program runs longer than the watchdog allows */
#endif
#include <xc.h>
#include "parts.h"
#if defined(PART_Q41)
#pragma config MVECEN = OFF
#endif
#include <stdio.h>
#include <string.h>
#include <stdarg.h>
#include "conf.h"

void putch(char c) { (void)c; }

volatile unsigned int ticks;
volatile unsigned char isr_bad;
volatile float fa = 3.0f, fb = 4.0f;
volatile long long wa = 100000LL, wb = 300000LL;
static unsigned char total_calls;

static unsigned long mix(unsigned int a, unsigned int b)
{
    static volatile unsigned int uses;          /* one object for every copy */
    unsigned char i;
    unsigned long r = 0;
    for (i = 0; i < 8; i++)
        r = r * 31 + a + b * i;
    uses++;
    return r;
}

static unsigned int sum_to(unsigned char n) { return n ? n + sum_to(n - 1) : 0; }
static unsigned char twice(unsigned char x) { return x * 2; }
static unsigned char thrice(unsigned char x) { return x * 3; }
static unsigned char (*volatile pick)(unsigned char) = twice;

struct pair { unsigned int low, high; };
static struct pair split(unsigned long v) { struct pair p; p.low = (unsigned int)v; p.high = (unsigned int)(v >> 16); return p; }
static int total(unsigned char n, ...)
{
    va_list ap;
    int t = 0;
    va_start(ap, n);
    while (n--)
        t += va_arg(ap, int);
    va_end(ap);
    return t;
}

/* a recursive 64-bit function keeps the result of its own call outside its frame: each copy has its own */
static long long climb(unsigned char n, unsigned char who) { return n ? climb(n - 1, who) + 100000LL + who : who; }

static unsigned char work(unsigned char who, char *buf)
{
    unsigned char ok = 1;
    ok &= mix(1000u + who, 7) == mix(1000u + who, 7);
    ok &= fa * fb + who == 12.0f + who;
    ok &= wa * wb + who == 30000000000LL + who;
    ok &= sum_to(5 + who) == (who ? 21 : 15);
    ok &= pick(10 + who) == 2 * (10 + who);
    sprintf(buf, "%d:%.1f:%ld", 40 + who, fa, 123456L + who);
    ok &= strcmp(buf, who ? "41:3.0:123457" : "40:3.0:123456") == 0;
    ok &= split(0x10002UL + who).low == 2u + who && split(0x30000UL * (who + 1)).high == 3u * (who + 1);
    ok &= total(3, 100 + who, 200, 300) == 600 + who;
    ok &= climb(4, who) == 400000LL + 5 * who;
    return ok;
}

static char isr_buf[24], main_buf[24];
volatile unsigned int during;

void __interrupt() on_timer(void)
{
    if (TMR0_FLAG) {
        TMR0_FLAG = 0;
        TMR0H = 0;                      /* the MPLAB X simulator (6.35) overflows a free-running 16-bit Timer0 only once */
        TMR0L = 0;
        if (!work(1, isr_buf))
            isr_bad = 1;
        ticks++;
    }
}

int main(void)
{
    unsigned char i, ok = 1;
    pick = thrice;
    pick = twice;
#if defined(PART_K22)
    T0CON = 0x08;                       /* off, 16 bits, Fosc/4, 1:1 */
#else
    T0CON0 = 0;
    T0CON1 = 0x40;                      /* Fosc/4, 1:1 */
#endif
    TMR0H = 0xFF;
    TMR0L = 0;
    TMR0_FLAG = 0;
    TMR0_ENABLE = 1;
    PERIPHERALS_ON();                /* the MPLAB X simulator wants it for Timer0, though DS40002043F p.199 does not */
    ei();
#if defined(PART_K22)
    T0CON = 0x88;                       /* on */
#else
    T0CON0 = 0x90;                      /* 16 bits, on */
#endif
    /* at least six times, and until two interrupts have come during it, however long `work` takes */
    i = 0;
    do {
        if (!work(0, main_buf))
            ok = 0;
    } while (++i < 6 || ticks < 2);
    during = ticks;
    while (ticks < 2)
        ;
    di();
    CHECK(ok);
    CHECK(!isr_bad);
    CHECK(ticks >= 2 && during >= 2);       /* they came while the main line was in `work` */
    CHECK(strcmp(main_buf, "40:3.0:123456") == 0);
    CHECK(strcmp(isr_buf, "41:3.0:123457") == 0);
    CHECK(mix(1, 2) != mix(2, 1));
    CHECK(sum_to(20) == 210);
    CHECK(pick(21) == 42 && thrice(3) == 9);
    total_calls = 1;
    CHECK(total_calls == 1);
    done = 1;
    return 0;
}
