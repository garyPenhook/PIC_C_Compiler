// results: res:80/4
// expect: res[0]=1 res[1]=0 res[2]=65 res[3]=97 res[4]=1 res[5]=1 res[6]=0 res[7]=123 res[8]=-45 res[9]=65536 res[10]=255 res[11]=-1000 res[12]=7 res[13]=4 res[14]=5 res[15]=1 res[16]=1 res[17]=2 res[18]=1 res[19]=1
// <ctype.h> and <stdlib.h>: classification, conversion both ways, sorting and searching with function pointers.
#include <ctype.h>
#include <stdlib.h>
#include <string.h>
volatile long res[20];
static char num[] = "-1000";

static int cmpint(const void *a, const void *b)
{
    int x = *(const int *)a, y = *(const int *)b;
    return x < y ? -1 : x > y;
}

int main(void)
{
    int a[6] = { 5, 2, 9, 1, 7, 3 };
    int key = 7;
    const int *f;
    char *end;
    res[0] = isdigit('7');
    res[1] = isdigit('x');
    res[2] = toupper('a');
    res[3] = tolower('A');
    res[4] = isalpha('q') && isupper('Q') && islower('q');
    res[5] = isspace('\t') && isxdigit('f') && ispunct('!');
    res[6] = isalnum('-');
    res[7] = atoi("  123abc");
    res[8] = atoi("-45");
    res[9] = atol("65536");
    res[10] = strtol("0xff", 0, 0);
    res[11] = strtol(num, &end, 10);               /* the end pointer is a data pointer: the text is in RAM */
    res[12] = *end == 0 ? 7 : 8;
    qsort(a, 6, sizeof a[0], cmpint);
    res[13] = a[0] + 3;                              /* 1 + 3 */
    res[14] = a[5] - 4;                              /* 9 - 4 */
    f = (const int *)bsearch(&key, a, 6, sizeof a[0], cmpint);
    res[15] = f == &a[4];
    key = 4;
    res[16] = bsearch(&key, a, 6, sizeof a[0], cmpint) == 0;
    res[17] = abs(-2);
    res[18] = labs(-100000L) == 100000L;
    srand(1);
    res[19] = rand() >= 0 && rand() <= RAND_MAX;
    return 0;
}
