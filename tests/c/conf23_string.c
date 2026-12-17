// results: fail:2 count:2 done:2
// expect: fail=0 done=1
// std: c23
// no-oracle
// `memccpy` (C23 7.26.2.2) and `memset_explicit` (7.26.6.2), which a freestanding implementation must have.
#include <string.h>
#include "conf.h"

int main(void)
{
    char d[8];
    char key[6] = {1, 2, 3, 4, 5, 6};
    void *r;

    memset(d, 'x', sizeof d);
    r = memccpy(d, "abcdef", 'c', 6);
    CHECK(r == d + 3 && d[0] == 'a' && d[2] == 'c' && d[3] == 'x');

    memset(d, 'x', sizeof d);
    r = memccpy(d, "abcdef", 'z', 4);          /* not found within n: n bytes copied, null */
    CHECK(r == 0 && d[3] == 'd' && d[4] == 'x');

    memset(d, 'x', sizeof d);
    r = memccpy(d, "abc", 'a', 3);             /* found in the first byte */
    CHECK(r == d + 1 && d[0] == 'a' && d[1] == 'x');

    memset(d, 'x', sizeof d);
    r = memccpy(d, "abc", 'c', 0);             /* n of 0 copies nothing */
    CHECK(r == 0 && d[0] == 'x');

    memset(d, 'x', sizeof d);
    r = memccpy(d, "ab\0cd", 0, 5);            /* the terminator is copied and found */
    CHECK(r == d + 3 && d[2] == 0 && d[3] == 'x');

    memset(d, 'x', sizeof d);
    r = memccpy(d, "a\xffz", 0x1ff, 3);        /* c is converted to unsigned char: 0xff */
    CHECK(r == d + 2 && (unsigned char)d[1] == 0xff);

    memset_explicit(key, 0, sizeof key);
    CHECK(key[0] == 0 && key[5] == 0);
    memset_explicit(key + 1, 0x1a5, 3);        /* converted to unsigned char: 0xa5 */
    CHECK(key[0] == 0 && (unsigned char)key[1] == 0xa5 && (unsigned char)key[3] == 0xa5 && key[4] == 0);
    memset_explicit(key, 7, 0);
    CHECK(key[0] == 0);
    {
        char tmp[4] = {9, 9, 9, 9};            /* a local wiped and then not read: the stores stay */
        memset_explicit(tmp, 0, sizeof tmp);
    }

    done = 1;
    return 0;
}
