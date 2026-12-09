// results: r:8/1
// expect: r[0]=50 r[1]=43 r[2]=0 r[3]=1 r[4]=118 r[5]=43 r[6]=0 r[7]=1
/* `p[i]` with a 16-bit variable index: the low bytes of the pointer and of the index add with a carry into the high byte,
   so the elements past a 256-byte boundary (here `big + 200` and an index above 55) are the right ones. */
volatile unsigned char r[8];
static unsigned char big[300];
volatile unsigned int vi = 299;

static void fill(unsigned char *p, unsigned int n)
{
    unsigned int i;
    for (i = 0; i < n; i++)
        p[i] = (unsigned char)i;
}

static unsigned char sum(unsigned char *p, unsigned int n)
{
    unsigned int i;
    unsigned char s = 0;
    for (i = 0; i < n; i++)
        s += p[i];
    return s;
}

static unsigned char at(unsigned char *p, unsigned int i) { return p[i]; }

int main(void)
{
    unsigned int k = vi;
    fill(big, 300);
    r[0] = sum(big, 300);
    r[1] = at(big, k);
    r[2] = at(big, k - 43);              /* big[256] */
    r[3] = at(big, k - 42);
    r[4] = sum(big + 200, 100);          /* elements 200..299: bytes 200..255 and 0..43 */
    r[5] = at(big + 200, k - 200) + at(big + 1, 255);   /* big[299] + big[256] */
    r[6] = at(big + 255, 1);             /* big[256] */
    r[7] = at(big + 250, 7);             /* big[257] */
    return 0;
}
