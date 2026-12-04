// no-oracle: the installed xc8-cc stops with "error in backend: unknown expression type" on any _Generic
// results: res:44/2
// expect: res[0]=1 res[1]=2 res[2]=3 res[3]=4 res[4]=5 res[5]=6 res[6]=7 res[7]=8 res[8]=9 res[9]=10 res[10]=11 res[11]=12 res[12]=1 res[13]=12 res[14]=99 res[15]=150 res[16]=3 res[17]=21 res[18]=0 res[19]=6 res[20]=1 res[21]=107
#define KIND(x) _Generic((x), \
    int: 1, unsigned int: 2, long: 3, unsigned long: 4, \
    long long: 5, unsigned long long: 6, signed char: 7, \
    const char *: 8, char *: 9, float: 10, \
    struct S: 11, int *: 12, default: 99)

struct S { int a; };
struct T { int a; };

static int twice(int x) { return 2 * x; }
static long twicel(long x) { return 2 * x; }
#define TWICE(x) _Generic((x), int: twice, long: twicel)(x)

static int calls;
static int side(void) { calls++; return 3; }

volatile int res[22];

int main(void)
{
    int i = 0;
    unsigned int u = 0;
    long l = 0;
    unsigned long ul = 0;
    long long ll = 0;
    unsigned long long ull = 0;
    signed char sc = 0;
    const char cc[] = "ab";
    char buf[3];
    float f = 0;
    struct S s = { 1 };
    struct T t = { 1 };
    int *ip = &i;
    const int ci = 0;
    int arr[4];
    res[0] = KIND(i);
    res[1] = KIND(u);
    res[2] = KIND(l);
    res[3] = KIND(ul);
    res[4] = KIND(ll);
    res[5] = KIND(ull);
    res[6] = KIND(sc);
    res[7] = KIND(cc);          // an array decays: const char *
    res[8] = KIND(buf);         // char *
    res[9] = KIND(f);
    res[10] = KIND(s);
    res[11] = KIND(ip);
    res[12] = KIND(ci);         // the qualifiers of an lvalue are dropped: int
    res[13] = KIND(arr);        // int[4] decays to int *
    res[14] = KIND(t);          // struct T is not struct S
    res[15] = TWICE(i + 75);
    // the controlling expression is not evaluated, and neither is an expression that is not chosen
    res[16] = _Generic(side(), int: 3, default: side() + 100);
    res[17] = _Generic(1L, long: 21, int: 22);
    res[18] = calls;
    res[19] = _Generic((char)0, signed char: 5, default: 6) + _Generic(1 + 1, int: 0, default: 1);
    res[20] = sizeof(_Generic(1, int: (char)1, default: 2L));
    res[21] = _Generic(L'a', long: 99, default: 0) + _Generic(u'a', unsigned int: 1, default: 0) + _Generic(U"a", const unsigned long *: 100, unsigned long *: 7, default: 0);
    return 0;
}
