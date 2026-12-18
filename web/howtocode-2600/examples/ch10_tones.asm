; machine: atari 2600
; ch10_tones.asm: every sound the TIA makes. The joystick's up and down choose the kind (AUDC0, 0 to 15: the upper
; marker), left and right the pitch (AUDF0, 0 to 31: the lower one), and the button stops it. Chapter 10, Sound.
; CC0.

TV              equ     0               ; 0 NTSC, 1 PAL, 2 SECAM

        processor 6502
        include "startup.asm"

        seg.u   Variables
        org     FREE_RAM
Kind            ds      1
Pitch           ds      1
Which           ds      1

        seg     Code
        org     PROGRAM

Init:
        lda     #4                      ; a pure tone, in the middle
        sta     Kind
        lda     #15
        sta     Pitch
        lda     #YELLOW
        sta     COLUP0
        lda     #GREEN
        sta     COLUP1
        lda     #GREY
        sta     COLUPF
        rts

Overscan:
        lda     Kind
        sta     AUDC0
        lda     Pitch
        sta     AUDF0
        ldx     #10
        bit     INPT4                   ; bit 7 is 0 while the button is down
        bmi     Loud
        ldx     #0
Loud:
        stx     AUDV0
        lda     Frames
        and     #7                      ; a step every 8 frames
        bne     Done
        lda     SWCHA                   ; right, left, down, up: 0 where it's pushed
        asl
        bcs     NotRight
        inc     Pitch
NotRight:
        asl
        bcs     NotLeft
        dec     Pitch
NotLeft:
        asl
        bcs     NotDown
        dec     Kind
NotDown:
        asl
        bcs     NotUp
        inc     Kind
NotUp:
        lda     Pitch                   ; round from 31 to 0, and 0 to 31
        and     #31
        sta     Pitch
        lda     Kind
        and     #15
        sta     Kind
Done:
        rts

Blank:
        lda     Kind                    ; 8 pixels for each kind
        asl
        asl
        asl
        adc     #16                     ; the carry's clear: the number was small
        ldx     #0
        jsr     SetX
        lda     Pitch                   ; and 4 for each pitch
        asl
        asl
        adc     #16
        ldx     #1
        jsr     SetX
        sta     WSYNC
        sta     HMOVE
        rts

; Two bands of 96 lines, each a ruler marked every 8 pixels with its marker under it. X says which.
Kernel:
        ldx     #0
Band:
        stx     Which
        ldy     #30
Gap:
        sta     WSYNC
        dey
        bne     Gap
        ldy     #8
Ruler:
        sta     WSYNC
        lda     #0
        sta     PF0                     ; 5: nothing at the left edge,
        lda     #$AA
        sta     PF1                     ; 10: blocks 4 pixels wide, 8 apart, from pixel 16 to pixel 143,
        lda     #$55
        sta     PF2                     ; 15
        ldx     #2
RulerWait:
        dex
        bne     RulerWait               ; 26
        lda     #$50
        sta     PF0                     ; 31: and marks in the middle, when PF0 is drawn again
        dey
        bne     Ruler
        sty     PF0
        sty     PF1
        sty     PF2
        ldx     Which
        lda     #%11110000
        sta     GRP0,x
        ldy     #16
Marker:
        sta     WSYNC
        dey
        bne     Marker
        sty     GRP0,x
        ldy     #42
Rest:
        sta     WSYNC
        dey
        bne     Rest
        inx
        cpx     #2
        bne     Band
        rts

        org     $FFFC
        .word   Reset
        .word   Reset
