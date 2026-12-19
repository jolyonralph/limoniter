\ BeebAsm. ch05_plot.asm: points put straight into the screen's memory in mode 5, making a sine wave.
\ BBC Micro, Master and Electron. Chapter 5, The screen's memory. CC0.
; machine: bbc

INCLUDE "acorn.asm"

screen = &5800
addr   = &70
colour = &72

ORG &1900
GUARD screen
.start
  LDA #22 : JSR oswrch
  LDA #5 : JSR oswrch
  LDX #0
.no_cursor                              \ VDU 23,1,0,0,0,0,0,0,0,0
  LDA cursor_off,X : JSR oswrch
  INX : CPX #10 : BNE no_cursor
  LDA #2 : STA colour                   \ yellow
  LDX #0
.wave
  LDY sine,X
  JSR plot
  INX : CPX #160 : BNE wave
  JSR osrdch : BCC leave
  LDA #126 : JSR osbyte
.leave
  RTS

.cursor_off
  EQUB 23, 1, 0, 0, 0, 0, 0, 0, 0, 0

\ Puts a point in mode 5 at X (0 to 159) and Y (0 to 255, from the top), in colour (0 to 3). Keeps X.
.plot
  TYA : PHA
  LSR A : LSR A : LSR A : TAY           \ Y / 8 is the character row
  LDA row_lo,Y : STA addr
  LDA row_hi,Y : STA addr + 1
  TXA : AND #&FC                        \ each byte has 4 points, and the next is 8 bytes on: X / 4 * 8
  ASL A                                 \ which can be more than 255
  BCC no_carry
  INC addr + 1 : CLC
.no_carry
  ADC addr : STA addr
  BCC in_page
  INC addr + 1
.in_page
  PLA : AND #7 : TAY                    \ the line in the row is the last part of the address
  TXA : PHA
  AND #3 : TAX                          \ which of the byte's four points
  LDA (addr),Y
  AND clear,X                           \ take out what was there
  STA (addr),Y
  LDA masks,X
  LDX colour
  AND colours,X                         \ and put in the colour's bits for that point
  ORA (addr),Y
  STA (addr),Y
  PLA : TAX
  RTS

.masks   EQUB &88, &44, &22, &11        \ each point has a bit in each half of the byte
.clear   EQUB &77, &BB, &DD, &EE
.colours EQUB &00, &0F, &F0, &FF        \ a byte that's all one colour
.row_lo
FOR n, 0, 31
  EQUB LO(screen + n * 320)
NEXT
.row_hi
FOR n, 0, 31
  EQUB HI(screen + n * 320)
NEXT
.sine
FOR n, 0, 159
  EQUB INT(128 - 100 * SIN(n * PI / 80) + 0.5)
NEXT
.end

SAVE "PLOT", start, end
