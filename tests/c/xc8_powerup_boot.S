/* XC8's powerup routine (its pic18/powerup.S): runs after reset and returns to the start-up code with `goto start`. */
#include <xc.inc>
    GLOBAL powerup, start
    PSECT powerup,class=CODE,delta=1,reloc=2
powerup:
    movlb 5
    movlw 90
    movwf 0x00, b
    goto start
    END
