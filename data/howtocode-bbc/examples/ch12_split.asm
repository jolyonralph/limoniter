\ BeebAsm. ch12_split.asm: two background colours on one screen, the second put in by a timer half way down.
\ BBC Micro and Master. Chapter 12, Interrupts and timers. CC0.
; machine: bbc

INCLUDE "acorn.asm"

\ The vertical sync's interrupt comes 30 lines before the picture starts (chapter 6). A line is 64 microseconds,
\ which is what the timer counts in. The interrupt comes 12 lines early, and waits for the right moment: if the MOS
\ is busy with an interrupt of its own, ours is late, but the moment isn't. The 44 is what it takes to start the
\ timer and to get to the palette, so that it changes off the edge of the picture.
split_line = 128
early = 12
delay = (30 + split_line - early) * 64 - 44

MACRO BACKGROUND actual                 \ logical colour 0 of a four-colour mode has four entries
  LDA #&00 + (actual EOR 7) : STA ula_palette
  LDA #&10 + (actual EOR 7) : STA ula_palette
  LDA #&40 + (actual EOR 7) : STA ula_palette
  LDA #&50 + (actual EOR 7) : STA ula_palette
ENDMACRO

ORG &1900
.start
  LDX #0
.text
  LDA setup,X : JSR oswrch : INX : CPX #setup_end - setup : BNE text
  SEI
  LDA irq1v : STA old
  LDA irq1v + 1 : STA old + 1
  LDA #LO(interrupt) : STA irq1v
  LDA #HI(interrupt) : STA irq1v + 1
  LDA user_acr : AND #&3F : STA user_acr        \ timer 1 counts down once and stops
  LDA #&C0 : STA user_ier               \ and interrupts when it gets there
  CLI
.wait
  BIT escape : BPL wait                 \ nothing to do: it all happens by itself
  LDA #126 : JSR osbyte
  SEI
  LDA #&40 : STA user_ier               \ no more interrupts from the timer
  LDA #&C0 : STA sys_ier                \ and the MOS's goes on
  LDA old : STA irq1v
  LDA old + 1 : STA irq1v + 1
  CLI
  LDA #22 : JSR oswrch
  LDA #7 : JMP oswrch

\ Every interrupt comes here first. A is free to use: the MOS has put it in &FC. X and Y aren't touched.
.interrupt
  LDA sys_ifr : AND #2 : BNE vertical_sync
  BIT user_ifr : BVS timer              \ bit 6 is timer 1
  JMP (old)                             \ one of the MOS's
.timer
  LDA user_t1l                          \ reading it takes the interrupt away
.not_yet
  LDA user_t1h : CMP #&FD : BCS not_yet \ it's gone on past 0 to &FFFF and down: 12 lines is &300
  BACKGROUND 4                          \ blue
  LDA #&40 : STA sys_ier                \ hold the MOS's timer until the vertical sync, so it can't be in the way
  LDA irq_a
  RTI
.vertical_sync
  LDA #LO(delay) : STA user_t1l
  LDA #HI(delay) : STA user_t1h         \ this starts it
  BACKGROUND 1                          \ red, for the top of the next picture
  LDA #&C0 : STA sys_ier                \ the MOS can have its timer back: less than one of its ticks was held
  JMP (old)                             \ the MOS wants its vertical sync too, so we haven't cleared it

.old EQUW 0
.setup
  EQUB 22, 5
  EQUB 23, 1, 0, 0, 0, 0, 0, 0, 0, 0
  EQUB 23, 0, 8, 0, 0, 0, 0, 0, 0, 0    \ no interlace, or every other picture is half a line out
  EQUB 31, 4, 8 : EQUS "RED SKY"
  EQUB 31, 4, 24 : EQUS "BLUE SEA"
.setup_end
.end

SAVE "SPLIT", start, end
