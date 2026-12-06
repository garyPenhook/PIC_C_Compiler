/* the assembly module of asm_module.c; preprocessed, being a .S file */
#include <xc.inc>

GLOBAL _swap, _sum, _count_up
GLOBAL C_left, C_right, C_table, C_total, C_calls

PSECT mod_data,class=RAM,space=1,delta=1
held:   DS 1
index:  DS 1
scratch: DS 20

PSECT modtext,class=CODE,delta=2
_swap:
    banksel C_left
    movf C_left, w
    banksel held
    movwf held
    banksel C_right
    movf C_right, w
    banksel C_left
    movwf C_left
    banksel held
    movf held, w
    banksel C_right
    movwf C_right
    ; overwrite every byte this module owns
    banksel scratch
    movlw 20
    movwf index
    movlw low scratch
    movwf FSR0L
    movlw high scratch
    movwf FSR0H
    movlw 0xFF
fill:
    movwi FSR0++
    decfsz index, f
    goto fill
    return

_sum:
    movlw 8
    banksel index
    movwf index
    movlw low C_table
    movwf FSR0L
    movlw high C_table
    movwf FSR0H
    banksel C_total
    clrf C_total
    clrf C_total+1
next:
    moviw FSR0++
    banksel C_total
    addwf C_total, f
    movlw 0
    addwfc C_total+1, f
    banksel index
    decfsz index, f
    goto next
    return

_count_up:
    banksel C_calls
    incf C_calls, f
    return
