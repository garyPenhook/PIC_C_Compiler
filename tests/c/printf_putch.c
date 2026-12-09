// results: r:8/1 n:4/2
// expect: n[0]=4 n[1]=4 r[0]=97 r[1]=98 r[2]=49 r[3]=50 r[4]=4 r[5]=1
/* A `putch` that itself formats with `sprintf` (text only: a number would make the formatting routines recursive, refused) must not redirect or recount the `printf` that is writing through it. */
#include <stdio.h>
volatile char r[8];
volatile int n[4];
static unsigned char pos;
static char out[8], scratch[8];
static unsigned char calls;
void putch(char c)
{
#ifndef __XC8                   /* XC8 has no recursion */
    sprintf(scratch, "<>");
#endif
    calls++;
    if (pos < 7)
        out[pos++] = c;
}

int main(void)
{
    unsigned char i;
    n[0] = printf("ab%d", 12);
    n[1] = sprintf(scratch, "%d", 1234);
    for (i = 0; i < 4; i++)
        r[i] = out[i];
    r[4] = calls;
    r[5] = scratch[0] == 0x31;
    return 0;
}
