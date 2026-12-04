// results: res:84/4
// expect: res[0]=22 res[1]=22 res[2]=1 res[3]=33 res[4]=1 res[5]=44 res[6]=3 res[7]=2 res[8]=7 res[9]=30 res[10]=30 res[11]=1 res[12]=6 res[13]=4 res[14]=3 res[15]=100 res[16]=3 res[17]=9 res[18]=5 res[19]=1 res[20]=1
// no-oracle
// Structure values of `?:`, `=` and `,`; `long long` as a switch controller, index and pointer offset; arrays of
// structures with no size and braces left out; long long programs that never write the two words `long long` side by side.
volatile long res[21];
typedef struct { char a; int b; } S;
static S g1 = { 1, 11 }, g2 = { 2, 22 }, g3;
typedef struct { char n[4]; int v[3]; } T;
static T t[] = { "ab", 1, 2, 3, { "cde", { 4 } } };
static S u[] = { 1, 2, 3, 4, [5] = 5, 6 };
static int arr[6] = { 10, 20, 30, 40, 50, 60 };
volatile long long wide = 0x100000002LL;
volatile int pick;
long int long big;

static S mk(int k) { S s; s.a = (char)k; s.b = k * 100; return s; }
static int take(S s) { return s.b; }
static int which(long long v)
{
    switch (v) {
    case 2: return 1;
    case 0x100000002LL: return 2;
    case 0x200000002LL: return 3;
    case -1: return 4;
    default: return 5;
    }
}

int main(void)
{
    unsigned char k = 0;
    S *p = &g2;
    long long i = 2;
    int *q = arr;
    int n = pick;

    g3 = n ? g1 : *p;
    res[k++] = g3.b;
    res[k++] = (n ? g1 : g2).b;
    g3 = (g1 = g2);
    res[k++] = g3.a == 2 && g1.a == 2 && g1.b == 22;
    g1.b = 33;
    res[k++] = (n++, g1).b;
    res[k++] = n == 1;
    res[k++] = take((g2.b = 44, g2));
    res[k++] = n ? mk(3).a : mk(4).a;
    res[k++] = which(wide);
    (void)g1;
    (void)n;
    res[k++] = (long)(sizeof t / sizeof t[0]) * 3 + (t[1].n[2] == 'e');
    res[k++] = arr[i];
    res[k++] = *(q + i);
    res[k++] = which(i);
    q += i;
    res[k++] = which(-1) + (*q == 30) + 1;
    res[k++] = t[1].v[0];
    res[k++] = t[0].v[2];
    res[k++] = (n ? mk(1) : mk(2)).b / 1 - 0 >= 100 ? 100 : 0;
    res[k++] = (long)(sizeof u / sizeof u[0]) / 2;
    res[k++] = u[1].a * u[1].a;
    res[k++] = u[5].a;
    big = 100000;
    res[k++] = big * big == 10000000000;
    {
        S a = n ? g1 : g2;
        S b = (n = 0, g2);
        S c = (a = b);
        res[k++] = a.b == 44 && b.b == 44 && c.b == 44;
    }
    return 0;
}
