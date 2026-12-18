; machine: atari 2600
; ch12_timer.asm: how much time is left. Each frame does some work in the overscan, more and then less, and reads the
; timer when it's done: the green bar is what was left, 4 lines for each 64 cycles. Hold the button to do more work than
; there's time for: the frame comes out too long, and on a TV the picture rolls. Chapter 12, The timer and the
; game's thinking. CC0.

TV              equ     0               ; 0 NTSC, 1 PAL, 2 SECAM

        processor 6502
        include "startup.asm"

        seg.u   Variables
        org     FREE_RAM
Spare           ds      1               ; the timer when the work was done
Bar             ds      1               ; the bar's lines: 4 times that

        seg     Code
        org     PROGRAM

Init:
        rts

Blank:
        lda     Spare
        cmp     #48
        bcc     Fits
        lda     #47                     ; PAL's overscan is longer than the bar
Fits:
        asl
        asl
        sta     Bar
        rts

Overscan:
        lda     Frames
        and     #$7F
        cmp     #64
        bcc     Upward
        eor     #$7F                    ; 0 to 63 and back
Upward:
        tax
        inx
        bit     INPT4
        bmi     Work
        ldx     #120                    ; too much: 3,120 cycles, and the overscan has about 2,100
Work:
        ldy     #4                      ; 26 cycles a time round
Wait:
        dey
        bne     Wait
        dex
        bne     Work
        lda     TIMINT                  ; has it run out already? Bit 7 says so
        bmi     Late
        lda     INTIM
        sta     Spare
        rts
Late:
        lda     #0
        sta     Spare
        rts

Kernel:
        ldy     Bar
        ldx     #GREEN
        stx     COLUBK
        ldx     #192
        cpy     #0
        beq     NoBar
BarLine:
        sta     WSYNC
        dex
        dey
        bne     BarLine
NoBar:
        lda     #RED
        sta     COLUBK
Rest:
        sta     WSYNC
        dex
        bne     Rest
        stx     COLUBK
        rts

        org     $FFFC
        .word   Reset
        .word   Reset
