// results: fail:2 count:2 done:2 seen:1
// expect: fail=0 done=1 seen=1
// no-oracle
// `longjmp` while a fast timer interrupts, from calls and out of a recursion: the move of the stack pointer and of the
// return address is not broken by a request, and the interrupt enable is left as it was.
#include <cpic.h>
#include <setjmp.h>
#include "parts.h"
#include "conf.h"
#if defined(PART_Q41)
#pragma config MVECEN = OFF
#endif

volatile unsigned char seen;
static volatile unsigned char ticks;
static jmp_buf env;

void __interrupt() isr(void)
{
    TMR0_FLAG = 0;
    ticks++;
#if defined(PART_K22)
    TMR0L = 160;
#endif
}

static void deep(unsigned char n)
{
    unsigned char k;
    for (k = ticks % 7; k; k--)
        NOP();
    if (n)
        deep(n - 1);
    else
        longjmp(env, 1);
}

int main(void)
{
    volatile unsigned int i = 0, back = 0;
#if defined(PART_K22)
    T0CON = 0xC8;
#else
    T0CON1 = 0x40;
    TMR0H = 96;
    T0CON0 = 0x80;
#endif
    TMR0_FLAG = 0;
    TMR0_ENABLE = 1;
    ei();
    if (setjmp(env))
        back++;
    CHECK(GLOBAL_ENABLE);
    if (i < 300) {
        i++;
        deep((unsigned char)(i % 9));
    }
    di();
    if (setjmp(env) == 0)
        longjmp(env, 2);
    CHECK(!GLOBAL_ENABLE);          /* left off when it was off */
    CHECK(back == 300);
    seen = ticks != 0;
    done = 1;
    return 0;
}
