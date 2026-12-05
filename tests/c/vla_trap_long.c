// results: res:2/2
// no-halt
// expect: res[0]=0
// no-oracle
// A size wider than 16 bits is compared whole: 65544 must not be cut to 8 and succeed. A negative size traps the same way.
volatile int res[1];

int main(void)
{
    volatile long n = 65544L;
    char a[n];
    a[0] = 1;
    res[0] = 1;
    return 0;
}
