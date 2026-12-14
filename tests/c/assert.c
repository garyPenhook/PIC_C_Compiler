// results: r:8/2 msg:48
// expect: r[0]=1 r[1]=1 r[2]=0 r[3]=1
// no-oracle
// no-halt
// <assert.h>: a true assertion and one under NDEBUG do nothing; a false one writes its message and stops the program.
#include <assert.h>

volatile int r[4];
volatile char msg[48];
static unsigned char n;
static const char want[] = "a.c:100: main: eight < 5 -- assertion failed\n";
static unsigned char wrong;

void putch(char c)
{
    if (c != want[n])
        wrong = 1;
    msg[n++] = c;
    if (n == sizeof want - 1 && !wrong)
        r[3] = 1;
}

static_assert(sizeof(int) == 2, "int");

#define NDEBUG
#include <assert.h>
static void off(volatile int *p) { assert(*p == 99); r[0] = 1; }
#undef NDEBUG
#include <assert.h>

volatile int eight = 8;

int main(void)
{
    off(&eight);
    assert(eight == 8);
    r[1] = n == 0;
#line 100 "a.c"
    assert(eight < 5);
    r[2] = 1;
    return 0;
}
