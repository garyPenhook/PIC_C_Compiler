// results: fail:2 count:2 done:2
// no-oracle
// expect: fail=0 count=24 done=1
// printf and sprintf with %e, %g, %p and a width or precision from an argument (`*`). Values are rounded to nearest with ties
// to even, from the exact binary value.
#include <stdio.h>
#include <string.h>
#include "conf.h"

volatile float one = 1.0f, zero = 0.0f;
volatile int w = 8, p = 2, neg = -7, none = -1, wide = 3;
unsigned char obj[4] __at(0x4A0);
const unsigned char table[2] = {1, 2};
static char buf[64];
void putch(char c) { (void)c; }
#define IS(want) CHECK(strcmp(buf, want) == 0)

static unsigned char calls;
static int next(void) { return ++calls + 3; }

int main(void)
{
    float inf = one / zero, big = 3.402823466e38f, tiny = 1.175494351e-38f;
    const unsigned char *cp = obj;
    sprintf(buf, "%e", one);                        IS("1.000000e+00");
    sprintf(buf, "%.2e|%.0e|%#.0e", 1234.5f, 2.5f, 3.0f);   IS("1.23e+03|2e+00|3.e+00");
    sprintf(buf, "%E", -0.000123f);                 IS("-1.230000E-04");
    sprintf(buf, "%.9e", big);                      IS("3.402823466e+38");
    sprintf(buf, "%.9e", tiny);                     IS("1.175494351e-38");
    sprintf(buf, "%.1e", 9.96f);                    IS("1.0e+01");
    sprintf(buf, "%e|%G", zero, -inf);              IS("0.000000e+00|-INF");
    sprintf(buf, "%012.3e|", -one);                 IS("-001.000e+00|");
    sprintf(buf, "%g|%g|%g", one, 0.0001f, 0.00001f);       IS("1|0.0001|1e-05");
    sprintf(buf, "%g|%g", 100000.0f, 1000000.0f);   IS("100000|1e+06");
    sprintf(buf, "%.3g|%.3g", 3.14159f, 1234.0f);   IS("3.14|1.23e+03");
    sprintf(buf, "%#g|%.0g", 1.5f, 25.0f);          IS("1.50000|2e+01");
    sprintf(buf, "%+8.4g|%-6g|", 2.5f, zero);       IS("    +2.5|0     |");
    sprintf(buf, "%*d|", w, 42);                    IS("      42|");
    sprintf(buf, "%*d|", neg, 42);                  IS("42     |");
    sprintf(buf, "%0*u|%*c|", wide, 5u, wide, 'x'); IS("005|  x|");
    sprintf(buf, "%*.*f|", w, p, 3.14159f);         IS("    3.14|");
    sprintf(buf, "%.*f|%.*g", none, one, p, 3.14159f);      IS("1.000000|3.1");
    sprintf(buf, "%-*.*e|", 10, 1, 25.0f);          IS("2.5e+01   |");
    sprintf(buf, "%*s|%*ld", 4, "ab", w, 100000L);  IS("  ab|  100000");
    sprintf(buf, "%*d %*d", next(), 1, next(), 2);  IS("   1     2");
    sprintf(buf, "%p %p", obj, cp);                 IS("0x4a0 0x4a0");
    sprintf(buf, "%7p|%p", obj + 1, (void *)0);     IS("  0x4a1|0x0");
    sprintf(buf, "%p", table);
    CHECK(buf[0] == '0' && buf[1] == 'x' && buf[2] != '0');
    done = 1;
    return 0;
}
