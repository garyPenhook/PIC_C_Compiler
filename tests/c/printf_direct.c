// results: ok:1 length:1 done:1
// expect: ok=1 length=62 done=1
/* A program with `printf` alone, none of whose counts is used: the text goes straight to `putch`. */
#include <stdio.h>
#include <string.h>
volatile unsigned int u16[] = {0u,1u,9u,10u,11u,99u,100u,101u,999u,1000u,1001u,9999u,10000u,10001u,40960u,65535u,15u,16u,255u,256u,4095u,7u,42u,12345u};
volatile int s16[] = {0,-1,1,-9,-10,-100,-1000,-10000,32767,-32767,-32767-1};
volatile unsigned long u32[] = {0ul,9ul,10ul,65535ul,65536ul,99999ul,100000ul,1000000ul,10000000ul,99999999ul,100000000ul,999999999ul,1000000000ul,4294967295ul,7ul};
volatile long s32[] = {0L,-1L,2147483647L,-2147483647L-1,-100000L};
volatile char ch = 'A';
const char *volatile word = "pic";
volatile unsigned char ok, length;
volatile unsigned char done;
static char out[96];
static unsigned char pos;

void putch(char c)
{
    if (pos < sizeof out - 1)
        out[pos++] = c;
}

int main(void)
{
    printf("%u,", u16[15]);
    printf("%d,", s16[10]);
    printf("%lu,", u32[13]);
    printf("%ld,", s32[3]);
    printf("%04X,", u16[1]);
    printf("%02u:", u16[2]);
    printf("%c%s", ch, word);
    printf("[%5u|%-4d]", u16[3], s16[3]);
    printf("\r\n");
    length = pos;
    ok = strcmp(out, "65535,-32768,4294967295,-2147483648,0001,09:Apic[   10|-9  ]\r\n") == 0;
    done = 1;
    return 0;
}
