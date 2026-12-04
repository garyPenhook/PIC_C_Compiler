// results: res:80/8
// expect: res[0]=5000000003 res[1]=15000000000 res[2]=1666666666 res[3]=2 res[4]=-1000000000 res[5]=-1 res[6]=15 res[7]=1 res[8]=80000000000 res[9]=625000000
// Basic 64-bit arithmetic.
volatile long long res[10];
volatile long long a = 5000000000LL, b = 3;
volatile unsigned long long u = 18446744073709551615ULL;

int main(void)
{
    res[0] = a + b;
    res[1] = a * b;
    res[2] = a / b;
    res[3] = a % b;
    res[4] = a - 6000000000LL;
    res[5] = u;
    res[6] = u >> 60;
    res[7] = (long long)-1 < 0;
    res[8] = a << 4;
    res[9] = (long)(a >> 3);
    return 0;
}
