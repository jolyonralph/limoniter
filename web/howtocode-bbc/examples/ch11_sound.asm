\ BeebAsm. ch11_sound.asm: an envelope and a short tune, played through the MOS while the program gets on.
\ BBC Micro, Master and Electron. Chapter 11, Sound. CC0.
; machine: bbc

INCLUDE "acorn.asm"

note = &70

ORG &1900
.start
  LDX #LO(bell) : LDY #HI(bell)
  LDA #8 : JSR osword                   \ ENVELOPE
  LDX #0
.next
  STX note
  LDA pitches,X : STA sound + 4
  LDA lengths,X : STA sound + 6
  LDX #LO(sound) : LDY #HI(sound)
  LDA #7 : JSR osword                   \ SOUND: waits only if the channel's queue is full
  LDX note
  INX : CPX #lengths - pitches : BNE next
  RTS                                   \ the last notes play on by themselves

\ Each number is two bytes, the low one first.
.sound
  EQUW &0001                            \ channel 1, after what it's playing
  EQUW 1                                \ envelope 1 (0 to -15 would be a steady loudness)
  EQUW 0                                \ the pitch, in quarters of a semitone
  EQUW 0                                \ the length, in twentieths of a second

.bell
  EQUB 1                                \ which envelope
  EQUB 1                                \ a step is a hundredth of a second
  EQUB 0, 0, 0                          \ no change of pitch
  EQUB 0, 0, 0
  EQUB 126                              \ up to its loudest at once
  EQUB &FC                              \ down 4 a step
  EQUB &FF                              \ then 1 a step
  EQUB &FC                              \ and 4 once the note is over
  EQUB 126, 80                          \ the first two stop at these

.pitches EQUB 100, 116, 128, 148, 128, 116, 100 \ C E G C G E C: a semitone is 4
.lengths EQUB 4, 4, 4, 8, 4, 4, 12
.end

SAVE "TUNE", start, end
