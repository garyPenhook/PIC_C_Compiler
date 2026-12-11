/* <string.h> (C99 7.21), written in C and compiled with the program: a routine that is not called costs nothing.
   The source arguments are `const` pointers, which reach both RAM and program memory (ADR 0003). */
#ifndef _CPIC_STRING_H
#define _CPIC_STRING_H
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
#endif
