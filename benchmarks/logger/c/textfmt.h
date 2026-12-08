#include "types.h"
#define TEXT_MAX 24
extern u8 text[TEXT_MAX];
extern u8 text_length;
void text_clear(void);
void text_char(u8 c);
void text_number(u16 v);
u16 text_sum(void);
