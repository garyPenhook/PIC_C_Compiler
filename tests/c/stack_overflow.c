// results: r_ovf:1 done:1
// no-halt
// expect: r_ovf=1 done=1
// no-oracle
// A recursion deeper than the software stack does not run over other data: the routine's entry check sets the
// stack-overflow flag (PCON0 bit 7, STKOVF) and executes RESET, as a hardware-stack overflow does with STVREN set.
// After the restart the flag is still set (RESET leaves it as it was, DS40002043F p.93) and the program reports it.
#include <cpic.h>
#include "parts.h"
volatile unsigned char r_ovf, done;
#if defined(PART_K22)
__persistent volatile unsigned char restarted;
#endif

unsigned int down(unsigned int n) { return n == 0 ? 0 : down(n + 1) + 1; }

int main(void)
{
#if defined(PART_K22)
    /* The K22 has no flag software can set, and the simulator does not clear RCON.RI on a RESET: a `__persistent` object
       tells the restart. */
    if (restarted == 0x5A) {
#else
    if (PCON0 & 0x80) {
#endif
        r_ovf = 1;
        done = 1;
        for (;;) {
        }
    }
#if defined(PART_K22)
    restarted = 0x5A;
#endif
    down(1);
    done = 2;
    return 0;
}
