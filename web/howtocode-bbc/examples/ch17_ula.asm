\ BeebAsm. ch17_ula.asm: the Electron's ULA by hand: two skies from its two interrupts, and a falling note.
\ Electron only. In Limoniter, choose the Electron in the machine's panel. Chapter 17, The Electron. CC0.
; machine: bbc

INCLUDE "acorn.asm"

elk_status = &FE00
note = &70

ORG &1900
.start
  LDA #129 : LDX #0 : LDY #&FF : JSR osbyte
  CPX #1 : BEQ is_electron
  LDX #0
.sorry
  LDA message,X : BEQ told : JSR osasci : INX : BNE sorry
.told
  RTS
.is_electron
  LDX #0
.text
  LDA setup,X : JSR oswrch : INX : CPX #setup_end - setup : BNE text
  SEI
  LDA irq1v : STA old
  LDA irq1v + 1 : STA old + 1
  LDA #LO(interrupt) : STA irq1v
  LDA #HI(interrupt) : STA irq1v + 1
  CLI
  LDA #5 * 8 + 2 : STA elk_control      \ mode 5, and the counter makes sound
  LDA #20 : STA note
.frame
  LDA #19 : JSR osbyte
  LDA note : STA elk_counter            \ 1,000,000 / (32 * (note + 1)) Hz
  INC note
  BIT escape : BPL frame
  LDA #126 : JSR osbyte
  SEI
  LDA old : STA irq1v
  LDA old + 1 : STA irq1v + 1
  CLI
  LDA #22 : JSR oswrch                  \ a mode change puts the palette and the control register right
  LDA #6 : JMP oswrch

\ The display's end is at line 256, and the other interrupt at line 100. The MOS clears them, so we only look.
.interrupt
  LDA elk_status
  AND #4 : BNE display_end
  LDA elk_status
  AND #8 : BEQ not_ours
  LDA #sea_8 : STA elk_palette          \ line 100: the sea
  LDA #sea_9 : STA elk_palette + 1
  JMP (old)
.display_end
  LDA #sky_8 : STA elk_palette          \ the sky, ready for the next picture
  LDA #sky_9 : STA elk_palette + 1
.not_ours
  JMP (old)

\ Mode 5's four colours are in two registers, and a 0 turns a gun on:
\   &FE08  B3 B2 B1 B0 G3 G2 -- --
\   &FE09  -- -- G1 G0 R3 R2 R1 R0
\ Colours 1, 2 and 3 are red, yellow and white in both.
colours_8 = %10001100                   \ blue on in 3; green in 2 and 3
colours_9 = %00001110                   \ red on in 1, 2 and 3
sky_8 = (colours_8 OR %00010000) EOR &FF        \ 0 is cyan: blue
sky_9 = (colours_9 OR %00010000) EOR &FF        \ and green
sea_8 = (colours_8 OR %00010000) EOR &FF        \ and then blue
sea_9 = colours_9 EOR &FF

.old EQUW 0
.message EQUS "This one is for the Electron.", 13, 0
.setup
  EQUB 22, 5
  EQUB 23, 1, 0, 0, 0, 0, 0, 0, 0, 0
  EQUB 31, 8, 6 : EQUS "SKY"
  EQUB 31, 8, 20 : EQUS "SEA"
.setup_end
.end

SAVE "ULA", start, end
