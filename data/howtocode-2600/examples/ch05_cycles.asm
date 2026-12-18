; machine: atari 2600
; ch05_cycles.asm: colours changed across a line by counting cycles. Seven stripes, each 5 cycles (15 pixels)
; wide, and under them a staircase whose edge moves 15 pixels for each time round a loop. Nothing is drawn but the
; background: the picture is only when its colour was written. Chapter 5, The kernel. CC0.

TV              equ     0               ; 0 NTSC, 1 PAL, 2 SECAM

        processor 6502
        include "startup.asm"

        seg     Code
        org     PROGRAM

Init:
Blank:
Overscan:
        rts

; The numbers on the right are the cycle of the line each instruction ends on. A colour written by an STA that ends
; on cycle c shows from pixel 3c - 68.
Kernel:
        ldx     #95                     ; one black line, then 95 lines of stripes
Stripes:
        sta     WSYNC                   ; 0
        ldy     #4                      ; 2
StripesWait:
        dey
        bne     StripesWait             ; 21: 5 cycles a time, but 4 for the last
        nop                             ; 23
        lda     #RED                    ; 25
        sta     COLUBK                  ; 28: pixel 16
        lda     #ORANGE
        sta     COLUBK                  ; 33: pixel 31
        lda     #YELLOW
        sta     COLUBK                  ; 38: pixel 46
        lda     #GREEN
        sta     COLUBK                  ; 43: pixel 61
        lda     #SKY
        sta     COLUBK                  ; 48: pixel 76
        lda     #BLUE
        sta     COLUBK                  ; 53: pixel 91
        lda     #PINK
        sta     COLUBK                  ; 58: pixel 106
        lda     #BLACK
        sta     COLUBK                  ; 63: pixel 121
        dex                             ; 65
        bne     Stripes                 ; 68, and the STA WSYNC ends on 71: 5 to spare

; Six steps of 16 lines. X counts the lines, 127 down to 32, so X / 16 goes from 7 down to 2: the times round.
        ldx     #127
Stairs:
        sta     WSYNC                   ; 0
        lda     #GREEN                  ; 2
        sta     COLUBK                  ; 5: before pixel 0, so the line starts green
        txa                             ; 7
        lsr
        lsr
        lsr
        lsr                             ; 15
        tay                             ; 17
StairsWait:
        dey
        bne     StairsWait              ; 16 + 5 times Y
        lda     #BLUE                   ; 18 + 5Y
        sta     COLUBK                  ; 21 + 5Y: pixel 15Y - 5
        dex
        cpx     #31
        bne     Stairs

        sta     WSYNC                   ; the 192nd line's end
        lda     #BLACK
        sta     COLUBK
        rts

        org     $FFFC
        .word   Reset
        .word   Reset
