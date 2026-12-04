// results: res:80/4
// expect: res[0]=5 res[1]=0 res[2]=1 res[3]=1 res[4]=4 res[5]=7 res[6]=9 res[7]=1 res[8]=1 res[9]=2 res[10]=65 res[11]=1 res[12]=1 res[13]=0 res[14]=0 res[15]=4
// <string.h>: copy, compare, search; sources in RAM and in program memory.
#include <string.h>
volatile long res[20];
static char buf[24];
static char buf2[24];
static const char flash[] = "flash text";

int main(void)
{
    char *p;
    res[0] = strlen("hello");
    strcpy(buf, "hello");
    res[1] = strcmp(buf, "hello");
    res[2] = strcmp("abd", "abc");
    res[3] = strcmp("abc", "abd") < 0;
    res[4] = strncmp("abcdef", "abcxyz", 4) == 0 ? 3 : 4;
    strcat(buf, " world");
    res[5] = strlen(buf) - 4;                     /* 11 - 4 */
    memset(buf2, 'x', 8);
    buf2[8] = 0;
    res[6] = strlen(buf2) + 1;
    res[7] = memcmp(buf, "hello", 5) == 0;
    p = (char *)strchr(buf, 'w');
    res[8] = p - buf - 5;
    res[9] = (char *)strstr(buf, "lo") - buf - 1;
    strncpy(buf2, flash, 4);
    res[10] = buf2[0] - 'f' + 65;
    res[11] = memchr(buf, 'o', 11) == buf + 4;
    res[12] = strrchr(buf, 'o') == buf + 7;
    memcpy(buf2, buf, 12);
    res[13] = strcmp(buf2, buf);
    memmove(buf + 2, buf, 5);                     /* overlapping, forward */
    res[14] = strncmp(buf, "hehello", 7);
    res[15] = strlen(flash) - 6;
    return 0;
}
