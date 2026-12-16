// results: id:2 cfg:1 both:4 pair:2 sp:2 s1:1 s2:1 sm:1 s3:1 done:1
// expect: id=4660 cfg=159 both=2675446324 pair=30738 sp=4866 s1=86 s2=120 sm=120 s3=86 done=1
// oracle-skip: sm
// (XC8 v4.00 drops the member's offset in the static `&mid.b` and reads 0x12, the byte at `mid`, though it reads `mid.b`
// itself as 0x78)
// A `const` object placed with `__at` is in program memory (XC8 DS-50002737L 5.4.4.2), read with table reads: here the ID
// locations (200000h) and a configuration word (300004h; CONFIG3H, 300005h, on the K22) that `#pragma config` writes.
#include "parts.h"
#if defined(PART_K22)
#pragma config CONFIG3H = 0x9F
#define CONFIG_AT 0x300005
#pragma config IDLOC0 = 0x34, IDLOC1 = 0x12, IDLOC2 = 0x78, IDLOC3 = 0x56 /* a byte each */
#else
#pragma config WDTE = OFF
#define CONFIG_AT 0x300004
#pragma config IDLOC0 = 0x1234, IDLOC1 = 0x5678
#endif
extern const unsigned int idloc0 __at(0x200000);
extern const unsigned char idbytes[4] __at(0x200000);
extern const volatile unsigned char config3l __at(CONFIG_AT);
struct two { unsigned char a, b; };
extern const struct two __at(0x200001) mid;
/* the address of such an object is a constant, so it can initialise a static pointer */
static const unsigned int *pw = &idloc0;
static const unsigned char *const pb = &idbytes[3];
static const unsigned char *sm_p = &mid.b;
static const unsigned char *pd = idbytes + 3;     /* the array as a value: a constant too */
volatile unsigned int id, pair, sp;
volatile unsigned char s1, s2, sm, s3;
volatile unsigned char cfg, done;
volatile unsigned long both;

static unsigned char at(const unsigned char *p, unsigned char i) { return p[i]; }

int main(void)
{
    unsigned char i = 2;
    id = idloc0;
    cfg = config3l;
    both = ((unsigned long)cfg << 24) | ((unsigned long)idbytes[i] << 16) | ((unsigned long)at(idbytes, 1) << 8) | idbytes[0];
    pair = mid.a | (unsigned int)mid.b << 8;
    const unsigned char *pm = &mid.b;
    s1 = *pb; s2 = *pm; sm = *sm_p; s3 = *pd;
    sp = *pw + *pb + *pm;      /* 0x1234 + 0x56 + 0x78 */
    done = 1;
    return 0;
}
