// results: fail:2 count:2 done:2
// expect: fail=0 done=1
// std: c23
// no-oracle
// `constexpr` objects (C23 6.7.2, Modern C 5.6.5): `const`, with a value that is a constant expression, so one can size
// an array, label a `case` or give an enumerator its value; the initialiser must fit exactly.
#include "conf.h"

constexpr int N = 4;
constexpr unsigned char MAX = 255;
constexpr long BIG = 70000L * 2;
constexpr float HALF = 0.5f;
constexpr bool YES = true;
constexpr int *NOTHING = nullptr;
constexpr auto SQ = N * N;
static constexpr int ST = 9;
enum { FROM_CONSTEXPR = N + 1 };

static int table[N];
static char bytes[MAX / 51];
static float f = HALF * 4;

static int pick(int v)
{
    switch (v) {
    case N: return 1;
    case ST: return 2;
    default: return 0;
    }
}

int main(void)
{
    constexpr int local = N * 2;
    int arr[local];
    const int *p = &N;
    CHECK(sizeof(table) == 8 && sizeof(bytes) == 5 && sizeof(arr) == 16 && local == 8);
    CHECK(MAX == 255 && BIG == 140000L && sizeof(BIG) == 4 && HALF == 0.5f && f == 2.0f && YES);
    CHECK(NOTHING == nullptr && SQ == 16 && sizeof(SQ) == 2 && FROM_CONSTEXPR == 5);
    CHECK(pick(4) == 1 && pick(9) == 2 && pick(5) == 0 && *p == 4);
    CHECK((_Generic(MAX, unsigned char: 1, default: 0)) == 1);
    static_assert(N == 4 && ST == 9);
    done = 1;
    return 0;
}
