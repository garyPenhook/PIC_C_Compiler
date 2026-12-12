/* <locale.h> (C99 7.11). There is only the "C" locale. */
#ifndef _CPIC_LOCALE_H
#define _CPIC_LOCALE_H
#include <stddef.h>

#define LC_ALL 0
#define LC_COLLATE 1
#define LC_CTYPE 2
#define LC_MONETARY 3
#define LC_NUMERIC 4
#define LC_TIME 5

struct lconv {
    char *decimal_point, *thousands_sep, *grouping;
    char *int_curr_symbol, *currency_symbol, *mon_decimal_point, *mon_thousands_sep, *mon_grouping;
    char *positive_sign, *negative_sign;
    char int_frac_digits, frac_digits, p_cs_precedes, p_sep_by_space, n_cs_precedes, n_sep_by_space, p_sign_posn,
        n_sign_posn, int_p_cs_precedes, int_p_sep_by_space, int_n_cs_precedes, int_n_sep_by_space, int_p_sign_posn,
        int_n_sign_posn;
};

/* "C" and "" name it; a null pointer asks which locale is in use. */
static char *setlocale(int category, const char *locale)
{
    static char name[2] = "C";
    if (category < LC_ALL || category > LC_TIME)
        return 0;
    if (locale && locale[0] && !(locale[0] == 'C' && !locale[1]))
        return 0;
    return name;
}

static struct lconv *localeconv(void)
{
    static char point[2] = ".";
    static char none[1] = "";
    static struct lconv c;
    char *digits;
    unsigned char i;
    c.decimal_point = point;
    c.thousands_sep = c.grouping = none;
    c.int_curr_symbol = c.currency_symbol = c.mon_decimal_point = c.mon_thousands_sep = c.mon_grouping = none;
    c.positive_sign = c.negative_sign = none;
    /* every `char` member is CHAR_MAX: not available in this locale (C99 7.11.2.1) */
    digits = &c.int_frac_digits;
    for (i = 0; i < 14; i++)
        digits[i] = (char)255;
    return &c;
}
#endif
