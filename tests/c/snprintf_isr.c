// results: ok:2/1 n:4/2
// expect: ok[0]=1 ok[1]=1 n[0]=5 n[1]=10
// no-oracle
// `snprintf` in the main line and `sprintf` in an interrupt: each has its own copy of the room left, and the
// interrupt's starts without a limit.
#include <xc.h>
#include "parts.h"
#if defined(PART_Q41)
#pragma config MVECEN = OFF
#endif
#include <stdio.h>
#include <string.h>

volatile unsigned char ok[2];
volatile int n[2];
static char a[4], b[16];

void __interrupt() isr(void)
{
    TMR0_FLAG = 0;
    n[1] = sprintf(b, "%d-%d", 1234, 56789u);
}

int main(void)
{
    volatile int v = 12345;
    n[0] = snprintf(a, sizeof a, "%d", v);
    TMR0_ENABLE = 1;
    ei();
    TMR0_FLAG = 1;
    NOP();
    di();
    ok[0] = strcmp(a, "123") == 0;
    ok[1] = strcmp(b, "1234--8747") == 0;
    return 0;
}
