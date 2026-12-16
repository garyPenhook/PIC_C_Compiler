// results: fail:2 count:2 done:2
// expect: fail=0 count=6 done=1
// Values taken straight from where they are: 16- and 32-bit reads through a pointer into a variable and into the only
// argument of a call, and ordered compares of a variable with a computed value, signed and unsigned.
#include "conf.h"

struct node { unsigned int n; long wide; struct node *next; };

static struct node c = { 3, -70000L, 0 };
static struct node b = { 2, 100000L, &c };
static struct node a = { 1, -1L, &b };

volatile long vl = -100000L;
volatile unsigned long vu = 0x12345678ul;
volatile int vi = -300;

static unsigned int seen;

static void take(unsigned int v)
{
    seen += v;
}

static unsigned int walk(const struct node *p)
{
    unsigned int s = 0;
    while (p) {
        unsigned int n = p->n;
        take(p->n);
        s += n;
        p = p->next;
    }
    return s;
}

int main(void)
{
    struct node *p = &a;
    long x, y = vl;
    unsigned long u = vu, w = 0x12340000ul;
    int i = vi, j = 250;
    take(0);
    CHECK(walk(&a) == 6 && seen == 6);
    x = p->wide;
    CHECK(x == -1L && x > y && y < x - 1 && !(x < y + 1) && x >= y * 2 + 100000L);
    p = p->next;
    x = p->wide;
    CHECK(x == 100000L && x > y + 1 && y <= -x && !(y > -x) && y + x >= 0);
    p = p->next;
    x = p->wide;
    CHECK(x == -70000L && x > y && x < y + 30001L && !(x >= y + 30001L));
    CHECK(u >= w + 0x5678ul && u > w + 1 && !(u < w + 0x5678ul) && w <= u - 1 && u <= w + 0x5678ul);
    CHECK(i < j - 1 && j > i + 1 && i >= j - 550 && !(i > j - 550) && i <= -j - 50);
    done = 1;
    return 0;
}
