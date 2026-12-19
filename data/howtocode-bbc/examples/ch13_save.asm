\ BeebAsm. ch13_save.asm: keeps a count in a file of how many times it's been run, and copes if the file isn't
\ there. BBC Micro, Master and Electron, with a disc or a tape. Chapter 13, Discs and tapes. CC0.
; machine: bbc

INCLUDE "acorn.asm"

stack = &70

ORG &1900
.start
  TSX : STX stack                       \ an error can come from deep inside the MOS
  LDA brkv : STA old
  LDA brkv + 1 : STA old + 1
  LDA #LO(failed) : STA brkv
  LDA #HI(failed) : STA brkv + 1
  LDA #&FF : JSR file                   \ load it
  JMP loaded
.failed                                 \ the MOS comes here with an error
  LDX stack : TXS                       \ throw away all it left on the stack
  LDY #0 : LDA (error),Y : STA number   \ its number
  LDA #0 : STA count
.loaded
  LDA old : STA brkv                    \ errors go to BASIC again from here on
  LDA old + 1 : STA brkv + 1

  INC count
  LDA #0 : JSR file                     \ save it
  LDA count : CLC : ADC #'0' : JSR oswrch
  JMP osnewl

\ Calls OSFILE with A. The MOS writes in the block, so it's made again each time.
.file
  PHA
  LDX #17
.copy
  LDA block,X : STA work,X : DEX : BPL copy
  PLA
  LDX #LO(work) : LDY #HI(work)
  JMP osfile

.name EQUS "COUNT", 13
.block
  EQUW name
  EQUD &FFFF0000 + count                \ where to load it. FFFF at the top is this machine's own memory
  EQUD 0                                \ 0 in its first byte: load it there, not where the file says
  EQUD &FFFF0000 + count                \ the first byte to save
  EQUD &FFFF0000 + count + 1            \ and the one after the last
.work SKIP 18
.old EQUW 0
.number EQUB 0
.count EQUB 0
.end

SAVE "RUNS", start, end
