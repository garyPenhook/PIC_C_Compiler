// results: res:48/2
// expect: res[0]=8 res[1]=11603 res[2]=2 res[3]=1455 res[4]=4 res[5]=39303 res[6]=5 res[7]=51 res[8]=2 res[9]=1207 res[10]=31 res[11]=38 res[12]=65502 res[13]=64946 res[14]=159 res[15]=440 res[16]=60531 res[17]=65535 res[18]=38 res[19]=105 res[20]=5495 res[21]=18 res[22]=7 res[23]=684
// The value of an assignment through a pointer is the value stored, converted to the type of the object: it is read from
// where it was made, not back through the pointer, which may have been stepped since or be changed by the store itself.
#include <stdint.h>
#include <stdbool.h>
volatile uint16_t res[24];
struct node { struct node *next; uint8_t v; };
struct node nodes[3];
uint8_t a[16], b[16] = { 3, 1, 4, 1, 5, 9, 2, 6, 0, 8, 7 };
uint16_t wa[8], wb[8] = { 300, 2, 0x100, 0xFF00, 7, 0, 9 };
int8_t sa[4];
int32_t la[3];
bool flags[3];
volatile uint8_t in = 5;

static uint16_t sum(const uint8_t *p, uint8_t n) { uint16_t s = 0; while (n--) s = s * 3 + *p++; return s; }
uint8_t copy(uint8_t *d, const uint8_t *s) { uint8_t n = 0; while ((*d++ = *s++)) n++; return n; }
uint8_t copy_xor(uint8_t *d, const uint8_t *s, uint8_t k) { uint8_t n = 0; while ((*d++ = *s++ ^ k)) n++; return n; }
uint8_t copy_pre(uint8_t *d, const uint8_t *s) { uint8_t n = 0; while ((*++d = *++s) != 9) n++; return n; }
uint8_t copy_words(uint16_t *d, const uint16_t *s) { uint8_t n = 0; while ((*d++ = *s++)) n++; return n; }
uint8_t copy_low(uint8_t *d, const uint16_t *s) { uint8_t n = 0; while ((*d++ = *s++)) n++; return n; }
uint16_t total(uint8_t *d, const uint8_t *s, uint8_t n) { uint16_t t = 0; while (n--) t += (*d++ = *s++); return t; }
void chain(uint8_t *d, uint8_t *e, uint8_t v) { *d++ = *e++ = v + 250; *d++ = *e++ = v; *d = *e = 1; }
int16_t narrow(int8_t *d, int16_t v) { int16_t r = (*d++ = v); r += (*d++ = v + 100); return r + (*d = -v); }
uint16_t update(uint8_t *d, uint8_t v) { uint16_t r = (*d++ += v); r = r * 2 + (*d++ ^= v); r = r * 2 + (*d-- <<= 1); return r + (*d |= 0x80); }
int32_t wide(int32_t *d, int16_t v) { int32_t r = (*d++ = v); return r + (*d++ = (int32_t)v * 1000); }
uint8_t truth(bool *d, uint16_t v) { uint8_t r = (*d++ = v); r = r * 2 + (*d++ = v & 1); return r * 2 + (*d = !v); }
// the store changes the pointer it goes through
uint8_t unlink_next(struct node *p) { struct node *q = (p->next = p->next->next); return q->v; }
uint8_t self(struct node **pp) { struct node **w = pp; return (*w++ = &nodes[2])->v; }
// the source is the byte just stored
uint8_t smear(uint8_t *p, uint8_t n) { uint8_t r = 0; const uint8_t *s = p++; while (n--) r += (*p++ = *s++); return r; }
uint8_t hold(volatile uint8_t *d, uint8_t v) { uint8_t r = (*d++ = v + 1); return r + (*d = r); }
uint8_t stop(uint8_t *d, const uint8_t *s, uint8_t n) { while (n && (*d++ = *s++)) n--; return n; }

int main(void)
{
    uint8_t v = in, i = 0;
    int32_t l;
    struct node *np = &nodes[0];
    res[i++] = copy(a, b); res[i++] = sum(a, 10);
    res[i++] = copy_xor(a + 1, b, v - 1); res[i++] = sum(a, 6);
    res[i++] = copy_pre(a + 2, b); res[i++] = sum(a, 9);
    res[i++] = copy_words(wa, wb); res[i++] = wa[0] + wa[3] + wa[4] + wa[5];
    res[i++] = copy_low(a, wb); res[i++] = sum(a, 4);
    res[i++] = total(a, b, v + 3);
    chain(a, a + 8, v + 1); res[i++] = sum(a, 3) + sum(a + 8, 3);
    res[i++] = narrow(sa, 0x17F - v); res[i++] = sa[0] + sa[1] * 3 + sa[2] * 5;
    res[i++] = update(a, v); res[i++] = sum(a, 3);
    l = wide(la, -v); res[i++] = l; res[i++] = l >> 16;
    res[i++] = truth(flags, 0x100) * 8 + truth(flags, v);
    nodes[0].next = &nodes[1]; nodes[1].next = &nodes[2]; nodes[2].v = v + 30; nodes[1].v = 9;
    res[i] = unlink_next(nodes); res[i] += self(&np); res[i++] += np->v;
    a[0] = v; res[i] = smear(a, 6); res[i++] += sum(a, 7);
    res[i] = hold(a, v); res[i++] += a[1];
    res[i] = stop(a, b, 4) * 256; res[i++] += stop(a, b + 4, 11); res[i++] = sum(a, 5);
    return 0;
}
