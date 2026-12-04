// no-oracle: the installed xc8-cc has no variable length arrays ("not supported for the current target")
// results: res:64/2
// expect: res[0]=15 res[1]=20 res[2]=10 res[3]=5 res[4]=6 res[5]=21 res[6]=0 res[7]=40 res[8]=120 res[9]=45 res[10]=11 res[11]=3 res[12]=36 res[13]=2 res[14]=0 res[15]=10 res[16]=6 res[17]=1 res[18]=1 res[19]=6 res[20]=28 res[21]=10
struct P { int x; int y; };

static int sum(const int *p, int n)
{
    int s = 0;
    while (n--) s += *p++;
    return s;
}

static int fill_sum(int n)
{
    int a[n];
    int i, s = 0;
    for (i = 0; i < n; i++) a[i] = i + 1;
    for (i = 0; i < n; i++) s += a[i];
    return s;
}

static int param(int n, int a[n]) { return a[n - 1] + sizeof a; }   // a parameter is a pointer: sizeof is 2

static int rec(int n)
{
    int a[n];
    int i;
    if (n == 0) return 0;
    for (i = 0; i < n; i++) a[i] = n;
    return a[n - 1] + rec(n - 1) + a[0] - n;
}

static int early(int n)
{
    int a[n];
    a[0] = 7;
    if (n > 2) return a[0] + n;     // the pool is given back on return
    return a[0];
}

static int nested(int n)
{
    int total = 0, k;
    for (k = 1; k <= n; k++) {
        int row[k * 2];             // a new array each pass: the pool must not run out
        int j;
        for (j = 0; j < k * 2; j++) row[j] = j;
        if (k == 2) continue;
        total += row[k * 2 - 1];
        if (k == 20) break;
    }
    return total;
}

static int in_switch(int k, int n)
{
    int r = 0;
    int keep[3];
    keep[0] = 5;
    switch (k) {
    case 2:
        r = 2;
        break;
    case 1:                             // the last label: no jump may enter the scope of the array below
        ;
        int a[n];                       // the case label is before the declaration: the jump skips the start of the block
        a[0] = 4;
        r = a[0];
        break;
    }
    {
        int b[n + 1];                   // taken from where the switch left the pool: it must have given back its own
        b[n] = 1;
        r += b[n] + keep[0];
    }
    return r;
}

volatile int res[32];
volatile unsigned char sink;

int main(void)
{
    volatile int in = 5;
    int n = in;
    int a[n];
    struct P ps[n];
    int m[in][3];
    char c[in + 1];
    int i;
    for (i = 0; i < n; i++) a[i] = i + 1;
    res[0] = sum(a, n);                             // 1 + 2 + 3 + 4 + 5
    res[1] = sizeof a + sizeof(int) * 5;            // 10 + 10: the size is the one declared, known at run time
    res[2] = sizeof(a) / sizeof(a[0]) * 2;          // 5 elements
    res[3] = a[4];
    res[4] = *(a + 5 - 1) + 1;
    for (i = 0; i < n; i++) { ps[i].x = i; ps[i].y = i * i; }
    res[5] = ps[2].y + ps[4].y + 1;                 // 4 + 16 + 1
    for (i = 0; i < n; i++) { m[i][0] = i; m[i][1] = i * 2; m[i][2] = i * 3; }
    res[6] = m[0][2];
    res[7] = m[4][1] + m[3][2] + 23;                // 8 + 9 + 23
    res[8] = sizeof(m[0]) * 20;                     // a row of 3 ints is 6 bytes
    c[0] = 'a';
    c[in] = 'z';
    res[9] = c[in] - c[0] + 20;                     // 25 + 20
    res[10] = fill_sum(4) + 1;                      // 10 + 1
    res[11] = param(3, a) - 2;                      // a[2] + sizeof(int *) = 3 + 2
    res[12] = rec(3) + rec(4) + 20;                 // 6 + 10 + 20
    res[13] = early(1) - 5 + early(3) - 10;         // 7 - 5 + 10 - 10
    res[14] = sink;
    res[15] = nested(3) + 4;                        // k = 1: 1, k = 2 skipped, k = 3: 5; and 4
    {
        int b[in * 2];
        b[9] = 6;
        res[16] = b[9];
    }
    res[17] = sizeof(int[in]) == 10;
    // 200 passes that each take 2 * k bytes from a pool of 256: they all give them back
    res[18] = nested(20) > 0;
    res[20] = in_switch(1, 3) + in_switch(2, 3) + in_switch(1, 60);   // 10 + 8 + 10; main holds 66 bytes, so a leak of 120 would overflow
    {
        int w[2];                                   // taken after a switch has run: it must not land on `a`, the first array
        w[0] = 99;
        w[1] = 99;
        res[21] = in_switch(1, 3);
        {
            int v[2];
            v[0] = 99;
            v[1] = 99;
        }
    }
    res[19] = a[0] + a[4] + a[3] - 4;               // the arrays of main are still there, and nothing wrote over them
    return 0;
}
