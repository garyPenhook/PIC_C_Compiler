// results: fail:2 count:2 done:2
// expect: fail=0 done=1
// std: c23
// no-oracle
// `typeof` and `typeof_unqual` (C23 6.7.3.6, Modern C 18.3.2): the type of a type name or of an expression that is not
// evaluated; `typeof` keeps the qualifiers of an object, `typeof_unqual` drops them.
#include "conf.h"

int g = 5;
const int cg = 6;
typedef typeof(g) T;
static int calls;

static int sum(int a, int b) { return a + b; }
static int counted(void) { return ++calls; }

#define SWAP(a, b) do { typeof(a) t_ = (a); (a) = (b); (b) = t_; } while (0)

int main(void)
{
    long l = 70000;
    typeof(l) m = l + 1;
    typeof(int *) p = &g;
    typeof(g + 1L) w = 3;
    typeof_unqual(cg) u = 1;
    typeof(cg) c2 = 2;
    typeof(sum) *fp = sum;
    typeof(*p) arr[3] = {1, 2, 3};
    typeof(counted()) n = 7;
    int x = 1, y = 2;
    SWAP(x, y);
    u++;
    CHECK(sizeof(m) == 4 && m == 70001 && sizeof w == 4 && sizeof(T) == 2);
    CHECK(*p == 5 && fp(1, 2) == 3 && sizeof arr == 6 && n == 7);
    CHECK(x == 2 && y == 1 && u == 2 && c2 == 2);
    CHECK(calls == 0);
    CHECK(sizeof(typeof(l)) == 4 && (long)(typeof(l))3 == 3);
    CHECK((_Generic((typeof(g) *)0, int *: 1, default: 0)) == 1);
    CHECK((_Generic(&c2, const int *: 1, default: 0)) == 1);
    CHECK((_Generic(&u, int *: 1, default: 0)) == 1);
    done = 1;
    return 0;
}
