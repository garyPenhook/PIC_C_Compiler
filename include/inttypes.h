/* <inttypes.h> (C99 7.8). The `SCN` macros are not provided: there is no `scanf`. */
#ifndef _CPIC_INTTYPES_H
#define _CPIC_INTTYPES_H
#if __STDC_VERSION__ >= 202311L
#define __STDC_VERSION_INTTYPES_H__ 202311L
#endif
#include <stdint.h>
#include <stddef.h>
#include <__strtoll.h>

#define PRId8 "d"
#define PRIdLEAST8 "d"
#define PRIdFAST8 "d"
#define PRId16 "d"
#define PRIdLEAST16 "d"
#define PRIdFAST16 "d"
#define PRId32 "ld"
#define PRIdLEAST32 "ld"
#define PRIdFAST32 "ld"
#define PRId64 "lld"
#define PRIdLEAST64 "lld"
#define PRIdFAST64 "lld"
#define PRIdMAX "jd"
#define PRIdPTR "d"
#define PRIi8 "i"
#define PRIiLEAST8 "i"
#define PRIiFAST8 "i"
#define PRIi16 "i"
#define PRIiLEAST16 "i"
#define PRIiFAST16 "i"
#define PRIi32 "li"
#define PRIiLEAST32 "li"
#define PRIiFAST32 "li"
#define PRIi64 "lli"
#define PRIiLEAST64 "lli"
#define PRIiFAST64 "lli"
#define PRIiMAX "ji"
#define PRIiPTR "i"
#define PRIo8 "o"
#define PRIoLEAST8 "o"
#define PRIoFAST8 "o"
#define PRIo16 "o"
#define PRIoLEAST16 "o"
#define PRIoFAST16 "o"
#define PRIo32 "lo"
#define PRIoLEAST32 "lo"
#define PRIoFAST32 "lo"
#define PRIo64 "llo"
#define PRIoLEAST64 "llo"
#define PRIoFAST64 "llo"
#define PRIoMAX "jo"
#define PRIoPTR "o"
#define PRIu8 "u"
#define PRIuLEAST8 "u"
#define PRIuFAST8 "u"
#define PRIu16 "u"
#define PRIuLEAST16 "u"
#define PRIuFAST16 "u"
#define PRIu32 "lu"
#define PRIuLEAST32 "lu"
#define PRIuFAST32 "lu"
#define PRIu64 "llu"
#define PRIuLEAST64 "llu"
#define PRIuFAST64 "llu"
#define PRIuMAX "ju"
#define PRIuPTR "u"
#define PRIx8 "x"
#define PRIxLEAST8 "x"
#define PRIxFAST8 "x"
#define PRIx16 "x"
#define PRIxLEAST16 "x"
#define PRIxFAST16 "x"
#define PRIx32 "lx"
#define PRIxLEAST32 "lx"
#define PRIxFAST32 "lx"
#define PRIx64 "llx"
#define PRIxLEAST64 "llx"
#define PRIxFAST64 "llx"
#define PRIxMAX "jx"
#define PRIxPTR "x"
#define PRIX8 "X"
#define PRIXLEAST8 "X"
#define PRIXFAST8 "X"
#define PRIX16 "X"
#define PRIXLEAST16 "X"
#define PRIXFAST16 "X"
#define PRIX32 "lX"
#define PRIXLEAST32 "lX"
#define PRIXFAST32 "lX"
#define PRIX64 "llX"
#define PRIXLEAST64 "llX"
#define PRIXFAST64 "llX"
#define PRIXMAX "jX"
#define PRIXPTR "X"

typedef struct { intmax_t quot; intmax_t rem; } imaxdiv_t;

static intmax_t imaxabs(intmax_t x) { return x < 0 ? -x : x; }

static imaxdiv_t imaxdiv(intmax_t n, intmax_t d)
{
    imaxdiv_t r;
    r.quot = n / d;
    r.rem = n % d;
    return r;
}

/* `intmax_t` is `long long` */
static intmax_t strtoimax(const char *s, char **end, int base)
{
    const char *e;
    intmax_t v = __strtoll_c(s, &e, base);
    if (end)
        *end = __str_data(e);
    return v;
}

static uintmax_t strtoumax(const char *s, char **end, int base)
{
    const char *e;
    uintmax_t v = __strtoull_c(s, &e, base);
    if (end)
        *end = __str_data(e);
    return v;
}

#define strtoimax(s, end, base) _Generic((end), const char **: __strtoll_c, default: strtoimax)((s), (end), (base))
#define strtoumax(s, end, base) _Generic((end), const char **: __strtoull_c, default: strtoumax)((s), (end), (base))
#endif
