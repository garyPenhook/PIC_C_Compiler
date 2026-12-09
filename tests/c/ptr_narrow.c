// results: r:8/1 n:8/2
// expect: r[0]=121 r[1]=104 r[2]=255 r[3]=0 r[4]=5 r[5]=1 r[6]=97 r[7]=98
// expect: n[0]=294 n[1]=428 n[2]=394 n[3]=390
// Pointers that only ever hold program-memory addresses (string literals) are kept in two bytes on a part with at most
// 64 KB of program memory: indexing, stepping, comparing, subtracting, returning, two literals in one variable.
volatile unsigned char r[8];
volatile unsigned int n[4];
volatile unsigned char flag;

static unsigned char at(const char *s, unsigned char i) { return (unsigned char)s[i]; }

static unsigned int sum(const char *s)
{
    unsigned int t = 0;
    while (*s) t += (unsigned char)*s++;
    return t;
}

static unsigned int twice(const char *s) { return sum(s) + sum(s); }

static const char *skip(const char *s)
{
    while (*s == ' ') s++;
    return s;
}

static unsigned char cmp(const char *a, const char *b)
{
    while (*a && *a == *b) { a++; b++; }
    return (unsigned char)(*a - *b);
}

static unsigned char dist(const char *s, const char *e) { return (unsigned char)(e - s); }

int main(void)
{
    const char *p = "hello";
    const char *e = p;
    const char *q, *z;
    r[0] = at("xyz", 1);
    n[0] = sum("abc");
    q = skip("   hi");
    r[1] = (unsigned char)*q;
    r[2] = cmp("abc", "abd");
    r[3] = cmp("same", "same");
    while (*e) e++;
    r[4] = dist(p, e);
    r[5] = (unsigned char)(p < e);
    flag = 0;
    z = flag ? "bb" : "aa";
    r[6] = (unsigned char)*z;
    flag = 1;
    z = flag ? "bb" : "aa";
    r[7] = (unsigned char)*z;
    n[1] = sum(p + 1);
    n[2] = sum("ab") + sum("cd");
    n[3] = twice("ab");
    return 0;
}
