// results: res:32/4
// expect: res[0]=15 res[1]=21 res[2]=83 res[3]=40 res[4]=3
// no-oracle
// Pointers to the automatic objects of recursive routines (they live in software-stack frames, ADR 0004) and pointers
// through which a callee changes its caller's variables.
volatile long res[8];

static int sum_to(int n, int *acc)
{
    int local = n;
    int *lp = &local;
    if (n == 0)
        return 0;
    *acc += *lp;                 /* this level's own copy of n */
    return sum_to(n - 1, acc) + 0 * *lp;
}

static void walk(unsigned char *p, unsigned char n)
{
    unsigned char mine[2];
    unsigned char *m = mine;
    m[0] = n;
    m[1] = n + 1;
    if (n > 0)
        walk(p + 1, n - 1);
    *p = m[0] + m[1];           /* survives the deeper calls only if the frames are separate */
}

static void down(int n, int *out)
{
    int here = n * 2;
    if (n > 0)
        down(n - 1, out);
    *out += here;
}

int main(void)
{
    int acc = 0;
    unsigned char b[4];
    int total = 0;
    unsigned char i;

    sum_to(5, &acc);
    res[0] = acc;                        /* 5+4+3+2+1 */
    acc = 0;
    sum_to(6, &acc);
    res[1] = acc;                        /* 21 */
    for (i = 0; i < 4; i++)
        b[i] = 0;
    walk(b, 3);                          /* b[0] = 3+4, b[1] = 2+3, b[2] = 1+2, b[3] = 0+1 */
    res[2] = b[0] * 8 + b[1] * 4 + b[2] * 2 + b[3];   /* 56 + 20 + 6 + 1 */
    down(4, &total);                     /* 8+6+4+2+0 = 20 */
    res[3] = total * 2;                  /* 40 */
    res[4] = b[3] + b[2] - 1;            /* 1 + 3 - 1 */
    return 0;
}
