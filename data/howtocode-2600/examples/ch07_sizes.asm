; machine: atari 2600
; ch07_sizes.asm: what NUSIZ0 does. Eight bands, one for each value of its low three bits: one to three copies of
; the player, or one twice or four times as wide. Each is drawn as it is and then reflected, with missile 0 beside it,
; which is copied with it and is 1, 2, 4 or 8 pixels wide. Chapter 7, Players, missiles and the ball. CC0.

TV              equ     0               ; 0 NTSC, 1 PAL, 2 SECAM

        processor 6502
        include "startup.asm"

        seg     Code
        org     PROGRAM

Init:
        lda     #YELLOW
        sta     COLUP0
Overscan:
        rts

Blank:
        lda     #20
        ldx     #0
        jsr     SetX                    ; player 0 at 20,
        lda     #8
        ldx     #2
        jsr     SetX                    ; missile 0 at 8
        sta     WSYNC
        sta     HMOVE
        rts

; Eight bands of 24 lines.
Kernel:
        ldx     #0
Band:
        sta     WSYNC
        txa
        ora     NuSizes,x               ; the band is the player's copies and width; the table, the missile's width
        sta     NUSIZ0
        lda     #0
        sta     REFP0
        jsr     DrawF                   ; 9 lines
        sta     WSYNC
        lda     #8
        sta     REFP0
        jsr     DrawF
        sta     WSYNC
        sta     WSYNC
        sta     WSYNC
        sta     WSYNC
        inx
        cpx     #8
        bne     Band
        lda     #0
        sta     REFP0
        rts
NuSizes:
        .byte   $00,$10,$20,$30,$00,$10,$20,$30

; The letter F, eight lines, with the missile on beside it.
DrawF:
        ldy     #7
DrawLine:
        lda     Shape,y
        sta     WSYNC
        sta     GRP0
        lda     #2
        sta     ENAM0
        dey
        bpl     DrawLine
        lda     #0
        sta     WSYNC
        sta     GRP0
        sta     ENAM0
        rts

; Upside down, as most shapes in 2600 programs are: counting Y down to 0 saves a CPY on every line.
Shape:
        .byte   %11000000
        .byte   %11000000
        .byte   %11000000
        .byte   %11111000
        .byte   %11111000
        .byte   %11000000
        .byte   %11111111
        .byte   %11111111

        org     $FFFC
        .word   Reset
        .word   Reset
