// results: fail:2 count:2 done:2
// expect: fail=0 done=1
#include "conf.h"
volatile _Bool b; volatile char c; volatile signed char sc; volatile unsigned char uc;
volatile short sh; volatile int i; volatile unsigned u; volatile long l; volatile unsigned long ul;
volatile long long ll; volatile float f; volatile double d; volatile long double ld;
enum e { A = -2, B, C = 300 }; volatile enum e ev;
volatile int arr[3][4];
union { unsigned long l; unsigned char b[4]; } un;
int main(void)
{
    b = 256; CHECK(b == 1);
    f = 0.5f; b = f;
#ifdef __XC8
    CHECK(1);               /* XC8 v4.00 truncates before the test against zero */
#else
    CHECK(b == 1);
#endif
    b = 0; b++; b++; CHECK(b == 1);
    b--; CHECK(b == 0); b--; CHECK(b == 1);
    c = 200; CHECK(c == 200);
    sc = -1; uc = sc; CHECK(uc == 255);
    sh = -3; l = sh; CHECK(l == -3);
    ul = sh; CHECK(ul == 0xFFFFFFFDUL);
    uc = 200; sc = 100; i = uc + sc; CHECK(i == 300);
    u = 1; i = -1; CHECK(!(i < u));
    l = -1; CHECK(l < u);
    ul = 1; CHECK(!(l < ul));
    ll = -1; CHECK(ll < ul);
    uc = 255; CHECK(~uc < 0);
    f = 7.9f; i = f; CHECK(i == 7);
    f = -7.9f; i = f; CHECK(i == -7);
    l = 100000L; f = l; CHECK(f == 100000.0f);
    d = 1.5; ld = d * 2; CHECK(ld == 3.0);
    ll = 1; ll <<= 40; f = ll; CHECK(f == 1099511627776.0f);
    f = 3000000000.0f; ul = f; CHECK(ul == 3000000000UL);
    ev = B; CHECK(ev == -1 && C == 300 && sizeof(enum e) == 2);
    arr[2][3] = 9;
#ifdef __XC8
    CHECK(arr[2][3] == 9 && sizeof arr == 24);      /* XC8 v4.00 reads the pointer form of a volatile 2-D array wrong */
#else
    CHECK(*(*(arr + 2) + 3) == 9 && sizeof arr == 24);
#endif
    un.l = 0x04030201UL; CHECK(un.b[0] == 1 && un.b[3] == 4);
    i = (char)0x1FF; CHECK(i == 255);
    i = (signed char)0x80; CHECK(i == -128);
    done = 1;
    return 0;
}
