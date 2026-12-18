; machine: atari 2600
; ch13_superchip.asm: a 16K cartridge, switched the F6 way, with the Superchip's 128 bytes of RAM. A message scrolls
; across the playfield: it's read from bank 0, its letters' shapes from bank 1, and the 48 bytes it's drawn from are in
; the cartridge's RAM. Chapter 13, Bank switching. CC0.

TV              equ     0               ; 0 NTSC, 1 PAL, 2 SECAM

        processor 6502
        include "vcs.asm"

BANK0           equ     $FFF6           ; touching one of these puts its bank in view
BANK1           equ     $FFF7
BANK2           equ     $FFF8
BANK3           equ     $FFF9
Start           equ     $FFD0           ; ch13_stubs.asm, the same in every bank
ReadText        equ     $FFD6
ReadFont        equ     $FFE0

; The Superchip's RAM is written at one address and read at another, 128 bytes on: the cartridge slot has no wire to
; say whether the processor is reading or writing. So INC, ASL and the rest, which do both, don't work on it.
WRITE           equ     $F000
READ            equ     $F080
ROWS            equ     8               ; the message's rows: six bytes each, one for each playfield register

        if TV == 0
BLANK_TIME      equ     44              ; as in startup.asm, which chapter 4 explains
OVERSCAN_TIME   equ     34
        else
BLANK_TIME      equ     77
OVERSCAN_TIME   equ     60
        endif

        seg.u   Variables
        org     $80
Frames          ds      1
Place           ds      1               ; where in the message the next letter is
Columns         ds      1               ; how many of this letter's columns are still to come
Letter          ds      2               ; where its shape is
Shape           ds      ROWS            ; its eight rows, the next column in bit 7

; ---- bank 0: the message ----

        seg     Code
        org     $1000
        rorg    $F000
        ds      256,$FF                 ; the RAM hides the first 256 bytes of every bank. Keep them all the same:
Text:                                   ; that's how emulators know a Superchip cartridge
        .byte   "HOW TO CODE: THE ATARI 2600.  "
        .byte   "THIS MESSAGE IS IN BANK 0, ITS LETTERS ARE IN BANK 1, "
        .byte   "AND THE PICTURE IS IN THE SUPERCHIP'S RAM.      ",0
        org     $1FD0
        rorg    $FFD0
        include "ch13_stubs.asm"
        org     $1FFC
        rorg    $FFFC
        .word   Start
        .word   Start

; ---- bank 1: the letters, from the space (32) to Z (90), 8 bytes each, 5 columns wide from bit 7 ----

        org     $2000
        rorg    $F000
        ds      256,$FF
Font:
        .byte   $00,$00,$00,$00,$00,$00,$00,$00         ; space
        .byte   $20,$20,$20,$20,$20,$00,$20,$00         ; !
        .byte   $00,$00,$00,$00,$00,$00,$00,$00         ; "
        .byte   $00,$00,$00,$00,$00,$00,$00,$00         ; #
        .byte   $00,$00,$00,$00,$00,$00,$00,$00         ; $
        .byte   $00,$00,$00,$00,$00,$00,$00,$00         ; %
        .byte   $00,$00,$00,$00,$00,$00,$00,$00         ; &
        .byte   $20,$20,$40,$00,$00,$00,$00,$00         ; '
        .byte   $00,$00,$00,$00,$00,$00,$00,$00         ; (
        .byte   $00,$00,$00,$00,$00,$00,$00,$00         ; )
        .byte   $00,$00,$00,$00,$00,$00,$00,$00         ; *
        .byte   $00,$00,$00,$00,$00,$00,$00,$00         ; +
        .byte   $00,$00,$00,$00,$20,$20,$40,$00         ; ,
        .byte   $00,$00,$00,$70,$00,$00,$00,$00         ; -
        .byte   $00,$00,$00,$00,$00,$60,$60,$00         ; .
        .byte   $00,$00,$00,$00,$00,$00,$00,$00         ; /
        .byte   $70,$88,$98,$A8,$C8,$88,$70,$00         ; 0
        .byte   $20,$60,$20,$20,$20,$20,$70,$00         ; 1
        .byte   $70,$88,$08,$30,$40,$80,$F8,$00         ; 2
        .byte   $F0,$08,$08,$70,$08,$08,$F0,$00         ; 3
        .byte   $10,$30,$50,$90,$F8,$10,$10,$00         ; 4
        .byte   $F8,$80,$F0,$08,$08,$88,$70,$00         ; 5
        .byte   $70,$80,$80,$F0,$88,$88,$70,$00         ; 6
        .byte   $F8,$08,$10,$20,$40,$40,$40,$00         ; 7
        .byte   $70,$88,$88,$70,$88,$88,$70,$00         ; 8
        .byte   $70,$88,$88,$78,$08,$08,$70,$00         ; 9
        .byte   $00,$60,$60,$00,$60,$60,$00,$00         ; :
        .byte   $00,$00,$00,$00,$00,$00,$00,$00         ; ;
        .byte   $00,$00,$00,$00,$00,$00,$00,$00         ; <
        .byte   $00,$00,$00,$00,$00,$00,$00,$00         ; =
        .byte   $00,$00,$00,$00,$00,$00,$00,$00         ; >
        .byte   $70,$88,$10,$20,$20,$00,$20,$00         ; ?
        .byte   $00,$00,$00,$00,$00,$00,$00,$00         ; @
        .byte   $70,$88,$88,$F8,$88,$88,$88,$00         ; A
        .byte   $F0,$88,$88,$F0,$88,$88,$F0,$00         ; B
        .byte   $70,$88,$80,$80,$80,$88,$70,$00         ; C
        .byte   $F0,$88,$88,$88,$88,$88,$F0,$00         ; D
        .byte   $F8,$80,$80,$F0,$80,$80,$F8,$00         ; E
        .byte   $F8,$80,$80,$F0,$80,$80,$80,$00         ; F
        .byte   $70,$88,$80,$B8,$88,$88,$70,$00         ; G
        .byte   $88,$88,$88,$F8,$88,$88,$88,$00         ; H
        .byte   $70,$20,$20,$20,$20,$20,$70,$00         ; I
        .byte   $38,$10,$10,$10,$10,$90,$60,$00         ; J
        .byte   $88,$90,$A0,$C0,$A0,$90,$88,$00         ; K
        .byte   $80,$80,$80,$80,$80,$80,$F8,$00         ; L
        .byte   $88,$D8,$A8,$A8,$88,$88,$88,$00         ; M
        .byte   $88,$C8,$A8,$98,$88,$88,$88,$00         ; N
        .byte   $70,$88,$88,$88,$88,$88,$70,$00         ; O
        .byte   $F0,$88,$88,$F0,$80,$80,$80,$00         ; P
        .byte   $70,$88,$88,$88,$A8,$90,$68,$00         ; Q
        .byte   $F0,$88,$88,$F0,$A0,$90,$88,$00         ; R
        .byte   $78,$80,$80,$70,$08,$08,$F0,$00         ; S
        .byte   $F8,$20,$20,$20,$20,$20,$20,$00         ; T
        .byte   $88,$88,$88,$88,$88,$88,$70,$00         ; U
        .byte   $88,$88,$88,$88,$88,$50,$20,$00         ; V
        .byte   $88,$88,$88,$A8,$A8,$D8,$88,$00         ; W
        .byte   $88,$88,$50,$20,$50,$88,$88,$00         ; X
        .byte   $88,$88,$50,$20,$20,$20,$20,$00         ; Y
        .byte   $F8,$08,$10,$20,$40,$80,$F8,$00         ; Z
        org     $2FD0
        rorg    $FFD0
        include "ch13_stubs.asm"
        org     $2FFC
        rorg    $FFFC
        .word   Start
        .word   Start

; ---- bank 2: nothing yet but what every bank must have ----

        org     $3000
        rorg    $F000
        ds      256,$FF
        org     $3FD0
        rorg    $FFD0
        include "ch13_stubs.asm"
        org     $3FFC
        rorg    $FFFC
        .word   Start
        .word   Start

; ---- bank 3: the program ----

        org     $4000
        rorg    $F000
        ds      256,$FF

Reset:
        sei
        cld
        ldx     #$FF
        txs
        inx
        txa
Clear:
        sta     $00,x
        inx
        bne     Clear
        ldx     #ROWS*6-1               ; the cartridge's RAM starts full of anything, as the console's does
ClearRam:
        sta     WRITE,x
        dex
        bpl     ClearRam
        lda     #1
        sta     Columns                 ; so the first letter is fetched at once
        lda     #YELLOW
        sta     COLUPF

NextFrame:
        lda     #2
        sta     WSYNC
        sta     WSYNC
        sta     VSYNC
        sta     WSYNC
        sta     WSYNC
        sta     WSYNC
        lda     #0
        sta     VSYNC
        lda     #BLANK_TIME
        sta     TIM64T
        inc     Frames
WaitBlank:
        lda     INTIM
        bne     WaitBlank
        sta     WSYNC
        sta     VBLANK
        jsr     Kernel
        lda     #2
        sta     VBLANK
        lda     #OVERSCAN_TIME
        sta     TIM64T
        lda     Frames
        and     #3
        bne     WaitOverscan
        jsr     Scroll                  ; a block every 4 frames
WaitOverscan:
        lda     INTIM
        bne     WaitOverscan
        jmp     NextFrame

; Scroll: the picture moves left one block, about 1,000 cycles. The new column comes from Shape.
Scroll:
        dec     Columns
        bne     Shift
        jsr     NewLetter
Shift:
        ldx     #ROWS-1
ShiftRow:
        asl     Shape,x                 ; the new block, into the carry; then through the six bytes, right to left
        lda     READ+40,x               ; the right half's PF2: its rightmost block is bit 7, so it goes right
        ror
        sta     WRITE+40,x
        lda     READ+32,x               ; PF1's rightmost is bit 0, so it goes left
        rol
        sta     WRITE+32,x
        lda     READ+24,x               ; PF0's rightmost is bit 7, and its leftmost is bit 4:
        ror                             ; that's bit 3 now,
        sta     WRITE+24,x
        and     #8
        cmp     #8                      ; and this puts it in the carry
        lda     READ+16,x               ; and the left half the same
        ror
        sta     WRITE+16,x
        lda     READ+8,x
        rol
        sta     WRITE+8,x
        lda     READ,x
        ror
        sta     WRITE,x
        dex
        bpl     ShiftRow
        rts

; NewLetter: the message's next letter from bank 0, and its shape from bank 1.
NewLetter:
        ldy     Place
        jsr     ReadText
        bne     GotLetter
        sta     Place                   ; the 0 at its end: round again
        beq     NewLetter
GotLetter:
        inc     Place
        sec
        sbc     #32
        sta     Letter                  ; times 8, in 16 bits, and the font's address
        lda     #0
        sta     Letter+1
        ldx     #3
Times8:
        asl     Letter
        rol     Letter+1
        dex
        bne     Times8
        lda     Letter
        clc
        adc     #<Font
        sta     Letter
        lda     Letter+1
        adc     #>Font
        sta     Letter+1
        ldy     #ROWS-1
ReadShape:
        jsr     ReadFont
        sta     Shape,y                 ; abs,Y, since STA has no zero page,Y: it's one cycle more
        dey
        bpl     ReadShape
        lda     #6                      ; five columns, and one between letters
        sta     Columns
        rts

; 48 lines, eight rows of 12 (as chapter 6's asymmetric playfield, but from RAM), and 48 more.
Kernel:
        ldy     #48
Above:
        sta     WSYNC
        dey
        bne     Above
Row:
        ldx     #12
RowLine:
        sta     WSYNC                   ; 0
        lda     READ,y                  ; 4
        sta     PF0                     ; 7
        lda     READ+8,y
        sta     PF1                     ; 14
        lda     READ+16,y
        sta     PF2                     ; 21
        nop
        nop
        nop                             ; 27
        lda     READ+24,y
        sta     PF0                     ; 34
        nop
        lda     READ+32,y
        sta     PF1                     ; 43
        nop
        lda     READ+40,y
        sta     PF2                     ; 52
        dex
        bne     RowLine                 ; 57
        iny
        cpy     #ROWS
        bne     Row
        ldy     #48
        sta     WSYNC
        lda     #0
        sta     PF0
        sta     PF1
        sta     PF2
Below:
        dey
        beq     Finished
        sta     WSYNC
        jmp     Below
Finished:
        rts

        org     $4FD0
        rorg    $FFD0
        include "ch13_stubs.asm"
        org     $4FFC
        rorg    $FFFC
        .word   Start
        .word   Start
