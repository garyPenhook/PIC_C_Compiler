// results: res:2/2
// no-halt
// expect: res[0]=0
// no-oracle
// An array larger than the pool resets the part, as a recursion deeper than the software stack does (ADR 0008). The program
// starts again, with the statics cleared; res[0] is written only after the declaration, so it stays 0.
volatile int res[1];

int main(void)
{
    volatile int n = 257;
    char a[n];
    a[0] = 1;
    res[0] = 1;
    return 0;
}
