// results: r:8/1
// expect: r[0]=104 r[1]=101 r[2]=104 r[3]=101 r[4]=108 r[5]=108 r[6]=111 r[7]=111
// `memmove` of overlapping buffers, forward: the destination (a data pointer) lies above the source (a generic pointer),
// so the copy must run backwards. The two pointers are compared as the same kind (they were not once).
#include <string.h>
volatile unsigned char r[8];
char buf[24] = "hello world";
int main(void)
{
    memmove(buf + 2, buf, 5);
    for (unsigned char i = 0; i < 8; i++)
        r[i] = buf[i];
    return 0;
}
