// results: fail:2 count:2 done:2
// expect: fail=0 done=1
// Flexible array members (C99 6.7.2.1p16): no part of the size, reached through a pointer into a larger buffer.
#include <stddef.h>
#include "conf.h"

struct msg {
    unsigned char len;
    int kind;
    unsigned char data[];
};
struct words {
    char tag;
    long v[];
};
union either { struct msg m; struct words w; };

unsigned char buf[16];
long wbuf[4];
const struct msg empty = { 3, 7 };

static unsigned sum(const struct msg *p)
{
    unsigned s = 0;
    for (unsigned char i = 0; i < p->len; i++)
        s += p->data[i];
    return s;
}

int main(void)
{
    struct msg *m = (struct msg *)buf;
    struct words *w = (struct words *)wbuf;
    struct msg copy;
    unsigned char i;

    CHECK(sizeof(struct msg) == 4 && offsetof(struct msg, data) == 4);
    CHECK(sizeof(struct words) == 2 && offsetof(struct words, v) == 2);
    CHECK(sizeof(union either) == 4);
    m->len = 4;
    m->kind = -2;
    for (i = 0; i < 4; i++)
        m->data[i] = 10 * (i + 1);
    CHECK(buf[0] == 4 && buf[4] == 10 && buf[7] == 40);
    CHECK(sum(m) == 100);
    CHECK(*(m->data + 2) == 30 && &m->data[1] == buf + 5);
    w->v[1] = 0x12345678L;
    w->v[0] = -1;
    CHECK(((unsigned char *)wbuf)[6] == 0x78 && ((unsigned char *)wbuf)[9] == 0x12 && w->v[1] == 0x12345678L);
    /* assignment copies the members before the array, and nothing of it */
    copy = *m;
    CHECK(copy.len == 4 && copy.kind == -2);
    CHECK(empty.len == 3 && empty.kind == 7);
    done = 1;
    return 0;
}
