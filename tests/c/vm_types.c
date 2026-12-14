// no-oracle: the installed xc8-cc has no variable length arrays
// results: r:64/2
// expect: r[0]=3 r[1]=6 r[2]=602 r[3]=833 r[4]=138 r[5]=227 r[6]=112 r[7]=8 r[8]=23 r[9]=10 r[10]=21 r[11]=2 r[12]=13 r[13]=-24325 r[14]=110 r[15]=1010 r[16]=12 r[17]=6 r[18]=1 r[19]=24 r[20]=16 r[21]=46 r[22]=17 r[23]=3 r[24]=16 r[25]=345 r[26]=35 r[27]=32 r[28]=106 r[29]=4 r[30]=8 r[31]=12
// Variably modified types (C99 6.7.5.2): pointers to variable length arrays, variable inner dimensions, typedefs, and
// sizes worked out where the declaration is reached or on entry to the function.
typedef unsigned char u8;

volatile int r[32];
volatile int three = 3, four = 4;
static int evaluated;

static int count(int n) { evaluated++; return n; }

static int diag(int n, int m, int a[n][m])
{
    int i, s = 0;
    for (i = 0; i < n && i < m; i++)
        s += a[i][i];
    return s + (int)sizeof a[0] * 100;
}

static int second(int n, int (*p)[n])
{
    return (*p)[1] + (int)sizeof *p * 100;
}

static int row_sum(int n, int m, const int (*p)[m])
{
    int i, j, s = 0;
    for (i = 0; i < n; i++, p++)
        for (j = 0; j < m; j++)
            s += (*p)[j];
    return s;
}

static int sized(int n, int a[][count(n) + 1])
{
    return (int)sizeof *a;
}

static int cube(int x, int y, int z, int a[x][y][z])
{
    a[1][1][1] += 1;
    return a[1][2][3] + (int)(sizeof a[0] + sizeof a[0][0] * 10);
}

static int rec(int n, int a[][n])
{
    if (n == 0)
        return 0;
    return (int)sizeof a[0] + rec(n - 1, a) + (int)sizeof a[0];
}

static int flat(int n, int (*p)[n])
{
    return (*p)[0] + (*p)[n - 1];
}

/* more forms: a conditional, a pointer to such a pointer, an array of them, a cast, a call through a pointer, a size
   that changes from one pass of a loop to the next */
static void more(int n)
{
    int x[3] = {7, 8, 9};
    int flat_of[4] = {1, 2, 3, 4};
    int (*p)[n] = &x;
    int (*q)[3] = &x;
    int (**pp)[n] = &p;
    int (*both[2])[n] = {&x, &x};
    int (*call)(int, int (*)[*]) = flat;
    int i, s = 0;
    r[20] = (int)sizeof(*(n ? p : q)) + (p == q) + (*(n ? q : p))[2];
    (**pp)[1] = 40;
    r[21] = x[1] + (int)sizeof(**pp);
    r[22] = (*both[1])[2] + (int)(sizeof both / sizeof both[0]) + (int)sizeof *both[0];
    r[23] = ((int (*)[n - 1])flat_of)[1][0];
    r[24] = call(n, &x);
    for (i = 0; i < 3; i++) {
        typedef char t[n + i];
        s = s * 10 + (int)sizeof(t);
    }
    r[25] = s;
    {
        int a[n][n];
        a[1][2] = 5;
        r[26] = diag(n, n, a) - diag(n, n, a) + a[1][2] + (int)(sizeof a / sizeof a[0]) * 10;
        r[27] = (int)(&a[2] - &a[0]) + (int)(a[1] - a[0]) * 10;
    }
    /* the two arms of a conditional: the result has a constant size either arm has, or that of the arm taken */
    {
        int (*c)[3] = &x;
        volatile int no = 0, yes = 1;
        r[28] = (int)sizeof(*(no ? (int (*)[n])x : c)) + (int)((no ? (int (*)[n])x : c) + 1 - c) * 100;
        r[29] = (int)sizeof(*(yes ? (int (*)[n - 1])x : (int (*)[n + 1])x));
        r[30] = (int)sizeof(*(no ? (int (*)[n - 1])x : (int (*)[n + 1])x));
        r[31] = (int)((char *)((yes ? (int (*)[n])x : (int (*)[n + 1])x) + 2) - (char *)x);
    }
}

int main(void)
{
    int n = three, m = four;
    int x[3] = {1, 2, 3};
    int g[3][4];
    int cubes[2][3][4];
    int i, j, k;
    for (i = 0; i < 3; i++)
        for (j = 0; j < 4; j++)
            g[i][j] = i * 10 + j;
    for (i = 0; i < 2; i++)
        for (j = 0; j < 3; j++)
            for (k = 0; k < 4; k++)
                cubes[i][j][k] = i * 100 + j * 10 + k;

    /* a pointer to a variable length array */
    int (*p)[n] = &x;
    r[0] = (*p)[2];
    r[1] = (int)sizeof *p;
    r[2] = second(3, &x);

    /* variable inner dimensions of a parameter */
    r[3] = diag(3, 4, g);
    r[4] = row_sum(3, 4, g);
    r[5] = cube(2, 3, 4, cubes);
    r[6] = cubes[1][1][1];

    /* a typedef keeps the size it had where it was declared */
    typedef int row[m];
    m = 100;
    row *q = g;
    r[7] = (int)sizeof(row);
    r[8] = q[2][3];
    q++;
    r[9] = (*q)[0];
    q += 1;
    r[10] = (*q)[1];
    r[11] = (int)(q - (row *)g);
    r[12] = (int)((q - 2)[1][3]);

    /* a variable length array of variable length arrays, from the pool */
    {
        int k2 = three, w = four;
        u8 t[k2][w];
        for (i = 0; i < 3; i++)
            for (j = 0; j < 4; j++)
                t[i][j] = (u8)(i * 4 + j);
        r[13] = t[2][3] + (int)sizeof t * 100 + (int)sizeof t[0] * 10000;
        u8 (*tp)[w] = t + 1;
        r[14] = tp[1][2] + (tp - t) * 100;
    }

    /* the size expression of a parameter is evaluated on entry, once */
    evaluated = 0;
    i = sized(4, 0);
    r[15] = i + evaluated * 1000;

    /* sizeof of a type, and of an operand with a side effect */
    r[16] = (int)sizeof(int[n][2]);
    {
        int (*s)[n] = &x;
        r[17] = (int)sizeof *s++;
        r[18] = (int)(s - &x);
    }
    r[19] = rec(3, 0);
    more(three);
    return 0;
}
