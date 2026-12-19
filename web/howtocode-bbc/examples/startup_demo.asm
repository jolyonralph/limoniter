\ BeebAsm. startup_demo.asm: the smallest whole program. Four bands of colour and a message, until a key is
\ pressed. For the BBC Micro, the Master and the Electron. Chapter 2, Working with Limoniter. CC0.
; machine: bbc

INCLUDE "acorn.asm"

ORG &1900
GUARD &5800                             \ mode 5's screen starts here

.start
  LDX #0
.next
  LDA picture,X                         \ send the whole table to the screen, a byte at a time
  JSR oswrch
  INX
  CPX #picture_end - picture
  BNE next
  LDA #21 : LDX #0 : JSR osbyte         \ throw away any key already waiting
  JSR osrdch                            \ wait for a key
  BCC leave
  LDA #126 : JSR osbyte                 \ it was ESCAPE: tell the MOS we've seen it
.leave
  LDA #22 : JSR oswrch                  \ back to a text mode: 7, which the Electron makes 6
  LDA #7 : JSR oswrch
  RTS

.picture
  EQUB 22, 5                            \ MODE 5: 20 columns of text, four colours
  EQUB 23, 1, 0, 0, 0, 0, 0, 0, 0, 0    \ no cursor
FOR band, 1, 3
  EQUB 17, 128 + band                   \ a background colour: 1 red, 2 yellow, 3 white
  EQUB 31, 0, band * 4                  \ TAB(0, band * 4)
  EQUS "                                        "
NEXT
  EQUB 17, 128, 17, 3                   \ white on black
  EQUB 31, 4, 20
  EQUS "HELLO ACORN!"
.picture_end
.end

SAVE "DEMO", start, end
