// results: fail:2 count:2 done:2
// expect: fail=0 count=8 done=1
// div and ldiv (C99 7.20.6.2): the quotient rounded towards zero and the remainder with the sign of the dividend.
#include <stdlib.h>
#include "conf.h"

volatile int n = -7, d = 2;
volatile long ln = 100000L, ld = -7L;

int main(void)
{
    div_t q = div(n, d);
    ldiv_t lq = ldiv(ln, ld);
    CHECK(q.quot == -3 && q.rem == -1);
    CHECK(q.quot * d + q.rem == n);
    q = div(7, -2);
    CHECK(q.quot == -3 && q.rem == 1);
    CHECK(div(32767, 1).quot == 32767 && div(6, 3).rem == 0);
    CHECK(lq.quot == -14285L && lq.rem == 5L);
    CHECK(lq.quot * ld + lq.rem == ln);
    lq = ldiv(-2147483647L, 65536L);
    CHECK(lq.quot == -32767L && lq.rem == -65535L);
    CHECK(sizeof(div_t) == 4 && sizeof(ldiv_t) == 8);
    done = 1;
    return 0;
}
