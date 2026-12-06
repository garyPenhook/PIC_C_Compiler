// A large program for the PIC18F27Q10: sixteen independent pieces of firmware-style work (checksums, hashes, sorting, matrix
// arithmetic, number conversion, encoding, a frame parser, a queue, 32-bit division loops, a sine table), each leaving one
// 32-bit result in res[]. benchmarks/bench.bas is the same program in Basil; both must leave the same results (the host
// build, `cc -DHOST benchmarks/bench.c`, prints the expected ones).
//
// Only unsigned integers of 8, 16 and 32 bits are used, with the width of every operation written out, so that the
// answer does not depend on the compiler's promotion rules.
#include <stdint.h>
#ifdef HOST
#include <stdio.h>
#endif

typedef uint8_t u8;
typedef uint16_t u16;
typedef uint32_t u32;

volatile u32 res[16];

static u8 buf[256];
static u16 w[64];
static u32 seed = 2463534242UL;

/* ---- the sine table: 255 * sin(90 degrees * i / 64), i = 0..64, in program memory ---- */
static const u8 sinq[65] = {
    0, 6, 13, 19, 25, 31, 37, 44, 50, 56, 62, 68, 74, 80, 86, 92, 98, 103, 109, 115,
    120, 126, 131, 136, 142, 147, 152, 157, 162, 167, 171, 176, 180, 185, 189, 193, 197, 201, 205, 208,
    212, 215, 219, 222, 225, 228, 231, 233, 236, 238, 240, 242, 244, 246, 247, 249, 250, 251, 252, 253,
    254, 254, 255, 255, 255
};

/* ---- the base64 alphabet, in program memory ---- */
static const u8 b64[64] = {
    65, 66, 67, 68, 69, 70, 71, 72, 73, 74, 75, 76, 77, 78, 79, 80,
    81, 82, 83, 84, 85, 86, 87, 88, 89, 90, 97, 98, 99, 100, 101, 102,
    103, 104, 105, 106, 107, 108, 109, 110, 111, 112, 113, 114, 115, 116, 117, 118,
    119, 120, 121, 122, 48, 49, 50, 51, 52, 53, 54, 55, 56, 57, 43, 47
};

/* the pattern the text search looks for: "abca" */
static const u8 pat[4] = { 97, 98, 99, 97 };

static u32 rnd(void)
{
    u32 x = seed;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    seed = x;
    return x;
}

static void fill(u8 *p, u16 n)
{
    u16 i;
    for (i = 0; i < n; i++)
        p[i] = (u8)(rnd() >> 11);
}

/* 1. CRC-16/CCITT, table driven */
static u16 crct[256];

static void crc16_init(void)
{
    u16 i, c;
    u8 j;
    for (i = 0; i < 256; i++) {
        c = (u16)(i << 8);
        for (j = 0; j < 8; j++) {
            if (c & 0x8000)
                c = (u16)((c << 1) ^ 0x1021);
            else
                c = (u16)(c << 1);
        }
        crct[i] = c;
    }
}

static u16 crc16(u8 *p, u16 n)
{
    u16 c = 0xFFFF, i;
    for (i = 0; i < n; i++)
        c = (u16)((c << 8) ^ crct[(u8)((c >> 8) ^ p[i])]);
    return c;
}

/* 2. CRC-32, bit by bit */
static u32 crc32(u8 *p, u16 n)
{
    u32 c = 0xFFFFFFFFUL;
    u16 i;
    u8 j;
    for (i = 0; i < n; i++) {
        c ^= p[i];
        for (j = 0; j < 8; j++) {
            if (c & 1)
                c = (c >> 1) ^ 0xEDB88320UL;
            else
                c >>= 1;
        }
    }
    return ~c;
}

/* 3. FNV-1a, 32 bits */
static u32 fnv1a(u8 *p, u16 n)
{
    u32 h = 2166136261UL;
    u16 i;
    for (i = 0; i < n; i++) {
        h ^= p[i];
        h *= 16777619UL;
    }
    return h;
}

/* 4. Adler-32 */
static u32 adler32(u8 *p, u16 n)
{
    u32 a = 1, b = 0;
    u16 i;
    for (i = 0; i < n; i++) {
        a = (a + p[i]) % 65521UL;
        b = (b + a) % 65521UL;
    }
    return (b << 16) | a;
}

/* 5. integer square root of 32-bit values */
static u16 isqrt(u32 x)
{
    u32 r = 0, bit = 1UL << 30;
    while (bit > x)
        bit >>= 2;
    while (bit) {
        if (x >= r + bit) {
            x -= r + bit;
            r = (r >> 1) + bit;
        } else
            r >>= 1;
        bit >>= 2;
    }
    return (u16)r;
}

/* 6. insertion sort and Shell sort of 16-bit values */
static void insertion(u8 n)
{
    u8 i, j;
    u16 v;
    for (i = 1; i < n; i++) {
        v = w[i];
        j = i;
        while (j > 0 && w[j - 1] > v) {
            w[j] = w[j - 1];
            j--;
        }
        w[j] = v;
    }
}

static void shell(u8 n)
{
    static const u8 gaps[4] = { 40, 13, 4, 1 };
    u8 g, i, j, gap;
    u16 v;
    for (g = 0; g < 4; g++) {
        gap = gaps[g];
        for (i = gap; i < n; i++) {
            v = w[i];
            j = i;
            while (j >= gap && w[j - gap] > v) {
                w[j] = w[j - gap];
                j -= gap;
            }
            w[j] = v;
        }
    }
}

static u32 sorted_sum(u8 n)
{
    u32 s = 0;
    u8 i, ok = 1;
    for (i = 0; i < n; i++) {
        s += (u32)w[i] * (u32)(i + 1);
        if (i > 0 && w[i - 1] > w[i])
            ok = 0;
    }
    return s ^ (ok ? 0UL : 0xFFFFFFFFUL);
}

/* 7. 6 x 6 matrix product, 16-bit elements, 32-bit sums */
static u16 ma[36], mb[36];
static u32 mc[36];

static u32 matrix(void)
{
    u8 i, j, k;
    u32 acc, x = 0;
    for (i = 0; i < 36; i++) {
        ma[i] = (u16)(rnd() >> 24);
        mb[i] = (u16)(rnd() >> 24);
    }
    for (i = 0; i < 6; i++)
        for (j = 0; j < 6; j++) {
            acc = 0;
            for (k = 0; k < 6; k++)
                acc += (u32)ma[i * 6 + k] * (u32)mb[k * 6 + j];
            mc[i * 6 + j] = acc;
        }
    for (i = 0; i < 36; i++)
        x = (x << 1 | x >> 31) ^ mc[i];
    return x;
}

/* 8. decimal conversion both ways */
static u8 txt[12];

static u8 u32toa(u32 v, u8 *out)
{
    u8 n = 0, i, tmp[10];
    do {
        tmp[n] = (u8)(v % 10) + 48;
        n++;
        v /= 10;
    } while (v);
    for (i = 0; i < n; i++)
        out[i] = tmp[n - 1 - i];
    out[n] = 0;
    return n;
}

static u32 atou32(u8 *s)
{
    u32 v = 0;
    u8 i = 0;
    while (s[i]) {
        v = v * 10 + (u32)(s[i] - 48);
        i++;
    }
    return v;
}

static u32 decimal(void)
{
    u8 k, n, i;
    u32 v, sum = 0;
    for (k = 0; k < 24; k++) {
        v = rnd() >> (k % 20);
        n = u32toa(v, txt);
        for (i = 0; i < n; i++)
            sum += txt[i];
        if (atou32(txt) != v)
            sum += 1000000UL;
        sum += n;
    }
    return sum;
}

/* 9. base64 of 63 bytes */
static u8 b64out[88];

static u32 base64(void)
{
    u8 i, o = 0;
    u32 a, s = 0;
    fill(buf, 63);
    for (i = 0; i < 63; i += 3) {
        a = ((u32)buf[i] << 16) | ((u32)buf[i + 1] << 8) | buf[i + 2];
        b64out[o++] = b64[(u8)(a >> 18) & 63];
        b64out[o++] = b64[(u8)(a >> 12) & 63];
        b64out[o++] = b64[(u8)(a >> 6) & 63];
        b64out[o++] = b64[(u8)a & 63];
    }
    for (i = 0; i < o; i++)
        s += (u32)b64out[i] * (u32)(i + 1);
    return s;
}

/* 10. sieve of Eratosthenes up to 400 */
static u8 flags[400];

static u16 sieve(void)
{
    u16 i, j, count = 0;
    for (i = 0; i < 400; i++)
        flags[i] = 1;
    for (i = 2; i < 400; i++) {
        if (flags[i]) {
            count++;
            for (j = i + i; j < 400; j += i)
                flags[j] = 0;
        }
    }
    return count;
}

/* 11. bit twiddling on 16-bit words */
static u32 bits(void)
{
    u8 i, j;
    u16 x, r, c;
    u32 s = 0;
    for (i = 0; i < 64; i++) {
        x = (u16)(rnd() >> 16);
        c = 0;
        r = 0;
        for (j = 0; j < 16; j++) {
            if (x & (u16)(1 << j))
                c++;
            r = (u16)(r << 1);
            if (x & (u16)(1 << j))
                r |= 1;
        }
        s += (u16)(c + r + (u16)((x << 3) | (x >> 13)));
        s ^= (u32)x << (i & 7);
    }
    return s;
}

/* 12. a frame parser: 0xA5, length, type, payload, CRC-8 of length, type and payload */
static u8 crc8(u8 c, u8 b)
{
    u8 j;
    c ^= b;
    for (j = 0; j < 8; j++) {
        if (c & 0x80)
            c = (u8)((c << 1) ^ 0x07);
        else
            c = (u8)(c << 1);
    }
    return c;
}

static u8 stream[128];

static u16 build_stream(void)
{
    u8 f, i, len, type, c;
    u16 n = 0;
    for (f = 0; f < 10; f++) {
        len = (u8)(1 + (f & 3));
        type = (u8)(f & 3);
        stream[n++] = 0xA5;
        stream[n++] = len;
        stream[n++] = type;
        c = crc8(crc8(0, len), type);
        for (i = 0; i < len; i++) {
            stream[n] = (u8)(rnd() >> 20);
            c = crc8(c, stream[n]);
            n++;
        }
        if (f == 6)
            c ^= 0x55;
        stream[n++] = c;
    }
    return n;
}

static u32 parse(u16 n)
{
    u8 state = 0, len = 0, type = 0, got = 0, c = 0, b, good = 0, bad = 0, mx = 0;
    u16 i, acc_add = 0, acc_xor = 0, cnt = 0;
    u8 pay[4];
    for (i = 0; i < n; i++) {
        b = stream[i];
        switch (state) {
        case 0:
            if (b == 0xA5)
                state = 1;
            break;
        case 1:
            len = b;
            c = crc8(0, b);
            state = (len >= 1 && len <= 4) ? 2 : 0;
            break;
        case 2:
            type = b;
            c = crc8(c, b);
            got = 0;
            state = 3;
            break;
        case 3:
            pay[got] = b;
            c = crc8(c, b);
            got++;
            if (got == len)
                state = 4;
            break;
        default:
            if (b == c) {
                good++;
                switch (type) {
                case 0:
                    acc_add += pay[0];
                    break;
                case 1:
                    acc_xor ^= (u16)(pay[0] | (u16)pay[1] << 8);
                    break;
                case 2:
                    cnt += len;
                    break;
                default:
                    if (pay[0] > mx)
                        mx = pay[0];
                    break;
                }
            } else
                bad++;
            state = 0;
            break;
        }
    }
    return ((u32)good << 24) | ((u32)bad << 16) | (u16)(acc_add + acc_xor + cnt + mx);
}

/* 13. a ring buffer */
typedef struct {
    u8 data[16];
    u8 head, tail, count;
} queue_t;

static queue_t q;

static u8 push(queue_t *p, u8 v)
{
    if (p->count == 16)
        return 0;
    p->data[p->head] = v;
    p->head = (u8)((p->head + 1) & 15);
    p->count++;
    return 1;
}

static u8 pop(queue_t *p, u8 *v)
{
    if (p->count == 0)
        return 0;
    *v = p->data[p->tail];
    p->tail = (u8)((p->tail + 1) & 15);
    p->count--;
    return 1;
}

static u32 ring(void)
{
    u16 i;
    u8 v, r;
    u32 s = 0;
    q.head = q.tail = q.count = 0;
    for (i = 0; i < 300; i++) {
        r = (u8)(rnd() >> 16);
        if (r & 1) {
            if (!push(&q, r))
                s += 7;
        } else if (pop(&q, &v))
            s += (u32)v * (u32)(i & 15);
        else
            s += 3;
    }
    return s + q.count;
}

/* 14. 32-bit division: the Collatz walk and Euclid's algorithm */
static u32 divloop(void)
{
    u32 n, steps, total = 0, a, b, t;
    u8 k;
    for (k = 1; k <= 40; k++) {
        n = k;
        steps = 0;
        while (n != 1) {
            if (n % 2 == 0)
                n /= 2;
            else
                n = 3 * n + 1;
            steps++;
        }
        total += steps;
    }
    for (k = 0; k < 40; k++) {
        a = rnd() >> 16;
        b = (rnd() >> 16) | 1;
        while (b) {
            t = a % b;
            a = b;
            b = t;
        }
        total += a;
    }
    return total;
}

/* 15. a sine from the table, interpolated, over a full turn of 1024 steps */
static u16 sin_mag(u16 a)
{
    u16 r = a & 255, v;
    u8 i, f, nx;
    if ((a >> 8) & 1)
        r = 256 - r;
    i = (u8)(r >> 2);
    f = (u8)(r & 3);
    nx = (i < 64) ? sinq[i + 1] : sinq[64];
    v = (u16)sinq[i] * 4 + (u16)(nx - sinq[i]) * f;
    return v;
}

static u32 sine(void)
{
    u16 a;
    u32 pos = 0, neg = 0;
    for (a = 0; a < 1024; a += 5) {
        if ((a >> 9) & 1)
            neg += sin_mag(a);
        else
            pos += sin_mag(a);
    }
    return pos + neg * 3;
}

/* 16. count the places a four-byte pattern occurs in 200 bytes of text */
static u32 search(void)
{
    u16 i;
    u8 j, ok;
    u32 hits = 0, first = 0;
    for (i = 0; i < 200; i++)
        buf[i] = (u8)(97 + (rnd() >> 24) % 3);
    for (i = 0; i + 4 <= 200; i++) {
        ok = 1;
        for (j = 0; j < 4; j++)
            if (buf[i + j] != pat[j]) {
                ok = 0;
                break;
            }
        if (ok) {
            if (!hits)
                first = i;
            hits++;
        }
    }
    return (hits << 16) | first;
}

int main(void)
{
    u8 i;
    u16 n;
    u32 s;

    crc16_init();
    fill(buf, 200);
    res[0] = crc16(buf, 200);
    res[1] = crc32(buf, 128);
    res[2] = fnv1a(buf, 200);
    res[3] = adler32(buf, 200);

    s = 0;
    for (i = 0; i < 40; i++)
        s += isqrt(rnd());
    res[4] = s;

    for (i = 0; i < 48; i++)
        w[i] = (u16)rnd();
    insertion(48);
    s = sorted_sum(48);
    for (i = 0; i < 64; i++)
        w[i] = (u16)(rnd() >> 3);
    shell(64);
    res[5] = s ^ sorted_sum(64);

    res[6] = matrix();
    res[7] = decimal();
    res[8] = base64();
    res[9] = sieve();
    res[10] = bits();
    n = build_stream();
    res[11] = parse(n);
    res[12] = ring();
    res[13] = divloop();
    res[14] = sine();
    res[15] = search();

#ifdef HOST
    for (i = 0; i < 16; i++)
        printf("res[%u] = %lu (0x%08lX)\n", i, (unsigned long)res[i], (unsigned long)res[i]);
#endif
    return 0;
}
