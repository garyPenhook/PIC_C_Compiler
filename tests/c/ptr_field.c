// results: res:16/2
// expect: res[0]=7 res[1]=4667 res[2]=18 res[3]=4692 res[4]=201 res[5]=5 res[6]=30 res[7]=2590
// `*p` and `p->field` through a pointer, with field offsets above 255: the pointer and the offset make the FSR.
#include <stdint.h>
struct s { uint8_t pad[300]; uint8_t a; uint16_t b; uint8_t c; };
static struct s v;
volatile uint16_t res[8];
static struct s w;

static void put(struct s *p, uint8_t x) {
    p->a = x;
    p->b = (uint16_t)(p->a + 0x1234);
    p->c = (uint8_t)(p->b >> 8);
}
static uint16_t sum(const struct s *p) { return (uint16_t)(p->a + p->b + p->c); }
static uint8_t bump(uint8_t *q) { *q = (uint8_t)(*q + 1); return *q; }

// The same field twice, and `*p` on both sides of one: each access must add the offset to the pointer once.
static void twice(struct s *p) {
    uint8_t *first = (uint8_t *)p;
    *first = 5;
    p->a = 10;
    p->a = (uint8_t)(p->a + p->a + p->a);
    p->b = (uint16_t)(*first + 0x0A00);
    p->b = (uint16_t)(p->b + p->b - p->b + p->a - *first);
    p->c = *first;
}
// Called through a volatile pointer, so that it is not inlined.
static void (*volatile fp)(struct s *) = twice;

int main(void) {
    uint8_t n = 200;
    put(&v, 7);
    res[0] = v.a;
    res[1] = v.b;
    res[2] = v.c;
    res[3] = sum(&v);
    res[4] = bump(&n);
    fp(&w);
    res[5] = w.c;
    res[6] = w.a;
    res[7] = w.b;
    return 0;
}
