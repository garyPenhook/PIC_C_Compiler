// results: r1:1 r2:1 r3:1 r4:1 done:1
// expect: r1=13 r2=13 r3=9 r4=7 done=1
// A constant table that holds addresses of variables may be read through a pointer that has lost its `const` (C99 6.7.3p5 forbids
// only writing it): such a table has to be where a data pointer reaches it.
#include <stdint.h>

struct it { uint8_t *v; uint8_t max; };
static uint8_t a = 7, b = 9;
static const struct it items[] = { { &a, 3 }, { &b, 4 } };
static uint8_t *const spots[] = { &a, &b };
volatile uint8_t r1, r2, r3, r4, i = 1, done;

static uint8_t get(struct it *p) { return *p->v + p->max; }
static uint8_t any(const void *q) { struct it *p = (struct it *)q; return *p->v + p->max; }
static uint8_t third(uint8_t **pp) { return **pp; }

int main(void)
{
    const struct it *p = &items[i];
    uint8_t *const *s = &spots[i];
    r1 = get((struct it *)p);
    r2 = any(&items[i]);
    r3 = third((uint8_t **)s);
    r4 = third((uint8_t **)&spots[0]);
    done = 1;
    return 0;
}
