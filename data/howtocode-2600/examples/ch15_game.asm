; machine: atari 2600
; ch15_game.asm: Duck Row, a small whole game. Three rows of ducks go by; move the gun with the joystick and shoot them
; with the button before the bar at the bottom runs out. The far row scores 30 a duck, the middle one 20 and the near
; one 10; clearing a row brings it back, with a bonus. RESET, or the button when it's over, starts a new game, and left
; difficulty at A makes every row fast. Chapter 15, A small whole game. CC0.

TV              equ     0               ; 0 NTSC, 1 PAL, 2 SECAM

        processor 6502
        include "startup.asm"

ROWS            equ     3
SCORE_X         equ     54              ; chapter 8 says why here
PAIRS           equ     18              ; pairs of lines in a row of ducks, after the 4 lines that set it up
NO_SHOT         equ     $80             ; ShotY when there's no shot
TIME            equ     16              ; the bar's length, at the start
        if TV == 0
TICK            equ     120             ; frames for each step of it: 2 seconds
        else
TICK            equ     100
        endif

        seg.u   Variables
        org     FREE_RAM
Playing         ds      1               ; 0 when the game's over, 1 while it's on
Score           ds      3               ; six digits, two to a byte
Time            ds      1               ; how much of the bar is left,
Tick            ds      1               ; and frames to its next step
GunX            ds      1
ShotX           ds      1
ShotY           ds      1               ; the pair of lines its top is on, from 0 at the top of the first row
RowX            ds      ROWS            ; each row's pixel across, if all its ducks are there
Ducks           ds      ROWS            ; which are: bit 2 the left one, bit 1 the middle, bit 0 the right
Hit             ds      ROWS            ; CXM0P after each row was drawn: bit 7 says the shot hit a duck
DrawX           ds      ROWS            ; where each row is drawn, and with what NUSIZ1
DrawSize        ds      ROWS
NoiseLeft       ds      2               ; frames left of each channel's sound
Row             ds      1               ; for the kernel, and the score's digits
Pair            ds      1
Keep            ds      1
Digits          ds      12

        seg     Code
        org     PROGRAM

Init:
        ldx     #ROWS-1
FillRow:
        lda     #%111
        sta     Ducks,x
        lda     Starts,x
        sta     RowX,x
        dex
        bpl     FillRow
        lda     #76
        sta     GunX
        lda     #NO_SHOT
        sta     ShotY
        rts
Starts:
        .byte   10,60,30

; ---- the game's thinking, below the picture ----

Overscan:
        lda     SWCHB
        lsr                             ; RESET, 0 while it's pressed
        bcc     NewGame
        lda     Playing
        bne     Play
        lda     INPT4                   ; over: the button starts again
        bmi     NotPlaying
NewGame:
        jsr     Init
        lda     #0
        sta     Score
        sta     Score+1
        sta     Score+2
        lda     #TIME
        sta     Time
        lda     #TICK
        sta     Tick
        lda     #1
        sta     Playing
NotPlaying:
        jmp     Sounds

Play:
        dec     Tick
        bne     TimeLeft
        lda     #TICK
        sta     Tick
        dec     Time
        bne     TimeLeft
        lda     #0
        sta     Playing
        lda     #NO_SHOT
        sta     ShotY
TimeLeft:

; The gun, 2 pixels a frame.
        lda     SWCHA
        asl                             ; right
        bcs     NotRight
        ldx     GunX
        cpx     #150
        bcs     NotRight
        inc     GunX
        inc     GunX
NotRight:
        asl                             ; left
        bcs     NotLeft
        ldx     GunX
        cpx     #4
        bcc     NotLeft
        dec     GunX
        dec     GunX
NotLeft:

; The shot: one at a time, 4 lines a frame.
        lda     ShotY
        bmi     NoShot
        jsr     CheckHit
        lda     ShotY
        bmi     NoShot                  ; it hit
        sec
        sbc     #2
        sta     ShotY                   ; past the top it's 254 or 255, so bit 7 is set: gone
        jmp     Sounds
NoShot:
        lda     INPT4
        bmi     Sounds
        lda     Playing
        beq     Sounds
        lda     GunX
        clc
        adc     #3                      ; the gun's middle: the shot is 2 pixels wide
        sta     ShotX
        lda     #56
        sta     ShotY
        lda     #8                      ; a burst of noise
        sta     AUDC0
        lda     #12
        sta     NoiseLeft

; Two sounds, one on each channel: each gets quieter until it's gone. The shot's falls, and a hit's rises.
Sounds:
        ldx     #1
Sound:
        lda     NoiseLeft,x
        sta     AUDV0,x
        beq     Silent
        dec     NoiseLeft,x
Silent:
        dex
        bpl     Sound
        lda     #16
        sec
        sbc     NoiseLeft
        sta     AUDF0
        lda     NoiseLeft+1
        sta     AUDF1
        rts

; CheckHit: the last picture's shot hit a duck if CXM0P said so in one of the rows.
CheckHit:
        ldx     #ROWS-1
Look:
        lda     Hit,x
        bmi     Found
        dex
        bpl     Look
        rts
Found:
        lda     ShotX                   ; how far along the row it was: its ducks are 32 pixels apart, so dividing by 32
        clc                             ; says which
        adc     #1
        sec
        sbc     RowX,x
        bcs     NotRound
        adc     #160                    ; the row goes off the right and comes back on the left (the carry's clear)
NotRound:
        lsr
        lsr
        lsr
        lsr
        lsr
        tay
        lda     Ducks,x
        and     Without,y
        cmp     Ducks,x
        beq     NotThere
        sta     Ducks,x
        tay                             ; is the row empty?
        bne     Points
        lda     #%111                   ; then it comes back, with as much again as a bonus
        sta     Ducks,x
        lda     Worth,x
        jsr     AddScore
Points:
        lda     Worth,x
        jsr     AddScore
        lda     #4                      ; a pure tone
        sta     AUDC1
        lda     #15
        sta     NoiseLeft+1
        lda     #NO_SHOT
        sta     ShotY
NotThere:
        rts
Without:
        .byte   %011,%101,%110,%111,%111,%111,%111,%111
Worth:
        .byte   $30,$20,$10             ; in decimal, as the score is

; AddScore: A, two decimal digits, added to the score.
AddScore:
        sed
        clc
        adc     Score+2
        sta     Score+2
        lda     Score+1
        adc     #0
        sta     Score+1
        lda     Score
        adc     #0
        sta     Score
        cld
        rts

; ---- above the picture: the ducks move, and everything the kernel will want is worked out ----

Blank:
        ldx     #ROWS-1
MoveRow:
        bit     SWCHB                   ; the left difficulty switch is bit 6, which BIT puts in V
        bvs     Go
        lda     Frames
        and     Slow,x
        bne     Moved
Go:
        lda     RowX,x
        clc
        adc     Ways,x
        cmp     #160                    ; 160 is off the right, and 255 off the left
        bcc     OnScreen
        lda     #0
        ldy     Ways,x
        bpl     OnScreen
        lda     #159
OnScreen:
        sta     RowX,x
Moved:
        ldy     Ducks,x                 ; the ducks left make a size and a place: a missing one at the left moves
        lda     Sizes,y                 ; the first copy along
        sta     DrawSize,x
        lda     RowX,x
        clc
        adc     Alongs,y
        cmp     #160
        bcc     NoWrap
        sbc     #160                    ; the carry's set
NoWrap:
        sta     DrawX,x
        dex
        bpl     MoveRow

        ldx     #2                      ; the digits' addresses, as chapter 8 has them
        ldy     #8
Pointers:
        lda     Score,x
        and     #$F0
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

        lda     #SCORE_X                ; both players where the score wants them, and the shot
        ldx     #0
        jsr     SetX
        lda     #SCORE_X+8
        inx
        jsr     SetX
        lda     ShotX
        inx
        jsr     SetX
        sta     WSYNC
        sta     HMOVE
        lda     #WHITE
        sta     COLUP0
        sta     COLUP1
        lda     #3
        sta     NUSIZ0
        sta     NUSIZ1
        sta     VDELP0
        sta     VDELP1
        lda     #0
        sta     REFP1
        sta     WSYNC
        sta     HMCLR                   ; or the next HMOVE would move the shot again
        rts
Ways:
        .byte   1,$FF,1                 ; right, left, right
Slow:
        .byte   0,1,1                   ; the far row moves every frame, the others every other frame
Sizes:                                  ; NUSIZ1 for each set of ducks
        .byte   0,0,0,2,0,4,2,6         ; 2 is two copies 32 apart, 4 two copies 64 apart, 6 three 32 apart
Alongs:                                 ; and how far along its first duck is
        .byte   0,64,32,32,0,0,0,0

; ---- the picture: 12 lines for the score, three rows of 40, and 60 for the gun, the ground and the time ----

Kernel:
        sta     WSYNC
        sta     WSYNC
        lda     #7
        sta     Row
ScoreLine:                              ; chapter 8 explains this, cycle by cycle
        ldy     Row
        lda     (Digits),y
        sta     GRP0
        sta     WSYNC
        lda     (Digits+2),y
        sta     GRP1
        lda     (Digits+4),y
        sta     GRP0
        lda     (Digits+6),y
        sta     Keep
        lda     (Digits+8),y
        tax
        lda     (Digits+10),y
        tay
        lda     Keep
        sta     GRP1
        stx     GRP0
        sty     GRP1
        sta     GRP0
        dec     Row
        bpl     ScoreLine
        sta     WSYNC                   ; the last of the digits' lines is over
        lda     #0
        sta     GRP0
        sta     GRP1
        sta     GRP0
        sta     VDELP0
        sta     VDELP1
        lda     #$10
        sta     NUSIZ0                  ; one gun, and a shot 2 pixels wide
        ldy     #0                      ; the first row
        sty     Row
        sty     Pair
        sta     CXCLR
        sta     WSYNC                   ; 12 lines

; A row: four lines to set it up, then 18 pairs. Y is the row here, and X and Pair the pair of lines.
NextRow:
        lda     DrawX,y
        ldx     #1
        jsr     SetX                    ; the first line finds the pixel
        ldy     Row
        lda     DrawSize,y              ; the second sets the ducks up
        sta     NUSIZ1
        lda     Colours,y
        sta     COLUP1
        lda     Faces,y
        sta     REFP1
        sta     WSYNC
        sta     HMOVE                   ; the third moves them
        lda     Pair
        clc
        adc     #2                      ; the four lines are two pairs the shot goes through too
        tax
        ldy     #0
        sta     WSYNC
        nop                             ; the fourth
        sta     HMCLR                   ; over 24 cycles after the HMOVE

DuckPair:
        txa                             ; is the shot on this pair of lines?
        sec
        sbc     ShotY
        cmp     #4                      ; it's four pairs tall
        lda     #0
        bcs     NoShotHere
        lda     #2
NoShotHere:
        sta     WSYNC                   ; the pair's first line
        sta     ENAM0
        lda     Duck,y
        sta     WSYNC                   ; its second
        sta     GRP1
        inx
        iny
        cpy     #PAIRS
        bne     DuckPair

        stx     Pair
        ldy     Row
        lda     CXM0P                   ; what the shot touched in this row alone
        sta     Hit,y
        sta     CXCLR
        iny
        sty     Row
        cpy     #ROWS
        bne     NextRow
        sta     WSYNC                   ; the last pair's second line, and 132 lines gone

; The gun: player 0 again, somewhere else.
        lda     #0
        sta     ENAM0
        lda     #SKY
        sta     COLUP0
        lda     GunX
        ldx     #0
        jsr     SetX                    ; 2 lines
        sta     WSYNC
        sta     HMOVE
        ldy     #7
        ldx     Playing
GunRow:
        lda     Gun,y
        cpx     #0
        bne     GunShown                ; no gun when the game's over
        lda     #0
GunShown:
        sta     WSYNC
        sta     GRP0
        sta     WSYNC
        dey
        bpl     GunRow
        lda     #GREEN
        sta     WSYNC
        sta     COLUBK                  ; the ground
        lda     #0
        sta     GRP0
        ldx     #10
Ground:
        sta     WSYNC
        dex
        bne     Ground
        stx     COLUBK                  ; X is 0: black

; The time: a bar that shrinks towards the middle, 16 blocks of the mirrored playfield down to none.
        lda     #1
        sta     CTRLPF
        lda     #ORANGE
        sta     COLUPF
        ldy     Time
        ldx     #8
        sta     WSYNC
        lda     Bar1,y
        sta     PF1
        lda     Bar2,y
        sta     PF2
BarLine:
        sta     WSYNC
        dex
        bne     BarLine
        stx     PF1
        stx     PF2
        ldx     #20
Below:
        sta     WSYNC
        dex
        bne     Below
        rts

Colours:
        .byte   YELLOW,ORANGE,PINK
Faces:
        .byte   0,8,0                   ; the middle row looks the way it's going: left
Bar1:                                   ; PF1 and PF2 for 0 to 16 blocks, the middle ones last to go
        .byte   $00,$00,$00,$00,$00,$00,$00,$00,$00,$01,$03,$07,$0F,$1F,$3F,$7F,$FF
Bar2:
        .byte   $00,$80,$C0,$E0,$F0,$F8,$FC,$FE,$FF,$FF,$FF,$FF,$FF,$FF,$FF,$FF,$FF
Gun:
        .byte   %11111111,%11111111,%11111111,%01111110,%00011000,%00011000,%00011000,%00011000
Duck:                                   ; 18 pairs: 5 empty, the duck, and 5 more, so GRP1 ends at 0
        .byte   0,0,0,0,0
        .byte   %00001100
        .byte   %00001111
        .byte   %00001110
        .byte   %10001100
        .byte   %11111100
        .byte   %11111110
        .byte   %01111100
        .byte   %00111000
        .byte   0,0,0,0,0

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
