// results: r:6/1 n:12/2
// expect: r[0]=1 r[1]=1 r[2]=100 r[3]=1 r[4]=114 r[5]=250
// expect: n[0]=428 n[1]=415 n[2]=0 n[3]=421 n[4]=444 n[5]=209
// A `static const` table of string addresses lives in program memory on a PIC18 (its entries are written once the
// tables are placed): read by a run-time index, with a null entry, compared, stepped, and passed to a function that is
// also given a RAM buffer.
volatile unsigned int n[6];
volatile unsigned char r[6];

static const char *const tbl[5] = { "rate", "gain", 0, "mode", "trim" };

static unsigned int sum(const char *s)
{
    unsigned int t = 0;
    while (*s) t += (unsigned char)*s++;
    return t;
}

int main(void)
{
    unsigned char i;
    char buf[4];
    const char *p;
    for (i = 0; i < 5; i++)
        n[i] = tbl[i] ? sum(tbl[i]) : 0;
    buf[0] = 'h';
    buf[1] = 'i';
    buf[2] = 0;
    n[5] = sum(buf);
    r[0] = (unsigned char)(tbl[0] == tbl[0]);
    r[1] = (unsigned char)(tbl[1] != tbl[3]);
    r[2] = (unsigned char)tbl[3][2];
    r[3] = (unsigned char)(tbl[2] == 0);
    p = tbl[4];
    p++;
    r[4] = (unsigned char)*p;
    r[5] = (unsigned char)(tbl[1][0] - tbl[3][0]);
    return 0;
}
