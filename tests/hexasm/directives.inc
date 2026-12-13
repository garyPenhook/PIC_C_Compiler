#define STEPS 3
load    MACRO value, where
        LOCAL again
        movlw value
again:  movwf BANKMASK(where)
        ENDM
