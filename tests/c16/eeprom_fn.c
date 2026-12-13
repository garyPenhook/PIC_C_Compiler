// results: r:8/1
// expect: r[0]=17 r[1]=34 r[2]=0 r[3]=90 r[4]=91 r[5]=1 r[6]=1 r[7]=34
// XC8's `eeprom_read`, `eeprom_write` and `__EEPROM_DATA` on a mid-range part.
#include <xc.h>

__EEPROM_DATA(17, 34, 0, 0, 0, 0, 0, 1);

volatile unsigned char r[8];

int main(void)
{
    r[0] = eeprom_read(0);
    r[1] = eeprom_read(1);
    r[2] = eeprom_read(2);
    eeprom_write(3, 90);
    eeprom_write(255, 91);
    r[3] = eeprom_read(3);
    r[4] = EEPROM_READ(255);
    r[5] = eeprom_read(7);
    ei();
    eeprom_write(4, r[1]);
    r[6] = INTCONbits.GIE;
    r[7] = eeprom_read(4);
    return 0;
}
