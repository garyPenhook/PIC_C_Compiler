// results: fail:2 count:2 done:2
// expect: fail=0 count=4 done=1
// Addresses of constant data passed as pointers, built at the width they are used at: string literals, pointers read from
// a constant table, and the address of a routine, with `*s++` walking both kinds of memory.
#include "conf.h"

static const char *const names[4] = { "rate", "gain", "mode", "trim" };
static char ram[5] = "data";
static unsigned int total, calls;
volatile unsigned char vi = 2;

static void add(char c)
{
    total = total * 3 + (unsigned char)c;
}

static void walk(const char *s)
{
    while (*s)
        add(*s++);
}

static unsigned int of(const char *s)
{
    total = 0;
    walk(s);
    return total;
}

static void twice(void)
{
    calls += 2;
}

static void run(void (*f)(void))
{
    f();
}

int main(void)
{
    unsigned char i = vi;
    CHECK(of("ok") == 'o' * 3 + 'k' && of("") == 0);
    CHECK(of(names[i]) == (('m' * 3 + 'o') * 3 + 'd') * 3 + 'e' && of(names[i + 1]) == of("trim"));
    CHECK(of(ram) == (('d' * 3 + 'a') * 3 + 't') * 3 + 'a');
    run(twice);
    CHECK(calls == 2);
    done = 1;
    return 0;
}
