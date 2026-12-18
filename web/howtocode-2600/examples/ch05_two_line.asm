; machine: atari 2600
; ch05_two_line.asm: a two-line kernel. Two players move up and down at different speeds, each drawn by code that
; has two lines, 152 cycles, to work in; VDELP0 and VDELP1 put each on any line, not only on every other one.
; Chapter 5, The kernel. CC0.

TV              equ     0               ; 0 NTSC, 1 PAL, 2 SECAM

        processor 6502
        include "startup.asm"

HEIGHT          equ     8               ; rows in each shape, two lines a row

        seg.u   Variables
        org     FREE_RAM
Y0              ds      1               ; each player's top line
Y1              ds      1
Pair0           ds      1               ; and the pair of lines that's in
Pair1           ds      1

        seg     Code
        org     PROGRAM

Init:
        lda     #RED
        sta     COLUP0
        lda     #YELLOW
        sta     COLUP1
        lda     #BLUE
        sta     COLUPF
        lda     #1
        sta     CTRLPF                  ; the playfield mirrored
        lda     #$30
        sta     PF0                     ; a wall down each side
        rts

Overscan:
        lda     Frames
        bpl     Down0                   ; 0 to 127 and back
        eor     #$FF
Down0:
        clc
        adc     #20
        sta     Y0                      ; 20 to 147
        lda     Frames
        asl                             ; the other goes twice as fast
        bcc     Down1
        eor     #$FF
Down1:
        lsr
        clc
        adc     #40
        sta     Y1                      ; 40 to 167
        rts

Blank:
        lda     #56
        ldx     #0
        jsr     SetX
        lda     #96
        ldx     #1
        jsr     SetX
        sta     WSYNC
        sta     HMOVE
; A line is a pair of lines and a half: Y / 2 says which pair, and the bit left over goes in VDELPx, which shows the
; player a line later.
        lda     Y0
        lsr
        sta     Pair0
        lda     #0
        rol                             ; the carry LSR left
        sta     VDELP0
        ldy     Y1                      ; GRP1 is written on the second line of each pair, so it's a line down already
        dey
        tya
        lsr
        sta     Pair1
        lda     #0
        rol
        sta     VDELP1
        rts

; One line, then 95 pairs, then one more. Y counts the pairs. At the top of the loop, A is what GRP0 is to be.
Kernel:
        ldy     #0
        tya
Pairs:
        sta     WSYNC                   ; the first line of the pair
        sta     GRP0                    ; 3: before the line is seen
        tya                             ; 5
        sec                             ; 7
        sbc     Pair1                   ; 10: how far down the shape this pair is
        cmp     #HEIGHT                 ; 12: off the top is a big number, so one test does for both ends
        bcs     Nothing1
        tax
        lda     Shape1,x
        bcc     Draw1                   ; always: the carry's still clear
Nothing1:
        lda     #0
Draw1:
        sta     WSYNC                   ; the second line
        sta     GRP1                    ; 3
        iny                             ; 5: player 0, for the next pair
        tya
        sec
        sbc     Pair0
        cmp     #HEIGHT
        bcs     Nothing0
        tax
        lda     Shape0,x
        bcc     Draw0
Nothing0:
        lda     #0
Draw0:
        cpy     #95                     ; leaves A alone
        bne     Pairs                   ; at most 33 cycles of each 76 used: there's room for a playfield too

        sta     WSYNC
        lda     #0
        sta     GRP0                    ; GRP0 twice, with GRP1 between: with VDEL on, each player has an old
        sta     GRP1                    ; shape waiting as well as a new one
        sta     GRP0
        sta     WSYNC
        rts

Shape0:
        .byte   %00011000
        .byte   %00111100
        .byte   %01111110
        .byte   %11011011
        .byte   %11111111
        .byte   %00100100
        .byte   %01011010
        .byte   %10100101
Shape1:
        .byte   %00111100
        .byte   %01111110
        .byte   %11111111
        .byte   %11100111
        .byte   %11100111
        .byte   %11111111
        .byte   %01111110
        .byte   %00111100

        org     $FFFC
        .word   Reset
        .word   Reset
