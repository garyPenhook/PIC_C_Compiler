// results: r:32/2
// expect: r[0]=1 r[1]=1 r[2]=1 r[3]=111 r[4]=222 r[5]=1 r[6]=1 r[7]=0 r[8]=1 r[9]=1 r[10]=111 r[11]=1 r[12]=0 r[13]=1 r[14]=1 r[15]=1
// no-oracle
// The heap: blocks that do not overlap, exhaustion, reuse, joining of free neighbours, `calloc` and `realloc`.
#define _CPIC_HEAP_SIZE 64
#include <stdlib.h>

volatile unsigned int r[16];
volatile unsigned char ten = 10;

int main(void)
{
    unsigned char *a, *b, *c, *d, *e;
    unsigned char i, ok;
    a = malloc(ten);
    b = malloc(ten);
    c = malloc(ten);
    r[0] = a && b && c;
    r[1] = b - a >= 10 && c - b >= 10;
    r[2] = malloc(40) == 0;
    a[0] = 111;
    c[9] = 222;
    for (i = 0; i < 10; i++)
        b[i] = i;
    r[3] = a[0];
    r[4] = c[9];
    free(b);
    d = malloc(8);
    r[5] = d == b;                      /* the freed block is used again */
    free(d);
    free(c);
    d = malloc(40);                     /* the two freed blocks and the rest, joined */
    r[6] = d == b;
    r[7] = malloc(40) != 0;
    free(d);
    e = calloc(5, 4);
    for (ok = 1, i = 0; i < 20; i++)
        ok &= e[i] == 0;
    r[8] = ok;
    d = realloc(a, 24);                 /* `e` is in the way: it moves to the 28 bytes left */
    r[9] = d != a && d != 0;
    r[10] = d[0];
    r[11] = realloc(d, 4) == d;
    r[12] = realloc(d, 100) != 0;
    r[13] = calloc(40000U, 40000U) == 0;
    free(d);
    free(e);
    r[14] = (d = malloc(62)) == a;      /* all of it is one block again */
    free(d);
    r[15] = malloc(63) == 0;
    return 0;
}
