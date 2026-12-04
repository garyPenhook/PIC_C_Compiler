/* <cpic.h>: the registers of the part the program is compiled for (--device) and what a program needs to use them. */
#ifndef _CPIC_H_
#define _CPIC_H_

#include <cpic_device.h>

/* one instruction each */
#define NOP() asm("nop")
#define CLRWDT() asm("clrwdt")
#define SLEEP() asm("sleep")
#define RESET() asm("reset")
#ifndef ei
#define ei() (INTCONbits.GIE = 1)
#endif
#ifndef di
#define di() (INTCONbits.GIE = 0)
#endif

/* __delay_ms(n), __delay_us(n): busy-wait n milliseconds or microseconds at the clock the program says it runs at, which is
   the macro _XTAL_FREQ (a whole number of Hz, defined before the call). The delay is counted in instruction cycles (four
   clocks each) and is exact for a constant n; a variable n must be 8 or 16 bits. */
#define __delay_ms(x) __builtin_delay_ms((x), _XTAL_FREQ)
#define __delay_us(x) __builtin_delay_us((x), _XTAL_FREQ)

#endif
