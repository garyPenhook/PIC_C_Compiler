// results: res:128/8
// expect: res[0]=10000000001 res[1]=-6 res[2]=36 res[3]=1 res[4]=123456789012 res[5]=2 res[6]=100 res[7]=7 res[8]=5000000000 res[9]=-5000000000 res[10]=8 res[11]=3 res[12]=1 res[13]=4294967296 res[14]=-1 res[15]=250
// 64-bit values through functions, arrays, structures, pointers, ?:, conditions, ++, compound assignment and conversions.
struct S { int tag; long long v; unsigned char c; };
volatile long long res[16];
volatile long long g = 10000000000LL;
long long tab[4] = { 1, -2, 3000000000LL, 4 };
struct S st = { 7, 123456789012LL, 9 };

static long long add1(long long x) { return x + 1; }
static long long mix(int a, long long b, unsigned char c, long long d) { return a + b * c - d; }
static long long fact(long long n) { return n * 2; }
static int is_big(long long v) { return v > 4000000000LL; }

int main(void)
{
    long long x = 5, y;
    long long *p = &tab[2];
    struct S loc = st;
    int i;
    float f = 1.0e10f;
    res[0] = add1(g);
    res[1] = mix(1, -2, 3, 1);                   /* 1 + (-2*3) - 1 = -6 */
    res[2] = fact(3) * fact(3) - 0;              /* 36 */
    res[3] = is_big(p[0] + 2000000000LL);        /* 5000000000 > 4000000000 */
    res[4] = loc.v;
    y = x;
    y++;
    ++y;
    y += 2;
    y <<= 1;                                     /* ((5+1+1)+2)*2 = 18 */
    res[5] = y == 18 ? 2 : 3;
    res[6] = y > 10 ? 100 : 200;
    for (i = 0; i < 3; i++) tab[0] += tab[i] ;   /* tab[0]: 2, then 0, then 3000000000 */
    res[7] = tab[0] + 0 > 0 ? 7 : 8;
    res[8] = 5000000000LL;
    res[9] = -res[8];
    y = 0;
    res[10] = y ? 1 : 8;
    while (y < 3) y++;
    res[11] = y;
    res[12] = !(y - 3);
    res[13] = (long long)f > 0 ? 4294967296LL : 0;
    res[14] = (long long)-1.5f;
    res[15] = (unsigned char)(long long)250;
    return 0;
}
