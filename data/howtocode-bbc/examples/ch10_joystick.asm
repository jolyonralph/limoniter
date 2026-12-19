\ BeebAsm. ch10_joystick.asm: a pointer put where the joystick is, changed by its fire button.
\ BBC Micro and Master, or an Electron with a Plus 1. Chapter 10. CC0.
; machine: bbc

INCLUDE "acorn.asm"

column = &70
row    = &71
fire   = &72

ORG &1900
.start
  LDA #22 : JSR oswrch
  LDA #5 : JSR oswrch
.frame
  LDA #19 : JSR osbyte
  LDA #32 : JSR pointer
  LDA #128 : LDX #1 : JSR osbyte        \ ADVAL(1): left and right. The top byte is in Y.
  TYA : EOR #&FF                        \ 255 is the left, so turn it round
  LSR A : LSR A : LSR A                 \ 0 to 31
  CMP #19 : BCC on_screen
  LDA #18                               \ never the last column: a letter in the bottom right corner scrolls
.on_screen
  STA column
  LDA #128 : LDX #2 : JSR osbyte        \ ADVAL(2): up and down. 255 is the top.
  TYA : EOR #&FF
  LSR A : LSR A : LSR A
  STA row
  LDA #128 : LDX #0 : JSR osbyte        \ ADVAL(0): the buttons, the first stick's in bit 0
  TXA : AND #1 : STA fire
  CLC : ADC #'+'                        \ "+", or "," while it's pressed
  JSR pointer
  BIT escape : BPL frame
  LDA #126 : JSR osbyte
  LDA #22 : JSR oswrch
  LDA #7 : JMP oswrch

.pointer
  PHA
  LDA #31 : JSR oswrch
  LDA column : JSR oswrch
  LDA row : JSR oswrch
  PLA : JMP oswrch
.end

SAVE "STICK", start, end
