/* <cpic.h>: the registers of the part the program is compiled for (--device) and what a program needs to use them. */
#ifndef _CPIC_H_
#define _CPIC_H_

#include <cpic_device.h>

/* one instruction each */
#define NOP() asm("nop")
#define CLRWDT() asm("clrwdt")
#define SLEEP() asm("sleep")
#define RESET() asm("reset")
/* ei(), di(): set and clear the global interrupt enable (GIEH when priorities are used, which gates every interrupt). */
#ifdef __dsPIC33__  /* GIE, bit 15 of INTCON2: all interrupts when set (DS70005399D Register 7-4, p.95) */
#ifndef ei
#define ei() (INTCON2bits.GIE = 1)
#endif
#ifndef di
#define di() (INTCON2bits.GIE = 0)
#endif
#elif defined(INTCON0)  /* the vectored interrupt controller of the PIC18-Q41 (DS40002214G p.127) */
#ifndef ei
#define ei() (INTCON0bits.GIE = 1)
#endif
#ifndef di
#define di() (INTCON0bits.GIE = 0)
#endif
#else
#ifndef ei
#define ei() (INTCONbits.GIE = 1)
#endif
#ifndef di
/* Here an interrupt that arrives as the bit is being cleared can still be taken (so the simulator has it, as measured
   against MPLAB X's), and RETFIE sets the bit again (DS40002043F p.194): clear it until it stays clear. */
#define di() do { INTCONbits.GIE = 0; } while (INTCONbits.GIE)
#endif
#endif

/* A section that interrupts must not enter, wherever it is called from:
       unsigned char s;
       di_save(s);          keeps the global interrupt enable in s, then di()
       ...                  objects shared with interrupt routines are still declared volatile
       ei_restore(s);       ei() only if the enable was set, so sections nest and may be used in an interrupt routine */
#ifdef __dsPIC33__
#define __CPIC_GIE INTCON2bits.GIE
#elif defined(INTCON0)
#define __CPIC_GIE INTCON0bits.GIE
#else
#define __CPIC_GIE INTCONbits.GIE
#endif
#ifndef di_save
#define di_save(s) do { (s) = __CPIC_GIE; di(); } while (0)
#endif
#ifndef ei_restore
#define ei_restore(s) do { if (s) ei(); } while (0)
#endif

/* __delay_ms(n), __delay_us(n): busy-wait n milliseconds or microseconds at the clock the program says it runs at, which is
   the macro _XTAL_FREQ (a whole number of Hz, defined before the call). The delay is counted in instruction cycles (four
   clocks each) and is exact for a constant n; a variable n must be 8 or 16 bits. */
#define __delay_ms(x) __builtin_delay_ms((x), _XTAL_FREQ)
#define __delay_us(x) __builtin_delay_us((x), _XTAL_FREQ)

#endif
