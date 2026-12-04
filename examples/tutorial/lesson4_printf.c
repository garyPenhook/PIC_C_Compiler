// results: out:32/1 n:4/2
// expect: n[0]=24 n[1]=13 out[0]=86 out[2]=51 out[23]=10
// no-oracle
/* Tutorial 4: printf into memory */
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
