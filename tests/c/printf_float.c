// results: ok:44/2 cnt:2/2
// no-oracle
// expect: ok[0]=1 ok[1]=1 ok[2]=1 ok[3]=1 ok[4]=1 ok[5]=1 ok[6]=1 ok[7]=1 ok[8]=1 ok[9]=1 ok[10]=1 ok[11]=1 ok[12]=1 ok[13]=1 ok[14]=1 ok[15]=1 ok[16]=1 ok[17]=1 ok[18]=1 ok[19]=1 ok[20]=1 ok[21]=1 cnt=10
// printf and sprintf with %f: precision, width, flags, rounding to even, carries, large numbers, infinities and NaN.
#include <stdio.h>
#include <string.h>
volatile int ok[22];
volatile int cnt;
volatile float one = 1.0f, zero = 0.0f;
static char buf[64];
void putch(char c) { (void)c; }
static unsigned char k;
#define CHECK(want) (ok[k++] = strcmp(buf, want) == 0)

int main(void)
{
    float third = one / 3.0f, inf = one / zero, nan = zero / zero, nz = -zero;
    sprintf(buf, "%f", 1.5f);            CHECK("1.500000");
    sprintf(buf, "%f", 0.1f);            CHECK("0.100000");
    sprintf(buf, "%.1f", 2.25f);         CHECK("2.2");        /* a tie goes to even */
    sprintf(buf, "%.1f", 2.75f);         CHECK("2.8");
    sprintf(buf, "%.0f", 0.5f);          CHECK("0");
    sprintf(buf, "%.0f", 1.5f);          CHECK("2");
    sprintf(buf, "%.0f", 2.5f);          CHECK("2");
    sprintf(buf, "%.2f", 9.9999f);       CHECK("10.00");      /* the carry reaches the integer part */
    sprintf(buf, "%.2f", 0.999f);        CHECK("1.00");
    sprintf(buf, "%8.2f|", 3.14159f);    CHECK("    3.14|");
    sprintf(buf, "%08.2f", -3.14159f);   CHECK("-0003.14");
    sprintf(buf, "%-8.1f|", 2.0f);       CHECK("2.0     |");
    sprintf(buf, "%+.1f", 2.0f);         CHECK("+2.0");
    sprintf(buf, "%f", third);           CHECK("0.333333");
    sprintf(buf, "%f", 0.000123f);       CHECK("0.000123");
    sprintf(buf, "%f", 1e10f);           CHECK("10000000000.000000");
    sprintf(buf, "%.0f", 1e20f);         CHECK("100000002004087734272");
    sprintf(buf, "%f", 0.0f);            CHECK("0.000000");
    sprintf(buf, "%f", nz);              CHECK("-0.000000");
    sprintf(buf, "%f|%5f|%.3f", inf, -inf, nan); CHECK("inf| -inf|nan");
    sprintf(buf, "%#.0f", 3.0f);         CHECK("3.");
    sprintf(buf, "x=%.3f y=%d", -0.0625f, 7); CHECK("x=-0.062 y=7");
    cnt = sprintf(buf, "%.2f", 12.5f);   /* 5 characters */
    cnt += printf("%.1f", 1.0f) + 2;     /* 3 characters, so 5 + 3 + 2 */
    return 0;
}
