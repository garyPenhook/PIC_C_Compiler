// results: fail:2 count:2 done:2
// expect: fail=0 count=15 done=1
// Pointers among variable arguments (ADR 0006): every object pointer goes as a generic pointer, and va_arg of a data
// pointer converts it back, so a data pointer read as a pointer to const, and the reverse, both reach the object.
// An argument of an odd size (a generic pointer) is followed by words: on the dsPIC33,
// which reads a word only at an even address, each argument takes a whole number of words.
#include <stdarg.h>
#include "conf.h"

char buf[4] = "xyz";
static const char rom[] = "klm";

static void ram_pointers(int n, ...)
{
    va_list ap;
    const char *g;
    char *d;
    void *v;
    char **pp;
    int k;
    va_start(ap, n);
    g = va_arg(ap, const char *);       /* passed a data pointer */
    d = va_arg(ap, char *);
    k = va_arg(ap, int);                /* the next argument is still found after a converted one */
    v = va_arg(ap, void *);
    pp = va_arg(ap, char **);
    va_end(ap);
    CHECK(g[1] == 'y');
    CHECK(d[2] == 'z');
    CHECK(k == 7);
    CHECK(*(char *)v == 'x');
    CHECK(**pp == 'x');
    d[0] = 'w';                         /* written through the converted pointer */
}

static char first(int n, ...)
{
    va_list ap;
    const char *g;
    va_start(ap, n);
    g = va_arg(ap, const char *);
    va_end(ap);
    return g ? g[0] : 0;
}

static int after_odd(int n, ...)
{
    va_list ap;
    const char *g, *h;
    int x, y;
    va_start(ap, n);
    g = va_arg(ap, const char *);
    x = va_arg(ap, int);
    h = va_arg(ap, const char *);
    y = va_arg(ap, int);
    va_end(ap);
    return g[0] == 'r' && h[1] == 'l' ? x + y : -1;
}

static char *same(int n, ...)
{
    va_list ap;
    char *d;
    va_start(ap, n);
    d = va_arg(ap, char *);
    va_end(ap);
    return d;
}

int main(void)
{
    char *b = buf;
    char *nul = 0;
    ram_pointers(0, buf, buf, 7, buf, &b);
    CHECK(buf[0] == 'w');
    CHECK(first(0, rom) == 'k');        /* program memory */
    CHECK(first(0, "q") == 'q');
    CHECK(first(0, buf) == 'w');        /* data memory */
    CHECK(first(0, nul) == 0);          /* a null data pointer stays null */
    CHECK(same(0, b + 1) == buf + 1);   /* a data pointer comes back as it went */
    CHECK(same(0, nul) == 0);
    CHECK(after_odd(0, "r", 1000, rom, 234) == 1234);
    CHECK(after_odd(0, rom, -5, rom, 5) == -1);         /* rom[0] is 'k' */
    CHECK(after_odd(0, "r", 1, buf, 2) == -1);          /* buf[1] is 'y' */
    done = 1;
    return 0;
}
