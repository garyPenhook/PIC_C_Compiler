// results: fail:2 count:2 done:2
// expect: fail=0 done=1
#include "conf.h"
typedef unsigned char u8; typedef int arr3[3]; typedef int (*binop)(int, int);
static u8 zeroed[4]; static int zi; static float zf; static int *zp;
int tent[]; int later = 4; int tent[3];
extern int ext; int ext = 6;
struct bf { unsigned a : 3; unsigned b : 5; unsigned : 0; unsigned c : 1; } bits;
struct node { int v; struct node *next; } n2 = {2, 0}, n1 = {1, &n2};
union un { int i; char c[2]; } u1 = {0x0201}, u2 = {.c = {3, 4}};
int a[8] = {[5] = 1, [2] = 3, 4};
struct { int a[3]; struct { int x, y; } p; } d = {.p.y = 2, .a[1] = 5};
struct { int x, y; } v[3] = {[1].y = 2, 7};
struct { int a[2]; int b; } be[2] = {1, 2, 3, 4, 5, 6};
const struct { int k; char s[3]; } ct[] = {{1, "ab"}, {2, "c"}};
inline static int twice(int x) { return x * 2; }
const int rows[2][3] = {{1, 2, 3}, {4, 5, 6}};
int cells[2][3] = {{7, 8, 9}, {10, 11, 12}};
int cell(const int (*p)[3], int i, int j) { return p[i][j]; }
int counter(void) { static int n = 10; return ++n; }
int first(const int p[static 2], int q[const]) { return p[1] + q[0]; }
struct flex { char n; int d[]; };
static int fbuf[3];
int main(void)
{
    register int r = 3; auto int au = 4; int local = counter(); arr3 t = {1}; binop op = 0;
    CHECK(zeroed[3] == 0 && zi == 0 && zf == 0.0f && zp == 0);
    CHECK(tent[2] == 0 && sizeof tent == 6 && later == 4 && ext == 6);
    bits.a = 9; bits.b = 33; bits.c = 1;
    CHECK(bits.a == 1 && bits.b == 1 && bits.c == 1 && sizeof bits == 2);
    CHECK(n1.next->v == 2);
    CHECK(u1.c[0] == 1 && u1.c[1] == 2 && u2.c[1] == 4);
    CHECK(a[2] == 3 && a[3] == 4 && a[5] == 1 && a[0] == 0 && a[7] == 0);
    CHECK(d.p.y == 2 && d.a[1] == 5 && d.a[0] == 0 && d.p.x == 0);
    CHECK(v[1].y == 2 && v[2].x == 7 && v[0].y == 0);
    CHECK(be[0].b == 3 && be[1].a[0] == 4 && be[1].b == 6);
    CHECK(ct[1].k == 2 && ct[0].s[1] == 'b' && ct[1].s[1] == 0);
    CHECK(twice(r) + au == 10);
    CHECK(local == 11 && counter() == 12);
    CHECK(t[0] == 1 && t[2] == 0 && op == 0);
    { int x = r + 1, y = x * 2; int z[2] = {x, y}; CHECK(z[1] == 8); }
    { const int (*p)[3] = &rows[1]; volatile int one = 1; CHECK((*p)[one] == 5 && sizeof *p == 6); }
    CHECK(cell(rows, 1, 2) == 6 && cell((const int (*)[3])cells, 1, 0) == 10);
    CHECK(first(a + 1, a + 2) == 6);
    CHECK(sizeof(struct flex) == 2 && ((struct flex *)fbuf)->d == (int *)((char *)fbuf + 2));
    done = 1;
    return 0;
}
