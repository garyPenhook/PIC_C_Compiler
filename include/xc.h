/* cpic's <xc.h>: the device header of the target, from the device pack. The real xc.h of MPLAB XC8 needs the XC8
   compiler's own headers (language_support.h, builtins.h), which declare things this compiler does not have; this one does
   what a program needs: it names the part and includes the pack's header for it. */
#ifndef _XC_H_
#define _XC_H_

#define __XC8 1
#define __PICC18__ 1
#define _XC8_VERSION 4000

#include <pic18_chip_select.h>

/* the instruction macros of XC8's builtins.h and pic18.h that need no floating point */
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
   the macro _XTAL_FREQ (a whole number of Hz, defined before the call as with the target's own compiler). The delay is
   counted in instruction cycles (four clocks each) and is exact for a constant n; a variable n must be 8 or 16 bits. */
#define __delay_ms(x) __builtin_delay_ms((x), _XTAL_FREQ)
#define __delay_us(x) __builtin_delay_us((x), _XTAL_FREQ)

#endif
