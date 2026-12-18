; machine: atari 2600
; startup_demo.asm: the smallest whole program on How To Code's 2600 startup. Bands of colour that roll up the
; screen, a new colour on every line. Chapter 4, The frame and the startup. CC0.

TV              equ     0               ; 0 NTSC, 1 PAL, 2 SECAM

        processor 6502
        include "startup.asm"

        seg     Code
        org     PROGRAM

; Nothing to set up, and nothing to work out: the startup counts the frames, and that's all that changes.
Init:
Blank:
Overscan:
        rts

Kernel:
        ldx     #192                    ; lines to draw
        ldy     Frames                  ; the first line's colour, so the bands move a line a frame
Line:
        sty     COLUBK
        iny
        sta     WSYNC                   ; wait for this line to end
        dex
        bne     Line
        stx     COLUBK                  ; X is 0: black
        rts

        org     $FFFC                   ; the processor's vectors, in the last bytes of the cartridge:
        .word   Reset                   ; where it starts
        .word   Reset                   ; and where BRK goes
