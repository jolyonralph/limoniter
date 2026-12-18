; machine: atari 2600
; ch11_paddles.asm: a paddle, read while the picture is drawn. The paddle's capacitor is emptied in the blank, and
; each line asks whether it has charged yet: the line it does is how far round the knob is. The background changes
; colour on that line, and the bat at the bottom goes to the same number across. Its button makes the bat white.
; Plug the paddles into the left socket. Chapter 11, Input. CC0.

TV              equ     0               ; 0 NTSC, 1 PAL, 2 SECAM

        processor 6502
        include "startup.asm"

        seg.u   Variables
        org     FREE_RAM
Reading         ds      1               ; the last line the paddle hadn't charged by

        seg     Code
        org     PROGRAM

Init:
        rts

Overscan:
        lda     #$82                    ; bit 7 grounds the paddles' capacitors (and bit 1 keeps the picture off):
        sta     VBLANK                  ; the startup writes 0 as the picture starts, and they start charging
        ldx     #YELLOW
        bit     SWCHA                   ; the paddles' buttons are where the joysticks' right is: bit 7, 0 pressed
        bmi     NotPressed
        ldx     #WHITE
NotPressed:
        stx     COLUP0
        rts

Blank:
        lda     Reading                 ; 0 to 190: 152 is as far right as the bat goes
        cmp     #152
        bcc     OnScreen
        lda     #152
OnScreen:
        ldx     #0
        jsr     SetX
        sta     WSYNC
        sta     HMOVE
        rts

; Y is the line.
Kernel:
        ldy     #0
Line:
        ldx     #GREEN
        lda     INPT0                   ; bit 7: 1 once it has charged
        bmi     Charged
        sty     Reading
        ldx     #BLUE
Charged:
        tya
        sec
        sbc     #176                    ; the bat is 8 lines, from 176
        cmp     #8
        lda     #0
        bcs     NoBat
        lda     #$FF
NoBat:
        sta     WSYNC
        sta     GRP0
        stx     COLUBK
        iny
        cpy     #191
        bne     Line
        sta     WSYNC
        lda     #0
        sta     GRP0
        sta     COLUBK
        rts

        org     $FFFC
        .word   Reset
        .word   Reset
