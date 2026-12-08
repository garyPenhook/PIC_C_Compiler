// no-oracle: the installed xc8-cc has no variable length arrays ("not supported for the current target")
// results: res:12/2
// expect: res[0]=100 res[1]=200 res[2]=200 res[3]=200 res[4]=7 res[5]=100
// A goto that ends the life of a variable length array gives it back: each loop here takes far more than the pool in all.
volatile int res[6];
volatile int in = 100;

// back to before the declaration, in the same block
static int back(int n)
{
    int k = 0, s = 0;
again:;
    char a[n];
    a[n - 1] = 1;
    s += a[n - 1];
    if (++k < 100) goto again;
    return s;
}

// back over two arrays, and back to between them: the first one stays as it is
static int between(int n)
{
    int k = 0, j, s = 0;
outer:;
    char a[n];
    a[0] = 1;
    j = 0;
inner:;
    char b[n];
    b[0] = a[0];
    s += b[0];
    if (++j < 20) goto inner;
    if (++k < 10) goto outer;
    return s;
}

// out of nested blocks, forward and back
static int out(int n)
{
    int k = 0, s = 0;
top:
    {
        char a[n];
        a[0] = 1;
        {
            char b[n];
            b[0] = a[0];
            s += b[0];
            if (++k < 100) goto next;
            goto done;
        }
    }
next:
    {
        char c[n];
        c[0] = 1;
        s += c[0];
        goto top;
    }
done:
    {
        char d[n * 2];                  // fits only if nothing above is still held
        d[n * 2 - 1] = 1;
        s += d[n * 2 - 1];
    }
    return s + 0;
}

// an array declared in a `for` ends with the loop
static int in_for(int n)
{
    int k, s = 0;
    for (k = 0; k < 100; k++)
        for (char a[n]; s < 2 * k + 2; s++)
            a[0] = 0;
    return s;
}

// each level of a recursion gives back only its own
static int rec(int depth, int n)
{
    int k = 0, s = 0;
again:;
    char a[n];
    a[0] = 1;
    if (depth) s += rec(depth - 1, n);
    s += a[0];
    if (++k < 2) goto again;
    return s;
}

int main(void)
{
    int n = in;
    char keep[n / 10];                  // in the pool below every array above: none of them may give it back
    keep[0] = 7;
    res[0] = back(n);
    res[1] = between(n);
    res[2] = out(n) - 0;
    res[3] = in_for(n);
    res[4] = keep[0];
    res[5] = rec(0, n) + rec(3, 40) * 3 + 8;
    return 0;
}
