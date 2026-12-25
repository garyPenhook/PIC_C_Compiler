// results: res:3/1
// expect: res[0]=1 res[1]=1 res[2]=1
// no-oracle
// A call through a function pointer of a type that is not the function's, which C leaves undefined: cpic calls nothing.
// The other compiler calls the function or refuses the program, so these values are cpic's own.
#include <stdarg.h>

volatile unsigned char res[3];
static volatile unsigned char wrong;

static void spoil(void) { wrong++; }
static void seti(int x) { wrong += (unsigned char)x; }
static int count(int n, ...) { wrong++; return n; }

typedef void (*anyfn)(void);
typedef int (*unop)(int);

int main(void)
{
    void (*wrongly)(int) = seti;
    anyfn other = (anyfn)spoil;

    wrongly(0);
    ((void (*)(int))other)(1);                 /* `spoil` takes nothing: not called */
    res[0] = (wrong == 0);
    ((unop)(anyfn)count)(1);                   /* variadic: not called through a type that is not */
    res[1] = (wrong == 0);
    res[2] = (count(3, 4) == 3 && wrong == 1);
    return 0;
}
