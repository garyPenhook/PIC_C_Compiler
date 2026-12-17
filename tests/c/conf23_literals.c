// results: fail:2 count:2 done:2
// expect: fail=0 done=1
// std: c23
// no-oracle
// A storage class in a compound literal (C23 6.5.3.6, Modern C 13.2): a `static` one is one object that keeps its value
// from visit to visit, and one in file scope is static anyway. The target's own compiler is no oracle for C23.
#include "conf.h"

struct S { int a, b; };

static int *const counter = &(static int){ 100 };
static struct S *const shared = &(static struct S){ .b = 5 };

static int bump(void)
{
    int *p = &(static int){ 10 };
    return ++*p;
}

static int fresh(void)
{
    int *p = &(int){ 10 };
    return ++*p;
}

static int same_object(int k)
{
    static int *seen;
    int *p = &(static int){ 0 };
    if (k == 0)
        seen = p;
    return seen == p;
}

int main(void)
{
    CHECK(bump() == 11);
    CHECK(bump() == 12);
    CHECK(bump() == 13);
    CHECK(fresh() == 11);
    CHECK(fresh() == 11);
    CHECK(++*counter == 101 && ++*counter == 102);
    shared->a += 3;
    CHECK(shared->a == 3 && shared->b == 5);
    CHECK(same_object(0) && same_object(1));
    for (int i = 0; i < 3; i++) {
        int *q = (static int[]){ 7, 8, 9 };
        CHECK(q[i] == 7 + i);
        q[0] += 1;
    }
    CHECK(((static int[]){ 7, 8, 9 })[0] == 7);
    CHECK((register int){ 4 } == 4);
    done = 1;
    return 0;
}
