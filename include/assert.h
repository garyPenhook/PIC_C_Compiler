/* <assert.h> (C99 7.2, C11 7.2). A failed assertion writes `file:line: function: expression -- assertion failed` through
   `putch`, which the program defines as for <stdio.h>, and stops as `abort` does. */
#ifndef _CPIC_ASSERT_H
#define _CPIC_ASSERT_H
#if __STDC_VERSION__ >= 202311L
#define __STDC_VERSION_ASSERT_H__ 202311L
#endif

void putch(char c);

static void __assert_fail(const char *where, const char *func, const char *what)
{
    while (*where)
        putch(*where++);
    while (*func)
        putch(*func++);
    while (*what)
        putch(*what++);
    for (;;)
        ;
}

#define __ASSERT_STR2(x) #x
#define __ASSERT_STR(x) __ASSERT_STR2(x)
#if __STDC_VERSION__ >= 201112L && __STDC_VERSION__ < 202311L
#define static_assert _Static_assert
#endif
#endif

/* outside the guard: each inclusion follows `NDEBUG` as it is then */
#undef assert
#ifdef NDEBUG
#define assert(e) ((void)0)
#else
#define assert(e) \
    ((e) ? (void)0 \
         : __assert_fail(__FILE__ ":" __ASSERT_STR(__LINE__) ": ", __func__, ": " #e " -- assertion failed\n"))
#endif
