// results: res:96/4 cast:8/4
// expect: res[0]=4 res[1]=5 res[2]=99 res[3]=101 res[4]=300 res[5]=400 res[6]=100 res[7]=10 res[8]=3 res[9]=99 res[10]=121 res[11]=1 res[12]=1 res[13]=30 res[14]=101 res[15]=5 res[16]=111 res[17]=5 res[18]=-1 res[19]=0 res[20]=114 res[21]=30 res[22]=3 res[23]=20 cast[0]=20 cast[1]=1
// oracle-skip: cast
// Generic pointers (`const T *`, 24 bits): string literals and constant tables in program memory read through the same
// pointer type as objects in data memory. `cast` (an address through an integer) is cpic's own rule, which XC8 does not share.
volatile long res[24];
volatile long cast[2];
const unsigned char key[4] = { 1, 2, 3, 4 };
const unsigned char greeting[6] = { 'H', 'e', 'l', 'l', 'o', 0 };
const int table[4] = { 100, 200, 300, 400 };
unsigned char ram[4] = { 10, 20, 30, 40 };
static const char *sp = "hello";
static const char *names[3] = { "one", "three", 0 };
static unsigned char *dptrs[2] = { ram, ram + 2 };
static const unsigned char *mixed[2] = { key, ram + 1 };
unsigned char copy[6];

static void *my_memcpy(void *d, const void *s, unsigned n)
{
    unsigned char *dp = d;
    const unsigned char *sp = s;
    while (n--)
        *dp++ = *sp++;
    return d;
}

static int my_strcmp(const char *a, const char *b)
{
    while (*a && *a == *b) {
        a++;
        b++;
    }
    return (unsigned char)*a - (unsigned char)*b;
}

static unsigned len(const char *s)
{
    unsigned n = 0;
    while (*s++)
        n++;
    return n;
}

static unsigned sum(const unsigned char *p, unsigned char n)
{
    unsigned s = 0;
    while (n--)
        s += *p++;
    return s;
}

int main(void)
{
    const char *s = "abcde";
    const char *s2;
    const int *tp = table;
    const int *np = 0;
    unsigned char *d = 0;
    const unsigned char *g;
    const unsigned char *r = &ram[2];

    res[0] = len("abcd");
    res[1] = len((const char *)greeting);
    res[2] = s[2];
    res[3] = *(s + 4);
    res[4] = tp[2];
    res[5] = *(tp + 3);
    res[6] = sum(ram, 4);
    res[7] = sum(key, 4);
    s2 = s + 3;
    res[8] = s2 - s;
    res[9] = 2[s];
    res[10] = "xyz"[1];
    res[11] = np == 0;
    g = d;
    res[12] = g == 0;
    res[13] = *r;
    res[14] = sp[1];
    res[15] = len(sp);
    cast[0] = *(const unsigned char *)(unsigned)&ram[1];
    cast[1] = *(const volatile unsigned char *)(unsigned)&ram[3] == 40;
    my_memcpy(copy, greeting, 6);
    res[16] = copy[4];
    res[17] = len((const char *)copy);
    res[18] = my_strcmp("abc", "abd");
    res[19] = my_strcmp(names[1], "three");
    res[20] = names[1][2];
    res[21] = *dptrs[1];
    res[22] = mixed[0][2];
    res[23] = mixed[1][0];
    return 0;
}
