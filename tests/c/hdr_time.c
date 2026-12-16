// results: fail:2 count:2 done:2
// expect: fail=0 done=1
// no-oracle
// <time.h>. The times are those the host's C library gives for the same numbers.
#include <string.h>
#include <time.h>
#include "conf.h"

static char text[80];

static unsigned char formats(const char *f, const struct tm *t, const char *want)
{
    size_t n = strftime(text, sizeof text, f, t);
    return n == strlen(want) && !strcmp(text, want);
}

static void times(void)
{
    static const struct { time_t t; int year, mon, mday, hour, min, sec, wday, yday; } known[] = {
        { 0UL, 70, 0, 1, 0, 0, 0, 4, 0 },
        { 951827696UL, 100, 1, 29, 12, 34, 56, 2, 59 },
        { 1234567890UL, 109, 1, 13, 23, 31, 30, 5, 43 },
        { 4294967295UL, 206, 1, 7, 6, 28, 15, 0, 37 },
    };
    struct tm a, *g;
    time_t t;
    unsigned char i;
    for (i = 0; i < 4; i++) {
        t = known[i].t;
        g = gmtime(&t);
        CHECK(g->tm_year == known[i].year && g->tm_mon == known[i].mon && g->tm_mday == known[i].mday);
        CHECK(g->tm_hour == known[i].hour && g->tm_min == known[i].min && g->tm_sec == known[i].sec);
        CHECK(g->tm_wday == known[i].wday && g->tm_yday == known[i].yday);
        a = *g;
        CHECK(mktime(&a) == known[i].t);
    }
    /* fields out of their ranges: month 13 of 1999, day 32, 25:61:61 is 2000-02-02 02:02:01 */
    memset(&a, 0, sizeof a);
    a.tm_year = 99; a.tm_mon = 12; a.tm_mday = 32; a.tm_hour = 25; a.tm_min = 61; a.tm_sec = 61;
    CHECK(mktime(&a) == 949456921UL);
    CHECK(a.tm_year == 100 && a.tm_mon == 1 && a.tm_mday == 2 && a.tm_hour == 2 && a.tm_min == 2 && a.tm_sec == 1);
    a.tm_year = 69;
    CHECK(mktime(&a) == (time_t)-1);
    t = 1234567890UL;
    g = gmtime(&t);
    CHECK(formats("%a %A %b %B %h", g, "Fri Friday Feb February Feb"));
    CHECK(formats("%c|%C %d %D %e", g, "Fri Feb 13 23:31:30 2009|20 13 02/13/09 13"));
    CHECK(formats("%F %g %G %H %I %j %m %M", g, "2009-02-13 09 2009 23 11 044 02 31"));
    CHECK(formats("%p %r %R %S %T", g, "PM 11:31:30 PM 23:31 30 23:31:30"));
    CHECK(formats("%u %U %V %w %W %x %X", g, "5 06 07 5 06 02/13/09 23:31:30"));
    CHECK(formats("%y %Y %Ey %Od %z%Z%%", g, "09 2009 09 13 %"));
    t = 1104537600UL;                                   /* 2005-01-01, in week 53 of 2004 */
    CHECK(formats("%G-W%V %e", gmtime(&t), "2004-W53  1"));
    CHECK(strftime(text, 4, "%Y", gmtime(&t)) == 0 && strftime(text, 5, "%Y", gmtime(&t)) == 4);
    CHECK(!strcmp(ctime(&t), "Sat Jan  1 00:00:00 2005\n"));
    CHECK(difftime(5UL, 9UL) == -4.0 && difftime(9UL, 5UL) == 4.0);
}

int main(void)
{
    times();
    done = 1;
    return 0;
}
