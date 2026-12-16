/* `wint_t` and `WEOF`, shared by <wchar.h> and <wctype.h>. */
#ifndef _CPIC_WINT_H
#define _CPIC_WINT_H
#include <stdint.h>
typedef unsigned int wint_t;
#define WEOF ((wint_t)0xFFFFU)
#endif
