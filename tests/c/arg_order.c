// results: res:40/4
// expect: res[0]=0 res[1]=5 res[2]=1 res[3]=100 res[4]=7 res[5]=1 res[6]=9 res[7]=1 res[8]=1 res[9]=1
// no-oracle
// Arguments are read in the order written (DIALECT.md): what a structure or 64-bit argument holds is taken before a later
// argument changes the object. The value of a structure assignment evaluates the index of its left side once. Elements
// of structure type may be initialised from any expression of that type, braces left out around the list.
typedef struct { int a; int b; } S;
volatile long res[10];
static S g, h, arr[3];
static long long w;
volatile unsigned char idx = 1;
static int first(S x, S y) { return x.a; }
static int second(S x, S y) { return y.a; }
static int llfirst(long long a, S y) { return (int)a; }
static int scal(int a, S y) { return a; }
static S *self(S *p) { return p; }

static void init(S *p)
{
    S v[] = { *p, g, *self(p), h };
    res[8] = sizeof v / sizeof v[0] == 4 && v[0].a == p->a && v[3].a == h.a;
}

int main(void)
{
    S out;
    g.a = 0;
    h.a = 5;
    res[0] = first(g, (g = h));
    g.a = 0;
    res[1] = second(g, (g = h));
    w = 1;
    res[2] = llfirst(w, (w = 100, g));
    res[3] = (int)w;
    g.a = 7;
    res[4] = scal(g.a, (g = h));
    w = 1;
    res[5] = w + (w = 100) == 101;
    h.a = 9;
    out = (arr[idx] = h);
    res[6] = arr[1].a;
    res[7] = out.a == 9 && arr[0].a == 0 && arr[2].a == 0;
    init(&h);
    {
        int n = 1;
        S v[] = { n ? g : h, (n++, h) };
        res[9] = sizeof v == 2 * sizeof(S) && v[0].a == g.a && v[1].a == 9;
    }
    return 0;
}
