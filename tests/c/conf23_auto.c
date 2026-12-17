// results: fail:2 count:2 done:2
// expect: fail=0 done=1
// std: c23
// no-oracle
// `auto` takes the type of its initialiser (C23 6.7.10, Modern C 18.3.1): after lvalue conversion, so an array becomes a
// pointer and the qualifiers of the top level go; it comes with `static` and `const` and in a `for`.
#include "conf.h"

static auto top = 5L;
static const auto ctop = 6U;

static int calls;
static long counted(void) { return ++calls; }

#define SWAP(X, Y) do { auto const p1 = &(X); auto const p2 = &(Y); auto tmp = *p1; *p1 = *p2; *p2 = tmp; } while (0)

int main(void)
{
    auto i = 3;
    auto l = 70000L + i;
    auto f = 1.5f;
    auto c = 'a';
    auto s = "abc";
    const int k = 4;
    auto kk = k;
    int arr[3] = {1, 2, 3};
    auto ap = arr;
    auto z = (unsigned char)200;
    auto const cc = 7;
    static auto st = 9;
    auto n = counted();
    long sum = 0;
    for (auto j = 0; j < 4; j++)
        sum += j;
    int x = 1, y = 2;
    SWAP(x, y);
    kk++;
    st++;
    CHECK(sizeof(i) == 2 && sizeof(l) == 4 && l == 70003L && sizeof(f) == 4 && f == 1.5f);
    CHECK(sizeof(c) == sizeof(int) && s[1] == 'b' && sizeof(s) == sizeof(char *));
    CHECK(kk == 5 && k == 4 && ap[2] == 3 && sizeof(ap) == sizeof(int *) && sizeof(arr) == 6);
    CHECK(sizeof(z) == 1 && z == 200 && cc == 7 && st == 10 && n == 1 && calls == 1);
    CHECK(sum == 6 && x == 2 && y == 1 && top == 5 && ctop == 6 && sizeof(top) == 4 && sizeof(ctop) == 2);
    CHECK((_Generic(kk, int: 1, default: 0)) == 1 && (_Generic(&cc, const int *: 1, default: 0)) == 1);
    done = 1;
    return 0;
}
