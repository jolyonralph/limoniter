; machine: atari 2600
; ch08_score.asm: a six-digit score, 48 pixels wide, from the two players: three copies of each, side by side, and
; every copy given its own shape as the beam gets to it. The score counts up, in decimal. Chapter 8, The
; six-digit score. CC0.

TV              equ     0               ; 0 NTSC, 1 PAL, 2 SECAM

        processor 6502
        include "startup.asm"

SCORE_X         equ     54              ; the first digit's pixel. The writes below are timed for it: 52 to 55 work

        seg.u   Variables
        org     FREE_RAM
Score           ds      3               ; six digits, two to a byte, the highest first
Digits          ds      12              ; where each digit's shape is
Row             ds      1
Keep            ds      1

        seg     Code
        org     PROGRAM

Init:
        lda     #YELLOW
        sta     COLUP0
        sta     COLUP1
        lda     #BLUE
        sta     COLUBK
        lda     #3
        sta     NUSIZ0                  ; three copies, close: 16 pixels from one to the next,
        sta     NUSIZ1                  ; and the other player's fill the gaps
        sta     VDELP0                  ; bit 0 of 3 is 1: each shape waits for the other player's to be written
        sta     VDELP1
        rts

; One more, in decimal: SED makes ADC carry at 10, not at 16.
Overscan:
        sed
        clc
        lda     Score+2
        adc     #1
        sta     Score+2
        lda     Score+1
        adc     #0
        sta     Score+1
        lda     Score
        adc     #0
        sta     Score
        cld
        rts

Blank:
        lda     #SCORE_X
        ldx     #0
        jsr     SetX
        lda     #SCORE_X+8
        ldx     #1
        jsr     SetX
        sta     WSYNC
        sta     HMOVE
; Each digit's address: the font starts a page, and a digit has 8 bytes, so it's the digit times 8.
        ldx     #2
        ldy     #8
Pointers:
        lda     Score,x
        and     #$F0                    ; the left digit, times 16: half that
        lsr
        sta     Digits,y
        lda     Score,x
        and     #$0F
        asl
        asl
        asl
        sta     Digits+2,y
        lda     #>Font
        sta     Digits+1,y
        sta     Digits+3,y
        dey
        dey
        dey
        dey
        dex
        bpl     Pointers
        rts

Kernel:
        ldx     #90
Above:
        sta     WSYNC
        dex
        bne     Above

; Eight lines, counted by Row from 7 to 0. The numbers are the cycle each instruction ends on. The first two digits
; are ready before the line starts; the last four are written at 44, 47, 50 and 53, each while the digit before it is
; being drawn.
        lda     #7
        sta     Row
Line:
        ldy     Row                     ; on the line before: 64
        lda     (Digits),y              ; 69
        sta     GRP0                    ; 72: digit 1 waits in player 0
        sta     WSYNC                   ; 75
        lda     (Digits+2),y            ; 5
        sta     GRP1                    ; 8: digit 2 waits in player 1, and digit 1 shows
        lda     (Digits+4),y            ; 13
        sta     GRP0                    ; 16: digit 3 waits, and digit 2 shows
        lda     (Digits+6),y            ; 21
        sta     Keep                    ; 24
        lda     (Digits+8),y            ; 29
        tax                             ; 31
        lda     (Digits+10),y           ; 36
        tay                             ; 38
        lda     Keep                    ; 41: digits 4, 5 and 6 in A, X and Y
        sta     GRP1                    ; 44: digit 3 shows
        stx     GRP0                    ; 47: digit 4 shows
        sty     GRP1                    ; 50: digit 5 shows
        sta     GRP0                    ; 53: digit 6 shows. What's written doesn't matter: the writing does it
        dec     Row                     ; 58
        bpl     Line                    ; 61, and 60 at the end

        sta     WSYNC                   ; first, as the rest would only just fit on this line
        lda     #0
        sta     GRP0
        sta     GRP1
        sta     GRP0
        ldx     #93
Below:
        sta     WSYNC
        dex
        bne     Below
        rts

        align   256
; The ten digits, upside down: the last line first.
Font:
        .byte   %01111100,%11000110,%11100110,%11010110  ; 0
        .byte   %11001110,%11000110,%01111100,%00000000
        .byte   %01111110,%00011000,%00011000,%00011000  ; 1
        .byte   %01111000,%00111000,%00011000,%00000000
        .byte   %11111110,%11000000,%01110000,%00011100  ; 2
        .byte   %00000110,%11000110,%01111100,%00000000
        .byte   %01111100,%11000110,%00000110,%00111100  ; 3
        .byte   %00000110,%11000110,%01111100,%00000000
        .byte   %00001100,%00001100,%11111110,%11001100  ; 4
        .byte   %01101100,%00111100,%00011100,%00000000
        .byte   %01111100,%11000110,%00000110,%00000110  ; 5
        .byte   %11111100,%11000000,%11111110,%00000000
        .byte   %01111100,%11000110,%11000110,%11111100  ; 6
        .byte   %11000000,%01100000,%00111100,%00000000
        .byte   %00110000,%00110000,%00110000,%00011000  ; 7
        .byte   %00001100,%00000110,%11111110,%00000000
        .byte   %01111100,%11000110,%11000110,%01111100  ; 8
        .byte   %11000110,%11000110,%01111100,%00000000
        .byte   %01111000,%00001100,%00000110,%01111110  ; 9
        .byte   %11000110,%11000110,%01111100,%00000000

        org     $FFFC
        .word   Reset
        .word   Reset
