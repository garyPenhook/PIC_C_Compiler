// results: res:96/4
// expect: res[0]=6 res[1]=21 res[2]=2 res[3]=2 res[4]=1 res[5]=9 res[6]=15 res[7]=7 res[8]=5 res[9]=36 res[10]=3 res[11]=11 res[12]=2 res[13]=5 res[14]=88 res[15]=4
// Aliasing: each case is wrong code if a pass assumes a store through a pointer cannot reach a named variable.
volatile long res[24];
int g;
unsigned char arr[6];
static int *gp;

static void bump(int *p)
{
    *p = *p + 1;
}

static void set_g(void)
{
    g = 77;
}

static void write_via(int *p, int v)
{
    *p = v;
}

static int read_g(int *p)
{
    g = 1;
    *p = 2;
    return g;
}

int main(void)
{
    int x, i, n, s, k;
    int *p, *q;
    unsigned char *b;

    /* a store through a pointer, then the variable is read: the old value must not be reused */
    x = 5;
    p = &x;
    *p = 6;
    res[0] = x;                          /* 6 */

    /* in a loop: x is rewritten each pass, bumped through p, and summed */
    s = 0;
    for (i = 1; i <= 6; i++) {
        x = i;
        *p += 0;
        bump(p);
        s += x - i;                      /* 1 each pass */
    }
    res[1] = s + 15;                     /* 6 + 15 */

    /* the callee changes a global named by the caller */
    g = 1;
    write_via(&g, 2);
    res[2] = g;                          /* 2 */
    gp = &g;
    g = 1;
    *gp = 2;
    res[3] = g;                          /* 2 */
    res[4] = read_g(&g) == 2;            /* 1 */

    /* two names for one object */
    q = &x;
    *p = 4;
    *q = 9;
    res[5] = *p;                         /* 9 */

    /* an array and a pointer into it */
    for (i = 0; i < 6; i++)
        arr[i] = i;
    b = arr + 2;
    b[1] = 9;
    b[-1] = 6;
    res[6] = arr[3] + arr[1];            /* 9 + 6 */
    arr[2] = 7;
    res[7] = *b;                         /* 7 */

    /* the loop bound changes through a pointer */
    n = 3;
    q = &n;
    k = 0;
    for (i = 0; i < n; i++) {
        if (i == 1)
            *q = 5;
        k++;
    }
    res[8] = k;                          /* 5 */

    /* a walking pointer */
    b = arr;
    for (i = 0; i < 6; i++)
        *b++ = i * i;
    res[9] = arr[5] + arr[3] + arr[1] + 1;                              /* 25 + 9 + 1 + 1 */

    /* dead-store candidates */
    x = 1;
    *p = 3;
    res[10] = x;                         /* 3 */
    *p = 11;
    x = x;
    res[11] = *p;                        /* 11 */
    set_g();
    g = 2;
    res[12] = g;                         /* 2 */
    x = 5;
    write_via(p, x);
    res[13] = x;                         /* 5 */

    /* a pointer to a pointer variable */
    q = &i;
    p = &x;
    {
        int **pp = &p;
        **pp = 88;
    }
    res[14] = x;                         /* 88 */
    i = 4;
    res[15] = *q;                        /* 4 */
    return 0;
}
