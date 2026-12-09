// results: r:8/1 n:12/2
// expect: r[0]=3 r[1]=1 r[2]=0 r[3]=0 r[4]=2 r[5]=3 r[6]=1 r[7]=1
// expect: n[0]=21 n[1]=35 n[2]=70 n[3]=84 n[4]=900 n[5]=3000
// A pointer to `const char` that only ever holds RAM addresses keeps two bytes; `P[k]` is read as a place of its own, a
// flag made for `a && b[k]` is two nested tests, and a multiplication by 3, 5, 10 or 12 is shifts and an add. Comparing
// or subtracting such pointers needs the whole address.
volatile unsigned char r[8];
volatile unsigned int n[6];
volatile unsigned char x;
volatile unsigned int v;
static char buf[8];
static char buf2[8];

static unsigned char span(const char *s, unsigned char len)
{
    unsigned char k = 0;
    while (k < len && s[k] != 0) k++;
    return k;
}

static unsigned char same(const char *a, const char *b, unsigned char len)
{
    unsigned char k = 0;
    while (k < len && a[k] == b[k]) k++;
    if (k == len && b[k] == '\0') return 1;
    return 0;
}

static unsigned char count(const char *s, char c)
{
    unsigned char t = 0;
    while (*s) {
        if (*s == c) t++;
        s++;
    }
    return t;
}

static unsigned char dist(const char *a, const char *b) { return (unsigned char)(b - a); }
static unsigned char below(const char *a, const char *b) { return (unsigned char)(a < b); }

int main(void)
{
    unsigned char xl;
    unsigned int vl;
    buf[0] = 'a'; buf[1] = 'b'; buf[2] = 'c'; buf[3] = 0;
    buf2[0] = 'a'; buf2[1] = 'b'; buf2[2] = 'c'; buf2[3] = 'a'; buf2[4] = 'b'; buf2[5] = 0;
    x = 7;
    v = 300;
    r[0] = span(buf, 8);
    r[1] = same(buf, "abc", 3);
    r[2] = same(buf, "abd", 3);
    r[3] = same(buf, "abcd", 3);
    r[4] = count(buf2, 'a');
    r[5] = dist(buf, buf + 3);
    r[6] = below(buf, buf + 3);
    r[7] = same("abc", "abc", 3);
    xl = x;
    vl = v;
    n[0] = (unsigned int)xl * 3;
    n[1] = (unsigned int)xl * 5;
    n[2] = (unsigned int)xl * 10;
    n[3] = (unsigned int)xl * 12;
    n[4] = vl * 3;
    n[5] = vl * 10;
    return 0;
}
