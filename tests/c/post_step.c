// results: fail:2 count:2 done:2
// expect: fail=0 count=11 done=1
// The value `x++` and `x--` have before the step (`while (n--)`, `*p++`), a `?:` of `?:` cut to a byte, and fields of a
// structure reached through a pointer one after another, where FSR0 is stepped and not loaded again.
#include "conf.h"

struct rec { unsigned int tick; int temp; unsigned char mode; unsigned char pad[3]; unsigned int tail; };

static struct rec recs[4];
static unsigned char bytes[6] = { 1, 2, 3, 4, 5, 6 };
static unsigned char out[6];
volatile int vi = -5;
volatile unsigned char vk = 2;

static unsigned int sum(const unsigned char *p, unsigned char n)
{
    unsigned int s = 0;
    while (n--)
        s = (s << 1) ^ *p++;
    return s;
}

static void copy(unsigned char *d, const unsigned char *s, unsigned char n)
{
    while (n--)
        *d++ = *s++;
}

static unsigned char clamp(int x)
{
    return x < 0 ? 0 : x > 255 ? 255 : (unsigned char)x;
}

static void put(struct rec *r, unsigned int t, int v, unsigned char m)
{
    r->tick = t;
    r->temp = v;
    r->mode = m;
    r->tail = t + 1;
}

static unsigned int get(const struct rec *r)
{
    return r->tick + r->temp + r->mode + r->tail;
}

static struct rec *cur;
static struct rec **volatile where;

// `cur` is changed through a pointer to it between two fields: the second goes where it then points.
static void redirect(unsigned int t)
{
    struct rec **pp = where;
    cur->tick = t;
    *pp = &recs[1];
    cur->temp = 7;
}

static void redirect_local(struct rec *r, unsigned int t)
{
    struct rec **pp = &r;
    r->tick = t;
    *pp = &recs[0];
    r->temp = 8;
}

int main(void)
{
    unsigned char n = 3, k = vk, hits = 0;
    const unsigned char *p = bytes;
    CHECK(sum(bytes, 6) == 4 && sum(bytes, 0) == 0);
    copy(out, bytes, 6);
    CHECK(out[0] == 1 && out[5] == 6 && sum(out, 6) == 4);
    while (n--)
        hits += *p++;
    CHECK(hits == 6 && n == 255 && p == bytes + 3);
    if (k-- != 2)
        hits = 0;
    CHECK(k == 1 && hits == 6);
    CHECK(clamp(vi) == 0 && clamp(vi + 300) == 255 && clamp(vi + 105) == 100);
    put(&recs[vk], 1000, -7, 9);
    put(&recs[vk + 1], 0x1234, 0x0102, 3);
    CHECK(get(&recs[2]) == 1000 - 7 + 9 + 1001);
    CHECK(get(&recs[vk + 1]) == 0x1234 + 0x0102 + 3 + 0x1235);
    CHECK(recs[2].tick == 1000 && recs[2].temp == -7 && recs[2].mode == 9 && recs[2].tail == 1001);
    CHECK(recs[3].tick == 0x1234 && recs[3].temp == 0x0102 && recs[3].mode == 3 && recs[3].tail == 0x1235 && recs[1].tail == 0);
    cur = &recs[0];
    where = &cur;
    redirect(55);
    CHECK(recs[0].tick == 55 && recs[0].temp == 0 && recs[1].temp == 7);
    redirect_local(&recs[3], 66);
    CHECK(recs[3].tick == 66 && recs[3].temp == 0x0102 && recs[0].temp == 8);
    done = 1;
    return 0;
}
