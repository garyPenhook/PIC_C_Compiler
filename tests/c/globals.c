// results: r0:2 r1:2 r2:2 r3:2 r4:2 r5:2 r6:2 r7:2 r8:2 r9:2 done:1
// expect: r0=5 r1=7 r2=2 r3=1 r4=2 r5=10 r6=60 r7=102 r8=3 r9=4 done=1
// no-oracle
// Declarations, tentative definitions and initialisers in the shapes a code review found miscompiled, plus run-time
// initialisers of automatic objects and statements whose only effect is in the left operand of && or ||.
volatile int r0, r1, r2, r3, r4, r5, r6, r7, r8, r9;
volatile unsigned char done;

extern int x;
int get(void) { return x; }          /* lowered before the definition below: must read the same object */
int x = 5;

int y;
int gety(void) { return y; }
int y = 7;

int back[4] = { [3] = 1, [0] = 2 };  /* a designator that goes back */
int mixed[6] = { 1, [4] = 5, 6 };    /* continues after a designator */

int hit;
int f(void) { hit = hit + 1; return 1; }

void h();                            /* an old-style declaration: no prototype yet */
volatile int got;
void h(int a) { got = a; }           /* the prototype may come later */

int g1(void) { int d[3]; d[0] = 99; d[1] = 99; d[2] = 99; return d[0]; }
int g2(void) { int z[3] = { 1, 0, 2 }; return z[0] * 100 + z[1] * 10 + z[2]; }   /* z[1] must read 0, not g1's leftovers */

int main(void)
{
    int a, p, q;

    r0 = get();
    r1 = gety();
    r2 = back[0];
    r3 = back[3];
    hit = 0;
    f() && 0;                        /* the call must happen */
    f() || hit;
    r4 = hit;
    a = r0 + 1;
    {
        const int n = a + 1;         /* const, with a run-time initialiser */
        const int half = n / 2;
        r5 = n + half;               /* 7 + 3 */
    }
    p = 10;
    q = 20;
    {
        int arr[3] = { p, q, p + q };    /* run-time elements */
        r6 = arr[0] + arr[1] + arr[2];
    }
    g1();
    r7 = g2();
    h(3);
    r8 = got;
    r9 = mixed[0] + mixed[4] + mixed[5] - 8;   /* 1 + 5 + 6 - 8 */
    done = 1;
    return 0;
}
