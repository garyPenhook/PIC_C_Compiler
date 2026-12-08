// A line of text: decimal numbers without leading zeros, and a position-weighted checksum of the line.
#include "textfmt.h"

u8 text[TEXT_MAX];
u8 text_length;

void text_clear(void) { text_length = 0; }

void text_char(u8 c)
{
    if (text_length < TEXT_MAX)
        text[text_length++] = c;
}

void text_number(u16 v)
{
    u8 digits[5];
    u8 n = 0;
    do {
        digits[n++] = '0' + (u8)(v % 10);
        v /= 10;
    } while (v != 0);
    while (n != 0)
        text_char(digits[--n]);
}

u16 text_sum(void)
{
    u16 s = 0;
    u8 i;
    for (i = 0; i < text_length; i++)
        s = s * 31 + text[i];
    return s;
}
