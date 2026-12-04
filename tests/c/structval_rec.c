// results: res:8/2
// expect: res[0]=24 res[1]=7 res[2]=5 res[3]=33
// no-oracle
// Structures by value in a recursive function: each level has its own copy.
struct P { int x; int y; };

static int fact(struct P p)
{
    struct P q;
    if (p.x <= 1)
        return 1;
    q.x = p.x - 1;
    q.y = p.y + 1;
    return p.x * fact(q);
}

static int walk(struct P p)
{
    if (p.x == 0)
        return p.y;
    p.x--;
    p.y += 2;
    return walk(p);
}

volatile int res[4];

int main(void)
{
    struct P a = { 4, 0 };
    res[0] = fact(a);
    res[1] = walk(a) - 1;
    res[2] = a.x + 1;
    res[3] = 33;
    return 0;
}
