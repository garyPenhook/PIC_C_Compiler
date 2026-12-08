// results: r:64/2
// expect: r[0]=99 r[1]=97 r[2]=98 r[3]=114 r[4]=105 r[5]=100 r[6]=122 r[7]=110 r[8]=101 r[9]=1 r[10]=121 r[11]=113 r[12]=1 r[13]=119 r[14]=107 r[15]=3 r[16]=3 r[17]=100 r[18]=99 r[19]=101 r[20]=98 r[21]=342 r[22]=110 r[23]=104 r[24]=103 r[25]=1
// no-oracle
// A string literal is a `char` array in C, so it may be given to a `char *`: directly, moved along, or chosen by `?:`.
#include <stdarg.h>
#include <string.h>
volatile int r[32];
volatile int flag, one = 1;

static char *at_file = "mn";
static char *table[2] = { "no", "yes" };

static char first(char *s) { return s[0]; }
static char *doit(int f) { return 1 + (f ? "\0wrong\n" : "\0right\n"); }
static char *pick(int a, int b) { return a ? "q" : b ? "st" : 0; }

// the same among variable arguments, taken with `va_arg` of `char *`: here and through a list handed on
static int handed(va_list *ap) { char *s = va_arg(*ap, char *); return s[0]; }

static char *taken(int which, ...)
{
    va_list ap;
    char *s = 0;
    va_start(ap, which);
    while (which--)
        s = va_arg(ap, char *);
    va_end(ap);
    return s;
}

static int through(int n, ...)
{
    va_list ap;
    int t = 0;
    va_start(ap, n);
    while (n--)
        t += handed(&ap);
    va_end(ap);
    return t;
}

int main(void)
{
    char buf[3] = "zz";
    char *p = flag ? "ab" : "cd";
    char *q;
    r[0] = p[0];
    p = one ? "ab" : "cd";
    r[1] = p[0];
    r[2] = first(flag ? "a" : "b");
    q = doit(flag);
    r[3] = q[0];
    r[4] = q[1];
    q = "abcd" + one;
    r[5] = q[2];
    q = flag ? "x" : buf;                 /* one arm is data */
    r[6] = q[1];
    r[7] = at_file[1];
    r[8] = table[one][1];
    r[9] = pick(0, 0) == 0;
    q = "xy";
    q[0] = 'w';                           /* the copy is in RAM (C leaves writing a literal undefined) */
    r[10] = q[1];
    r[11] = pick(1, 0)[0];
    q = (char *)"cast";
    r[12] = strcmp(q, "cast") == 0;
    q = "xy";
    r[13] = q[0];                         /* the same literal, the same copy */
    q = one ? (flag ? "ij" : "kl") : "mn";
    r[14] = q[0];
    r[15] = (int)strlen(one ? "abc" : "de");
    {
        const char *end = "abc" + 3;
        q = "abc" + (end - "abc");        /* the difference is a number; one past the characters */
        r[16] = q[-3] == 'a' ? 3 : 0;
    }
    q = (one ? "abc" : "d") + 4;          /* one past the array */
    q -= 2;
    r[17] = q[-1] == 'b' ? 100 : 0;
    q = (flag ? "ab" : "cd") + 3;         /* one past, from the other arm */
    r[18] = q[-3];
    q = one + (flag ? "ab" : "de");       /* the count first */
    r[19] = q[0];
    q = one + "abc";
    r[20] = q[0];
    r[21] = through(3, "nn", flag ? "o" : "n", buf);              /* the first characters: n, n, z */
    r[22] = taken(1, "no")[0];
    q = taken(2, "gh", "gh" + one);
    r[23] = q[0];
    q = taken(1, one ? "gh" : buf);
    r[24] = q[0];
    q[0] = 'G';
    r[25] = taken(1, "gh")[0] == 'G';                           /* one copy, as for a `char *` */
    return 0;
}
