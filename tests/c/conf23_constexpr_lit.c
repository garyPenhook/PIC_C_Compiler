// results: fail:2 count:2 done:2
// expect: fail=0 done=1
// std: c23
// no-oracle
// `constexpr` compound literals (C23 6.5.3.6, Modern C 5.6.5): `const`, each scalar a constant that its type holds exactly,
// static storage at file scope or with `static`, and usable as an address constant.
#include "conf.h"

struct S { int a, b; };
enum { chough, raven, magpie };

#define NAMES (constexpr char[3][8]){ [chough] = "chough", [raven] = "raven", [magpie] = "magpie" }

static const struct S *const shared = &(constexpr struct S){ .b = 5, .a = 2 };
static const char (*const names)[8] = NAMES;
static const unsigned char *const ramp = (constexpr unsigned char[]){ 1, 2, 4, 8 };

static int visits(void)
{
    static const int *const p = &(static constexpr int){ 40 };
    return *p + 2;
}

int main(void)
{
    const int *seven = &(constexpr int){ 7 };
    const struct S *local = &(constexpr struct S){ 3, 4 };
    int sum = 0;
    for (int i = 0; i < 4; i++)
        sum += ramp[i];
    CHECK(shared->a == 2 && shared->b == 5);
    CHECK(names[raven][0] == 'r' && names[magpie][5] == 'e' && names[chough][6] == 0 && names[raven][5] == 0);
    CHECK(sum == 15 && sizeof((constexpr unsigned char[]){ 1, 2, 4, 8 }) == 4);
    CHECK(*seven == 7 && local->a + local->b == 7);
    CHECK(visits() == 42 && visits() == 42);
    done = 1;
    return 0;
}
