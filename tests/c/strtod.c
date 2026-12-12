// results: r:44/4 n:6/2
// expect: r[0]=1069547520 r[1]=3282206720 r[2]=1266679808 r[3]=2139095039 r[4]=2139095040 r[5]=0 r[6]=4286578688 r[7]=1077936128 r[8]=1036831949 r[9]=1090519040 r[10]=0
// expect: n[0]=2 n[1]=2 n[2]=1
// no-oracle
// atof, strtof and strtod: the bits of the values, where the reading stops, and `errno`.
#include <stdlib.h>
#include <errno.h>

volatile unsigned long r[11];
volatile unsigned int n[3];

static unsigned long bits(float f)
{
    union { float f; unsigned long u; } b;
    b.f = f;
    return b.u;
}

int main(void)
{
    const char *end;
    static const char text[] = "0x1.8p1;";
    errno = 0;
    r[0] = bits(atof("1.5"));
    r[1] = bits(atof("  -3.25e2"));
    r[2] = bits(atof("16777217"));
    r[3] = bits(atof("3.4028235e38"));
    r[4] = bits(atof("1e39"));
    n[0] = errno;
    errno = 0;
    r[5] = bits(atof("1e-46"));
    n[1] = errno;
    r[6] = bits(atof("-inf"));
    r[7] = bits(strtod(text, &end));
    n[2] = *end == ';';
    r[8] = bits(strtof("0.1", 0));
    r[9] = bits(atof("0.000008e6"));
    r[10] = bits(atof("abc"));
    return 0;
}
