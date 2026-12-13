/* <xc.h>, for source written for MPLAB XC8: <cpic.h> and the macros by which such source knows its compiler. */
#ifndef _XC_H_
#define _XC_H_

#ifndef __dsPIC33__
/* as MPLAB XC8 v4.00 defines them (DS-50002737L table 5-16; checked with xc8-cc -E): the version times 10000 */
#define __XC 1
#define __XC8 1
#define __XC8_VERSION 40000
#ifdef __PIC16__
/* XC8 v4.00 defines these for the PIC10/12/14/16 parts (DS-50002737L table 5-16; checked with xc8-cc -E) */
#define __PICC__ 1
#define __PICCPRO__ 1
#else
#define __PICC18__ 1
#endif
#endif

#include <cpic.h>

/* XC8's EEPROM functions, on the mid-range parts that have data EEPROM. A program with functions of its own by these names
   defines _CPIC_NO_EEPROM_FUNCTIONS before including <xc.h>. */
#if defined(__PIC16__) && _EEPROMSIZE && !defined(_CPIC_NO_EEPROM_FUNCTIONS)
#define eeprom_read __cpic_eeprom_read
#define eeprom_write __cpic_eeprom_write
#define EEPROM_READ(address) __cpic_eeprom_read(address)
#define EEPROM_WRITE(address, value) __cpic_eeprom_write((address), (value))
#endif

#endif
