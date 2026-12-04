// results: res:64/4
// no-oracle
// expect: res[0]=7 res[1]=3 res[2]=-2 res[3]=1 res[4]=1 res[5]=0 res[6]=10 res[7]=2 res[8]=1 res[9]=1 res[10]=1073741824 res[11]=3 res[12]=-3 res[13]=1 res[14]=0 res[15]=4
// Floating point: constants, arithmetic, comparisons, conversions, and the library behind them (C99 6.3.1.4, 6.5, F.3).
volatile long res[16];
volatile float fa = 2.5f, fb = 4.0f;
volatile int ia = 3;
float gf = 1.5;
volatile unsigned char flag;

int main(void)
{
    float x = fa + fb;                /* 6.5 */
    float y = x * 2.0f - 6.0f;        /* 7.0 */
    res[0] = (long)y;                 /* 7 */
    res[1] = (long)(fb - 1.0f / 1.0f);/* 3 */
    res[2] = (long)(-2.9f);           /* -2: cut towards zero */
    res[3] = fa < fb;                 /* 1 */
    res[4] = fa <= 2.5f;              /* 1 */
    res[5] = fa > fb;                 /* 0 */
    res[6] = (long)(fb * fa);         /* 10 */
    res[7] = (long)(fb / 2);          /* 2: the int converts to float */
    res[8] = ia == 3.0;               /* 1 */
    res[9] = fa != 0;                 /* 1 */
    {
        float two = 2.0f;
        unsigned long bits = *(volatile unsigned long *)&two;
        res[10] = (long)bits;         /* 0x40000000 */
    }
    res[11] = (long)(gf * 2.0f);      /* 3 */
    {
        float n = -fa;
        res[12] = (long)(n + -0.5f);  /* -3 */
    }
    flag = 0;
    if (fa) flag = 1;
    res[13] = flag;
    fa = 0.0f;
    res[14] = fa ? 1 : 0;             /* 0 */
    {
        float c = 0.0f;
        int i;
        for (i = 0; i < 4; i++) c += 1.0f;
        res[15] = (long)c;            /* 4 */
    }
    return 0;
}
