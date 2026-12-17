/* <stddef.h> (C99 7.17). */
#ifndef _CPIC_STDDEF_H
#define _CPIC_STDDEF_H
typedef unsigned int size_t;
typedef int ptrdiff_t;
/* 32 bits, signed: the type of L'x' and the element of L"x" (as in XC8) */
typedef long wchar_t;
#if __STDC_VERSION__ >= 201112L
/* nothing is aligned to more than a byte */
typedef char max_align_t;
#endif
#if __STDC_VERSION__ >= 202311L
/* the type of nullptr is void * here, not a type of its own: see docs/C23_PLAN.md */
typedef void *nullptr_t;
#endif
#define NULL ((void *)0)
#define offsetof(type, member) ((size_t)&(((type *)0)->member))
#endif
