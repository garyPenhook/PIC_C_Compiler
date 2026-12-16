/* <wctype.h> (C99 7.25), the "C" locale: only the characters of <ctype.h> are in a class or have another case. */
#ifndef _CPIC_WCTYPE_H
#define _CPIC_WCTYPE_H
#include <ctype.h>
#include <__wint.h>

typedef unsigned char wctype_t;
typedef unsigned char wctrans_t;

static int __wnarrow(wint_t c) { return c < 128 ? (int)c : -1; }
static int iswalnum(wint_t c) { return isalnum(__wnarrow(c)); }
static int iswalpha(wint_t c) { return isalpha(__wnarrow(c)); }
static int iswblank(wint_t c) { return isblank(__wnarrow(c)); }
static int iswcntrl(wint_t c) { return iscntrl(__wnarrow(c)); }
static int iswdigit(wint_t c) { return isdigit(__wnarrow(c)); }
static int iswgraph(wint_t c) { return isgraph(__wnarrow(c)); }
static int iswlower(wint_t c) { return islower(__wnarrow(c)); }
static int iswprint(wint_t c) { return isprint(__wnarrow(c)); }
static int iswpunct(wint_t c) { return ispunct(__wnarrow(c)); }
static int iswspace(wint_t c) { return isspace(__wnarrow(c)); }
static int iswupper(wint_t c) { return isupper(__wnarrow(c)); }
static int iswxdigit(wint_t c) { return isxdigit(__wnarrow(c)); }

static wint_t towlower(wint_t c) { return iswupper(c) ? c + 32 : c; }
static wint_t towupper(wint_t c) { return iswlower(c) ? c - 32 : c; }

static int __wname_is(const char *a, const char *b)
{
    while (*a && *a == *b) {
        a++;
        b++;
    }
    return *a == *b;
}

static wctype_t wctype(const char *property)
{
    static const char *const names[12] = { "alnum", "alpha", "blank", "cntrl", "digit", "graph",
                                           "lower", "print", "punct", "space", "upper", "xdigit" };
    unsigned char i;
    for (i = 0; i < 12; i++)
        if (__wname_is(property, names[i]))
            return i + 1;
    return 0;
}

static int iswctype(wint_t c, wctype_t desc)
{
    switch (desc) {
    case 1: return iswalnum(c);
    case 2: return iswalpha(c);
    case 3: return iswblank(c);
    case 4: return iswcntrl(c);
    case 5: return iswdigit(c);
    case 6: return iswgraph(c);
    case 7: return iswlower(c);
    case 8: return iswprint(c);
    case 9: return iswpunct(c);
    case 10: return iswspace(c);
    case 11: return iswupper(c);
    case 12: return iswxdigit(c);
    default: return 0;
    }
}

static wctrans_t wctrans(const char *property)
{
    return __wname_is(property, "tolower") ? 1 : __wname_is(property, "toupper") ? 2 : 0;
}

static wint_t towctrans(wint_t c, wctrans_t desc)
{
    return desc == 1 ? towlower(c) : desc == 2 ? towupper(c) : c;
}
#endif
