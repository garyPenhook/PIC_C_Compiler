// results: traps:2 sum:2 done:2
// expect: traps=1 sum=7 done=1
// A trap of the dsPIC33 is a handler named after it (`AddressError` here): a word read at an odd address takes it. The
// handler clears the flag and the program goes on past the instruction that faulted.
#include <xc.h>

volatile unsigned int traps, sum, done;
volatile unsigned char buf[4] = { 1, 2, 3, 4 };

void __interrupt() AddressError(void)
{
    INTCON1bits.ADDRERR = 0;
    traps++;
}

int main(void)
{
    volatile unsigned int *p = (volatile unsigned int *)&buf[1];
    unsigned int v = *p;                /* odd address: the trap */
    sum = v - v + 7;
    done = 1;
    return 0;
}
