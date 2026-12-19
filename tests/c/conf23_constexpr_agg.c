// results: fail:2 count:2 done:2
// expect: fail=0 done=1
// std: c23
// no-oracle
// `constexpr` arrays and structures (C23 6.7.2, 6.6, Modern C 5.6.5): every scalar in the initialiser is a constant that
// its type holds exactly; `s.m` of a constexpr structure is itself a constant, an element of an array is not.
#include "conf.h"

struct point { int x, y; };
struct box { struct point lo, hi; unsigned char tag; };

constexpr unsigned char sine[8] = {0, 49, 90, 117, 127, 117, 90, 49};
constexpr char names[2][4] = {"ab", "cde"};
constexpr struct point ORIGIN = {};
constexpr struct point P = {.y = 7, .x = 3};
constexpr struct box B = {{1, 2}, {5, 9}, 'q'};
constexpr struct box C = {1, 2, 5, 9, 'q'};
static constexpr int idx[] = {[2] = 4, 1};

static int area[P.x + B.hi.y];
enum { SIZE = B.hi.x - B.lo.x };

static int pick(int v)
{
    switch (v) {
    case P.x: return 1;
    case B.hi.y: return 2;
    default: return 0;
    }
}

int main(void)
{
    constexpr struct point local = {10, 20};
    unsigned char sum = 0;
    for (int i = 0; i < 8; i++)
        sum += sine[i];
    int tail[local.y - local.x];
    CHECK(sum == (unsigned char)(0 + 49 + 90 + 117 + 127 + 117 + 90 + 49));
    CHECK(sizeof(area) == (3 + 9) * sizeof(int) && SIZE == 4 && sizeof(tail) == 10 * sizeof(int));
    CHECK(ORIGIN.x == 0 && ORIGIN.y == 0 && P.x == 3 && P.y == 7);
    CHECK(B.tag == 'q' && C.hi.x == 5 && C.lo.y == 2 && C.tag == B.tag);
    CHECK(names[0][1] == 'b' && names[1][2] == 'e' && names[0][2] == 0);
    CHECK(pick(3) == 1 && pick(9) == 2 && pick(4) == 0);
    CHECK(sizeof(idx) == 4 * sizeof(int) && idx[2] == 4 && idx[3] == 1 && idx[0] == 0);
    static_assert(P.x == 3 && B.lo.x + B.hi.x == 6 && local.y == 20);
    done = 1;
    return 0;
}
