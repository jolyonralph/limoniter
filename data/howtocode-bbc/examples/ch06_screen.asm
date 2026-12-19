\ BeebAsm. ch06_screen.asm: a narrower mode 1. 32 characters a row instead of 40 make a row exactly 512 bytes and
\ the screen 16K, from &4000. BBC Micro and Master only: the Electron has no 6845. Chapter 6. CC0.
; machine: bbc

INCLUDE "acorn.asm"

screen = &4000
addr   = &70

MACRO PALETTE logical, actual            \ bits 7 and 5 are the colour, and bits 6 and 4 can be anything
FOR other, 0, 3
  EQUB (logical AND 2) * 64 + (logical AND 1) * 32 + (other AND 2) * 32 + (other AND 1) * 16 + (actual EOR 7)
NEXT
ENDMACRO

ORG &1900
GUARD screen
.start
  LDA #22 : JSR oswrch
  LDA #1 : JSR oswrch
  LDA #19 : JSR osbyte                  \ change the 6845 while nothing is being drawn
  LDY #0
.registers
  LDA values,Y : STA crtc_reg
  LDA values + 1,Y : STA crtc_data
  INY : INY : CPY #values_end - values : BNE registers

  LDX #0                                \ the palette: logical colour * 16 + (colour EOR 7)
.palette
  LDA colours,X : STA ula_palette
  INX : CPX #16 : BNE palette

  LDA #0 : STA addr                     \ stripes, each character row a colour: every row starts on a page
  LDA #HI(screen) : STA addr + 1
.row
  LDA addr + 1 : LSR A : AND #3 : TAX   \ two pages a row
  LDA stripes,X
  LDY #0
.fill
  STA (addr),Y : INY : BNE fill
  INC addr + 1 : BPL row                \ until &8000
  JSR osrdch : BCC leave
  LDA #126 : JSR osbyte
.leave
  LDA #22 : JSR oswrch                  \ a mode change puts every register back
  LDA #7 : JMP oswrch

.values
  EQUB 1, 64                            \ displayed: 64 of the 6845's characters, not 80
  EQUB 2, 90                            \ the sync 8 sooner, to keep the picture in the middle
  EQUB 12, HI(screen DIV 8)             \ and where the screen starts, divided by 8
  EQUB 13, LO(screen DIV 8)
  EQUB 10, 32                           \ no cursor
.values_end
.stripes EQUB &00, &0F, &F0, &FF
.colours                                \ a four-colour mode needs four entries for each colour
  PALETTE 0, 0                          \ black
  PALETTE 1, 4                          \ blue
  PALETTE 2, 6                          \ cyan
  PALETTE 3, 7                          \ white
.end

SAVE "SCREEN", start, end
