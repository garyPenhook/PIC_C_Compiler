/* <uchar.h> (C11 7.28): the types of u'x', U'x', u"x" and U"x". The conversion functions are not provided. */
#ifndef _CPIC_UCHAR_H
#define _CPIC_UCHAR_H
#if __STDC_VERSION__ >= 202311L
/* the type of u8'x' (C23) */
typedef unsigned char char8_t;
#endif
typedef unsigned int char16_t;
typedef unsigned long char32_t;
#endif
