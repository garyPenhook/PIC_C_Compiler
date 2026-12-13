/* XC8's powerup routine (its pic/powerup.S, enhanced mid-range): back to the start-up code with `goto start`. */
#include <xc.inc>
    GLOBAL powerup, start
    PSECT powerup,class=CODE,delta=2
powerup:
    movlb 0
    movlw 90
    movwf 0x6F
    movlp start>>8
    goto start & 0x7FF | (powerup & not 0x7FF)
    END
