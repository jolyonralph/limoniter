\ BeebAsm. ch18_speed.asm: clears mode 5's screen in two ways, twelve times each, and prints how many hundredths of
\ a second each took. BBC Micro, Master and Electron. Chapter 18, Speed. CC0.
; machine: bbc

INCLUDE "acorn.asm"

screen = &5800
addr   = &70
times  = &72

ORG &1900
GUARD screen
.start
  LDA #22 : JSR oswrch
  LDA #5 : JSR oswrch
  JSR clock_to_zero
  LDA #12 : STA times
.slow
  JSR clear_loop
  DEC times : BNE slow
  JSR read_clock : STA slow_time
  JSR clock_to_zero
  LDA #12 : STA times
.fast
  JSR clear_unrolled
  DEC times : BNE fast
  JSR read_clock : STA fast_time
  LDA slow_time : JSR decimal
  LDA fast_time
\ Prints A in decimal, and a new line.
.decimal
  LDX #0
.hundreds
  CMP #100 : BCC got_hundreds : SBC #100 : INX : BNE hundreds
.got_hundreds
  PHA : TXA : ORA #'0' : JSR oswrch : PLA
  LDX #0
.tens
  CMP #10 : BCC got_tens : SBC #10 : INX : BNE tens
.got_tens
  PHA : TXA : ORA #'0' : JSR oswrch : PLA
  ORA #'0' : JSR oswrch
  JMP osnewl

\ The obvious way: 11 cycles a byte.
.clear_loop
  LDA #0 : STA addr
  LDA #HI(screen) : STA addr + 1
  LDA #0 : TAY
.byte
  STA (addr),Y                          \ 6
  INY                                   \ 2
  BNE byte                              \ 3
  INC addr + 1 : BPL byte
  RTS

\ The same bytes with 40 instructions in the loop, one a page: a little over 5 cycles a byte.
.clear_unrolled
  LDA #0 : TAX
.across
FOR page, 0, 39
  STA screen + page * 256,X             \ 5
NEXT
  INX                                   \ 2 and 3, shared by 40
  BNE across
  RTS

.clock_to_zero
  LDX #LO(zero) : LDY #HI(zero) : LDA #2 : JMP osword   \ TIME = 0
.read_clock
  LDX #LO(time) : LDY #HI(time) : LDA #1 : JSR osword
  LDA time
  RTS
.zero EQUB 0, 0, 0, 0, 0
.time SKIP 5
.slow_time EQUB 0
.fast_time EQUB 0
.end

SAVE "SPEED", start, end
