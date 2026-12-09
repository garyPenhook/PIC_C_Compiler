// results: res:20/2
// expect: res[0]=6 res[1]=294 res[2]=300 res[3]=12 res[4]=241 res[5]=6 res[6]=294 res[7]=6 res[8]=294 res[9]=102
// A pointer to `const` may point to data or to program memory, and a read through it tests which. Where every value that
// reaches the pointer is of one kind the test is dropped; a pointer that sees both must keep both reads.
volatile int res[16];
static char ram[4] = {1, 2, 3, 0};
static const char lit[] = "abc";
volatile int sel;

static int both(const char *p)          /* called with data and with program memory */
{
    int s = 0;
    while (*p)
        s += *p++;
    return s;
}

static int only_ram(const char *p)      /* data only */
{
    int s = 0;
    while (*p)
        s += 2 * *p++;
    return s;
}

static int only_rom(const char *p)      /* program memory only */
{
    int s = 0;
    while (*p) {
        s += *p;
        p++;
    }
    return s;
}

static const char *pick(int k)          /* a returned pointer of either kind */
{
    if (k)
        return lit;
    return ram;
}

static int third(const char *p)         /* reached through an offset */
{
    return p[2];
}

int main(void)
{
    const char *q;
    res[0] = both(ram);
    res[1] = both(lit);
    res[2] = both(ram) + both("abc");
    res[3] = only_ram(ram);
    res[4] = only_rom("xy");
    q = sel ? lit : ram;                /* one variable, two kinds */
    res[5] = both(q);
    sel = 1;
    q = sel ? lit : ram;
    res[6] = both(q);
    res[7] = both(pick(0));
    res[8] = both(pick(1));
    res[9] = third(ram) + third("abcd");
    return 0;
}
