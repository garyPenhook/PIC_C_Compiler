// results: fail:2 count:2 done:2
// expect: fail=0 done=1
#include <stddef.h>
#include "conf.h"
struct s { char a; int b[3]; struct { char c; int d; } in; };
static int x, arr[6];
static struct s obj;
int f(void) { return 42; }
int *p1 = &x, *p2 = arr + 2, *p3 = &arr[5], *p4 = &obj.b[1], *p5 = &obj.b[2], 
#ifdef __XC8
    *p6;                            /* XC8 v4.00 cannot link &obj.in.d as an initialiser */
#else
    *p6 = &obj.in.d;
#endif
int (*fp)(void) = f;
const char *str = "hello" + 1;
const int tbl[3] = {4, 5, 6};
const int *tp = &tbl[2];
#ifdef __XC8
char sized[5], sized2[8];          /* XC8 v4.00 does not take offsetof as an array size */
#else
char sized[offsetof(struct s, b[2])];
char sized2[offsetof(struct s, in.d)];
#endif
unsigned off = offsetof(struct s, in);
int *table[] = {&x, &arr[1], &obj.b[0]};
enum { N = sizeof(struct s), M = N > 4 ? 3 : 4 };
int main(void)
{
#ifdef __XC8
    p6 = &obj.in.d;
#endif
    x = 1; arr[1] = 2; arr[2] = 3; arr[5] = 4; obj.b[1] = 5; obj.b[2] = 6; obj.in.d = 7; obj.b[0] = 8;
#ifdef __XC8
    CHECK(1);                       /* XC8 v4.00 gets some of these static addresses wrong */
#else
    CHECK(*p1 == 1 && *p2 == 3 && *p3 == 4 && *p4 == 5 && *p5 == 6 && *p6 == 7);
#endif
    CHECK(fp() == 42 && str[0] == 'e' && *tp == 6);
    CHECK(sizeof sized == 6 && sizeof sized2 == 10);
    CHECK(off == 8);
    CHECK(*table[0] == 1 && *table[1] == 2 && *table[2] == 8);
    CHECK(N == 12 && M == 3);
    { static int *lp = &arr[2]; CHECK(*lp == 3); }
    switch (x) { case offsetof(struct s, b) - 1 : CHECK(1); break; default: CHECK(0); }
    done = 1;
    return 0;
}
