\ BeebAsm. ch10_keys.asm: a block moved with Z, X, : and / (or the cursor keys), as many at once as you like.
\ BBC Micro, Master and Electron. Chapter 10, The keyboard and the joysticks. CC0.
; machine: bbc

INCLUDE "acorn.asm"

column = &70
row    = &71

ORG &1900
.start
  LDX #0
.text
  LDA setup,X : JSR oswrch : INX : CPX #setup_end - setup : BNE text
  LDA #10 : STA column
  LDA #16 : STA row
  LDA #&FF : JSR block
.frame
  LDA #19 : JSR osbyte
  LDA #19 : JSR osbyte                  \ 25 steps a second
  LDA #32 : JSR block                   \ take it away: a space over it
  LDX #0
.keys
  TXA : PHA
  LDY key_numbers,X
  TYA : TAX
  JSR pressed
  PLA : TAX
  BCC not_down
  LDA column : CLC : ADC moves_x,X
  CMP #20 : BCS no_x                    \ 20, or &FF (-1), is off the screen
  STA column
.no_x
  LDA row : CLC : ADC moves_y,X
  CMP #31 : BCS not_down                \ the last row is left alone: its last letter would scroll the screen
  STA row
.not_down
  INX : CPX #8 : BNE keys
  LDA #&FF : JSR block
  BIT escape : BPL frame
  LDA #126 : JSR osbyte
  LDA #21 : LDX #0 : JSR osbyte         \ don't leave what was pressed for BASIC to read
  LDA #22 : JSR oswrch
  LDA #7 : JMP oswrch

\ C set if the key with negative INKEY number X is down now.
.pressed
  LDA #129 : LDY #&FF : JSR osbyte
  CPX #&FF                              \ sets C if X is &FF
  RTS

\ Prints character A at column, row.
.block
  PHA
  LDA #31 : JSR oswrch
  LDA column : JSR oswrch
  LDA row : JSR oswrch
  PLA : JMP oswrch

.key_numbers EQUB key_z, key_x, key_colon, key_slash, key_left, key_right, key_up, key_down
.moves_x     EQUB &FF, 1, 0, 0, &FF, 1, 0, 0
.moves_y     EQUB 0, 0, &FF, 1, 0, 0, &FF, 1
.setup
  EQUB 22, 5
  EQUB 23, 1, 0, 0, 0, 0, 0, 0, 0, 0
  EQUB 23, 255, 255, 129, 189, 165, 165, 189, 129, 255  \ character 255 is our block
.setup_end
.end

SAVE "KEYS", start, end
