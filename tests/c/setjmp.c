// results: fail:2 count:2 done:2
// expect: fail=0 done=1
// no-oracle
// <setjmp.h>: back from a call several levels deep and out of a recursion, with what the routine had before `setjmp`
// still there, and the interrupted bank, pointer and stack state good enough to go on.
#include <setjmp.h>
#include "conf.h"

static jmp_buf top, inner;
static volatile unsigned char depth;
static unsigned int table[40];
static volatile unsigned char seen;

static void thrower(int code) { if (code) longjmp(top, code); seen++; }
static void middle(int code) { unsigned char pad[8]; unsigned char i; for (i = 0; i < 8; i++) pad[i] = i; thrower(code + pad[0]); seen += pad[7]; }
static void dive(unsigned char n) { if (n) { dive(n - 1); depth++; } else longjmp(top, 9); }
static unsigned int count_down(unsigned int n) { return n ? 1 + count_down(n - 1) : 0; }

static unsigned char jumps;

static void nested(void)
{
    volatile unsigned char again = 0;
    if (setjmp(inner) == 0) {
        longjmp(inner, 3);
    } else {
        again++;
    }
    CHECK(again == 1);
}

int main(void)
{
    unsigned int keep = 1234, other = 4321;
    unsigned char i;
    volatile unsigned char rounds = 0;
    int r;

    for (i = 0; i < 40; i++)
        table[i] = i * 7;
    r = setjmp(top);
    if (r == 0) {
        CHECK(jumps == 0);
        jumps = 1;
        middle(5);
        CHECK(0);
    } else if (r == 5) {
        /* `keep` was not changed after `setjmp`: it is what it was */
        CHECK(jumps == 1 && keep == 1234);
        jumps = 2;
        dive(30);
        CHECK(0);
    } else if (r == 9) {
        CHECK(jumps == 2 && depth == 0 && keep == 1234);
        CHECK(count_down(25) == 25);            /* the stack of recursive routines is where it was */
        jumps = 3;
        longjmp(top, 0);                        /* 0 comes back as 1 */
    } else {
        CHECK(r == 1 && jumps == 3);
    }
    {
        unsigned int sum = 0, mine = other + 1;
        for (i = 0; i < 40; i++)
            sum += table[i];
        CHECK(sum == 5460 && mine == 4322);
    }
    nested();
    if (setjmp(top) == 0) {
        rounds++;
        middle(0);
        CHECK(seen == 8);
        thrower(2);
    }
    CHECK(rounds == 1 && keep == 1234);
    CHECK(count_down(25) == 25);
    done = 1;
    return 0;
}
