#ifndef BOARD_H
#define BOARD_H
#include <cpic.h>
#include <stdio.h>
#define _XTAL_FREQ 64000000
extern volatile unsigned char ticks;
extern char text[24];
extern const unsigned char font[];
extern const unsigned char unused_table[];
extern int unused_variable;
void format(int v);
void pins(void);
#endif
