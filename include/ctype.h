/* <ctype.h> (C99 7.4), the "C" locale, written as functions of the unsigned char range (the argument is `int`). */
#ifndef _CPIC_CTYPE_H
#define _CPIC_CTYPE_H

static int isdigit(int c) { return c >= '0' && c <= '9'; }
static int isupper(int c) { return c >= 'A' && c <= 'Z'; }
static int islower(int c) { return c >= 'a' && c <= 'z'; }
static int isalpha(int c) { return isupper(c) || islower(c); }
static int isalnum(int c) { return isalpha(c) || isdigit(c); }
static int isxdigit(int c) { return isdigit(c) || (c >= 'A' && c <= 'F') || (c >= 'a' && c <= 'f'); }
static int isspace(int c) { return c == ' ' || (c >= 9 && c <= 13); }
static int isblank(int c) { return c == ' ' || c == 9; }
static int iscntrl(int c) { return (c >= 0 && c < 32) || c == 127; }
static int isprint(int c) { return c >= 32 && c < 127; }
static int isgraph(int c) { return c > 32 && c < 127; }
static int ispunct(int c) { return isgraph(c) && !isalnum(c); }
static int toupper(int c) { return islower(c) ? c - 32 : c; }
static int tolower(int c) { return isupper(c) ? c + 32 : c; }
#endif
