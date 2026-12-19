\ BeebAsm. ch07_sideways.asm: hills that scroll past, moved by the 6845. Only one new column is drawn each frame.
\ BBC Micro and Master. Chapter 7, Hardware scrolling. CC0.
; machine: bbc

INCLUDE "acorn.asm"

screen = &5800                          \ mode 5: 10K, up to &7FFF
addr   = &70
origin = &72                            \ the address shown at the top left
place  = &74                            \ how far along the hills the right-hand side is
height = &75
line   = &76

ORG &1900
GUARD screen
.start
  LDA #22 : JSR oswrch
  LDA #5 : JSR oswrch
  LDX #0
.text
  LDA setup,X : JSR oswrch : INX : CPX #setup_end - setup : BNE text
  LDA #LO(screen) : STA origin
  LDA #HI(screen) : STA origin + 1
  LDA #0 : STA place
.frame
  LDA origin : CLC : ADC #8 : STA origin        \ one character (4 points) along
  BCC moved
  INC origin + 1
  BPL moved
  LDA #HI(screen) : STA origin + 1      \ past &7FFF, so back to the start
.moved
  LDA #19 : JSR osbyte                  \ wait for the picture to end
  LDA origin : STA addr
  LDA origin + 1
  LSR A : ROR addr : LSR A : ROR addr : LSR A : ROR addr        \ divided by 8, for the 6845
  LDX #12 : STX crtc_reg : STA crtc_data
  LDX #13 : STX crtc_reg
  LDA addr : STA crtc_data
  JSR column
  INC place
  BIT escape : BPL frame
  LDA #126 : JSR osbyte
  LDA #22 : JSR oswrch
  LDA #7 : JMP oswrch

\ Draws the column that has just come in on the right: 32 characters, 312 bytes on from the left-hand side.
.column
  LDA origin : CLC : ADC #LO(312) : STA addr
  LDA origin + 1 : ADC #HI(312) : JSR wrap : STA addr + 1
  LDX place
  LDA hills,X : STA height
  LDA #0 : STA line
.character
  LDY #0
.byte
  LDA line : CMP height
  LDA #0                                \ sky
  BCC put
  LDA #&0F                              \ and hill
.put
  STA (addr),Y
  INC line
  INY : CPY #8 : BNE byte
  LDA addr : CLC : ADC #LO(320) : STA addr
  LDA addr + 1 : ADC #HI(320) : JSR wrap : STA addr + 1
  LDA line : BNE character              \ 256 lines, and it's 0 again
  RTS

\ An address past the end of the screen's memory goes round to its start.
.wrap
  BPL in_screen
  SEC : SBC #&28                        \ 10K
.in_screen
  RTS

.setup
  EQUB 23, 1, 0, 0, 0, 0, 0, 0, 0, 0    \ no cursor
  EQUB 19, 0, 4, 0, 0, 0                \ a blue sky
  EQUB 19, 1, 2, 0, 0, 0                \ and green hills
.setup_end
.hills
FOR n, 0, 255
  EQUB INT(160 + 40 * SIN(n * PI / 64) + 20 * SIN(n * PI / 16))
NEXT
.end

SAVE "HILLS", start, end
