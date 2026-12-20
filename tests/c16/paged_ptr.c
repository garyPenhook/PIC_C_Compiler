// results: r:24/4 ticks:1 done:1
// expect: r[0]=1061601378 r[1]=9 r[2]=4294964276 r[3]=656905 r[4]=76 r[5]=8421376 ticks=3 done=1
// no-oracle
// A PIC16 program of more than two pages that uses pointers, a jump table, signed 32-bit division and an interrupt routine
// that calls a routine on another page: the page bits are followed through all of them. NAMED adds a pointer to a port
// register by its name, which changes nothing. With any of the others a pointer may reach PCLATH, so every call selects
// its page.
#include <cpic.h>
volatile unsigned long r[6];
volatile unsigned int sum;
volatile unsigned char ticks, done;
unsigned char buf[8];
volatile unsigned char seen;
volatile unsigned int where = 0x0C;
typedef struct { unsigned char regs[12], port; } bank_t;
#if defined NAMED
volatile unsigned char *p = &PORTA;
#define LOOK *p
#elif defined CORE
volatile unsigned char *p = &PCLATH;
#define LOOK *p
#elif defined SHADOW
volatile unsigned char *p = &PCLATH_SHAD;
#define LOOK *p
#elif defined NUMBER
volatile unsigned char *p = (volatile unsigned char *)0x0C;
#define LOOK *p
#elif defined CAST
#define LOOK *(volatile unsigned char *)where
#elif defined PEEK
#define LOOK ((volatile unsigned char *)0)[where]
#elif defined SUM
#define LOOK *((volatile unsigned char *)0 + where)
#elif defined FIXED
#define LOOK ((volatile unsigned char *)0)[12]
#elif defined OVERLAY
#define LOOK ((volatile bank_t *)0)->port
#elif defined PUN
union { unsigned int n; volatile unsigned char *p; } u;
#define LOOK (u.n = where, *u.p)
#else
#define LOOK 0
#endif

/* bulk: each statement is different, so that the compiler cannot share them */
volatile unsigned char v[16];
#define S1(n) v[(n) & 15] ^= (unsigned char)((n) * 167u + ((n) >> 4) * 59u + 1u);
#define S4(n) S1(n) S1((n) + 1) S1((n) + 2) S1((n) + 3)
#define S16(n) S4(n) S4((n) + 4) S4((n) + 8) S4((n) + 12)
#define S64(n) S16(n) S16((n) + 16) S16((n) + 32) S16((n) + 48)
#define S256(n) S64(n) S64((n) + 64) S64((n) + 128) S64((n) + 192)

/* called from the interrupt routine and, as a copy, from the main line */
static void note(unsigned char *p, unsigned char n) { unsigned char i; for (i = 0; i < n; i++) p[i] += 1; }

static void first(void) { S256(0) S256(256) S256(512) S256(768) }

static long scale(long a, long b) { return a / b + a % b; }

static unsigned int pick(unsigned char k, unsigned char *p)
{
    switch (k) {
    case 0: note(p, 1); return 11;
    case 1: note(p, 2); return 22;
    case 2: sum += 3; return 33;
    case 3: return (unsigned int)scale(-70001L, 7);
    case 4: p[7] = 9; return 55;
    case 5: note(p, 8); return 66;
    case 6: return p[0];
    default: return 1;
    }
}

static unsigned char isr_buf[2];
void __interrupt() isr(void)
{
    if (PIE0bits.TMR0IE && PIR0bits.TMR0IF) {
        PIR0bits.TMR0IF = 0;
        note(isr_buf, 2);
        ticks = isr_buf[1];
    }
}

static void second(void) { S256(1024) S256(1280) S256(1536) S256(1792) }

int main(void)
{
    unsigned char k, j;
    unsigned long h = 0;
    PIE0bits.TMR0IE = 1;
    INTCONbits.GIE = 1;
    first();
    for (j = 0; j < 3; j++)
        for (k = 0; k < 9; k++) {
            if (k == 4)
                PIR0bits.TMR0IF = 1;            /* an interrupt among the calls */
            h = h * 31 + pick(k, buf);
        }
    second();
    INTCONbits.GIE = 0;
    r[0] = h;
    r[1] = sum;
    r[2] = (unsigned long)scale(100000L, -33);
    r[3] = buf[0] + 256UL * buf[1] + 65536UL * buf[7];
    r[4] = pick(5, buf);
    r[4] += pick(6, buf);
    r[5] = v[0] + 256UL * v[7] + 65536UL * v[15];
    seen = LOOK;
    done = 1;
    return 0;
}
