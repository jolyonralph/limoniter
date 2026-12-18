; machine: atari 2600
; ch07_bounce.asm: a ball that bounces off the playfield and off a player, found by the TIA's collision latches. It
; moves across on one frame and down on the next, so when it has hit something, the direction it last moved in is the
; one to turn round. Chapter 7, Players, missiles and the ball. CC0.

TV              equ     0               ; 0 NTSC, 1 PAL, 2 SECAM

        processor 6502
        include "startup.asm"

BOX_X           equ     76              ; the player, drawn as a box
BOX_TOP         equ     80
BOX_HEIGHT      equ     32
BALL_HEIGHT     equ     4

        seg.u   Variables
        org     FREE_RAM
Place           ds      2               ; the ball's pixel across, and its top line
Step            ds      2               ; what's added to each: 2, or -2
Axis            ds      1               ; which moved last: 0 across, 1 down
Hits            ds      1               ; counts the bounces

        seg     Code
        org     PROGRAM

Init:
        lda     #WHITE
        sta     COLUPF
        lda     #$21
        sta     CTRLPF                  ; the playfield mirrored, the ball 4 pixels wide
        lda     #30
        sta     Place
        lda     #40
        sta     Place+1
        lda     #2
        sta     Step
        sta     Step+1
        rts

; The picture has just been drawn, so the latches say what the ball touched where it was drawn.
Overscan:
        ldx     Axis
        bit     CXBLPF                  ; bit 7, the ball and the playfield: BIT puts it in N,
        bmi     Hit
        bit     CXP0FB                  ; and bit 6, player 0 and the ball, in V
        bvc     Missed
Hit:
        lda     Place,x                 ; back to where it was before it moved, which touched nothing,
        sec
        sbc     Step,x
        sta     Place,x
        lda     #0                      ; and the other way from now on
        sec
        sbc     Step,x
        sta     Step,x
        inc     Hits
Missed:
        sta     CXCLR                   ; the latches stay set until they're cleared
        txa
        eor     #1
        sta     Axis
        tax                             ; now the other direction
        lda     Place,x
        clc
        adc     Step,x
        sta     Place,x
        lda     Hits                    ; the box's colour changes with every bounce
        asl
        asl
        asl
        asl
        ora     #$08
        sta     COLUP0
        rts

Blank:
        lda     Place
        ldx     #4
        jsr     SetX
        lda     #BOX_X
        ldx     #0
        jsr     SetX
        sta     WSYNC
        sta     HMOVE
        rts

; 8 lines of wall, 176 with a wall down each side, and 8 of wall. Y is the line.
Kernel:
        lda     #$F0
        sta     PF0
        lda     #$FF
        sta     PF1
        sta     PF2
        ldy     #0
Top:
        tya                             ; the ball is drawn in the walls too, or it could never touch them
        sec
        sbc     Place+1
        cmp     #BALL_HEIGHT
        lda     #0
        bcs     NoBallYet
        lda     #2
NoBallYet:
        sta     WSYNC
        sta     ENABL
        iny
        cpy     #8
        bne     Top
        lda     #$10
        sta     PF0
        lda     #0
        sta     PF1
        sta     PF2
Middle:
        tya                             ; the next line's ball,
        sec
        sbc     Place+1
        cmp     #BALL_HEIGHT            ; carry clear if it's on it
        lda     #0
        bcs     NoBall
        lda     #2
NoBall:
        tax
        tya                             ; and its box
        sec
        sbc     #BOX_TOP
        cmp     #BOX_HEIGHT
        lda     #0
        bcs     NoBox
        lda     #$FF
NoBox:
        sta     WSYNC
        sta     GRP0                    ; 3
        stx     ENABL                   ; 6
        iny
        cpy     #184
        bne     Middle
        lda     #$F0
        sta     WSYNC
        sta     PF0
        lda     #$FF
        sta     PF1
        sta     PF2
Bottom:
        sta     WSYNC
        iny
        cpy     #191
        bne     Bottom
        lda     #0
        sta     ENABL
        sta     PF0
        sta     PF1
        sta     PF2
        rts

        org     $FFFC
        .word   Reset
        .word   Reset
