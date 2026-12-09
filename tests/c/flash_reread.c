// results: r:16/1 n:4/2
// expect: r[0]=5 r[1]=104 r[2]=101 r[3]=108 r[4]=108 r[5]=111 r[6]=101 r[7]=108 r[8]=1 r[9]=2 r[10]=3 r[11]=104 r[12]=101 r[13]=101 r[14]=1 r[15]=0
// expect: n[0]=532 n[1]=2
// A byte of program memory tested and then read again through the same pointer reads once; reads of a pointer that moved
// in between, or a second pointer, still read what is there.
volatile unsigned char r[16];
volatile unsigned int n[1 + 1];
volatile unsigned char sink;

static unsigned int count(const char *s)
{
    unsigned int t = 0;
    while (*s) t += (unsigned char)*s++;
    return t;
}

static unsigned char len(const char *s)
{
    unsigned char k = 0;
    while (*s++) k++;
    return k;
}

static void both(const char *s, unsigned char *o)
{
    unsigned char a, b;
    a = (unsigned char)*s;
    s++;
    b = (unsigned char)*s;          /* the next byte, not the same one */
    o[0] = a;
    o[1] = b;
}

static unsigned char again(const char *s, const char *t)
{
    unsigned char a = (unsigned char)*s;
    unsigned char b = (unsigned char)*t;     /* another pointer: its own byte */
    return (unsigned char)(a == b);
}

int main(void)
{
    const char *w = "hello";
    unsigned char i = 0;
    r[0] = len(w);
    while (*w) { r[1 + i] = (unsigned char)*w++; i++; }   /* test, then read and step */
    both("el", (unsigned char *)&r[6]);
    {
        const char *q = "abc";
        const char *p = q;
        r[8] = (unsigned char)(*q++ - 'a' + 1);
        r[9] = (unsigned char)(*q++ - 'a' + 1);
        r[10] = (unsigned char)(*p - 'a' + 3);         /* p still at the start */
    }
    both("he", (unsigned char *)&r[11]);
    r[13] = (unsigned char)"hello"[1];
    r[14] = again("a", "a");
    r[15] = again("a", "b");
    n[0] = count("hello");
    n[1] = count("hi") - count("h") - 103;   /* 209 - 104 - 103 */
    return 0;
}
