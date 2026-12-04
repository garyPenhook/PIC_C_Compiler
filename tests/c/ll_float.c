// results: ok:40/2
// no-oracle
// expect: ok[0]=1 ok[1]=1 ok[2]=1 ok[3]=1 ok[4]=1 ok[5]=1 ok[6]=1 ok[7]=1 ok[8]=1 ok[9]=1 ok[10]=1 ok[11]=1 ok[12]=1 ok[13]=1 ok[14]=1 ok[15]=1
// Conversions between 64-bit integers and float: rounding, saturation, signs, constants and run-time values.
volatile int ok[20];
volatile long long big = 5000000000LL, m3 = -3, p62 = 1LL << 62, odd1 = 16777217LL, odd2 = 16777219LL;
volatile unsigned long long umax = 18446744073709551615ULL;
volatile float f5e9 = 5.0e9f, fneg = -2.5e9f, f1e30 = 1.0e30f, fn1e30 = -1.0e30f, nan;
volatile float zero = 0.0f;

int main(void)
{
    float x;
    nan = zero / zero;
    ok[0] = (float)big == 5.0e9f;                          /* exact */
    ok[1] = (long long)f5e9 == 5000000000LL;
    ok[2] = (long long)fneg == -2500000000LL;
    ok[3] = (float)m3 == -3.0f;
    ok[4] = (float)p62 == 4611686018427387904.0f;
    ok[5] = (float)odd1 == 16777216.0f;                    /* a tie goes to even */
    ok[6] = (float)odd2 == 16777220.0f;
    ok[7] = (float)umax == 18446744073709551616.0f;
    ok[8] = (long long)f1e30 == 9223372036854775807LL;      /* saturates */
    ok[9] = (long long)fn1e30 == (-9223372036854775807LL - 1);
    ok[10] = (unsigned long long)f1e30 == 18446744073709551615ULL;
    ok[11] = (unsigned long long)fn1e30 == 0;
    ok[12] = (long long)nan == 0;
    ok[13] = (long long)2.9f == 2 && (long long)-2.9f == -2; /* constants cut towards zero */
    x = 1.0f;
    x = x + big;                                           /* the integer becomes a float */
    ok[14] = x == 5.0e9f + 1.0f;
    ok[15] = (big * 2.0f) == 1.0e10f && (big > 4.9e9f) && (m3 < 0.0f);
    return 0;
}
