// results: res:96/4
// expect: res[0]=7 res[1]=9 res[2]=15 res[3]=3 res[4]=5 res[5]=20 res[6]=1 res[7]=1 res[8]=6 res[9]=40 res[10]=2 res[11]=7 res[12]=3 res[13]=1 res[14]=42 res[15]=8 res[16]=9 res[17]=300 res[18]=2 res[19]=0 res[20]=9
// Data pointers: address-of, dereference, arithmetic, indexing, parameters, results, pointers to pointers, aliasing.
volatile long res[24];
unsigned char buf[8] = { 1, 2, 3, 4, 5, 6, 7, 8 };
int words[4] = { 100, 200, 300, 400 };
unsigned char *gp = buf + 2;
int gx;

static void swap(int *a, int *b)
{
    int t = *a;
    *a = *b;
    *b = t;
}

static unsigned sum(const unsigned char *p, unsigned char n)
{
    unsigned s = 0;
    while (n--)
        s += *p++;
    return s;
}

static void fill(unsigned char *p, unsigned char n, unsigned char v)
{
    unsigned char i;
    for (i = 0; i < n; i++)
        p[i] = v + i;
}

static unsigned char *find(unsigned char *p, unsigned char n, unsigned char v)
{
    while (n--) {
        if (*p == v)
            return p;
        p++;
    }
    return 0;
}

static void setp(int **pp, int *q)
{
    *pp = q;
}

int main(void)
{
    int x = 7, y = 9, z;
    int *p = &x;
    int *q;
    int **pp = &q;
    unsigned char *b = buf;
    unsigned char loc[5];
    const unsigned char *e;

    res[0] = *p;                       /* 7 */
    *p = 5;
    res[1] = x + 4;                    /* 9: x was written through p */
    swap(&x, &y);                      /* x = 9, y = 5 */
    res[2] = x + y + 1;                /* 15 */
    res[3] = *(b + 2);                 /* 3 */
    res[4] = b[4];                     /* 5 */
    res[5] = sum(buf, 5) + 5;          /* 15 + 5 */
    res[6] = &buf[5] - &buf[3] == 2 ? 1 : 0;
    res[7] = (b + 3) > (b + 1);        /* 1 */
    res[8] = gp - buf + 4;             /* 2 + 4 = 6 */
    fill(loc, 5, 10);                  /* 10 11 12 13 14 */
    res[9] = loc[0] + loc[4] + 16;     /* 40 */
    e = find(buf, 8, 3);
    res[10] = e - buf;                 /* 2 */
    res[11] = find(buf, 8, 99) == 0 ? 7 : 0;
    q = &z;
    *pp = &y;                          /* q now points at y */
    res[12] = *q - 2;                  /* 5 - 2 */
    setp(&q, &x);
    res[13] = *q == 9;                 /* 1 */
    z = 40;
    p = &z;
    *p += 2;
    res[14] = z;                       /* 42 */
    p = words + 3;
    res[20] = p[-1] / 100 + p[0] / 100 + p[-3] / 100 + 1;   /* 3 + 4 + 1 + 1 */
    res[15] = (p - words) + 5;         /* 3 + 5 = 8 */
    res[16] = *--p / 100 + 6;          /* 300 / 100 + 6 */
    res[17] = *p;                      /* 300 */
    gx = 1;
    p = &gx;
    *p = 2;
    res[18] = gx;                      /* 2: the store through p is seen */
    res[19] = !gp + (q == 0);          /* 0 */
    return 0;
}
