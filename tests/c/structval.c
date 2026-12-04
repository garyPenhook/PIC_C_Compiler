// results: res:48/2
// expect: res[0]=7 res[1]=14 res[2]=5 res[3]=9 res[6]=605 res[7]=10 res[8]=10
struct P { int x; int y; };
struct B { struct P a, b; unsigned char k; char tag[3]; };

static int sum(struct P p) { return p.x + p.y; }
static struct P make(int x, int y) { struct P r; r.x = x; r.y = y; return r; }
static struct P twice(struct P p) { p.x *= 2; p.y *= 2; return p; }
static struct B build(struct P a, struct P b) { struct B r = { a, b, 3 }; r.tag[0] = 'o'; r.tag[1] = 'k'; r.tag[2] = 0; return r; }
static void bump(struct P p, int *out) { p.x++; *out = p.x; }

volatile int res[24];
struct P g = { 3, 4 };

int main(void)
{
    volatile int in = 5;
    struct P a = make(in, 2);
    struct P b = twice(a);
    struct P c;
    struct B big;
    int seen = 0;
    c = make(1, 1);
    res[0] = sum(a);
    res[1] = sum(b);
    res[2] = a.x;
    res[3] = twice(g).y + g.y - 3;
    big = build(a, b);
    res[4] = big.b.x * 10 + big.k * 3 - 10 + big.tag[0] - 'o' ;
    bump(a, &seen);
    res[6] = seen * 100 + a.x;
    res[7] = make(8, 9).y + c.x;
    res[8] = sum(make(1, 2)) + sum(g);
    return 0;
}
