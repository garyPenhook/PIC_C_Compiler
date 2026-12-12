// results: r:24/2
// expect: r[0]=3 r[1]=2 r[2]=44 r[3]=0 r[4]=3 r[5]=97 r[6]=98 r[7]=99 r[8]=1 r[9]=4 r[10]=3 r[11]=1
// The rest of <string.h>: strspn, strcspn, strpbrk, strtok, strcoll, strxfrm and strerror.
#include <string.h>
#include <errno.h>

volatile unsigned int r[12];

int main(void)
{
    char line[] = ",a,,b c,";
    char copy[8];
    char *t;
    unsigned char n = 0;
    r[0] = strspn("aabxa", "ab");
    r[1] = strcspn("xy,z", ";,");
    r[2] = *strpbrk("ab,cd", ";,");
    r[3] = strpbrk("abcd", ";,") != 0;
    for (t = strtok(line, ", "); t; t = strtok(0, ", ")) {
        r[5 + n] = t[0];
        n++;
    }
    r[4] = n;
    r[8] = strcoll("abd", "abc") > 0;
    r[9] = strxfrm(copy, "word", sizeof copy);
    r[10] = strxfrm(0, "abc", 0);
    r[11] = strcmp(strerror(EDOM), strerror(ERANGE)) != 0 && strerror(EDOM)[0] != 'u';
    return 0;
}
