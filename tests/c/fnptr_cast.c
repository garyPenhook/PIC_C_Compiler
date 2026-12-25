// results: res:18/2 hits:1
// expect: res[0]=7 res[1]=65531 res[2]=1 res[3]=1 res[4]=1 res[5]=1 res[6]=65527 res[7]=65534 res[8]=22 hits=2
// A cast of a function pointer to another function type and back (C99 6.3.2.3p8): tables of `void (*)(void)` in program
// memory and in RAM, and round trips through a parameter and a structure member. Calls through a type that is not the
// function's are in fnptr_mismatch.c.

volatile int res[9];
volatile unsigned char hits;

static int add(int a, int b) { return a + b; }
static int neg(int a) { return -a; }
static void bump(void) { hits++; }
static long next(long x) { return x + 1; }

typedef void (*anyfn)(void);
typedef int (*binop)(int, int);
typedef int (*unop)(int);

static const anyfn table[] = { (anyfn)add, (anyfn)neg, (anyfn)bump, (anyfn)next, 0 };
static anyfn ram[2];

struct slot { anyfn f; unsigned char tag; };

static int run(anyfn f, int x) { return ((unop)f)(x); }

int main(void)
{
    struct slot s;

    res[0] = ((binop)table[0])(3, 4);
    res[1] = ((unop)table[1])(5);
    table[2]();
    res[2] = (hits == 1);
    res[3] = (((long (*)(long))table[3])(100000L) == 100001L);
    res[4] = ((binop)(anyfn)add == add);
    res[5] = ((anyfn)(unop)0 == 0 && table[4] == 0);
    res[6] = run((anyfn)neg, 9);
    res[7] = ((unop)(anyfn)neg)(2);
    ram[1] = (anyfn)bump;
    ram[1]();
    s.f = (anyfn)add;
    s.tag = 2;
    res[8] = ((binop)s.f)(20, s.tag);
    return 0;
}
