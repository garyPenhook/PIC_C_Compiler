// results: fail:2 count:2 done:2
// expect: fail=0 done=1
// std: c23
// no-oracle
// C23 7.26.5: `memchr`, `strchr`, `strpbrk`, `strrchr` and `strstr` give a pointer to a plain object for a plain one and to
// `const` for a `const` one.
#include <string.h>
#include "conf.h"

static char buf[12] = "hello world";
static const char rom[] = "flash text";
static int calls;
static char *pick(void) { calls++; return buf; }

int main(void)
{
    char *p;
    const char *q;
    void *v;
    const void *cv;
    char *(*fp)(const char *, int);

    p = strchr(buf, 'w');                       /* no cast: the result is char * */
    CHECK(p == buf + 6);
    *p = 'W';
    CHECK(buf[6] == 'W');
    p = strrchr(buf, 'o');
    CHECK(p == buf + 7);
    p = strpbrk(buf, "xlW");
    CHECK(p == buf + 2);
    p = strstr(buf, "lo");
    CHECK(p == buf + 3);
    v = memchr(buf, 'o', 11);
    CHECK(v == buf + 4);
    p = strstr(buf, "zz");
    CHECK(p == 0);

    q = strchr(rom, 't');                       /* const in, const out */
    CHECK(q == rom + 6);
    q = strstr(rom, "text");
    CHECK(q == rom + 6);
    q = strrchr(rom, 'a');
    CHECK(q == rom + 2);
    q = strpbrk(rom, "xe");
    CHECK(q == rom + 7);
    cv = memchr(rom, 's', 10);
    CHECK(cv == rom + 3);
    q = strchr((const char *)buf, 'h');
    CHECK(q == buf);

    CHECK(_Generic(strchr(buf, 'h'), char *: 1, default: 0));
    CHECK(_Generic(strchr(rom, 'h'), const char *: 1, default: 0));
    CHECK(_Generic(memchr(buf, 'h', 1), void *: 1, default: 0));
    CHECK(_Generic(memchr(rom, 'h', 1), const void *: 1, default: 0));

    p = strchr(pick(), 'e');                    /* the argument is evaluated once */
    CHECK(p == buf + 1 && calls == 1);

    p = (strchr)(buf, 'd');                     /* the function itself is still there */
    CHECK(p == 0 || p == buf + 10);
    fp = 0;
    (void)fp;

    done = 1;
    return 0;
}
