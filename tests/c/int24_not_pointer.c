// results: res:12/2
// expect: res[0]=1 res[1]=0 res[2]=1 res[3]=300 res[4]=1 res[5]=21
// no-oracle
// A 24-bit integer is not a generic pointer: a comparison with 0x800000 is a real comparison, and a value that grows past
// it must take the branch even though every value assigned to it so far was below.
volatile int res[16];
volatile int n = 90;

static int crossed(__uint24 t)
{
    if (t >= (__uint24)0x800000)
        return 1;
    return 0;
}

int main(void)
{
    __uint24 t;
    int i, hits = 0;
    t = 1;
    for (i = 0; i < n; i++) {
        t += 100000;
        if (t >= (__uint24)0x800000)
            hits++;
    }
    res[0] = hits > 0;                  /* 90 * 100000 = 9,000,000 > 8,388,608 */
    res[1] = crossed(5);
    res[2] = crossed(0x900000);
    res[3] = crossed(0x800000) * 300;
    res[4] = t >= (__uint24)0x800000;
    res[5] = (int)(t - 8999980);        /* 9,000,001 - 8,999,980 */
    return 0;
}
