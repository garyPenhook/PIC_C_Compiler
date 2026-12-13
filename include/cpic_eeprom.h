/* <cpic_eeprom.h>: <cpic.h>, and eeprom_read and eeprom_write on the mid-range parts that have data EEPROM. They are not
   in <cpic.h> itself, so that a program may give functions of its own these names. */
#ifndef _CPIC_EEPROM_H_
#define _CPIC_EEPROM_H_

#include <cpic.h>

#if defined(__PIC16__) && _EEPROMSIZE && !defined(_CPIC_NO_EEPROM_FUNCTIONS)
#define eeprom_read __cpic_eeprom_read
#define eeprom_write __cpic_eeprom_write
#define EEPROM_READ(address) __cpic_eeprom_read(address)
#define EEPROM_WRITE(address, value) __cpic_eeprom_write((address), (value))
#endif

#endif
