/* <stddef.h> (C99 7.17). */
#ifndef _CPIC_STDDEF_H
#define _CPIC_STDDEF_H
#if __STDC_VERSION__ >= 202311L
#define __STDC_VERSION_STDDEF_H__ 202311L
#endif
typedef unsigned int size_t;
typedef int ptrdiff_t;
/* 32 bits, signed: the type of L'x' and the element of L"x" (as in XC8) */
typedef long wchar_t;
#if __STDC_VERSION__ >= 201112L
/* nothing is aligned to more than a byte */
typedef char max_align_t;
#endif
#if __STDC_VERSION__ >= 202311L
typedef __cpic_nullptr_t nullptr_t;
/* C23 7.21: reaching it is undefined, so what happens is ours to choose; the program stops where it is, as `abort` does
   (a call only where the program has one: an unused function costs nothing). */
static _Noreturn void __unreachable(void)
{
    for (;;)
        ;
}
#define unreachable() __unreachable()
#endif
#define NULL ((void *)0)
#define offsetof(type, member) ((size_t)&(((type *)0)->member))
#endif
