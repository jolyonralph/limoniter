; How To Code: the Atari 2600 - startup.asm, the startup most examples are built on. CC0.
;
; It sets the machine up, then makes a steady TV picture for ever: 262 lines a frame on NTSC, 312 on PAL and SECAM.
; Include it after setting TV (0 NTSC, 1 PAL, 2 SECAM), and define four routines, each ending with RTS:
;
;   Init        once, at the start: RAM is all 0, and the TIA's registers too
;   Blank       each frame, in the vertical blank before the picture: up to 2,700 cycles on NTSC
;   Kernel      draws the picture: 192 lines, each ended with STA WSYNC, returning straight after the last
;   Overscan    each frame, below the picture: up to 2,100 cycles on NTSC. The game's thinking goes here
;
; Each may change A, X and Y. Put your variables from FREE_RAM up, and your code from PROGRAM up:
;
;               seg.u   Variables
;               org     FREE_RAM
;       Score   ds      3
;               seg     Code
;               org     PROGRAM
;
; and end with the vectors at $FFFC. The picture is 192 lines on every TV: PAL's extra lines are left blank, half
; above and half below. Chapter 4, The frame and the startup, explains every line.

        include "vcs.asm"

; The timer's values, in 64s of cycles. Each runs out early enough in a line that a few cycles either way, from how the
; kernel ended, don't change how many lines there are.
        if TV == 0
BLANK_TIME      equ     44              ; 37 lines
OVERSCAN_TIME   equ     34              ; 29 lines, and one to spare
        else
BLANK_TIME      equ     77              ; 65 lines: PAL's 45, and 20 of the 36 more lines of picture it has
OVERSCAN_TIME   equ     60              ; 51 lines, and one to spare: its 36, and the other 16
        endif

        seg.u   Variables
        org     $80
Frames          ds      1               ; counts the frames, round and round from 0 to 255
FREE_RAM        equ     $81

        seg     Code
        org     $F000

Reset:
        sei                             ; habit: the 6507 has no interrupt pins, so nothing can interrupt it
        cld                             ; decimal mode is whatever it was at power-on
        ldx     #$FF
        txs                             ; the stack at the top of RAM, $FF down
        inx                             ; X = 0
        txa
Clear:
        sta     $00,x                   ; the TIA's registers, and the RAM at $80-$FF, all to 0
        inx
        bne     Clear
        jsr     Init

NextFrame:
        lda     #2
        sta     WSYNC                   ; the overscan's last line
        sta     WSYNC
        sta     VSYNC                   ; three lines of vertical sync: the TV starts a new frame
        sta     WSYNC
        sta     WSYNC
        sta     WSYNC
        lda     #0
        sta     VSYNC
        lda     #BLANK_TIME
        sta     TIM64T
        inc     Frames
        jsr     Blank
WaitBlank:
        lda     INTIM
        bne     WaitBlank
        sta     WSYNC
        sta     VBLANK                  ; A is 0: the picture on
        jsr     Kernel                  ; starts at cycle 9 of the first line
        lda     #2
        sta     VBLANK                  ; the picture off
        lda     #OVERSCAN_TIME
        sta     TIM64T
        jsr     Overscan
WaitOverscan:
        lda     INTIM
        bne     WaitOverscan
        jmp     NextFrame

; SetX: puts an object at a pixel across the screen. A is the pixel, 0 to 159, of its left edge; X says which
; object: 0 player 0, 1 player 1, 2 missile 0, 3 missile 1, 4 the ball. It takes two lines, whatever the pixel, and
; returns at the start of a line. It only sets the object's HM register for the last few pixels: once every object
; is placed, STA HMOVE straight after a STA WSYNC moves them all. Chapter 7 explains it.
SetX:
        cpx     #2                      ; a missile or the ball starts a pixel further left than a player does,
        adc     #0                      ; so it's given one more: CPX sets the carry if X is 2 or more
        sec
        sta     WSYNC
Divide:
        sbc     #15                     ; 5 cycles a time round: 15 pixels
        bcs     Divide
        eor     #7                      ; what's left over, -15 to -1, as HMxx wants it: 6 left to 8 right
        asl
        asl
        asl
        asl
        sta     HMP0+$100,x             ; HMP0 again, at an address that takes 5 cycles, not 4: RESP0 must come
                                        ; at cycle 23 or later, after the blank
        sta     RESP0,x                 ; the beam is here: so is the object
        sta     WSYNC                   ; at the right-hand edge this ends on cycle 76, the last it can
        rts

PROGRAM:
