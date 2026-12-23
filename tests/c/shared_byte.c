// results: r:4 done:1
// expect: r=4953 done=1
// The parameters of two routines that never run at once may share a byte of RAM: a value handed from one to the other through a local is
// then where it is wanted already, and its store has to stay though nothing reads it under that name.
#include <stdint.h>

volatile uint32_t r;
volatile uint8_t done;
volatile uint8_t vs = 73;
static uint8_t t[8];

static void mix(uint16_t x) { r = (r << 5 | r >> 27) ^ x; }
static uint16_t f0(uint16_t p)
{
    uint16_t l = (uint16_t)p;
    uint8_t i;
    for (i = 0; i < 4; i++) p = (uint16_t)((uint16_t)l + (uint16_t)t[5]);
    return (uint16_t)p;
}
static void f1(uint32_t p, uint8_t m)
{
    uint16_t l = (uint16_t)p;
    l = f0((uint16_t)((uint16_t)p ^ 4660U));
    mix((uint16_t)l);
}

int main(void)
{
    f1((uint16_t)(vs * 5U), 0);
    done = 1;
    return 0;
}
