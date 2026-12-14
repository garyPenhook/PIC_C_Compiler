/* <stdalign.h> (C11 7.15) */
#ifndef _CPIC_STDALIGN_H
#define _CPIC_STDALIGN_H
/* keywords in C23, where this header provides nothing */
#if __STDC_VERSION__ < 202311L
#define alignas _Alignas
#define alignof _Alignof
#define __alignas_is_defined 1
#define __alignof_is_defined 1
#endif
#endif
