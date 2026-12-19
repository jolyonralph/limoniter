\ BeebAsm. ch04_event.asm: a routine the MOS calls fifty times a second, as the picture ends, while the program
\ does something else. Press ESCAPE to stop. BBC Micro, Master and Electron. Chapter 4, The MOS. CC0.
; machine: bbc

INCLUDE "acorn.asm"

frames = &70                            \ counts the frames, all by itself
second = &71                            \ and the seconds
shown  = &72

ORG &1900
.start
  LDA #0 : STA frames : STA second
  LDA #&FF : STA shown
  LDA eventv : STA old                  \ keep the address that was there
  LDA eventv + 1 : STA old + 1
  SEI                                   \ don't let an event come while only half of it is ours
  LDA #LO(handler) : STA eventv
  LDA #HI(handler) : STA eventv + 1
  CLI
  LDA #14 : LDX #4 : JSR osbyte         \ turn on event 4, the vertical sync

.main
  LDA second : CMP shown : BEQ same     \ the program's own work: show the seconds as they change
  STA shown
  AND #7 : CLC : ADC #'0' : JSR oswrch
.same
  BIT escape : BPL main

  LDA #126 : JSR osbyte                 \ acknowledge ESCAPE
  LDA #13 : LDX #4 : JSR osbyte         \ the event off again
  SEI
  LDA old : STA eventv                  \ and the vector as it was
  LDA old + 1 : STA eventv + 1
  CLI
  JMP osnewl

\ The MOS comes here with the event's number in A and interrupts off. Every register has to be kept.
.handler
  CMP #4 : BNE not_ours
  INC frames
  PHA
  LDA frames : CMP #50 : BCC not_yet
  LDA #0 : STA frames
  INC second
.not_yet
  PLA
.not_ours
  JMP (old)

.old EQUW 0
.end

SAVE "EVENT", start, end
