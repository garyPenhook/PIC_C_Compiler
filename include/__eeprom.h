/* Data EEPROM of the enhanced mid-range parts that have it: what `__eeprom` objects are read and written with, and what
   <cpic_eeprom.h> names eeprom_read and eeprom_write. The EEPROM is in
   NVM region NVMREGS = 1 at NVMADR 7000h up (DS40001839E tables 11-2 and 11-3; DS40002325C 15.2.2): the register
   sequences are those of DS40001839E 11.4.1 to 11.4.3 and DS40002325C examples 15-5 and 15-6, the same on both.
   An interrupt routine and the main line share the NVM registers: do not use the EEPROM from both without masking. */
#ifndef __EEPROM_H_
#define __EEPROM_H_

static unsigned char __cpic_eeprom_read(unsigned char address)
{
    while (NVMCON1bits.WR)      /* a write still in progress */
        ;
    NVMCON1bits.NVMREGS = 1;
    NVMADRH = 0x70;
    NVMADRL = address;
    NVMCON1bits.RD = 1;
    return NVMDATL;
}

/* Returns once the write has started; the next read or write waits for it to finish. Interrupts are off for the unlock
   sequence and then as they were. */
static void __cpic_eeprom_write(unsigned char address, unsigned char value)
{
    unsigned char gie;
    while (NVMCON1bits.WR)
        ;
    NVMCON1bits.NVMREGS = 1;
    NVMADRH = 0x70;
    NVMADRL = address;
    NVMDATL = value;
    NVMCON1bits.WREN = 1;
    gie = INTCONbits.GIE;
    INTCONbits.GIE = 0;
    NVMCON2 = 0x55;
    NVMCON2 = 0xAA;
    NVMCON1bits.WR = 1;
    INTCONbits.GIE = gie;
    NVMCON1bits.WREN = 0;
}

#endif
