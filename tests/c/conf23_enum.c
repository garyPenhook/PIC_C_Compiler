// results: fail:2 count:2 done:2
// expect: fail=0 done=1
// std: c23
// no-oracle
// An enumeration with a type of its own, `enum e : type` (C23 6.7.3.3, Modern C 5.6.2): the size is that of the type,
// the constants have it too, and a value beyond 16 bits gives a plain enumeration a 32-bit type.
#include "conf.h"

enum small : unsigned char { S0, S1 = 200 };
enum wide : long { W0 = -70000, W1 = 70000 };
enum uns : unsigned { U0 = 40000 };
enum big { B0 = 1, B1 = 70000 };
enum nbig { N0 = -70000 };
enum later : short;
enum later : short { L0 = -3 };
enum : unsigned char { ANON = 255 };
enum plain { P0, P1 };
typedef enum small small_t;

int main(void)
{
    enum small s = S1;
    enum wide w = W0;
    enum later l = L0;
    CHECK(sizeof(enum small) == 1 && sizeof(small_t) == 1 && s == 200 && sizeof(S1) == 1);
    CHECK(sizeof(enum wide) == 4 && sizeof(W1) == 4 && w == -70000 && W1 - W0 == 140000L);
    CHECK(sizeof(enum uns) == 2 && sizeof(U0) == 2 && U0 > 32767);
    CHECK(sizeof(enum big) == 4 && sizeof(B1) == 4 && B1 + 1 == 70001L && sizeof(B0) == 4);
    CHECK(sizeof(enum nbig) == 4 && N0 < -65536L);
    CHECK(sizeof(enum later) == 2 && l == -3 && ANON == 255 && sizeof(ANON) == 1);
    CHECK(sizeof(enum plain) == 1 && sizeof(P1) == sizeof(int));
    CHECK((_Generic(U0, unsigned: 1, default: 0)) == 1);
    done = 1;
    return 0;
}
