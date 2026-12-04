// results: res:64/4
// expect: res[0]=7 res[1]=12 res[2]=5 res[3]=1 res[4]=0 res[5]=1 res[6]=35 res[7]=9 res[8]=14 res[9]=25 res[10]=1 res[11]=0 res[12]=3 res[13]=21 res[14]=1 res[15]=2
// Function pointers: assignment from a name and from &name, calls through variables, parameters, arrays, structure members and
// a function that returns one; null; comparisons; callbacks with arguments and results.
volatile long res[16];
volatile unsigned char hits;

static int add(int a, int b) { return a + b; }
static int mul(int a, int b) { return a * b; }
static int neg(int a) { return -a; }
static void bump(void) { hits++; }
static void bump2(void) { hits += 2; }

typedef int (*binop)(int, int);
typedef void (*thunk)(void);

struct ops { binop f; thunk t; unsigned char tag; };

static int apply(binop f, int a, int b) { return f(a, b); }
static binop pick(unsigned char which) { return which ? mul : add; }
static int twice(int (*g)(int), int x) { return g(g(x)); }
static int viafn(int f(int), int x) { return f(x); }      /* a parameter of function type is a pointer */

static binop table[3] = { add, mul, 0 };
static thunk hooks[2] = { bump, bump2 };

int main(void)
{
    binop f = add;
    thunk t;
    struct ops o;
    int i, s;

    res[0] = f(3, 4);                       /* 7 */
    f = &mul;
    res[1] = (*f)(3, 4);                    /* 12 */
    res[2] = apply(add, 2, 3);              /* 5 */
    res[3] = (f == mul);
    res[4] = (f == add);
    res[5] = (f != 0) && !(table[2]);       /* 1 */
    s = 0;
    for (i = 0; i < 2; i++)
        s += table[i](5, 5);
    res[6] = s;                             /* (5+5) + (5*5) */
    res[7] = twice(neg, 4) + 5;             /* neg(neg(4)) = 4, + 5 */
    res[8] = pick(0)(6, 8);                 /* 14 */
    res[9] = pick(1)(5, 5);                 /* 25 */
    t = bump;
    t();
    hooks[1]();
    hooks[0]();
    res[10] = (hits == 4);
    res[11] = 0;
    o.f = add; o.t = bump2; o.tag = 3;
    o.t();
    res[12] = o.tag;
    res[13] = o.f(10, 11);                  /* 21 */
    res[14] = (hits == 6);
    res[15] = viafn(neg, 5) + 7;            /* -5 + 7 */
    return 0;
}
