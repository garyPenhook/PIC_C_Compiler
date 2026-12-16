/* The interrupt registers of Timer0, Timer1 and Timer2, by the kind of PIC18 the program is built for: the Q10's
   (PIRx/PIEx/IPRx), the K22's (Timer0 in INTCON and INTCON2) and the Q41's (INTCON0, flags in PIR3). */
#ifndef PARTS_H
#define PARTS_H

#if defined(_18F04Q41) || defined(_18F05Q41) || defined(_18F06Q41) || defined(_18F14Q41) || defined(_18F15Q41) || defined(_18F16Q41)
#define PART_Q41
#elif defined(_18F23K22) || defined(_18F24K22) || defined(_18F25K22) || defined(_18F26K22) || defined(_18F43K22) || \
      defined(_18F44K22) || defined(_18F45K22) || defined(_18F46K22)
#define PART_K22
#endif

#if defined(PART_Q41)
#define TMR0_FLAG PIR3bits.TMR0IF
#define TMR0_ENABLE PIE3bits.TMR0IE
#define TMR0_PRIORITY IPR3bits.TMR0IP
#define TMR1_FLAG PIR3bits.TMR1IF
#define TMR1_ENABLE PIE3bits.TMR1IE
#define TMR1_PRIORITY IPR3bits.TMR1IP
#define TMR2_FLAG PIR3bits.TMR2IF
#define TMR2_ENABLE PIE3bits.TMR2IE
#define TMR2_PRIORITY IPR3bits.TMR2IP
#define GLOBAL_ENABLE INTCON0bits.GIE
#define HIGH_ENABLE INTCON0bits.GIE
#define LOW_ENABLE INTCON0bits.GIEL
#define PRIORITIES_ON() (INTCON0bits.IPEN = 1)
#define PERIPHERALS_ON() ((void)0)
#elif defined(PART_K22)
#define TMR0_FLAG INTCONbits.TMR0IF
#define TMR0_ENABLE INTCONbits.TMR0IE
#define TMR0_PRIORITY INTCON2bits.TMR0IP
#define TMR1_FLAG PIR1bits.TMR1IF
#define TMR1_ENABLE PIE1bits.TMR1IE
#define TMR1_PRIORITY IPR1bits.TMR1IP
#define TMR2_FLAG PIR1bits.TMR2IF
#define TMR2_ENABLE PIE1bits.TMR2IE
#define TMR2_PRIORITY IPR1bits.TMR2IP
#define GLOBAL_ENABLE INTCONbits.GIE
#define HIGH_ENABLE INTCONbits.GIEH
#define LOW_ENABLE INTCONbits.GIEL
#define PRIORITIES_ON() (RCONbits.IPEN = 1)
#define PERIPHERALS_ON() (INTCONbits.PEIE = 1)
#else
#define TMR0_FLAG PIR0bits.TMR0IF
#define TMR0_ENABLE PIE0bits.TMR0IE
#define TMR0_PRIORITY IPR0bits.TMR0IP
#define TMR1_FLAG PIR4bits.TMR1IF
#define TMR1_ENABLE PIE4bits.TMR1IE
#define TMR1_PRIORITY IPR4bits.TMR1IP
#define TMR2_FLAG PIR4bits.TMR2IF
#define TMR2_ENABLE PIE4bits.TMR2IE
#define TMR2_PRIORITY IPR4bits.TMR2IP
#define GLOBAL_ENABLE INTCONbits.GIE
#define HIGH_ENABLE INTCONbits.GIEH
#define LOW_ENABLE INTCONbits.GIEL
#define PRIORITIES_ON() (INTCONbits.IPEN = 1)
#define PERIPHERALS_ON() (INTCONbits.PEIE = 1)
#endif

#endif
