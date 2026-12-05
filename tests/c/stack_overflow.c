// results: r_ovf:1 done:1
// no-halt
// expect: r_ovf=1 done=1
// no-oracle
// A recursion deeper than the software stack does not run over other data: the routine's entry check sets the
// stack-overflow flag (PCON0 bit 7, STKOVF) and executes RESET, as a hardware-stack overflow does with STVREN set.
// After the restart the flag is still set (RESET leaves it as it was, DS40002043F p.93) and the program reports it.
volatile unsigned char r_ovf, done;

unsigned int down(unsigned int n) { return n == 0 ? 0 : down(n + 1) + 1; }

int main(void)
{
    if (PCON0 & 0x80) {
        r_ovf = 1;
        done = 1;
        for (;;) {
        }
    }
    down(1);
    done = 2;
    return 0;
}
