// results: r:48/8 s:48/8
// expect: r[0]=5000000000 r[1]=-1234567890123 r[2]=9223372036854775807 r[3]=-9223372036854775808 r[4]=-1 r[5]=255 s[0]=42 s[1]=-14285714285 s[2]=-5 s[3]=4 s[4]=-99 s[5]=1
// The `long long` functions of <stdlib.h>.
#include <stdlib.h>

volatile long long r[6];
volatile long long s[6];
volatile long long big = -100000000000LL;

int main(void)
{
    const char *rest;
    lldiv_t q;
    r[0] = llabs(-5000000000LL);
    r[1] = strtoll("  -1234567890123xyz", 0, 10);
    r[2] = strtoll("99999999999999999999", 0, 10);
    r[3] = strtoll("-99999999999999999999", 0, 10);
    r[4] = (long long)strtoull("18446744073709551615", 0, 10);
    r[5] = strtoll("0xFF", 0, 0);
    s[0] = atoll("42");
    q = lldiv(big, 7);
    s[1] = q.quot;
    s[2] = q.rem;
    s[3] = strtoll("100", &rest, 2);
    s[4] = strtoll("-99 left", &rest, 10);
    s[5] = *rest == ' ';
    return 0;
}
