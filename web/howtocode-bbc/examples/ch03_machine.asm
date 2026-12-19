\ BeebAsm. ch03_machine.asm: which machine is this, and how much memory is there? For every Acorn 8-bit but the
\ Atom. Chapter 3, The machine and its memory. CC0.
; machine: bbc

INCLUDE "acorn.asm"

text = &70

ORG &1900
.start
  LDA #129 : LDX #0 : LDY #&FF          \ INKEY(-256): which operating system
  JSR osbyte
  STX machine
  LDY #0
.look
  LDA numbers,Y
  CMP machine : BEQ found
  INY : CPY #names_lo - numbers : BNE look
  DEY                                   \ the last name is for one we don't know
.found
  LDA names_lo,Y : TAX
  LDA names_hi,Y : TAY
  JSR print

  LDX #LO(page_text) : LDY #HI(page_text) : JSR print
  LDA #131 : JSR osbyte                 \ where the MOS's own memory ends
  JSR hex16
  LDX #LO(himem_text) : LDY #HI(himem_text) : JSR print
  LDA #132 : JSR osbyte                 \ where the screen starts
  JSR hex16
  LDX #LO(tube_text) : LDY #HI(tube_text) : JSR print
  LDA #&EA : LDX #0 : LDY #&FF : JSR osbyte
  TXA : JSR hex8                        \ FF if there's a second processor, 00 if not
  JMP osnewl

\ Prints the text at YX, up to a zero.
.print
  STX text : STY text + 1
  LDY #0
.char
  LDA (text),Y : BEQ printed
  JSR osasci : INY : BNE char
.printed
  RTS

\ Prints the number in YX, as four hex digits.
.hex16
  TXA : PHA
  TYA : JSR hex8
  PLA
\ Prints A as two hex digits.
.hex8
  PHA
  LSR A : LSR A : LSR A : LSR A
  JSR digit
  PLA
  AND #15
.digit
  CMP #10 : BCC small
  ADC #6                                \ C is set, so that's 7 more: from "9" on to "A"
.small
  ADC #'0'
  JMP oswrch

.machine EQUB 0
.numbers
  EQUB &01, &FF, &FE, &FD, 0            \ the 0 is for anything else
.names_lo
  EQUB LO(electron), LO(bbc), LO(american), LO(master), LO(other)
.names_hi
  EQUB HI(electron), HI(bbc), HI(american), HI(master), HI(other)
.electron EQUS "Electron", 13, 0
.bbc      EQUS "BBC Micro", 13, 0
.american EQUS "American BBC Micro", 13, 0
.master   EQUS "BBC Master", 13, 0
.other    EQUS "Something else", 13, 0
.page_text  EQUS "Programs start at &", 0
.himem_text EQUS 13, "The screen is at &", 0
.tube_text  EQUS 13, "Second processor: ", 0
.end

SAVE "MACHINE", start, end
