; machine: atari 2600
; ch09_colours.asm: the colours. A row for each of the 16 hues, and 8 brightnesses across it, each 15 pixels wide: all
; 128 colours at once on NTSC. On PAL the top two rows and the bottom two are greys; on SECAM every row is the same
; eight colours. Chapter 9, Colours and TV systems. CC0.

TV              equ     0               ; 0 NTSC, 1 PAL, 2 SECAM

        processor 6502
        include "startup.asm"

        seg.u   Variables
        org     FREE_RAM
Hue             ds      1               ; the row's colour, in bits 4 to 7

        seg     Code
        org     PROGRAM

Init:
Blank:
Overscan:
        rts

; Sixteen rows of 12 lines, the last of each black: changing the row takes that line.
Kernel:
        lda     #0
        sta     Hue
        ldx     #11
Line:
        sta     WSYNC                   ; 0
        lda     #BLACK                  ; 2
        sta     COLUBK                  ; 5: the left edge, black
        ldy     #2                      ; 7
Wait:
        dey
        bne     Wait                    ; 16
        nop
        nop                             ; 20
        lda     Hue                     ; 23
        clc                             ; 25
        sta     COLUBK                  ; 28: pixel 16, the darkest
        adc     #2                      ; the next brightness is 2 more: bit 0 of a colour isn't used
        sta     COLUBK                  ; 33
        adc     #2
        sta     COLUBK                  ; 38
        adc     #2
        sta     COLUBK                  ; 43
        adc     #2
        sta     COLUBK                  ; 48
        adc     #2
        sta     COLUBK                  ; 53
        adc     #2
        sta     COLUBK                  ; 58
        adc     #2
        sta     COLUBK                  ; 63: pixel 121, the brightest, to the right edge
        dex                             ; 65
        bne     Line                    ; 68
        sta     WSYNC                   ; the twelfth line
        stx     COLUBK                  ; X is 0: black
        ldx     #11
        lda     Hue
        clc
        adc     #$10                    ; the next hue
        sta     Hue
        bne     Line                    ; round to 0 again after the sixteenth
        rts

        org     $FFFC
        .word   Reset
        .word   Reset
