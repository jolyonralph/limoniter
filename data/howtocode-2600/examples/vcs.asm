; How To Code: the Atari 2600 - vcs.asm, the names of the 2600's registers, and some colours. CC0.
;
; The names are Atari's, from the Stella Programmer's Guide. No code here, so any program can include it. Set TV
; first: 0 for NTSC, 1 for PAL, 2 for SECAM. Chapter 3, The machine, lists the registers; chapter 9, Colours and
; TV systems, explains the colours.

; ---- the TIA, written ----

VSYNC           equ     $00             ; bit 1: vertical sync
VBLANK          equ     $01             ; bit 1: picture off; bit 6: latch the fire buttons; bit 7: ground the paddles
WSYNC           equ     $02             ; any write: stop the processor until the line ends
RSYNC           equ     $03             ; any write: restart the line (for testing the chip: leave it alone)
NUSIZ0          equ     $04             ; player 0's copies and width, missile 0's width
NUSIZ1          equ     $05
COLUP0          equ     $06             ; the colour of player 0 and missile 0
COLUP1          equ     $07
COLUPF          equ     $08             ; the colour of the playfield and the ball
COLUBK          equ     $09             ; the colour of the background
CTRLPF          equ     $0A             ; bit 0: mirror; 1: score colours; 2: playfield in front; 4-5: ball's width
REFP0           equ     $0B             ; bit 3: player 0 reflected
REFP1           equ     $0C
PF0             equ     $0D             ; the playfield: 4 bits (4 to 7), drawn from bit 4
PF1             equ     $0E             ; 8 bits, drawn from bit 7
PF2             equ     $0F             ; 8 bits, drawn from bit 0
RESP0           equ     $10             ; any write: player 0 starts here
RESP1           equ     $11
RESM0           equ     $12
RESM1           equ     $13
RESBL           equ     $14
AUDC0           equ     $15             ; the kind of sound, 0 to 15
AUDC1           equ     $16
AUDF0           equ     $17             ; its pitch, 0 to 31: the sound is divided by one more than this
AUDF1           equ     $18
AUDV0           equ     $19             ; its volume, 0 to 15
AUDV1           equ     $1A
GRP0            equ     $1B             ; player 0's 8 pixels
GRP1            equ     $1C
ENAM0           equ     $1D             ; bit 1: missile 0 on
ENAM1           equ     $1E
ENABL           equ     $1F             ; bit 1: the ball on
HMP0            equ     $20             ; bits 4-7: how far HMOVE moves it, 7 left to 8 right
HMP1            equ     $21
HMM0            equ     $22
HMM1            equ     $23
HMBL            equ     $24
VDELP0          equ     $25             ; bit 0: player 0 shows what it had before GRP1 was last written
VDELP1          equ     $26
VDELBL          equ     $27
RESMP0          equ     $28             ; bit 1: missile 0 hidden, and kept in the middle of player 0
RESMP1          equ     $29
HMOVE           equ     $2A             ; any write: move everything by its HM register
HMCLR           equ     $2B             ; any write: every HM register 0
CXCLR           equ     $2C             ; any write: forget the collisions

; ---- the TIA, read (only bits 7 and 6 mean anything) ----

CXM0P           equ     $00             ; bit 7: missile 0 hit player 1; bit 6: missile 0 hit player 0
CXM1P           equ     $01             ; missile 1 and player 0; missile 1 and player 1
CXP0FB          equ     $02             ; player 0 and the playfield; player 0 and the ball
CXP1FB          equ     $03             ; player 1 and the playfield; player 1 and the ball
CXM0FB          equ     $04             ; missile 0 and the playfield; missile 0 and the ball
CXM1FB          equ     $05             ; missile 1 and the playfield; missile 1 and the ball
CXBLPF          equ     $06             ; the ball and the playfield
CXPPMM          equ     $07             ; the two players; the two missiles
INPT0           equ     $08             ; bit 7: paddle 0 has charged
INPT1           equ     $09
INPT2           equ     $0A
INPT3           equ     $0B
INPT4           equ     $0C             ; bit 7: the left joystick's button, 0 when it's pressed
INPT5           equ     $0D             ; the right one's

; ---- the RIOT ----

SWCHA           equ     $0280           ; the joysticks: right, left, down, up (bits 7-4 the left one's), 0 pushed
SWACNT          equ     $0281           ; which of SWCHA's bits are outputs
SWCHB           equ     $0282           ; bit 0 RESET, 1 SELECT (0 pressed), 3 colour, 6 and 7 difficulty (1 is A)
SWBCNT          equ     $0283
INTIM           equ     $0284           ; what's left on the timer
TIMINT          equ     $0285           ; bit 7: it has run out since it was set
TIM1T           equ     $0294           ; start the timer, counting every cycle,
TIM8T           equ     $0295           ; every 8,
TIM64T          equ     $0296           ; every 64,
T1024T          equ     $0297           ; or every 1024

; ---- colours that look much the same on each TV ----

BLACK           equ     $00
WHITE           equ     $0E
        if TV == 0
GREY            equ     $06
YELLOW          equ     $1E
ORANGE          equ     $38
BROWN           equ     $F2
RED             equ     $44
PINK            equ     $5A
BLUE            equ     $84
SKY             equ     $9A
GREEN           equ     $C6
        endif
        if TV == 1
GREY            equ     $06
YELLOW          equ     $2E
ORANGE          equ     $48
BROWN           equ     $22
RED             equ     $64
PINK            equ     $8A
BLUE            equ     $B4
SKY             equ     $9A
GREEN           equ     $56
        endif
        if TV == 2                      ; SECAM has only these eight, by the brightness bits alone
GREY            equ     $0A
YELLOW          equ     $0C
ORANGE          equ     $04
BROWN           equ     $04
RED             equ     $04
PINK            equ     $06
BLUE            equ     $02
SKY             equ     $0A
GREEN           equ     $08
        endif
