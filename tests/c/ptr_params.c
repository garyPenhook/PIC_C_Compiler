// results: res:24/4
// expect: res[0]=7 res[1]=7 res[2]=7 res[3]=1 res[4]=5 res[5]=1
// Regression: the back end's copy and parameter coalescing did not rename accesses made through a pointer variable,
// so a pointer parameter copied to a local (`b = base`) or handed on to the one routine that calls (`strtoul(s, end, ...)`)
// was read but never set, and the stores went to the wrong address.
volatile long res[6];
static char text[] = "-1000";

static void fill(void *base, unsigned size)
{
    unsigned char *b = (unsigned char *)base;
    unsigned k;
    for (k = 0; k < size; k++)
        b[k] = 7;
}

static unsigned inner(const char *s, char **end)
{
    unsigned n = 0;
    while (*s == '-')
        s++;
    for (; *s >= '0' && *s <= '9'; s++)
        n++;
    if (end)
        *end = (char *)s;
    return n;
}

static unsigned outer(const char *s, char **end)
{
    unsigned v = inner(s, end);
    return v + 1;
}

int main(void)
{
    unsigned char a[3] = { 1, 2, 3 };
    char *e = 0;
    fill(a, 3);
    res[0] = a[0];
    res[1] = a[1];
    res[2] = a[2];
    res[3] = outer(text, &e) - 4;
    res[4] = e - text;
    res[5] = *e == 0;
    return 0;
}
