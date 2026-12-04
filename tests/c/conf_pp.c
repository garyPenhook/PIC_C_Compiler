// results: fail:2 count:2 done:2
// expect: fail=0 done=1
#include "conf.h"
#define CAT(a, b) a##b
#define XCAT(a, b) CAT(a, b)
#define STR(x) #x
#define XSTR(x) STR(x)
#define NUM 42
#define F(x) ((x) + 1)
#define VA(fmt, ...) (sizeof #__VA_ARGS__)
#define SEL(_1, _2, N, ...) N
#define COUNT(...) SEL(__VA_ARGS__, 2, 1, 0)
int self = 3;
#define self (self + 1)
#define H "conf.h"
#include H
#if defined(NUM) && NUM * 2 == 84 && !defined(NOPE)
#define OK1 1
#else
#define OK1 0
#endif
#ifndef NUM
#error no
#elif 0
#error no
#endif
int xy = 7, v42 = 8;
int main(void)
{
    CHECK(self == 4);
#undef self
    CHECK(CAT(x, y) == 7 && XCAT(v, NUM) == 8);
    CHECK(sizeof STR(NUM) == 4 && sizeof XSTR(NUM) == 3);
    CHECK(F(F(F(0))) == 3);
    CHECK(VA("", a, b) == 5);
    CHECK(COUNT(a) == 1 && COUNT(a, b) == 2);
    CHECK(OK1 && self == 3);
    CHECK(__STDC__ == 1 && __STDC_HOSTED__ == 0);
#line 500
    CHECK(__LINE__ == 500);
    CHECK(sizeof __FILE__ > 1);
    _Pragma("anything") ;
    {
        /* the moment of translation (6.10.8): "Mmm dd yyyy" and "hh:mm:ss" */
        static const char d[] = __DATE__, t[] = __TIME__;
        CHECK(sizeof d == 12 && sizeof t == 9 && d[3] == ' ' && d[6] == ' ' && t[2] == ':' && t[5] == ':');
        CHECK(d[7] >= '1' && d[7] <= '9' && t[0] >= '0' && t[0] <= '2');
    }
    done = 1;
    return 0;
}
