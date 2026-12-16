// results: fail:2 count:2 done:2
// expect: fail=0 done=1
// no-oracle
// <fenv.h>, <signal.h> and <wctype.h>.
#include <fenv.h>
#include <signal.h>
#include <wctype.h>
#include "conf.h"

static volatile int got;
static void on_signal(int s) { got = got * 10 + s; }

static void classes(void)
{
    CHECK(iswalpha(L'a') && !iswalpha(L'1') && !iswalpha(0x141) && !iswalpha(WEOF));
    CHECK(iswdigit(L'7') && iswxdigit(L'f') && iswspace(L'\n') && iswpunct(L'!') && iswupper(L'Q'));
    CHECK(towupper(L'a') == L'A' && towlower(L'A') == L'a' && towupper(0x161) == 0x161);
    CHECK(iswctype(L'5', wctype("digit")) && !iswctype(L'x', wctype("digit")) && !wctype("nonsense"));
    CHECK(towctrans(L'b', wctrans("toupper")) == L'B' && !wctrans("x"));
}

static void signals(void)
{
    CHECK(signal(SIGINT, on_signal) == SIG_DFL);
    CHECK(signal(SIGTERM, on_signal) == SIG_DFL);
    CHECK(raise(SIGINT) == 0 && raise(SIGTERM) == 0 && got == 46);
    CHECK(signal(SIGINT, SIG_IGN) == on_signal);
    CHECK(raise(SIGINT) == 0 && got == 46);
    CHECK(signal(0, on_signal) == SIG_ERR && signal(7, on_signal) == SIG_ERR && raise(7) != 0);
    CHECK(signal(SIGFPE, SIG_ERR) == SIG_ERR);
}

static void environment(void)
{
    fenv_t env;
    CHECK(fegetround() == FE_TONEAREST && fesetround(FE_TONEAREST) == 0 && fesetround(1) != 0);
    CHECK(fegetenv(&env) == 0 && fesetenv(FE_DFL_ENV) == 0 && fetestexcept(FE_ALL_EXCEPT) == 0);
}

int main(void)
{
    environment();
    signals();
    classes();
    done = 1;
    return 0;
}
