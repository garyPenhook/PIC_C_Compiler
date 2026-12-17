/* <time.h> (C99 7.23). The part has no clock of its own: a program that calls `time` or `clock` defines it, from a timer
   or a real-time clock, as it defines `putch`. `time_t` counts seconds from 1970-01-01 00:00:00, and there is one time
   zone, so `localtime` is `gmtime`. */
#ifndef _CPIC_TIME_H
#define _CPIC_TIME_H
#if __STDC_VERSION__ >= 202311L
#define __STDC_VERSION_TIME_H__ 202311L
#endif
#include <stddef.h>

typedef unsigned long time_t;
typedef unsigned long clock_t;

#ifndef CLOCKS_PER_SEC
#define CLOCKS_PER_SEC 1000000UL
#endif
#define TIME_UTC 1

struct timespec { time_t tv_sec; long tv_nsec; };
struct tm {
    int tm_sec, tm_min, tm_hour, tm_mday, tm_mon, tm_year, tm_wday, tm_yday, tm_isdst;
};

time_t time(time_t *t);
clock_t clock(void);
int timespec_get(struct timespec *ts, int base);

static double difftime(time_t end, time_t start)
{
    return end >= start ? (double)(end - start) : -(double)(start - end);
}

static int __leap(long y) { return y % 4 == 0 && (y % 100 != 0 || y % 400 == 0); }

static const unsigned int __days_before[12] = { 0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334 };

static struct tm __tm;

static struct tm *gmtime(const time_t *timer)
{
    unsigned long days = *timer / 86400UL, rest = *timer % 86400UL;
    unsigned int y = 1970, d, len;
    unsigned char m;
    __tm.tm_hour = (int)(rest / 3600UL);
    __tm.tm_min = (int)(rest % 3600UL / 60UL);
    __tm.tm_sec = (int)(rest % 60UL);
    __tm.tm_wday = (int)((days + 4) % 7);       /* 1970-01-01 was a Thursday */
    d = (unsigned int)days;
    for (;;) {
        len = __leap(y) ? 366 : 365;
        if (d < len)
            break;
        d -= len;
        y++;
    }
    __tm.tm_year = (int)(y - 1900);
    __tm.tm_yday = (int)d;
    for (m = 11; m > 0; m--)
        if (d >= __days_before[m] + (m > 1 && __leap(y)))
            break;
    __tm.tm_mon = m;
    __tm.tm_mday = (int)(d - __days_before[m] - (m > 1 && __leap(y)) + 1);
    __tm.tm_isdst = 0;
    return &__tm;
}

static struct tm *localtime(const time_t *timer) { return gmtime(timer); }

/* The fields may be out of their ranges; all are put right. (time_t)-1 when the time does not fit a `time_t`. */
static time_t mktime(struct tm *tp)
{
    long y = tp->tm_year + 1900L, m = tp->tm_mon, days, secs, before;
    time_t t;
    y += m / 12;
    m %= 12;
    if (m < 0) {
        m += 12;
        y--;
    }
    if (y < 1 || y > 3000)
        return (time_t)-1;
    before = y - 1;
    /* 477 leap years came before 1970 */
    days = (y - 1970) * 365L + before / 4 - before / 100 + before / 400 - 477;
    days += __days_before[m] + (m > 1 && __leap(y)) + tp->tm_mday - 1L;
    secs = tp->tm_hour * 3600L + tp->tm_min * 60L + tp->tm_sec;
    days += secs / 86400L;
    secs %= 86400L;
    if (secs < 0) {
        secs += 86400L;
        days--;
    }
    if (days < 0 || days > 49710L || (days == 49710L && secs > 23295L))
        return (time_t)-1;
    t = (time_t)days * 86400UL + (time_t)secs;
    *tp = *gmtime(&t);
    return t;
}

static const char __day_name[7][10] = { "Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday" };
static const char __month_name[12][10] = { "January", "February", "March", "April", "May", "June", "July", "August",
                                           "September", "October", "November", "December" };

struct __tbuf { char *s; size_t n, max; };

static void __tput(struct __tbuf *b, char c)
{
    if (b->n < b->max)
        b->s[b->n] = c;
    b->n++;
}

/* `width` digits of `v` at least, the empty places filled with `pad` */
static void __tnum(struct __tbuf *b, long v, unsigned char width, char pad)
{
    char d[11];
    unsigned char k = 0;
    unsigned long u = (unsigned long)v;
    if (v < 0) {
        __tput(b, '-');
        u = 0UL - u;
    }
    do {
        d[k++] = (char)('0' + u % 10);
        u /= 10;
    } while (u);
    for (; width > k; width--)
        __tput(b, pad);
    while (k)
        __tput(b, d[--k]);
}

static void __tname(struct __tbuf *b, const char *name, unsigned char most)
{
    while (*name && most--)
        __tput(b, *name++);
}

/* the week of ISO 8601 and, in `*year`, the year it belongs to */
static int __iso_week(const struct tm *tp, long *year)
{
    long y = tp->tm_year + 1900L;
    int d = tp->tm_yday - (tp->tm_wday + 6) % 7 + 3;     /* the day of the year of this week's Thursday */
    if (d < 0) {
        y--;
        d += __leap(y) ? 366 : 365;
    } else if (d >= (__leap(y) ? 366 : 365)) {
        d -= __leap(y) ? 366 : 365;
        y++;
    }
    *year = y;
    return d / 7 + 1;
}

/* a conversion that is not made of others */
static void __tsimple(struct __tbuf *b, char c, const struct tm *tp)
{
    long y = tp->tm_year + 1900L, iso;
    int week;
    switch (c) {
    case 'a': case 'A':
        __tname(b, (unsigned)tp->tm_wday < 7 ? __day_name[tp->tm_wday] : "?", c == 'a' ? 3 : 9);
        break;
    case 'b': case 'h': case 'B':
        __tname(b, (unsigned)tp->tm_mon < 12 ? __month_name[tp->tm_mon] : "?", c == 'B' ? 9 : 3);
        break;
    case 'C': __tnum(b, y / 100, 2, '0'); break;
    case 'd': __tnum(b, tp->tm_mday, 2, '0'); break;
    case 'e': __tnum(b, tp->tm_mday, 2, ' '); break;
    case 'g': case 'G': case 'V':
        week = __iso_week(tp, &iso);
        if (c == 'V')
            __tnum(b, week, 2, '0');
        else if (c == 'g')
            __tnum(b, iso % 100, 2, '0');
        else
            __tnum(b, iso, 1, '0');
        break;
    case 'H': __tnum(b, tp->tm_hour, 2, '0'); break;
    case 'I': __tnum(b, (tp->tm_hour + 11) % 12 + 1, 2, '0'); break;
    case 'j': __tnum(b, tp->tm_yday + 1, 3, '0'); break;
    case 'm': __tnum(b, tp->tm_mon + 1, 2, '0'); break;
    case 'M': __tnum(b, tp->tm_min, 2, '0'); break;
    case 'n': __tput(b, '\n'); break;
    case 'p': __tname(b, tp->tm_hour < 12 ? "AM" : "PM", 2); break;
    case 'S': __tnum(b, tp->tm_sec, 2, '0'); break;
    case 't': __tput(b, '\t'); break;
    case 'u': __tnum(b, tp->tm_wday ? tp->tm_wday : 7, 1, '0'); break;
    case 'U': __tnum(b, (tp->tm_yday + 7 - tp->tm_wday) / 7, 2, '0'); break;
    case 'w': __tnum(b, tp->tm_wday, 1, '0'); break;
    case 'W': __tnum(b, (tp->tm_yday + 7 - (tp->tm_wday + 6) % 7) / 7, 2, '0'); break;
    case 'y': __tnum(b, y % 100, 2, '0'); break;
    case 'Y': __tnum(b, y, 1, '0'); break;
    case 'z': case 'Z': break;                            /* no time zone is known */
    case '%': __tput(b, '%'); break;
    default: __tput(b, '%'); __tput(b, c); break;
    }
}

static size_t strftime(char *s, size_t max, const char *format, const struct tm *tp)
{
    struct __tbuf b;
    const char *f, *sub;
    char c;
    b.s = s;
    b.n = 0;
    b.max = max;
    for (f = format; *f; f++) {
        if (*f != '%') {
            __tput(&b, *f);
            continue;
        }
        c = *++f;
        if (c == 'E' || c == 'O')                         /* the "C" locale has no other forms */
            c = *++f;
        if (!c)
            break;
        sub = c == 'c' ? "a b e H:M:S Y" : c == 'D' || c == 'x' ? "m/d/y" : c == 'F' ? "Y-m-d"
            : c == 'r' ? "I:M:S p" : c == 'R' ? "H:M" : c == 'T' || c == 'X' ? "H:M:S" : (const char *)0;
        if (!sub) {
            __tsimple(&b, c, tp);
            continue;
        }
        /* in these, a letter is a conversion and anything else is itself */
        for (; *sub; sub++)
            if ((*sub >= 'A' && *sub <= 'Z') || (*sub >= 'a' && *sub <= 'z'))
                __tsimple(&b, *sub, tp);
            else
                __tput(&b, *sub);
    }
    if (b.n >= max)
        return 0;
    s[b.n] = 0;
    return b.n;
}

/* "Sun Sep 16 01:03:52 1973\n" */
static char *asctime(const struct tm *tp)
{
    static char text[26];
    strftime(text, sizeof text, "%a %b %e %H:%M:%S %Y\n", tp);
    return text;
}

static char *ctime(const time_t *timer) { return asctime(localtime(timer)); }
#endif
