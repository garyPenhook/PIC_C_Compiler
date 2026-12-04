// results: res:12/2
// expect: res[0]=14 res[1]=36 res[2]=42 res[3]=-5 res[4]=12
// no-oracle
/* Tutorial 5: structures, tables in program memory, function pointers, recursion */
struct point { int x, y; };

static const unsigned char squares[8] = { 0, 1, 4, 9, 16, 25, 36, 49 };
static struct point origin = { 0, 0 };

static struct point add(struct point a, struct point b)
{
    struct point r = { a.x + b.x, a.y + b.y };
    return r;
}

static int twice(int v) { return v * 2; }
static int negate(int v) { return -v; }
static int (*ops[2])(int) = { twice, negate };

static unsigned int gcd(unsigned int a, unsigned int b)
{
    return b == 0 ? a : gcd(b, a % b);
}

volatile int res[6];

int main(void)
{
    struct point p = { 3, 4 }, q = add(p, origin);
    q = add(q, p);
    res[0] = q.x + q.y;             /* 14 */
    res[1] = squares[6];            /* 36 */
    res[2] = ops[0](21);            /* 42 */
    res[3] = ops[1](5);             /* -5 */
    res[4] = (int)gcd(84, 36);      /* 12 */
    return 0;
}
