// results: r:14/2
// expect: r[0]=0 r[1]=7 r[2]=100 r[3]=9 r[4]=0 r[5]=3 r[6]=100
// A file-scope array declared without a size and without `extern` is a tentative definition (C99 6.9.2): a later
// declaration may give the size, and one that none does has one element, zeroed, with RAM or a table of its own.
volatile int r[7];
int sized[];
int open[];
int guard = 100;
const int table[];
int list[];
static int fill(void) { sized[3] = 7; return sized[0]; }
int sized[4];
int list[] = { 1, 2, 3 };
int other = 100;
int main(void)
{
    volatile int i = 0;
    r[0] = open[i] + fill();
    r[1] = sized[3];
    open[0] = 9;
    r[2] = guard;
    r[3] = open[i];
    r[4] = table[i];
    r[5] = list[2];
    r[6] = other;
    return 0;
}
