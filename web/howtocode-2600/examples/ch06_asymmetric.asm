; machine: atari 2600
; ch06_asymmetric.asm: a playfield whose two halves are different: three words, 40 blocks across. The TIA only holds
; half a line, so every line writes PF0, PF1 and PF2 twice: the left half's in the blank before it, and the right
; half's once the left has been drawn. Chapter 6, The playfield. CC0.

TV              equ     0               ; 0 NTSC, 1 PAL, 2 SECAM

        processor 6502
        include "startup.asm"

ROWS            equ     21              ; of 9 lines: 189, and 3 more

        seg     Code
        org     PROGRAM

Init:
        lda     #YELLOW
        sta     COLUPF
        lda     #BLUE
        sta     COLUBK                  ; CTRLPF is 0: the right half repeats the left, and isn't mirrored
Blank:
Overscan:
        rts

; The numbers are the cycle each instruction ends on. PF0's second copy is drawn from cycle 49, PF1's from 55 and
; PF2's from 65, so each must be written before then, and after the first copy of the same register is drawn (by
; 28, 39 and 49).
Kernel:
        sta     WSYNC
        ldy     #0
Row:
        ldx     #9
RowLine:
        sta     WSYNC                   ; 0
        lda     Left0,y                 ; 4: the tables are each inside a page, so these are 4 and not 5
        sta     PF0                     ; 7
        lda     Left1,y
        sta     PF1                     ; 14
        lda     Left2,y
        sta     PF2                     ; 21
        nop
        nop
        nop                             ; 27
        lda     Right0,y
        sta     PF0                     ; 34: after 28, before 49
        nop                             ; 36
        lda     Right1,y
        sta     PF1                     ; 43: after 39, before 55
        nop                             ; 45
        lda     Right2,y
        sta     PF2                     ; 52: after 49, before 65
        dex                             ; 54
        bne     RowLine                 ; 57
        iny
        cpy     #ROWS
        bne     Row

        sta     WSYNC
        lda     #0
        sta     PF0
        sta     PF1
        sta     PF2
        sta     WSYNC
        rts

        align   256                     ; the six tables are 126 bytes: all in one page
Left0:
        .byte   %00000000               ; ....................
        .byte   %00000000               ; ........#.#.###.#.#.
        .byte   %00000000               ; ........#.#.#.#.#.#.
        .byte   %00000000               ; ........###.#.#.#.#.
        .byte   %00000000               ; ........#.#.#.#.###.
        .byte   %00000000               ; ........#.#.###.#.#.
        .byte   %00000000               ; ....................
        .byte   %00000000               ; ....................
        .byte   %00000000               ; .............##.###.
        .byte   %00000000               ; ............#...#.#.
        .byte   %00000000               ; ............#...#.#.
        .byte   %00000000               ; ............#...#.#.
        .byte   %00000000               ; .............##.###.
        .byte   %00000000               ; ....................
        .byte   %00000000               ; ....................
        .byte   %00100000               ; .#..###..#..##..###.
        .byte   %01010000               ; #.#..#..#.#.#.#..#..
        .byte   %01110000               ; ###..#..###.##...#..
        .byte   %01010000               ; #.#..#..#.#.#.#..#..
        .byte   %01010000               ; #.#..#..#.#.#.#.###.
        .byte   %00000000               ; ....................
Left1:
        .byte   %00000000
        .byte   %00001010
        .byte   %00001010
        .byte   %00001110
        .byte   %00001010
        .byte   %00001010
        .byte   %00000000
        .byte   %00000000
        .byte   %00000000
        .byte   %00000000
        .byte   %00000000
        .byte   %00000000
        .byte   %00000000
        .byte   %00000000
        .byte   %00000000
        .byte   %11100100
        .byte   %01001010
        .byte   %01001110
        .byte   %01001010
        .byte   %01001010
        .byte   %00000000
Left2:
        .byte   %00000000
        .byte   %01010111
        .byte   %01010101
        .byte   %01010101
        .byte   %01110101
        .byte   %01010111
        .byte   %00000000
        .byte   %00000000
        .byte   %01110110
        .byte   %01010001
        .byte   %01010001
        .byte   %01010001
        .byte   %01110110
        .byte   %00000000
        .byte   %00000000
        .byte   %01110011
        .byte   %00100101
        .byte   %00100011
        .byte   %00100101
        .byte   %01110101
        .byte   %00000000
Right0:
        .byte   %00000000               ; ....................
        .byte   %00000000               ; ....###.###.........
        .byte   %00000000               ; .....#..#.#.........
        .byte   %00000000               ; .....#..#.#.........
        .byte   %00000000               ; .....#..#.#.........
        .byte   %00000000               ; .....#..###.........
        .byte   %00000000               ; ....................
        .byte   %00000000               ; ....................
        .byte   %00110000               ; ##..###.............
        .byte   %01010000               ; #.#.#...............
        .byte   %01010000               ; #.#.##..............
        .byte   %01010000               ; #.#.#...............
        .byte   %00110000               ; ##..###.............
        .byte   %00000000               ; ....................
        .byte   %00000000               ; ....................
        .byte   %00000000               ; ....##...##.###.###.
        .byte   %00000000               ; ......#.#...#.#.#.#.
        .byte   %00000000               ; .....#..###.#.#.#.#.
        .byte   %00000000               ; ....#...#.#.#.#.#.#.
        .byte   %00000000               ; ....###.###.###.###.
        .byte   %00000000               ; ....................
Right1:
        .byte   %00000000
        .byte   %11101110
        .byte   %01001010
        .byte   %01001010
        .byte   %01001010
        .byte   %01001110
        .byte   %00000000
        .byte   %00000000
        .byte   %11100000
        .byte   %10000000
        .byte   %11000000
        .byte   %10000000
        .byte   %11100000
        .byte   %00000000
        .byte   %00000000
        .byte   %11000110
        .byte   %00101000
        .byte   %01001110
        .byte   %10001010
        .byte   %11101110
        .byte   %00000000
Right2:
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
        .byte   %00000000
        .byte   %00000000
        .byte   %00000000
        .byte   %01110111
        .byte   %01010101
        .byte   %01010101
        .byte   %01010101
        .byte   %01110111
        .byte   %00000000

        org     $FFFC
        .word   Reset
        .word   Reset
