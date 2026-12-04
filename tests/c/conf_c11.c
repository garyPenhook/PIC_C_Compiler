// results: fail:2 count:2 done:2
// expect: fail=0 done=1
// no-oracle (C11; XC8 is run as C99)
#include <iso646.h>
#include <stdalign.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdio.h>
#include <stdnoreturn.h>
#include "conf.h"
struct s { char tag; union { int i; char c[2]; }; _Static_assert(sizeof(int) == 2, "int"); } v;
typedef int T; typedef int T;
noreturn void stop(void) { for (;;) ; }
volatile max_align_t m; alignas(char) volatile int al;
int name_len(void) { return sizeof __func__; }
int main(void)
{
    bool b = true and not false;
    v.i = 0x0201;
    CHECK(v.c[0] == 1 && v.c[1] == 2);
    CHECK(b == 1 && alignof(long) == 1 && sizeof m == 1);
    CHECK(name_len() == 9);
    CHECK(_Generic(al, int: 1, default: 0) == 1);
    CHECK(offsetof(struct s, c[1]) == 2);
    CHECK((unsigned)&((struct s *)0x100)->c[1] == 0x102);
    { struct k { char a; const int c; const char t[4]; };
      _Static_assert(offsetof(struct k, c) == 1 && offsetof(struct k, t[2]) == 5 && offsetof(const struct k, t) == 3, "const members");
      static struct k at = {1, 2, "abc"}; const int *p = &at.c; const int *q = &((struct k *)&at)->c;
      CHECK(offsetof(struct k, t[3]) == 6 && *p == 2 && *q == 2); }
    CHECK(__STDC_VERSION__ == 201112L && __STDC_UTF_16__ == 1);
    if (!b) stop();
    done = 1;
    return 0;
}
