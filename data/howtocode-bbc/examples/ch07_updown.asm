\ BeebAsm. ch07_updown.asm: text that scrolls up for ever, by moving the start of the screen a row at a time, with
\ the 6845 or the Electron's ULA, whichever is there. BBC Micro, Master and Electron. Chapter 7. CC0.
; machine: bbc

INCLUDE "acorn.asm"

screen   = &5800                        \ mode 4: 40 columns, two colours, 10K
addr     = &70
origin   = &72
electron = &74                          \ 1 on an Electron
wait     = &75
letter   = &76

ORG &1900
GUARD screen
.start
  LDA #129 : LDX #0 : LDY #&FF : JSR osbyte
  CPX #1 : BEQ is_electron
  LDX #0
.is_electron
  STX electron
  LDX #0
.text
  LDA setup,X : JSR oswrch : INX : CPX #setup_end - setup : BNE text
  LDA #LO(screen) : STA origin
  LDA #HI(screen) : STA origin + 1
  LDA #0 : STA letter

.row
  LDA #5 : STA wait                     \ a row every five frames: ten rows a second
.frame
  LDA #19 : JSR osbyte
  DEC wait : BNE frame
  LDA origin : STA addr                 \ the row that leaves the top is the one that comes in at the bottom
  LDA origin + 1 : STA addr + 1
  JSR fill_row
  LDA origin : CLC : ADC #LO(320) : STA origin
  LDA origin + 1 : ADC #HI(320)
  BPL in_screen
  SEC : SBC #&28
.in_screen
  STA origin + 1
  JSR show
  BIT escape : BPL row
  LDA #126 : JSR osbyte
  LDA #22 : JSR oswrch
  LDA #7 : JMP oswrch

\ Tells the hardware that the screen starts at origin.
.show
  LDA electron : BNE show_electron
  LDA origin : STA addr
  LDA origin + 1
  LSR A : ROR addr : LSR A : ROR addr : LSR A : ROR addr
  LDX #12 : STX crtc_reg : STA crtc_data
  INX : STX crtc_reg
  LDA addr : STA crtc_data
  RTS
.show_electron
  LDA origin + 1 : LSR A : STA elk_start_hi     \ the ULA wants it divided by 2
  LDA origin : ROR A : STA elk_start_lo
  RTS

\ A row of forty stripes or bricks, so each row can be told from the last.
.fill_row
  INC letter
  LDA letter : AND #3 : TAX
  LDA patterns,X
  LDX #40
.cell
  LDY #7
.byte
  STA (addr),Y : DEY : BPL byte
  PHA
  LDA addr : CLC : ADC #8 : STA addr : BCC same_page : INC addr + 1
.same_page
  PLA
  DEX : BNE cell
  RTS
.patterns EQUB &00, &18, &7E, &18

.setup
  EQUB 22, 4
  EQUB 23, 1, 0, 0, 0, 0, 0, 0, 0, 0
.setup_end
.end

SAVE "UPDOWN", start, end
