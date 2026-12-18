; machine: atari 2600
; ch10_tune.asm: a tune in two voices, played by a driver of 60 lines. The tune is Auld Lang Syne, which only needs the
; five notes the TIA has nearly in tune. Each voice's note is shown as a block: further right is higher. Chapter 10,
; Sound. CC0.

TV              equ     0               ; 0 NTSC, 1 PAL, 2 SECAM

        processor 6502
        include "startup.asm"

BEAT            equ     14              ; frames in each length of 1, a quaver

        seg.u   Variables
        org     FREE_RAM
Next            ds      2               ; each voice's next note, counted from Tunes
Left            ds      2               ; frames left of this one
Pitch           ds      2
Loud            ds      2               ; its volume now

        seg     Code
        org     PROGRAM

Init:
        lda     #4                      ; the tune: the clock halved, a pure tone,
        sta     AUDC0
        lda     #12                     ; and the bass: divided by 6, an octave and a fifth lower
        sta     AUDC1
        lda     #Bass-Tunes             ; the tune starts at 0
        sta     Next+1
        lda     #1                      ; each voice's note is nearly over, so the first starts at once
        sta     Left
        sta     Left+1
        rts

; The driver, called once a frame: each voice in turn.
Overscan:
        ldx     #1
Voice:
        dec     Left,x
        bne     Playing
Fetch:
        ldy     Next,x                  ; the next note: its length in the top three bits, its pitch in the rest
        lda     Tunes,y
        bne     Note
        lda     Starts,x                ; a 0 ends the tune: round again
        sta     Next,x
        jmp     Fetch
Note:
        inc     Next,x
        pha
        and     #31
        sta     Pitch,x
        beq     Rest                    ; pitch 0 is a rest: X is kept, and A is 0
        lda     Volumes,x
Rest:
        sta     Loud,x
        pla
        lsr
        lsr
        lsr
        lsr
        lsr
        tay
        lda     Lengths,y
        sta     Left,x
Playing:
        lda     Left,x                  ; silent for its last 2 frames, so two the same are heard as two
        cmp     #3
        bcs     Fade
        lda     #0
        beq     Set
Fade:
        and     #3                      ; quieter every 4 frames, down to 3
        bne     Hold
        lda     Loud,x
        cmp     #4
        bcc     Hold
        dec     Loud,x
Hold:
        lda     Loud,x
Set:
        sta     AUDV0,x
        lda     Pitch,x
        sta     AUDF0,x
        dex
        bpl     Voice
        rts
Starts:
        .byte   0,Bass-Tunes
Volumes:
        .byte   10,8
Lengths:
        .byte   0,BEAT,2*BEAT,3*BEAT,4*BEAT,5*BEAT,6*BEAT,7*BEAT

; Each voice's block, 4 pixels for each pitch, as bright as it's loud.
Blank:
        ldx     #1
Show:
        lda     Pitch,x
        asl
        asl
        eor     #$FF                    ; 148 less four times the pitch: a smaller number is a higher note
        sec
        adc     #148
        jsr     SetX
        lda     Loud,x
        ora     Hues,x
        sta     COLUP0,x
        dex
        bpl     Show
        sta     WSYNC
        sta     HMOVE
        rts
Hues:
        .byte   GREEN&$F0,BLUE&$F0

Kernel:
        ldx     #0
Band:
        ldy     #40
Above:
        sta     WSYNC
        dey
        bne     Above
        lda     #$FF
        sta     GRP0,x
        ldy     #16
Block:
        sta     WSYNC
        dey
        bne     Block
        sty     GRP0,x
        ldy     #40
Below:
        sta     WSYNC
        dey
        bne     Below
        inx
        cpx     #2
        bne     Band
        rts

; The notes: a length, in quavers, times 32, and a pitch for AUDF. 0 ends it. With AUDC 4 the five notes of E major's
; scale that the tune uses are 31 (B), 27 (C sharp), 23 (E), 20 (F sharp) and 18 (G sharp), then 15 and 13.
Tunes:
        .byte   2*32+31
        .byte   3*32+23,1*32+23,2*32+23,2*32+18
        .byte   3*32+20,1*32+23,2*32+20,2*32+18
        .byte   3*32+23,1*32+23,2*32+18,2*32+15
        .byte   6*32+13,2*32+13
        .byte   3*32+15,1*32+18,2*32+18,2*32+23
        .byte   3*32+20,1*32+23,2*32+20,2*32+18
        .byte   3*32+23,1*32+27,2*32+27,2*32+31
        .byte   6*32+23
        .byte   0
Bass:
        .byte   2*32+0
        .byte   4*32+31,4*32+31
        .byte   4*32+20,4*32+20
        .byte   4*32+31,4*32+31
        .byte   4*32+23,4*32+23
        .byte   4*32+31,4*32+31
        .byte   4*32+20,4*32+20
        .byte   4*32+23,4*32+20
        .byte   6*32+31
        .byte   0

        org     $FFFC
        .word   Reset
        .word   Reset
