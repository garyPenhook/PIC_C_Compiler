// results: r:40/2 f:16/4
// expect: r[0]=300 r[1]=1003 r[2]=520 r[3]=520 r[4]=1003 r[5]=2007 r[6]=5 r[7]=7
// expect: r[8]=1 r[9]=6030 r[10]=428 r[11]=415 r[12]=0 r[13]=101 r[14]=202 r[15]=321
// expect: r[16]=77 r[17]=9 r[18]=2007 r[19]=1003
// expect: f[0]=1069547520 f[1]=1090519040 f[2]=1075838976 f[3]=1069547520
// also: const_agg_b.c
// `const` structures, unions and `float`s live in program memory: read by constant and run-time indexes, copied whole,
// passed and returned by value, reached through pointers, with strings and functions among their members, and declared
// `extern` in one file and defined in another.
volatile unsigned int r[20];
volatile float f[4];

struct rec { unsigned char code; unsigned int arg; };          // 3 bytes: odd elements start at odd addresses
struct wrap { struct rec in; unsigned char tail[3]; unsigned char lo : 3; unsigned char hi : 4; };

extern const struct rec other[3];                              // defined in const_agg_b.c
extern const float gain;

const struct rec tbl[4] = { { 1, 300 }, { 3, 1000 }, { 5, 2000, }, { .code = 9 } };
static const struct wrap w = { { 2, 500 }, { 7, 8, 9 }, 5, 1 };
static const float cal[3] = { 1.5f, 2, [2] = 2.5f };

static unsigned int inc(unsigned int x) { return x + 1; }
static unsigned int dbl(unsigned int x) { return x * 2; }
struct cmd { const char *name; unsigned int (*run)(unsigned int); unsigned int arg; };
extern const struct cmd cmds[3];                               // as from the table's own header
const struct cmd cmds[3] = { { "rate", inc, 100 }, { "gain", dbl, 101 }, { 0, 0, 7 } };

volatile unsigned char order[4] = { 1, 2, 0, 3 };

static unsigned int sum(const char *s)
{
    unsigned int t = 0;
    while (*s) t += (unsigned char)*s++;
    return t;
}
static unsigned int total(struct rec x) { return x.code + x.arg; }
static struct rec pick(unsigned char i) { return tbl[i]; }
static unsigned char next(unsigned char i) { return i + 1; }

int main(void)
{
    unsigned char i, k = order[0];
    struct rec a, b[2];
    const struct rec *p;
    r[0] = tbl[0].arg;
    r[1] = tbl[k].code + tbl[k].arg;                  // 3 + 1000
    a = tbl[order[3]];                                 // {9, 0}
    a = w.in;
    r[2] = a.arg + a.code + w.tail[k] + w.lo + w.hi - 2 - 1 - 4 + 3 + 4;   // 500+2+8+5+1-7+7
    r[2] = w.in.arg + w.tail[order[1]] + w.lo + w.hi + 5;                  // 500+9+5+1+5
    r[3] = w.in.arg + 20;
    b[order[2]] = tbl[order[0]];                       // a source index that reads an array
    r[4] = total(b[0]);                                // {3, 1000}
    b[1] = tbl[next(k)];                               // and one that calls
    r[5] = total(b[1]) + 2;                            // {5, 2000}
    a = pick(order[1]);                                // tbl[2]
    r[6] = a.code;
    r[7] = 0;
    for (p = tbl; p < tbl + 4; p++)
        if (p->code > 4) r[7] += 1;
    r[7] += 5;                                         // two of them
    r[8] = tbl[3].code == 9 && tbl[3].arg == 0;
    r[9] = 0;
    for (i = 0; i < 4; i++) r[9] += total(tbl[i]) * (i == order[1] ? 3 : 0);   // (5+2000)*3 + 15
    r[9] += 15;
    r[10] = sum(cmds[0].name);
    r[11] = sum(cmds[k].name);
    r[12] = cmds[2].name != 0 || cmds[2].run != 0;
    r[13] = cmds[0].run(cmds[0].arg);
    r[14] = cmds[order[0]].run(cmds[order[0]].arg);
    {
        static const struct rec local[2] = { { 20, 300 }, { 21, 301 } };
        const struct rec again[2] = { { 1, 75 }, { 2, 76 } };
        const float part[2] = { 8.0f, 2.5f };
        r[15] = local[k].arg + local[order[2]].code;    // 301 + 20
        r[16] = again[k].arg + 1;
        f[1] = part[order[2]];
        f[2] = part[k];
    }
    r[17] = other[order[1]].code;
    a = other[k];
    r[18] = a.code + a.arg + 1;                        // {6, 2000}
    r[19] = total(other[0]);
    f[0] = cal[0];
    f[2] = cal[k] + cal[order[2]] - 1.0f;              // 2 + 1.5 - 1
    f[3] = gain;
    return 0;
}
