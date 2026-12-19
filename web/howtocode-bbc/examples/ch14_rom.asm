\ BeebAsm. ch14_rom.asm: a sideways ROM with a command, *MACHINE, which says what it's running on, and a line in
\ *HELP. BBC Micro, Master and Electron. F9 plugs it in. Chapter 14, Sideways ROMs. CC0.
; machine: bbc

INCLUDE "acorn.asm"

line = &F2                              \ the MOS keeps the command's address here
text = &A8                              \ &A8 to &AF are for * commands while they run

ORG &8000
GUARD &C000

  EQUB 0, 0, 0                          \ not a language
  JMP service
  EQUB &82                              \ has a service entry, and it's 6502 code
  EQUB copyright - &8000
  EQUB 1                                \ version
  EQUS "Machine" : EQUB 0
  EQUS "1.00"
.copyright
  EQUB 0 : EQUS "(C)2026 How To Code" : EQUB 0

\ A = what's happening, X = our socket, Y = where in the command line. All three have to be kept, unless we deal
\ with it: then A is 0.
.service
  CMP #4 : BEQ command
  CMP #9 : BEQ help
  RTS

.help
  PHA : TYA : PHA : TXA : PHA
  LDX #LO(help_text) : LDY #HI(help_text) : JSR print
  PLA : TAX : PLA : TAY : PLA
  RTS                                   \ with A still 9, so that the other ROMs can have their say

.command
  PHA : TYA : PHA : TXA : PHA
  LDX #0
.compare
  LDA (line),Y
  CMP #'a' : BCC upper
  AND #&DF                              \ small letters will do too
.upper
  CMP name,X : BNE ended
  INY : INX : BNE compare
.ended
  CPX #name_end - name : BNE not_ours   \ not all of it
  CMP #'!' : BCS not_ours               \ and then a space or RETURN, not more letters
  LDA #129 : LDX #0 : LDY #&FF : JSR osbyte
  LDY #HI(electron)
  CPX #1 : BEQ is_electron
  LDX #LO(bbc) : LDY #HI(bbc)
  BNE say                               \ always: Y is at least &80
.is_electron
  LDX #LO(electron)
.say
  JSR print
  PLA : TAX : PLA : TAY : PLA
  LDA #0                                \ it was ours
  RTS
.not_ours
  PLA : TAX : PLA : TAY : PLA
  RTS

.print
  STX text : STY text + 1
  LDY #0
.char
  LDA (text),Y : BEQ printed
  JSR osasci : INY : BNE char
.printed
  RTS

.name EQUS "MACHINE"
.name_end
  EQUB 0                                \ so that nothing typed after it can match
.help_text EQUS 13, "Machine 1.00", 13, "  MACHINE", 13, 0
.electron EQUS "An Electron", 13, 0
.bbc EQUS "A BBC Micro or a Master", 13, 0
