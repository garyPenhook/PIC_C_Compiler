// results: res:80/4
// expect: res[0]=4 res[1]=13 res[2]=9 res[3]=100 res[4]=5 res[5]=4 res[6]=14 res[7]=4 res[8]=4 res[9]=16 res[10]=2 res[11]=3 res[12]=6 res[13]=4 res[14]=99 res[15]=52 res[16]=7 res[17]=32
// Structures and unions: layout without padding (XC8), members, nesting, pointers to structures, arrays of structures,
// block assignment, anonymous unions, a union read as a different member, self-referential types.
struct point { int x; int y; };
struct node { unsigned char v; struct node *next; };
struct rec {
    char tag;
    struct point p;
    unsigned char arr[3];
    union { unsigned long w; unsigned char b[4]; } u;
};
struct anon {
    int k;
    union { unsigned char lo; unsigned int word; };
};
volatile long res[20];
struct rec g;
struct point pts[3];

static int walk(const struct node *n)
{
    int s = 0;
    while (n) {
        s += n->v;
        n = n->next;
    }
    return s;
}

static void setx(struct point *p, int v)
{
    p->x = v;
}

int main(void)
{
    struct point a, b;
    struct node n1, n2;
    struct rec *r = &g;
    struct anon an;
    const struct point *pc = &a;
    unsigned char i;
    int total = 0;

    a.x = 3;
    a.y = 4;
    b = a;
    pts[1] = b;
    pts[2].y = pts[1].x + 10;
    n1.v = 7;
    n2.v = 9;
    n1.next = &n2;
    n2.next = 0;
    r->p.x = 100;
    r->arr[2] = 5;
    g.u.w = 0x01020304UL;
    res[0] = b.y;
    res[1] = pts[2].y;
    res[2] = n1.next->v;
    res[3] = r->p.x;
    res[4] = g.arr[2];
    res[5] = g.u.b[0];
    res[6] = sizeof(struct rec);
    res[7] = sizeof(struct point);
    res[8] = sizeof(g.u);
    res[9] = walk(&n1);
    res[10] = (unsigned char *)&g.p - (unsigned char *)&g;
    a.x = 99;
    res[11] = b.x;
    for (i = 0; i < 3; i++)
        pts[i].x = i * 2;
    for (i = 0; i < 3; i++)
        total += pts[i].x;
    res[12] = total;
    res[13] = pc->y;
    res[14] = pc->x;
    an.word = 0x1234;
    res[15] = an.lo;
    setx(&b, 7);
    res[16] = b.x;
    res[17] = sizeof(struct anon) * 10 - 2 * sizeof(struct point) + 0;
    return 0;
}
