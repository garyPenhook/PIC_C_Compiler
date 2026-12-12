// results: r:8/2
// expect: r[0]=1 r[1]=5 r[2]=6 r[3]=9
// no-oracle
// A program with functions of its own named as those of <stdio.h>, which it does not include: they are its own.
volatile unsigned int r[4];

static int vsnprintf(int x) { return x + 2; }
static void vprintf(void) { r[1] = 5; }
static void vsprintf(void) { vprintf(); r[2] = 6; r[3] = vsnprintf(7); }

int main(void)
{
    vsprintf();
    r[0] = 1;
    return 0;
}
