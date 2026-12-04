// results: res:64/2
// expect: res[0]=1 res[1]=2 res[2]=300 res[3]=0 res[4]=7 res[5]=9 res[7]=5 res[8]=17 res[9]=3 res[14]=81
struct P { int x; int y; };
struct R { struct P a, b; unsigned char tag; };
struct F { unsigned char lo : 3; unsigned char hi : 5; unsigned char z; };
struct N { char name[6]; int n; const int *p; };
union U { unsigned int w; unsigned char b[2]; };

static int target = 55;
static struct P g1 = { 1, 2 };
static struct P g2 = { .y = 300 };
static struct R g3 = { { 1, 2 }, { .y = 7 }, 9 };
static struct R g4 = { 1, 2, 3, 4, 5 };
static struct F gf = { 5, 17, 3 };
static struct N gn = { "abc", 4, &target };
static struct P garr[3] = { { 1, 2 }, [2] = { 5, 6 } };
static struct P gauto[] = { { 10, 11 }, { 12, 13 }, { 14, 15 } };
static union U gu = { 0x1234 };
static struct R g5 = { .b.x = 40, .a.y = 41 };

volatile int res[32];

int main(void)
{
    volatile int in = 21;
    struct P l1 = { in, in + 1 };
    struct R l2 = { { in }, { 0, in * 2 }, 77 };
    struct F lf = { 2, 9 };
    struct N ln = { "xy", 21, &target };
    struct P larr[3] = { { in, 1 }, { 2 } };
    struct P cp = l1;
    union U lu = { 0xA1B2 };
    res[0] = g1.x;
    res[1] = g1.y;
    res[2] = g2.y;
    res[3] = g2.x;
    res[4] = g3.b.y;
    res[5] = g3.tag;
    res[6] = g4.a.x + g4.a.y + g4.b.x + g4.b.y + g4.tag;
    res[7] = gf.lo;
    res[8] = gf.hi;
    res[9] = gf.z;
    res[10] = gn.name[1] + gn.n + *gn.p;
    res[11] = garr[0].y + garr[1].x + garr[2].y;
    res[12] = gauto[2].y + (int)(sizeof gauto / sizeof gauto[0]);
    res[13] = gu.b[0] + gu.b[1];
    res[14] = g5.b.x + g5.a.y + g5.a.x;
    res[15] = l1.x + l1.y;
    res[16] = l2.a.x + l2.a.y + l2.b.x + l2.b.y + l2.tag;
    res[17] = lf.lo + lf.hi * 10 + lf.z;
    res[18] = ln.name[0] + ln.name[2] + ln.n + *ln.p;
    res[19] = larr[0].x + larr[0].y + larr[1].x + larr[1].y + larr[2].x;
    res[20] = cp.x * 100 + cp.y;
    res[21] = lu.b[0] + lu.b[1];
    return 0;
}
