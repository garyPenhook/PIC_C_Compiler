// results: fail:1 sum:2 done:1
// expect: fail=0 sum=1132 done=1
// The PIC18-Q41's data addresses are 14 bits (DS40002214G figure 9-3), so an object may be placed with `__at` above 0xFFF:
// here an array that crosses 0x1000 and a structure in bank 20. Both are RAM, read and written directly, by index and
// through a pointer. Built for the 18F16Q41 only (tests/exec.rs).
volatile unsigned char across[8] __at(0xFFC);
struct pt { int x, y; };
volatile struct pt high __at(0x1480);
unsigned char work[64];
volatile unsigned char fail, done;
volatile unsigned int sum;

static unsigned char get(volatile unsigned char *p, unsigned char i) { return p[i]; }

int main(void)
{
    unsigned char i;
    for (i = 0; i < 8; i++)
        across[i] = 10 * i + 1;         /* 1, 11, ..., 71 */
    for (i = 0; i < 64; i++)
        work[i] = 0xEE;
    high.x = 500;
    high.y = -12;
    fail = 0;
    for (i = 0; i < 8; i++)
        if (get(across, i) != 10 * i + 1)
            fail++;
    if (high.x != 500 || high.y != -12)
        fail++;
    sum = high.x + high.y + across[0] + across[7] + across[3] + across[4] + ((volatile struct pt *)&high)->x;
    done = 1;
    return 0;
}
