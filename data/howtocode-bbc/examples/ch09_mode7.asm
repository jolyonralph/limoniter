\ BeebAsm. ch09_mode7.asm: a Mode 7 page: a heading of double height, colours, a block picture, and a bar that moves.
\ BBC Micro and Master. Chapter 9, Mode 7. CC0.
; machine: bbc

INCLUDE "acorn.asm"

screen = &7C00
bar    = &70
wait   = &71

MACRO AT column, row                    \ go on from here: TAB(column, row)
  EQUB 31, column, row
ENDMACRO

ORG &1900
.start
  LDX #0
.send
  LDA page,X : JSR oswrch
  INX : CPX #page_end - page : BNE send

  LDX #0                                \ the picture goes straight into memory: five rows of twelve
.draw
  LDA picture,X      : STA screen + 8 * 40 + 14,X
  LDA picture + 12,X : STA screen + 9 * 40 + 14,X
  LDA picture + 24,X : STA screen + 10 * 40 + 14,X
  INX : CPX #12 : BNE draw

  LDA #0 : STA bar
.frame
  LDX #3
.pause
  TXA : PHA : LDA #19 : JSR osbyte : PLA : TAX
  DEX : BNE pause
  LDX bar                               \ the bar on row 20, after its colour code
  CPX #38 : BCC draw_bar
  LDA #32
.empty
  STA screen + 20 * 40 + 1,X : DEX : BNE empty
.draw_bar
  LDA #255 : STA screen + 20 * 40 + 1,X \ all six blocks lit
  INX : STX bar
  BIT escape : BPL frame
  LDA #126 : JSR osbyte
  LDA #12 : JMP oswrch

.page
  EQUB 22, 7
  EQUB 23, 1, 0, 0, 0, 0, 0, 0, 0, 0
  AT 10, 1 : EQUB 141, 131 : EQUS "HOW TO CODE"         \ double height, yellow: the same line twice
  AT 10, 2 : EQUB 141, 131 : EQUS "HOW TO CODE"
  AT 0, 4 : EQUB 132, 157, 135 : EQUS "White on a blue background"
  AT 0, 6 : EQUB 130 : EQUS "Green," : EQUB 133 : EQUS "magenta," : EQUB 136, 129 : EQUS "flashing red"
  AT 13, 8 : EQUB 150                   \ cyan graphics, for each row of the picture
  AT 13, 9 : EQUB 150
  AT 13, 10 : EQUB 150
  AT 0, 20 : EQUB 145                   \ red graphics, for the bar
.page_end

\ Each character is two blocks across and three down: 32 + 1, 2, 4, 8, 16 and 64.
.picture
  EQUB 32, 32, 160 + 80, 160 + 92, 255, 255, 255, 255, 160 + 76, 160 + 80, 32, 32
  EQUB 32, 255, 255, 160 + 67, 255, 255, 255, 255, 160 + 67, 255, 255, 32
  EQUB 32, 32, 160 + 3, 160 + 15, 255, 255, 255, 255, 160 + 15, 160 + 3, 32, 32
.end

SAVE "PAGE7", start, end
