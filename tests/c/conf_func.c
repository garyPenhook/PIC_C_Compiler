// results: fail:2 count:2 done:2
// expect: fail=0 done=1
// no-oracle (XC8 refuses recursion on this part)
#include <stdarg.h>
#include "conf.h"
struct s { int a; char b[3]; };
struct s bump(struct s v) { v.a++; v.b[2]++; return v; }
int sum(const int a[], int n) { int t = 0; while (n--) t += a[n]; return t; }
int apply(int g(int), int x) { return g(x); }
static int neg(int x) { return -x; }
int fact(int n) { return n < 2 ? 1 : n * fact(n - 1); }
int odd(unsigned n); int even(unsigned n) { return n ? odd(n - 1) : 1; } int odd(unsigned n) { return n ? even(n - 1) : 0; }
int (*chooser(void))(int) { return neg; }
long long wide(long long a, float f, char c) { return a + (int)f + c; }
int later();
int use(void) { return 1; }
int later(int x) { return x + 1; }
void nothing(void) { return; }
long vsum(int n, ...) { va_list ap; long t = 0; va_start(ap, n); while (n--) t += va_arg(ap, long); va_end(ap); return t; }
#ifdef __XC8
int vm(int n, int a[]) { return a[n - 1]; }
#else
int vm(int n, int a[n]) { return a[n - 1]; }
#endif
int main(void)
{
    struct s v = {1, {0, 0, 5}}, w = bump(v); int a[3] = {1, 2, 3};
    CHECK(v.a == 1 && w.a == 2 && w.b[2] == 6);
    CHECK(sum(a, 3) == 6 && vm(3, a) == 3);
    CHECK(apply(neg, 4) == -4 && chooser()(2) == -2);
    CHECK(fact(5) == 120);
    CHECK(even(6) && !odd(6));
    CHECK(wide(1LL << 33, 2.7f, 'a') == (1LL << 33) + 99);
    CHECK(later(use()) == 2);
    nothing();
    CHECK(vsum(3, 1L, 2L, 100000L) == 100003L && vsum(0) == 0);
    done = 1;
    return 0;
}
