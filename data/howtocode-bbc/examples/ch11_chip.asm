\ BeebAsm. ch11_chip.asm: the sound chip by hand: a siren on one channel and a hiss on another.
\ BBC Micro and Master. Chapter 11, Sound. CC0.
; machine: bbc

INCLUDE "acorn.asm"

period = &70                            \ 16 bits, of which the chip has 10
frames = &72

ORG &1900
.start
  LDA #&E4 : JSR chip                   \ noise: white, at its highest
  LDA #&FA : JSR chip                   \ and quiet: 10 steps below the loudest
  LDA #&92 : JSR chip                   \ channel 1's loudness
  LDA #100 : STA frames
  LDA #LO(150) : STA period
  LDA #HI(150) : STA period + 1
.sweep
  LDA #19 : JSR osbyte
  LDA period : CLC : ADC #4 : STA period        \ a longer wave: a lower note
  BCC same : INC period + 1
.same
  LDA period : AND #15 : ORA #&80 : JSR chip    \ its low 4 bits, with the channel
  LDA period + 1 : STA frames + 1
  LDA period
  LSR frames + 1 : ROR A : LSR frames + 1 : ROR A
  LSR A : LSR A                         \ and then its high 6
  JSR chip
  BIT escape : BMI stop
  DEC frames : BNE sweep
.stop
  LDA #&9F : JSR chip                   \ 15 is off
  LDA #&FF : JSR chip
  LDA #126 : JMP osbyte

\ Sends A to the sound chip, on the bus it shares with the keyboard.
.chip
  PHP : SEI                             \ the MOS uses the same bus in its interrupts
  LDX #&FF : STX sys_ddra               \ all of port A out
  STA sys_porta
  LDX #0 : STX sys_portb                \ write enable on (it's on when it's low)
  NOP : NOP : NOP : NOP                 \ the chip needs 8 microseconds
  NOP : NOP : NOP : NOP
  LDX #8 : STX sys_portb                \ and off
  LDX #&7F : STX sys_ddra               \ as the MOS leaves it
  PLP
  RTS
.end

SAVE "SIREN", start, end
