\ BeebAsm. ch15_tube.asm: how many prime numbers are there below 49,152? It has a byte for each number, which only
\ fits in a second processor. BBC Micro or Master with a 6502 second processor. Chapter 15, The Tube. CC0.
; machine: bbc tube

INCLUDE "acorn.asm"

CPU 1                                   \ the second processor is a 65C02

sieve = &1000                           \ 48K, up to &CFFF
limit = &C000
addr  = &70
step  = &72
total = &74
value = &76
digits = &78

ORG &0800
GUARD sieve
.start
  LDA #HI(sieve) : STA addr + 1         \ clear it
  STZ addr
  LDA #0 : TAY
.clear
  STA (addr),Y : INY : BNE clear
  INC addr + 1
  LDX addr + 1 : CPX #HI(sieve + limit) : BNE clear

  LDA #2 : STA step : STZ step + 1
  STZ total : STZ total + 1
.number
  CLC                                   \ the byte for this number
  LDA step : STA addr
  LDA step + 1 : ADC #HI(sieve) : STA addr + 1
  LDA (addr)                            \ a 65C02 can do this without Y
  BNE next                              \ marked, so something smaller goes into it
  INC total : BNE mark : INC total + 1
.mark
  CLC                                   \ mark every number it goes into
  LDA addr : ADC step : STA addr
  LDA addr + 1 : ADC step + 1 : STA addr + 1
  BCS next                              \ past &FFFF
  CMP #HI(sieve + limit) : BCS next
  LDA #1 : STA (addr)
  BRA mark
.next
  INC step : BNE check : INC step + 1
.check
  LDA step + 1 : CMP #HI(limit) : BNE number

\ Prints total in decimal: divides it by ten, over and over, for a digit each time from the last to the first.
  STZ digits
.digit
  LDA #0 : LDX #16
.divide
  ASL total : ROL total + 1 : ROL A
  CMP #10 : BCC too_small
  SBC #10 : INC total
.too_small
  DEX : BNE divide
  PHA : INC digits
  LDA total : ORA total + 1 : BNE digit
.print
  PLA : ORA #'0' : JSR oswrch
  DEC digits : BNE print
  JMP osnewl
.end

SAVE "PRIMES", start, end
