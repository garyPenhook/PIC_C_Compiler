// results: out:64/1 n:12/2
// expect: n[0]=6 n[1]=11 n[2]=9 n[3]=3 n[4]=16 n[5]=5 out[0]=110 out[2]=45
#include <stdio.h>
volatile char out[64];
volatile int n[6];
static unsigned char pos;
void putch(char c) { if (pos < 63) out[pos++] = c; }
static char buf[40];
int main(void)
{
    n[0] = printf("n=%d\n", -42) ;
    n[1] = printf("%5u|%-4d|", 77u, 5);
    n[2] = sprintf(buf, "%x%X%c", 0xbeef, 0xBEEF, '!');
    n[3] = sprintf(buf, "%s", "abc");
    n[4] = printf("%05d %lu %s%%", 123, 100000ul, "ok");
    n[5] = printf("hello");
    return 0;
}
