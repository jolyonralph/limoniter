; machine: atari 2600
; ch11_input.asm: both joysticks and every switch on the console. Each joystick moves a player, and its button makes it
; white. Left and right difficulty at A make that player twice as wide, the TV switch at black and white takes the
; colour away, SELECT changes the shapes, and RESET puts everything back. Chapter 11, Input. CC0.

TV              equ     0               ; 0 NTSC, 1 PAL, 2 SECAM

        processor 6502
        include "startup.asm"

HEIGHT          equ     16

        seg.u   Variables
        org     FREE_RAM
Across          ds      2               ; each player's pixel, and its top line
Down            ds      2
Stick           ds      1
Switches        ds      1
Before          ds      1               ; SELECT, as it was last frame
Shape           ds      1               ; 0, or 16: which of the two shapes
Keep            ds      1

        seg     Code
        org     PROGRAM

Init:
        lda     #40
        sta     Across
        lda     #112
        sta     Across+1
        lda     #88
        sta     Down
        sta     Down+1
        lda     #0
        sta     Shape
        rts

Overscan:
        lda     SWCHA                   ; read once: it could change between two reads
        sta     Stick
        ldx     #0                      ; the left player's four bits come out first, then the right's
Player:
        asl     Stick                   ; right
        bcs     NotRight
        lda     Across,x
        cmp     #144
        bcs     NotRight
        inc     Across,x
NotRight:
        asl     Stick                   ; left
        bcs     NotLeft
        lda     Across,x
        beq     NotLeft
        dec     Across,x
NotLeft:
        asl     Stick                   ; down
        bcs     NotDown
        lda     Down,x
        cmp     #170
        bcs     NotDown
        inc     Down,x
NotDown:
        asl     Stick                   ; up
        bcs     NotUp
        lda     Down,x
        cmp     #4
        bcc     NotUp
        dec     Down,x
NotUp:
        inx
        cpx     #2
        bne     Player

        lda     SWCHB
        sta     Switches
        lsr                             ; bit 0, RESET: 0 while it's held down
        bcs     NotReset
        jsr     Init
NotReset:
        lda     Switches
        and     #2                      ; SELECT: only as it goes down, or it would change 60 times a second
        cmp     Before
        sta     Before                  ; STA leaves the flags alone
        beq     NotSelect               ; the same as before
        cmp     #0
        bne     NotSelect               ; just let go
        lda     Shape
        eor     #16
        sta     Shape
NotSelect:
        rts

Blank:
        ldx     #1
Place:
        lda     Across,x
        jsr     SetX
        lda     Hues,x
        ldy     INPT4,x                 ; the button: bit 7 is 0 while it's pressed
        bmi     NotPressed
        lda     #WHITE
NotPressed:
        tay
        lda     Switches
        and     #8                      ; the TV switch
        bne     InColour
        tya
        and     #$0F                    ; hue 0 is grey
        tay
InColour:
        sty     COLUP0,x
        dex
        bpl     Place
        sta     WSYNC
        sta     HMOVE
        ldy     #0                      ; the difficulty switches: bit 7 the right, bit 6 the left, 1 for A
        bit     Switches                ; BIT puts bit 7 in N and bit 6 in V
        bvc     LeftB
        ldy     #5                      ; twice as wide
LeftB:
        sty     NUSIZ0
        ldy     #0
        bit     Switches
        bpl     RightB
        ldy     #5
RightB:
        sty     NUSIZ1
        rts
Hues:
        .byte   RED,GREEN

; Y is the line. Both players' bytes for the next line are worked out on this one, so both can be written before it's
; seen. 68 cycles at most.
Kernel:
        ldy     #0
Line:
        tya                             ; the left player: 23 cycles at most
        sec
        sbc     Down
        cmp     #HEIGHT
        bcs     Nothing0
        ora     Shape                   ; the rows are 0 to 15, so OR adds 16
        tax
        lda     Shapes,x
        bcc     Draw0                   ; always
Nothing0:
        lda     #0
Draw0:
        sta     Keep
        tya                             ; the right one: 23 more
        sec
        sbc     Down+1
        cmp     #HEIGHT
        bcs     Nothing1
        ora     Shape
        tax
        lda     Shapes,x
        bcc     Draw1
Nothing1:
        lda     #0
Draw1:
        sta     WSYNC
        sta     GRP1                    ; 3
        lda     Keep
        sta     GRP0                    ; 9
        iny
        cpy     #192
        bne     Line                    ; 16
        rts

        align   32
Shapes:
        .byte   %00011000,%00011000,%00111100,%00111100,%01111110,%01111110,%11011011,%11011011
        .byte   %11111111,%11111111,%01100110,%01100110,%00100100,%00100100,%01100110,%01100110
        .byte   %10000001,%10000001,%01000010,%01000010,%01111110,%01111110,%11011011,%11011011
        .byte   %11111111,%11111111,%10111101,%10111101,%10100101,%10100101,%00011000,%00011000

        org     $FFFC
        .word   Reset
        .word   Reset
