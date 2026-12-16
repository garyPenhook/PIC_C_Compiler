// results: fail:2 count:2 done:2
// expect: fail=0 done=1
// no-oracle
// <wchar.h>, which XC8 v4.00 has not.
#include <errno.h>
#include <string.h>
#include <wchar.h>
#include "conf.h"

void putch(char c) { (void)c; }

static wchar_t wide[32];

static void wides(void)
{
    static const char *narrow;
    static const wchar_t *back;
    static wchar_t *state, *tok, *end;
    static char bytes[16];
    mbstate_t st;
    wchar_t one;

    CHECK(wcslen(L"hello") == 5);
    wcscpy(wide, L"ab");
    wcscat(wide, L"cd");
    wcsncat(wide, L"efgh", 2);
    CHECK(!wcscmp(wide, L"abcdef") && wcsncmp(wide, L"abz", 2) == 0 && wcscmp(wide, L"abz") < 0);
    CHECK(wcschr(wide, L'c') == wide + 2 && wcsrchr(wide, 0) == wide + 6 && !wcschr(wide, L'z'));
    CHECK(wcsstr(wide, L"cde") == wide + 2 && wcspbrk(wide, L"xd") == wide + 3);
    CHECK(wcsspn(wide, L"ba") == 2 && wcscspn(wide, L"e") == 4);
    wcsncpy(wide, L"q", 4);
    CHECK(wide[0] == L'q' && !wide[1] && !wide[3] && wide[4] == L'e');
    wmemset(wide, L'x', 3);
    wmemmove(wide + 1, wide, 3);
    CHECK(wmemcmp(wide, L"xxxx", 4) == 0 && wmemchr(wide, L'x', 4) == wide);
    wcscpy(wide, L" a,b,, c");
    tok = wcstok(wide, L" ,", &state);
    CHECK(!wcscmp(tok, L"a"));
    tok = wcstok(0, L" ,", &state);
    CHECK(!wcscmp(tok, L"b"));
    tok = wcstok(0, L" ,", &state);
    CHECK(!wcscmp(tok, L"c") && !wcstok(0, L" ,", &state));

    CHECK(btowc('A') == 65 && btowc(EOF) == WEOF && wctob(65) == 'A' && wctob(300) == EOF);
    CHECK(mbrtowc(&one, "Z", 1, &st) == 1 && one == L'Z' && mbrlen("", 1, &st) == 0);
    CHECK(wcrtomb(bytes, L'k', &st) == 1 && bytes[0] == 'k');
    errno = 0;
    CHECK(wcrtomb(bytes, (wchar_t)0x100, &st) == (size_t)-1 && errno == EILSEQ);
    narrow = "conv";
    CHECK(mbsrtowcs(wide, &narrow, 32, &st) == 4 && !narrow && !wcscmp(wide, L"conv"));
    back = wide;
    CHECK(wcsrtombs(bytes, &back, sizeof bytes, &st) == 4 && !back && !strcmp(bytes, "conv"));

    wcscpy(wide, L"  -123xyz");
    CHECK(wcstol(wide, &end, 10) == -123 && end == wide + 6);
    CHECK(wcstoul(L"0x1F", 0, 0) == 31);
    wcscpy(wide, L"zz");
    CHECK(wcstol(wide, &end, 10) == 0 && end == wide);
    CHECK(wcstoll(L"1234567890123", 0, 10) == 1234567890123LL);
    CHECK(wcstod(L"2.5", 0) == 2.5f);
    CHECK(putwchar(L'o') == 'o' && putwchar((wchar_t)999) == WEOF);
    {
        time_t t = 1104537600UL;
        CHECK(wcsftime(wide, 32, L"[%Y/%m]", gmtime(&t)) == 9 && !wcscmp(wide, L"[2005/01]"));
    }
}

int main(void)
{
    wides();
    done = 1;
    return 0;
}
