// results: r0:2 r1:2 r2:2 r3:2 r4:2 r5:4 r6:2 done:1
// expect: r0=6 r1=12 r2=8 r3=12 r4=-122 r5=-118 r6=6 done=1
// no-oracle
// Evaluation order that the standard leaves open (C99 6.5p3). cpic reads the left operand of a binary operator
// before an assignment, increment or ?: on its right takes effect (docs/DIALECT.md).
volatile int r0, r1, r2, r3, r4, r6;
volatile long r5;
volatile unsigned char done;

int main(void)
{
    int i;
    i = 1;
    r0 = i + (i = 5);                   /* 1 + 5 */
    i = 1;
    r1 = i + (i += 10);                 /* 1 + 11 */
    i = 1;
    r2 = i + (i > 0 ? (i = 7) : 0);     /* 1 + 7 */
    i = 3;
    r3 = (i ? i : 0) + (i = 9);         /* 3 + 9 */
    i = 5;
    r4 = (i -= (i = 127));              /* the old i (5) is read before the store: 5 - 127 (a constant right side that stored first) */
    {
        long c = 10;
        r5 = (c += ((c = 100) ? -128 : 0));   /* 10 + -128 */
    }
    i = 1;
    i += (i = 5);                       /* 1 + 5 */
    r6 = i;
    done = 1;
    return 0;
}
