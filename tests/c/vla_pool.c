// results: res:8/2
// expect: res[0]=1 res[1]=2 res[2]=3 res[3]=4
// no-oracle
// The pool holds 256 bytes by default: an array of exactly that size fits, and is given back at the end of its block.
volatile int res[4];

int main(void)
{
    volatile int n = 256;
    {
        char a[n];
        a[0] = 1;
        a[255] = 2;
        res[0] = a[0];
        res[1] = a[255];
    }
    {
        int m = n / 2;
        int b[m];                       // 128 ints: the whole pool again
        b[127] = 3;
        res[2] = b[127];
    }
    {
        int k = n;
        char c[k];                      // and once more, after a loop that took it each time
        c[k - 1] = 4;
        res[3] = c[255];
    }
    return 0;
}
