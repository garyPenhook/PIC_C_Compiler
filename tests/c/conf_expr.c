// results: fail:2 count:2 done:2
// expect: fail=0 done=1
#include <stddef.h>
#include "conf.h"
volatile int a = 17, b = -5; volatile long la = 100000L; int arr[5] = {1, 2, 3, 4, 5};
struct pt { int x, y; } pts[2] = {{1, 2}, {3, 4}}, *pp = pts;
int add(int x, int y) { return x + y; }
int sub(int x, int y) { return x - y; }
int (*ops[2])(int, int) = {add, sub};
struct pt mk(int x) { struct pt r = {x, x + 1}; return r; }
int main(void)
{
    int i, *p = arr, *q = &arr[4];
    CHECK(a / b == -3 && a % b == 2 && -a / 5 == -3 && -a % 5 == -2);
    CHECK((a & b) == 17 && (a | 64) == 81 && (a ^ 1) == 16 && ~a == -18);
    CHECK(a << 3 == 136 && b >> 1 == -3 && la * 3 == 300000L);
    CHECK(a > b && b < 0 && a >= 17 && b <= -5 && a != b && !(a == b));
    i = 0; CHECK((a || ++i) && !(0 && ++i) && !a == 0 && i == 0);
    CHECK((a > 0 ? 10 : 20) == 10 && (i = 1, i + 1) == 2);
    i = 10; i += 5; i -= 3; i *= 4; i /= 5; i %= 5; i <<= 4; i >>= 1; i &= 30; i |= 1; i ^= 2; CHECK(i == 3);
    i = 5; CHECK(i++ == 5 && ++i == 7 && i-- == 7 && --i == 5);
    CHECK(q - p == 4 && *(p + 2) == 3 && 2[arr] == 3 && p < q && q[-1] == 4);
    CHECK(pp->y == 2 && (pp + 1)->x == 3 && (*pp).x == 1 && &pts[1] - pp == 1);
    CHECK((long)a * 4000 == 68000L && sizeof(a + la) == 4 && sizeof a++ == 2 && a == 17);
    CHECK(ops[0](3, 4) == 7 && (*ops[1])(3, 4) == -1 && (&add)(1, 1) == 2 && (**add)(2, 2) == 4);
    CHECK(mk(8).y == 9);
    CHECK(((int[]){7, 8, 9})[2] == 9);
    CHECK((char *)&pts[1] - (char *)&pts[0] == sizeof(struct pt));
    CHECK(offsetof(struct pt, y) == 2);
    { struct pt t; t = pts[1]; CHECK(t.x == 3 && t.y == 4); }
    { volatile int *vp = &a; *vp = 3; CHECK(a == 3); }
    done = 1;
    return 0;
}
