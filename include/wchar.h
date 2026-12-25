/* <wchar.h> (C99 7.24) without streams: wide strings, conversion to and from bytes (the "C" locale: a byte is the wide
   character of the same value), numbers from wide text, `wcsftime` and `putwchar`. `wchar_t` is 32 bits, as in XC8.
   As in <string.h>, what a search returns is a `const` pointer. */
#ifndef _CPIC_WCHAR_H
#define _CPIC_WCHAR_H
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <stdio.h>
#include <errno.h>
#include <time.h>
#include <__wint.h>

typedef struct { unsigned char __unused; } mbstate_t;

static size_t wcslen(const wchar_t *s)
{
    size_t n = 0;
    while (s[n])
        n++;
    return n;
}

static wchar_t *wcscpy(wchar_t *d, const wchar_t *s)
{
    size_t i = 0;
    while ((d[i] = s[i]) != 0)
        i++;
    return d;
}

static wchar_t *wcsncpy(wchar_t *d, const wchar_t *s, size_t n)
{
    size_t i;
    for (i = 0; i < n && s[i]; i++)
        d[i] = s[i];
    for (; i < n; i++)
        d[i] = 0;
    return d;
}

static wchar_t *wcscat(wchar_t *d, const wchar_t *s)
{
    size_t n = 0, i = 0;
    while (d[n])
        n++;
    while ((d[n + i] = s[i]) != 0)
        i++;
    return d;
}

static wchar_t *wcsncat(wchar_t *d, const wchar_t *s, size_t n)
{
    size_t at = 0, i;
    while (d[at])
        at++;
    for (i = 0; i < n && s[i]; i++)
        d[at + i] = s[i];
    d[at + i] = 0;
    return d;
}

static wchar_t *wmemcpy(wchar_t *d, const wchar_t *s, size_t n)
{
    size_t i;
    for (i = 0; i < n; i++)
        d[i] = s[i];
    return d;
}

static wchar_t *wmemmove(wchar_t *d, const wchar_t *s, size_t n)
{
    size_t i;
    if (d <= s)
        for (i = 0; i < n; i++)
            d[i] = s[i];
    else
        for (i = n; i > 0; i--)
            d[i - 1] = s[i - 1];
    return d;
}

static wchar_t *wmemset(wchar_t *d, wchar_t c, size_t n)
{
    size_t i;
    for (i = 0; i < n; i++)
        d[i] = c;
    return d;
}

static int wmemcmp(const wchar_t *a, const wchar_t *b, size_t n)
{
    for (; n; n--, a++, b++)
        if (*a != *b)
            return *a < *b ? -1 : 1;
    return 0;
}

static int wcsncmp(const wchar_t *a, const wchar_t *b, size_t n)
{
    for (; n; n--, a++, b++) {
        if (*a != *b)
            return *a < *b ? -1 : 1;
        if (!*a)
            break;
    }
    return 0;
}

static int wcscmp(const wchar_t *a, const wchar_t *b) { return wcsncmp(a, b, (size_t)-1); }
static int wcscoll(const wchar_t *a, const wchar_t *b) { return wcscmp(a, b); }

static size_t wcsxfrm(wchar_t *d, const wchar_t *s, size_t n)
{
    size_t len = wcslen(s);
    if (len < n)
        wmemcpy(d, s, len + 1);
    return len;
}

static const wchar_t *wmemchr(const wchar_t *s, wchar_t c, size_t n)
{
    for (; n; n--, s++)
        if (*s == c)
            return s;
    return 0;
}

static const wchar_t *wcschr(const wchar_t *s, wchar_t c)
{
    for (;; s++) {
        if (*s == c)
            return s;
        if (!*s)
            return 0;
    }
}

static const wchar_t *wcsrchr(const wchar_t *s, wchar_t c)
{
    const wchar_t *last = 0;
    for (;; s++) {
        if (*s == c)
            last = s;
        if (!*s)
            return last;
    }
}

static size_t wcsspn(const wchar_t *s, const wchar_t *accept)
{
    size_t n = 0;
    while (s[n] && wcschr(accept, s[n]))
        n++;
    return n;
}

static size_t wcscspn(const wchar_t *s, const wchar_t *reject)
{
    size_t n = 0;
    while (s[n] && !wcschr(reject, s[n]))
        n++;
    return n;
}

static const wchar_t *wcspbrk(const wchar_t *s, const wchar_t *accept)
{
    s += wcscspn(s, accept);
    return *s ? s : 0;
}

static const wchar_t *wcsstr(const wchar_t *s, const wchar_t *find)
{
    size_t n = wcslen(find);
    if (!n)
        return s;
    for (; *s; s++)
        if (!wcsncmp(s, find, n))
            return s;
    return 0;
}

static wchar_t *wcstok(wchar_t *s, const wchar_t *delim, wchar_t **state)
{
    wchar_t *end;
    if (!s)
        s = *state;
    if (!s)
        return 0;
    s += wcsspn(s, delim);
    if (!*s) {
        *state = 0;
        return 0;
    }
    end = s + wcscspn(s, delim);
    if (*end) {
        *end = 0;
        *state = end + 1;
    } else {
        *state = 0;
    }
    return s;
}

/* -- bytes and wide characters ------------------------------------------------------------------------------------- */

static wint_t btowc(int c) { return c == EOF ? WEOF : (wint_t)(unsigned char)c; }
static int wctob(wint_t c) { return c < 256 ? (int)c : EOF; }
static int mbsinit(const mbstate_t *state) { (void)state; return 1; }

static size_t mbrtowc(wchar_t *out, const char *s, size_t n, mbstate_t *state)
{
    unsigned char c;
    (void)state;
    if (!s)
        return 0;
    if (!n)
        return (size_t)-2;
    c = (unsigned char)*s;
    if (out)
        *out = c;
    return c != 0;
}

static size_t mbrlen(const char *s, size_t n, mbstate_t *state) { return mbrtowc(0, s, n, state); }

static size_t wcrtomb(char *s, wchar_t c, mbstate_t *state)
{
    (void)state;
    if (!s)
        return 1;
    if (c < 0 || c > 255) {
        errno = EILSEQ;
        return (size_t)-1;
    }
    *s = (char)c;
    return 1;
}

static size_t mbsrtowcs(wchar_t *d, const char **src, size_t len, mbstate_t *state)
{
    const char *s = *src;
    size_t i;
    (void)state;
    for (i = 0; !d || i < len; i++) {
        if (d)
            d[i] = (unsigned char)s[i];
        if (!s[i]) {
            if (d)
                *src = 0;
            return i;
        }
    }
    *src = s + i;
    return i;
}

static size_t wcsrtombs(char *d, const wchar_t **src, size_t len, mbstate_t *state)
{
    const wchar_t *s = *src;
    size_t i;
    (void)state;
    for (i = 0; !d || i < len; i++) {
        if (s[i] < 0 || s[i] > 255) {
            if (d)
                *src = s + i;
            errno = EILSEQ;
            return (size_t)-1;
        }
        if (d)
            d[i] = (char)s[i];
        if (!s[i]) {
            if (d)
                *src = 0;
            return i;
        }
    }
    *src = s + i;
    return i;
}

/* -- numbers ------------------------------------------------------------------------------------------------------- */

/* The number is read from a copy in bytes: the white space in front of it, then up to 63 characters. Returns the white
   space that was skipped. */
static size_t __wcs_number(const wchar_t *s, char *out)
{
    size_t skip = 0;
    unsigned char i;
    while (s[skip] == ' ' || (s[skip] >= 9 && s[skip] <= 13))
        skip++;
    for (i = 0; i < 63 && s[skip + i] > 0 && s[skip + i] < 128; i++)
        out[i] = (char)s[skip + i];
    out[i] = 0;
    return skip;
}

/* where the number ended, in the wide string (a null pointer when that is in program memory, as for `strtol`) */
static void __wcs_end(wchar_t **end, const wchar_t *s, size_t skip, const char *text, const char *stop)
{
    if (end)
        *end = ((unsigned long)s & 0x800000UL) ? (wchar_t *)(stop == text ? s : s + skip + (stop - text)) : (wchar_t *)0;
}

#define __WCSTO(name, type, call)                                   \
    static type name(const wchar_t *s, wchar_t **end, int base)     \
    {                                                               \
        char text[64];                                              \
        const char *stop;                                           \
        size_t skip = __wcs_number(s, text);                        \
        type v = call(text, &stop, base);                           \
        __wcs_end(end, s, skip, text, stop);                        \
        return v;                                                   \
    }
__WCSTO(wcstol, long, __strtol_c)
__WCSTO(wcstoul, unsigned long, __strtoul_c)
__WCSTO(wcstoll, long long, __strtoll_c)
__WCSTO(wcstoull, unsigned long long, __strtoull_c)
#undef __WCSTO

static float wcstof(const wchar_t *s, wchar_t **end)
{
    char text[64];
    const char *stop;
    size_t skip = __wcs_number(s, text);
    float v = __strtod_c(text, &stop);
    __wcs_end(end, s, skip, text, stop);
    return v;
}
#define wcstod(s, end) ((double)wcstof(s, end))

/* -- output and time ----------------------------------------------------------------------------------------------- */

static wint_t putwchar(wchar_t c)
{
    if (c < 0 || c > 255) {
        errno = EILSEQ;
        return WEOF;
    }
    putchar((int)c);
    return (wint_t)c;
}

static size_t wcsftime(wchar_t *d, size_t max, const wchar_t *format, const struct tm *tp)
{
    size_t n = 0, got, i;
    char one[4], text[32];
    for (; *format; format++) {
        if (*format != '%') {
            if (n < max)
                d[n] = *format;
            n++;
            continue;
        }
        one[0] = '%';
        one[1] = (char)*++format;
        if (one[1] == 'E' || one[1] == 'O')
            one[1] = (char)*++format;
        if (!one[1])
            break;
        one[2] = 0;
        got = strftime(text, sizeof text, one, tp);
        for (i = 0; i < got; i++, n++)
            if (n < max)
                d[n] = (unsigned char)text[i];
    }
    if (n >= max)
        return 0;
    d[n] = 0;
    return n;
}
#endif
