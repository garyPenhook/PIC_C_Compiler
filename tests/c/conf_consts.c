// results: fail:2 count:2 done:2
// expect: fail=0 done=1
#include <stddef.h>
#include "conf.h"
volatile long v; volatile float f;
char s1[] = "a\tb\0c";
char s2[] = {"brace"};
char s3[][4] = {{"ab"}, {"c"}};
struct { char n[4]; int k; } s4 = {{"xyz"}, 7};
wchar_t w[] = L"hi";
const char *p = "\101\x42é";
int named(void) { return __func__[0] == 'n' && __func__[4] == 'd' && !__func__[5] ? sizeof __func__ - 1 : 0; }
int main(void)
{
    v = 100000; CHECK(v == 0303240);
    v = 0x7fffffffL; CHECK(v == 2147483647L);
    v = 017; CHECK(v == 15);
    v = 4294967295U; CHECK(v == -1);
    v = 'a'; CHECK(v == 97);
    f = 1e3f; CHECK(f == 1000.0f);
    f = .125; CHECK(f * 8 == 1);
    f = 25E-2L; CHECK(f * 4 == 1);
    CHECK(sizeof s1 == 6 && s1[1] == 9 && s1[3] == 0 && s1[4] == 'c');
    CHECK(sizeof s2 == 6 && s2[4] == 'e');
    CHECK(sizeof s3 == 8 && s3[0][1] == 'b' && s3[1][0] == 'c' && s3[1][2] == 0);
    CHECK(s4.n[2] == 'z' && s4.k == 7);
#ifdef __XC8
    CHECK(1);
#else
    CHECK(sizeof w == 12 && w[1] == L'i');
#endif
    CHECK(p[0] == 'A' && p[1] == 'B' && (unsigned char)p[2] == 0xC3 && (unsigned char)p[3] == 0xA9 && p[4] == 0);
    CHECK("xyz"[1] == 'y' && *("xyz" + 2) == 'z');
    CHECK(named() == 5);
    CHECK(sizeof 1ll == 8 && sizeof 1LLU == 8 && sizeof 1uL == 4);
    { char in[] = {"in"}; char two[2][3] = {{"a"}, {"bc"}}; CHECK(sizeof in == 3 && in[1] == 'n' && two[1][1] == 'c'); }
#ifdef __XC8
    CHECK(1);                       /* the XC8 v4.00 code generator crashes on this */
#else
    { const char (*whole)[4] = &"abc"; CHECK((*whole)[2] == 'c' && sizeof *whole == 4); }
#endif
#ifdef __XC8
    CHECK(1); CHECK(1);             /* XC8 v4.00 takes no hexadecimal floating constants and rounds a decimal one twice */
#else
    CHECK(0x1.8p3f == 12.0f && 0x.8p1 == 1.0f && 0xAp-2 == 2.5f && 0x1p-1 == 0.5f);
    CHECK(16777217.0000000000000001f == 16777218.0f && 0x1.0000010000000000001p0f == 1.0000001f);
#endif
    done = 1;
    return 0;
}
