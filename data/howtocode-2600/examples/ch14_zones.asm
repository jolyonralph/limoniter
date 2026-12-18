; machine: atari 2600
; ch14_zones.asm: twelve sprites from two players. The picture is six zones, and each puts both players somewhere
; new, with new colours and new shapes, in the few lines between it and the last. Chapter 14, Speed. CC0.

TV              equ     0               ; 0 NTSC, 1 PAL, 2 SECAM

        processor 6502
        include "startup.asm"

ZONES           equ     6               ; of 32 lines

        seg.u   Variables
        org     FREE_RAM
Left            ds      ZONES           ; each zone's two pixels across
Right           ds      ZONES
Zone            ds      1
Shape0          ds      2               ; where this zone's shapes are
Shape1          ds      2

        seg     Code
        org     PROGRAM

Init:
        ldx     #ZONES-1
Start:
        lda     Lefts,x
        sta     Left,x
        lda     Rights,x
        sta     Right,x
        dex
        bpl     Start
        lda     #>Shapes                ; every shape is in one page, so only the low bytes ever change
        sta     Shape0+1
        sta     Shape1+1
Blank:
        rts
Lefts:
        .byte   10,40,70,100,130,20
Rights:
        .byte   150,120,90,60,30,0

; The left ones go right and the right ones left, a pixel a frame, round the edges.
Overscan:
        ldx     #ZONES-1
Move:
        inc     Left,x
        lda     Left,x
        cmp     #160
        bcc     LeftOn
        lda     #0
        sta     Left,x
LeftOn:
        lda     Right,x
        bne     RightOn
        lda     #160
        sta     Right,x
RightOn:
        dec     Right,x
        dex
        bpl     Move
        rts

; Each zone: 4 lines for two SetXs, one to load the colours, one for HMOVE, 16 for the shapes and 10 of nothing.
Kernel:
        lda     #0
        sta     Zone
NextZone:
        ldy     Zone
        lda     Left,y                  ; LDA zero page,Y doesn't exist: this is LDA abs,Y, a cycle longer
        ldx     #0
        jsr     SetX                    ; its first WSYNC ends the line it's called on
        ldy     Zone
        lda     Right,y
        inx
        jsr     SetX
        ldy     Zone
        lda     Colours0,y
        sta     COLUP0
        lda     Colours1,y
        sta     COLUP1
        lda     Pictures0,y
        sta     Shape0
        lda     Pictures1,y
        sta     Shape1
        sta     WSYNC
        sta     HMOVE
        ldy     #7
        sta     WSYNC
Draw:
        lda     (Shape0),y              ; 10, after the DEY and BPL
        sta     GRP0                    ; 13
        lda     (Shape1),y              ; 18
        sta     GRP1                    ; 21: both before the line is seen
        sta     WSYNC
        sta     WSYNC                   ; two lines each
        dey
        bpl     Draw
        iny                             ; 0
        sty     GRP0
        sty     GRP1
        ldy     #10
Rest:
        sta     WSYNC
        dey
        bne     Rest
        inc     Zone
        lda     Zone
        cmp     #ZONES
        bne     NextZone
        rts

Colours0:
        .byte   RED,ORANGE,YELLOW,GREEN,SKY,PINK
Colours1:
        .byte   SKY,PINK,RED,ORANGE,YELLOW,GREEN
Pictures0:
        .byte   <Bird,<Fish,<Bird,<Fish,<Bird,<Fish
Pictures1:
        .byte   <Star,<Star,<Ghost,<Ghost,<Star,<Ghost

        align   256
Shapes:                                 ; upside down
Bird:   .byte   %00011000,%00111100,%01111111,%11111110,%11011000,%10011000,%00001110,%00000100
Fish:   .byte   %00000000,%00111001,%01111111,%11111110,%10111111,%01111111,%00111001,%00010000
Star:   .byte   %10000010,%11000110,%01101100,%00111000,%11111110,%00111000,%00111000,%00010000
Ghost:  .byte   %10101010,%11111110,%11111110,%11111110,%10010010,%10010010,%01111100,%00111000

        org     $FFFC
        .word   Reset
        .word   Reset
