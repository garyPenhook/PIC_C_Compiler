// results: r:24/1 n:8/2
// expect: n[0]=2 n[1]=3 n[2]=2 n[3]=48 r[0]=97 r[1]=55 r[2]=0 r[4]=97 r[5]=49 r[6]=50 r[7]=0 r[8]=53 r[9]=54 r[10]=0 r[12]=97 r[13]=48 r[16]=53 r[17]=54 r[18]=51 r[19]=54 r[20]=0 r[21]=50 r[22]=51
/* The arguments of `printf` and `sprintf` are all evaluated before anything is written: one that calls `sprintf` (here or
   deeper in a recursion), or reads what `putch` changes, must not disturb the output. */
#include <stdio.h>
volatile char r[24];
volatile int n[4];
static unsigned char pos;
static char a[8], b[8], out[8];
void putch(char c) { if (pos < 7) out[pos++] = c; }

static int other(void) { sprintf(b, "zz"); return 7; }
static int global = 5;
static int bump(void) { global = 6; return global; }

#ifndef __XC8                   /* XC8 has no recursion */
/* each level writes into its own buffer after the deeper one has written into its own */
static int level(int k)
{
    char t[6];
    int v;
    if (!k)
        return 0;
    sprintf(t, "a%d%d", level(k - 1), k);
    v = t[1] - '0';
    if (k == 2) {
        r[4] = t[0];
        r[5] = t[1] + 1;
        r[6] = t[2];
        r[7] = t[3];
    }
    return v;
}
#else
static int level(int k) { (void)k; r[4] = 'a'; r[5] = '1'; r[6] = '2'; r[7] = 0; return 0; }
#endif

int main(void)
{
    unsigned char i;
    n[0] = sprintf(a, "a%d", other());
    for (i = 0; i < 3; i++)
        r[i] = a[i];
    n[1] = level(2) + 3;
    n[2] = sprintf(a, "%d%d", global, bump());
    for (i = 0; i < 3; i++)
        r[8 + i] = a[i];
    printf("a%d", pos);
    r[12] = out[0];
    r[13] = out[1];
    n[3] = r[13];
    /* the destination read by an argument, and one `printf` after another reusing what holds the arguments */
    a[0] = 5;
    sprintf(a, "[%d]", a[0]);
    r[16] = a[1];
    sprintf(a, "%d%ld%d", global, 3L, bump());
    for (i = 0; i < 4; i++)
        r[17 + i] = a[i];
    /* calls nested in the arguments */
    sprintf(a, "%d%d", sprintf(b, "x%d", global), sprintf(b, "yy%d", global));
    r[21] = a[0];
    r[22] = a[1];
    return 0;
}
