; machine: atari 2600
; ch13_f8.asm: an 8K cartridge, switched the F8 way: two banks of 4K, one at a time. The program is in bank 1, which
; draws the lower digit; the upper one is drawn by bank 0, called in the middle of the picture on every frame. Chapter
; 13, Bank switching. CC0.

TV              equ     0               ; 0 NTSC, 1 PAL, 2 SECAM

        processor 6502
        include "vcs.asm"

BANK0           equ     $FFF8           ; reading or writing here puts bank 0 in view,
BANK1           equ     $FFF9           ; and here bank 1
; Code that's at the same address in both banks, so it carries on when the bank under it changes.
Start           equ     $FFE0
CallBank0       equ     $FFE6

        if TV == 0
BLANK_TIME      equ     44              ; as in startup.asm, which chapter 4 explains
OVERSCAN_TIME   equ     34
        else
BLANK_TIME      equ     77
OVERSCAN_TIME   equ     60
        endif

; ---- bank 0: first in the file. ORG says where in the file, RORG the address it runs at ----

        seg     Code
        org     $1000
        rorg    $F000

; Called from bank 1, by CallBank0: 96 lines, with a 0 in the middle.
DrawZero:
        lda     #RED
        sta     COLUP0
        ldx     #7
ZeroRow:
        lda     Zero,x
        ldy     #12
        sta     WSYNC
        sta     GRP0
        jmp     ZeroNext
ZeroLine:
        sta     WSYNC
ZeroNext:
        dey
        bne     ZeroLine
        dex
        bpl     ZeroRow
        rts
Zero:
        .byte   %00000000,%00111100,%01100110,%01110110,%01101110,%01100110,%00111100,%00000000

        org     $1FE0
        rorg    $FFE0
        sta     BANK1                   ; Start: the 2600 may power up with either bank in view
        jmp     Reset
        sta     BANK0                   ; CallBank0: from here on, bank 0's copy of this runs
        jsr     DrawZero
        sta     BANK1                   ; and from here, bank 1's
        rts

        org     $1FFC
        rorg    $FFFC
        .word   Start
        .word   Start

; ---- bank 1 ----

        org     $2000
        rorg    $F000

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
        lda     #7
        sta     NUSIZ0                  ; player 0 four times as wide
        sta     WSYNC
        ldx     #8
Across:
        dex
        bne     Across
        sta     RESP0                   ; near the middle: it needn't be exact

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
WaitBlank:
        lda     INTIM
        bne     WaitBlank
        sta     WSYNC
        sta     VBLANK
        jsr     CallBank0               ; 96 lines from the other bank,
        jsr     DrawOne                 ; and 96 from this one
        lda     #2
        sta     VBLANK
        lda     #OVERSCAN_TIME
        sta     TIM64T
WaitOverscan:
        lda     INTIM
        bne     WaitOverscan
        jmp     NextFrame

DrawOne:
        lda     #YELLOW
        sta     COLUP0
        ldx     #7
OneRow:
        lda     One,x
        ldy     #12
        sta     WSYNC
        sta     GRP0
        jmp     OneNext
OneLine:
        sta     WSYNC
OneNext:
        dey
        bne     OneLine
        dex
        bpl     OneRow
        rts
One:
        .byte   %00000000,%01111110,%00011000,%00011000,%00011000,%01111000,%00011000,%00000000

        org     $2FE0
        rorg    $FFE0
        sta     BANK1                   ; the same bytes as bank 0's
        jmp     Reset
        sta     BANK0
        jsr     DrawZero
        sta     BANK1
        rts

        org     $2FFC
        rorg    $FFFC
        .word   Start
        .word   Start
