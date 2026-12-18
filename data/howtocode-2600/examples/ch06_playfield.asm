; machine: atari 2600
; ch06_playfield.asm: a picture in the playfield. 24 rows of 8 lines, 40 blocks across: the left half is drawn
; here, and the TIA mirrors it for the right. The sky's colour changes with each row. Chapter 6, The playfield. CC0.

TV              equ     0               ; 0 NTSC, 1 PAL, 2 SECAM

        processor 6502
        include "startup.asm"

        seg     Code
        org     PROGRAM

Init:
        lda     #1
        sta     CTRLPF                  ; bit 0: the right half mirrors the left
        lda     #GREY
        sta     COLUPF
Blank:
Overscan:
        rts

; X is the row. Its colour and PF0 have to be written before pixel 0 (cycle 22), so they're loaded at the end of the
; line before and only stored after it; PF1 isn't drawn until cycle 28, nor PF2 until 38, so they can follow.
Kernel:
        ldx     #0
Row:
        lda     Sky,x
        ldy     Left0,x
        sta     WSYNC                   ; the first line of the row
        sta     COLUBK                  ; 3
        sty     PF0                     ; 6
        lda     Left1,x
        sta     PF1                     ; 13
        lda     Left2,x
        sta     PF2                     ; 20
        ldy     #7
RowLine:
        sta     WSYNC                   ; and seven more: the TIA keeps the playfield till it's changed
        dey
        bne     RowLine
        inx
        cpx     #24
        bne     Row

        lda     #0
        sta     COLUBK
        sta     PF0                     ; all off, or the last row would carry on down the overscan
        sta     PF1
        sta     PF2
        rts

; The rows' bytes, top first. The picture is beside them: PF0's four blocks are its bits 4 to 7, left to right;
; PF1's are its bits 7 to 0; PF2's are 0 to 7. So PF0 and PF2 are written backwards.
Left0:
        .byte   %00000000               ; ....................
        .byte   %00000000               ; ....................
        .byte   %00000000               ; ....................
        .byte   %00000000               ; ....................
        .byte   %00000000               ; ....................
        .byte   %10000000               ; ...#................
        .byte   %10000000               ; ...#................
        .byte   %11000000               ; ..##................
        .byte   %11000000               ; ..##................
        .byte   %11000000               ; ..##...........#.#.#
        .byte   %11000000               ; ..##...........#####
        .byte   %11000000               ; ..##............####
        .byte   %10100000               ; .#.#.#.#........####
        .byte   %11100000               ; .#####.#........####
        .byte   %11100000               ; .#####.#.#.#.#.#####
        .byte   %11100000               ; .#######.#.#.#.#####
        .byte   %11100000               ; .###################
        .byte   %01100000               ; .##.#########.######
        .byte   %01100000               ; .##.#########.######
        .byte   %11100000               ; .################...
        .byte   %11100000               ; .###############....
        .byte   %11100000               ; .###############....
        .byte   %11110000               ; ####################
        .byte   %11110000               ; ####################
Left1:
        .byte   %00000000
        .byte   %00000000
        .byte   %00000000
        .byte   %00000000
        .byte   %00000000
        .byte   %00000000
        .byte   %00000000
        .byte   %00000000
        .byte   %00000000
        .byte   %00000000
        .byte   %00000000
        .byte   %00000000
        .byte   %01010000
        .byte   %11010000
        .byte   %11010101
        .byte   %11110101
        .byte   %11111111
        .byte   %11111111
        .byte   %11111111
        .byte   %11111111
        .byte   %11111111
        .byte   %11111111
        .byte   %11111111
        .byte   %11111111
Left2:
        .byte   %00000000
        .byte   %00000000
        .byte   %00000000
        .byte   %00000000
        .byte   %00000000
        .byte   %00000000
        .byte   %00000000
        .byte   %00000000
        .byte   %00000000
        .byte   %10101000
        .byte   %11111000
        .byte   %11110000
        .byte   %11110000
        .byte   %11110000
        .byte   %11111010
        .byte   %11111010
        .byte   %11111111
        .byte   %11111101
        .byte   %11111101
        .byte   %00011111
        .byte   %00001111
        .byte   %00001111
        .byte   %11111111
        .byte   %11111111

        if TV == 0
Sky:    .byte   $80,$80,$82,$82,$84,$84,$86,$86,$76,$66,$66,$56
        .byte   $48,$48,$4A,$3A,$3A,$2A,$2A,$2C,$2C,$2C,$C4,$C4
        endif
        if TV == 1
Sky:    .byte   $B0,$B0,$B2,$B2,$B4,$B4,$B6,$B6,$A6,$A6,$86,$86
        .byte   $68,$68,$6A,$4A,$4A,$2A,$2A,$2C,$2C,$2C,$54,$54
        endif
        if TV == 2
Sky:    .byte   $02,$02,$02,$02,$02,$02,$02,$02,$06,$06,$06,$06
        .byte   $04,$04,$04,$04,$0C,$0C,$0C,$0C,$0C,$0C,$08,$08
        endif

        org     $FFFC
        .word   Reset
        .word   Reset
