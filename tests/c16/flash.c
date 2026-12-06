// results: r:12/2
// expect: r[0]=532 r[1]=10 r[2]=5 r[3]=1 r[4]=104 r[5]=3
// Constant data in program memory of the enhanced mid-range core: read through a pointer that may point to either
// memory (a generic pointer), through a table index, and by a string function; and a pointer to RAM and a pointer to
// flash compare apart.
#include <string.h>
volatile unsigned int r[6];
static const char tab[] = "hello";
static const unsigned char primes[8] = { 2, 3, 5, 7, 11, 13, 17, 19 };
static char ram[4] = { 1, 2, 3, 4 };

static int sum(const char *p, int n)
{
    int s = 0;
    while (n--)
        s += *p++;
    return s;
}

int main(void)
{
    const char *p = tab;
    r[0] = sum(tab, 5);                         /* 104 + 101 + 108 + 108 + 111 */
    r[1] = sum(ram, 4);
    r[2] = primes[2];
    r[3] = (p == tab) && (const char *)ram != tab;
    r[4] = (unsigned char)*p;
    r[5] = strlen("abc");
    return 0;
}
