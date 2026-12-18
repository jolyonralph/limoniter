; machine: atari 2600
; ch07_position.asm: the five objects, each put at any pixel by SetX. Each band has one of them under a ruler whose
; marks are 8 pixels apart: player 0, player 1, missile 0, missile 1 and the ball, moving right at different
; speeds. Chapter 7, Players, missiles and the ball. CC0.

TV              equ     0               ; 0 NTSC, 1 PAL, 2 SECAM

        processor 6502
        include "startup.asm"

        seg.u   Variables
        org     FREE_RAM
Places          ds      5               ; each object's pixel, in SetX's order
Count           ds      1

        seg     Code
        org     PROGRAM

Init:
        lda     #RED
        sta     COLUP0
        lda     #YELLOW
        sta     COLUP1
        lda     #WHITE
        sta     COLUPF
        lda     #$10
        sta     NUSIZ0                  ; missile 0 two pixels wide,
        lda     #$20
        sta     NUSIZ1                  ; missile 1 four,
        lda     #$30
        sta     CTRLPF                  ; and the ball eight
        ldx     #4
Start:
        txa
        sta     Places,x                ; 0 to 4, to begin with
        dex
        bpl     Start
        rts

; Object 0 moves a pixel every frame, object 1 every other frame, and so on, each going round from 159 to 0.
Overscan:
        ldx     #4
Move:
        lda     Frames
        and     Slow,x
        bne     Still
        inc     Places,x
        lda     Places,x
        cmp     #160
        bcc     Still
        lda     #0
        sta     Places,x
Still:
        dex
        bpl     Move
        rts
Slow:
        .byte   0,1,3,7,15

; All five, two lines each, and one HMOVE for them all.
Blank:
        ldx     #4
Place:
        lda     Places,x
        jsr     SetX
        dex
        bpl     Place
        sta     WSYNC
        sta     HMOVE
        rts

; One line, then five bands of 38, and one more. GRP0, GRP1, ENAM0, ENAM1 and ENABL are next to each other in the TIA,
; in SetX's order, so STA GRP0,X turns any of the five on.
Kernel:
        ldx     #0
Band:
        lda     #$50
        ldy     #6                      ; the ruler, six lines
        sta     WSYNC
        sta     PF0                     ; 3
        lda     #$AA
        sta     PF1
        lda     #$55
        sta     PF2
Ruler:
        sta     WSYNC
        dey
        bne     Ruler
        sty     PF0                     ; Y is 0
        sty     PF1
        sty     PF2
        lda     #$FF
        ldy     #30
        sta     WSYNC
        sta     GRP0,x                  ; the object on
Shown:
        sta     WSYNC
        dey
        bne     Shown
        sty     GRP0,x
        inx
        cpx     #5
        bne     Band

        sta     WSYNC
        sta     WSYNC
        rts

        org     $FFFC
        .word   Reset
        .word   Reset
