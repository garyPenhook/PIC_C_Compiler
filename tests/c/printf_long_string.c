// results: r:24/2 done:1
// expect: r[0]=302 r[1]=88 r[2]=89 r[3]=256 r[4]=255 r[5]=302 r[6]=7 r[7]=32 r[8]=97 r[9]=7 r[10]=97 r[11]=32 done=1
// no-oracle
// `%s` with a string of 256 characters or more, and padding around short and long ones.
#include <stdio.h>
#include <string.h>
volatile int r[12];
volatile unsigned char done;
static char text[301], out[310];

static void fill(int n)
{
    memset(text, 'a', n);
    text[n] = 0;
}

int main(void)
{
    fill(300);
    r[0] = sprintf(out, "X%sY", text);
    r[1] = out[0];
    r[2] = out[301];
    fill(256);
    r[3] = sprintf(out, "%s", text);
    r[4] = sprintf(out, "%255s", "x");
    fill(300);
    r[5] = sprintf(out, "[%255s]", text);   /* longer than the width: no padding */
    r[6] = sprintf(out, "[%5s]", "ab") ;
    r[7] = out[1];
    fill(5);
    sprintf(out, "[%4s]", text);
    r[8] = out[1];
    r[9] = sprintf(out, "[%-5s]", "ab");
    r[10] = out[1];
    r[11] = out[4];
    done = 1;
    return 0;
}
