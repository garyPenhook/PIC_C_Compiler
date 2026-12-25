/* <string.h> (C99 7.21), written in C and compiled with the program: a routine that is not called costs nothing.
   The source arguments are `const` pointers, which reach both RAM and program memory (ADR 0003). */
#ifndef _CPIC_STRING_H
#define _CPIC_STRING_H
#if __STDC_VERSION__ >= 202311L
#define __STDC_VERSION_STRING_H__ 202311L
#endif
#include <stddef.h>

/* The copies and the fill index the arguments: a call that passes the address of an object (and a constant size) then
   reaches the object directly, and the counter is a byte when the size is a constant below 256. */
static void *memcpy(void *d, const void *s, size_t n)
{
    size_t i;
    for (i = 0; i < n; i++)
        ((unsigned char *)d)[i] = ((const unsigned char *)s)[i];
    return d;
}

static void *memmove(void *d, const void *s, size_t n)
{
    size_t i;
    if ((unsigned char *)d <= (const unsigned char *)s) {
        for (i = 0; i < n; i++)
            ((unsigned char *)d)[i] = ((const unsigned char *)s)[i];
    } else {
        for (i = n; i > 0; i--)
            ((unsigned char *)d)[i - 1] = ((const unsigned char *)s)[i - 1];
    }
    return d;
}

static void *memset(void *d, int c, size_t n)
{
    size_t i;
    for (i = 0; i < n; i++)
        ((unsigned char *)d)[i] = (unsigned char)c;
    return d;
}

static int memcmp(const void *a, const void *b, size_t n)
{
    const unsigned char *ap = (const unsigned char *)a;
    const unsigned char *bp = (const unsigned char *)b;
    while (n--) {
        if (*ap != *bp)
            return *ap < *bp ? -1 : 1;
        ap++;
        bp++;
    }
    return 0;
}

static const void *memchr(const void *s, int c, size_t n)
{
    const unsigned char *sp = (const unsigned char *)s;
    while (n--) {
        if (*sp == (unsigned char)c)
            return sp;
        sp++;
    }
    return 0;
}

/* C23 7.26.2.2: copies up to `n` bytes, stopping after the first one equal to `c`; the result points just past it in the
   destination, or is null when `n` bytes held none. */
static void *memccpy(void *d, const void *s, int c, size_t n)
{
    size_t i;
    unsigned char uc = (unsigned char)c;
    for (i = 0; i < n; i++) {
        unsigned char b = ((const unsigned char *)s)[i];
        ((unsigned char *)d)[i] = b;
        if (b == uc)
            return (unsigned char *)d + i + 1;
    }
    return 0;
}

/* C23 7.26.6.2: memset whose stores are not removed as dead (a key or a password wiped before a buffer goes out of scope),
   so each goes through a volatile pointer. */
static void memset_explicit(void *d, int c, size_t n)
{
    volatile unsigned char *p = (volatile unsigned char *)d;
    size_t i;
    for (i = 0; i < n; i++)
        p[i] = (unsigned char)c;
}

static size_t strlen(const char *s)
{
    size_t n = 0;
    while (s[n])
        n++;
    return n;
}

static char *strcpy(char *d, const char *s)
{
    char *r = d;
    while ((*d++ = *s++) != 0)
        ;
    return r;
}

static char *strncpy(char *d, const char *s, size_t n)
{
    char *r = d;
    while (n && *s) {
        *d++ = *s++;
        n--;
    }
    while (n--)
        *d++ = 0;
    return r;
}

static char *strcat(char *d, const char *s)
{
    char *r = d;
    while (*d)
        d++;
    while ((*d++ = *s++) != 0)
        ;
    return r;
}

static char *strncat(char *d, const char *s, size_t n)
{
    char *r = d;
    while (*d)
        d++;
    while (n && *s) {
        *d++ = *s++;
        n--;
    }
    *d = 0;
    return r;
}

static int strcmp(const char *a, const char *b)
{
    while (*a && *a == *b) {
        a++;
        b++;
    }
    return (unsigned char)*a < (unsigned char)*b ? -1 : (unsigned char)*a > (unsigned char)*b;
}

static int strncmp(const char *a, const char *b, size_t n)
{
    while (n && *a && *a == *b) {
        a++;
        b++;
        n--;
    }
    if (n == 0)
        return 0;
    return (unsigned char)*a < (unsigned char)*b ? -1 : (unsigned char)*a > (unsigned char)*b;
}

static const char *strchr(const char *s, int c)
{
    for (;; s++) {
        if (*s == (char)c)
            return s;
        if (*s == 0)
            return 0;
    }
}

static const char *strrchr(const char *s, int c)
{
    const char *r = 0;
    for (;; s++) {
        if (*s == (char)c)
            r = s;
        if (*s == 0)
            return r;
    }
}

static const char *strstr(const char *h, const char *n)
{
    size_t i;
    if (*n == 0)
        return h;
    for (; *h; h++) {
        for (i = 0; n[i] && h[i] == n[i]; i++)
            ;
        if (n[i] == 0)
            return h;
    }
    return 0;
}

static size_t strspn(const char *s, const char *set)
{
    size_t n;
    const char *p;
    for (n = 0; s[n]; n++) {
        for (p = set; *p && *p != s[n]; p++)
            ;
        if (*p == 0)
            break;
    }
    return n;
}

static size_t strcspn(const char *s, const char *set)
{
    size_t n;
    const char *p;
    for (n = 0; s[n]; n++)
        for (p = set; *p; p++)
            if (*p == s[n])
                return n;
    return n;
}

static const char *strpbrk(const char *s, const char *set)
{
    s += strcspn(s, set);
    return *s ? s : 0;
}

/* C99 7.21.5.7. The string is cut up where it is, so it is in RAM. */
static char *strtok(char *s, const char *delim)
{
    static char *next;
    char *tok;
    if (!s)
        s = next;
    if (!s)
        return 0;
    s += strspn(s, delim);
    if (*s == 0) {
        next = 0;
        return 0;
    }
    tok = s;
    s += strcspn(s, delim);
    if (*s) {
        *s = 0;
        next = s + 1;
    } else {
        next = 0;
    }
    return tok;
}

/* the "C" locale is the only one, in which strings collate as `strcmp` compares them (C99 7.21.4.3, 7.21.4.5) */
static int strcoll(const char *a, const char *b) { return strcmp(a, b); }
static size_t strxfrm(char *d, const char *s, size_t n)
{
    size_t len = strlen(s), i;
    if (n > len)
        for (i = 0; i <= len; i++)
            d[i] = s[i];
    return len;
}

/* the messages of the values `<errno.h>` defines; like the search functions it returns a `const char *` */
static const char *strerror(int e)
{
    switch (e) {
    case 0: return "no error";
    case 1: return "domain error";               /* EDOM, ERANGE and EILSEQ of <errno.h> */
    case 2: return "result out of range";
    case 3: return "illegal byte sequence";
    default: return "unknown error";
    }
}

#if __STDC_VERSION__ >= 202311L
/* C23 7.26.5: the search functions return a pointer to `const` for a pointer to `const` and to a plain object for a plain
   one. The functions above return `const` (a `const` pointer reaches both RAM and program memory, ADR 0003), so these
   macros give the result the qualifier of the argument; `(strchr)(...)` and `&strchr` still name the function. The
   argument is evaluated once. A type that is not listed (a `volatile char *`) keeps the `const` result. */
#define __STRING_SEARCH(fn, s, ...) \
    _Generic((s), char *: (char *)fn(s, __VA_ARGS__), signed char *: (char *)fn(s, __VA_ARGS__), \
        unsigned char *: (char *)fn(s, __VA_ARGS__), default: fn(s, __VA_ARGS__))
/* memchr takes any object pointer: those of the scalar types are told apart; a structure pointer keeps the `const` result */
#define memchr(s, c, n) \
    _Generic((s), void *: (void *)memchr(s, c, n), char *: (void *)memchr(s, c, n), \
        signed char *: (void *)memchr(s, c, n), unsigned char *: (void *)memchr(s, c, n), \
        short *: (void *)memchr(s, c, n), unsigned short *: (void *)memchr(s, c, n), \
        int *: (void *)memchr(s, c, n), double *: (void *)memchr(s, c, n), long double *: (void *)memchr(s, c, n), \
        unsigned int *: (void *)memchr(s, c, n), long *: (void *)memchr(s, c, n), \
        unsigned long *: (void *)memchr(s, c, n), long long *: (void *)memchr(s, c, n), \
        unsigned long long *: (void *)memchr(s, c, n), float *: (void *)memchr(s, c, n), default: memchr(s, c, n))
#define strchr(s, c) __STRING_SEARCH(strchr, s, c)
#define strrchr(s, c) __STRING_SEARCH(strrchr, s, c)
#define strpbrk(s, set) __STRING_SEARCH(strpbrk, s, set)
#define strstr(s, sub) __STRING_SEARCH(strstr, s, sub)
#endif
#endif
