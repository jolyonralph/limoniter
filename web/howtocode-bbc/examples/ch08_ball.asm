\ BeebAsm. ch08_ball.asm: a ball that moves a point at a time, drawn with EOR from copies shifted beforehand, in
\ step with the picture. Mode 5. BBC Micro, Master and Electron. Chapter 8, Moving things. CC0.
; machine: bbc

INCLUDE "acorn.asm"

screen = &5800
addr   = &70
from   = &72
x_pos  = &74 : y_pos  = &75             \ where the ball is
x_step = &76 : y_step = &77             \ and which way it's going: 1 or &FF
lines  = &78
wide   = &79

ORG &1900
GUARD screen
.start
  LDX #0
.text
  LDA setup,X : JSR oswrch : INX : CPX #setup_end - setup : BNE text
  JSR make_shifts
  LDA #40 : STA x_pos : LDA #60 : STA y_pos
  LDA #1 : STA x_step : STA y_step
  JSR ball                              \ draw it once, so that there's one to take away
.frame
  LDA #19 : JSR osbyte
  JSR ball                              \ the second EOR takes it away
  LDA x_pos : CLC : ADC x_step : STA x_pos
  BEQ turn_x
  CMP #152 : BNE x_done
.turn_x
  LDA x_step : EOR #&FE : STA x_step    \ 1 and &FF turn into each other
.x_done
  LDA y_pos : CLC : ADC y_step : STA y_pos
  BEQ turn_y
  CMP #248 : BNE y_done
.turn_y
  LDA y_step : EOR #&FE : STA y_step
.y_done
  JSR ball
  BIT escape : BPL frame
  LDA #126 : JSR osbyte
  LDA #22 : JSR oswrch
  LDA #7 : JMP oswrch

\ EORs the ball on the screen at x_pos, y_pos: 3 bytes across, 8 lines.
.ball
  LDA y_pos : LSR A : LSR A : LSR A : TAY
  LDA x_pos : AND #&FC : ASL A          \ X / 4 * 8; C is its ninth bit
  PHP : CLC : ADC row_lo,Y : STA addr
  LDA row_hi,Y : ADC #0
  PLP : ADC #0 : STA addr + 1
  LDA y_pos : AND #7 : ORA addr : STA addr      \ rows start on multiples of 8, so ORA adds
  LDA x_pos : AND #3 : TAX
  LDA shift_lo,X : STA from
  LDA #HI(shifts) : STA from + 1
  LDX #8                                \ lines
  LDY #0
.line
  STY lines
  LDA (from),Y                          \ the copies are 24 bytes, three a line
  LDY #0 : EOR (addr),Y : STA (addr),Y
  LDY lines : INY : LDA (from),Y
  LDY #8 : EOR (addr),Y : STA (addr),Y
  LDY lines : INY : INY : LDA (from),Y
  LDY #16 : EOR (addr),Y : STA (addr),Y
  LDA addr : AND #7 : CMP #7 : BEQ next_row
  INC addr
  BNE line_done                         \ never 0: it would have been the last line of a row
.next_row
  LDA addr : CLC : ADC #LO(320 - 7) : STA addr
  LDA addr + 1 : ADC #HI(320 - 7) : STA addr + 1
.line_done
  LDA lines : CLC : ADC #3 : TAY
  DEX : BNE line
  RTS

\ Makes the four copies: each is the last one moved a point to the right.
.make_shifts
  LDX #0
.copy
  LDA shape,X : STA shifts,X : INX : CPX #24 : BNE copy
  LDX #0
.shift_line
  LDA shifts,X : PHA
  LDA shifts + 1,X : PHA
  \ A byte's points move right one: bits 7 to 4 and bits 3 to 0 each shift, and the last point of the byte before
  \ (bits 4 and 0) comes in at bits 7 and 3.
  LDA shifts,X : LSR A : AND #&77 : STA shifts + 24,X
  PLA : TAY : LSR A : AND #&77 : STA shifts + 25,X
  PLA : AND #&11 : ASL A : ASL A : ASL A : ORA shifts + 25,X : STA shifts + 25,X
  LDA shifts + 2,X : LSR A : AND #&77 : STA shifts + 26,X
  TYA : AND #&11 : ASL A : ASL A : ASL A : ORA shifts + 26,X : STA shifts + 26,X
  INX : INX : INX : CPX #72 : BNE shift_line
  RTS

.setup
  EQUB 22, 5
  EQUB 23, 1, 0, 0, 0, 0, 0, 0, 0, 0
.setup_end
.shape                                  \ 8 points across and 8 down, in colour 3; the third byte is room to move
  EQUB &33, &CC, 0
  EQUB &77, &EE, 0
  EQUB &FF, &FF, 0
  EQUB &FF, &FF, 0
  EQUB &FF, &FF, 0
  EQUB &FF, &FF, 0
  EQUB &77, &EE, 0
  EQUB &33, &CC, 0
.shift_lo EQUB LO(shifts), LO(shifts + 24), LO(shifts + 48), LO(shifts + 72)
.row_lo
FOR n, 0, 31
  EQUB LO(screen + n * 320)
NEXT
.row_hi
FOR n, 0, 31
  EQUB HI(screen + n * 320)
NEXT
.end
ALIGN 256
.shifts                                 \ 96 bytes the program makes for itself, so they aren't saved

SAVE "BALL", start, end
