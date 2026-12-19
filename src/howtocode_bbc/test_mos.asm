\ BeebAsm
\ An operating system for How To Code for the BBC Micro's tests, so that its examples can run where Acorn's can't
\ be. It's our own, written from what the published guides say each call does (the BBC Micro's User Guide and
\ Advanced User Guide, the Electron's, and the Master's Reference Manual), and it has only the calls the examples
\ use. It isn't a replacement for the real one: its sound has no envelope shapes, its one file is kept in RAM, and
\ it knows one text window, no graphics plotting and no flashing on the Electron.
\ The test puts the characters' shapes at &C000 and the keys' letters at key_plain and key_shifted.

ELECTRON = 0
MASTER = 0

ws = &D0                                \ the VDU driver's workspace
wd = &D2
wt = &D4
wc = &D6
kp = &E8                                \ keyboard
sp2 = &EA
store = &6000                           \ the one file: name (16), load, exec, length, then its bytes at &6020

clock = &0240
interval = &0245
enabled = &0250                         \ events
keydown_now = &0260
kin = &0261 : kout = &0262
vsyncs = &0263
himem = &0264                           \ high byte
startlo = &0265 : starthi = &0266
mode = &0267
col = &0268 : row = &0269
fg = &026A : bg = &026B
qcode = &026C : qleft = &026D : qn = &026E
queue = &0270                           \ 9 bytes
kinds = &027A                           \ bytes a character cell has: 8, 16, 32 or 1
ulacopy = &027B : palcopy = &027C
bpp = &027D
curs = &027E
vmode = &027F
pal = &0280                             \ 16
elpal = &0290                           \ 8
elctl = &0298
kbuf = &0300                            \ 32
sleft = &0340 : samp = &0344 : spit = &0348 : sn = &034C
squeue = &0350                          \ 4 channels of 4 notes: amplitude, pitch, length, 1 byte spare
flags = &0390
adchan = &03A0                          \ the joystick channel being read, and the four readings
adval = &03A1

IF MASTER
adc = &FE18
ELSE
adc = &FEC0
ENDIF
envs = &0800
escape = &FF

IF ELECTRON
shown_himem = &60
ELSE
shown_himem = &7C
ENDIF

ORG &C000
.font SKIP 768

.reset
  SEI : CLD : LDX #&FF : TXS
  LDA #0 : TAX
.wipe
  STA &00,X : STA &0200,X : STA &0300,X : INX : BNE wipe
  LDX #&35
.vecs
  LDA vectors,X : STA &0200,X : DEX : BPL vecs
IF ELECTRON
  LDA #&0C : STA &FE05
  LDA #&0B : STA &F4 : STA &FE05
  LDA #&80 : STA elctl                  \ CAPS LOCK is on
  LDA #&70 : STA &FE05
  LDA #&0C : STA &FE00
ELSE
  LDA #&0F : STA &FE42
  LDA #&7F : STA &FE43
  LDX #7
.latch
  TXA : ORA #8 : STA &FE40 : DEX : BPL latch
  LDA #6 : STA &FE40                    \ CAPS LOCK's light, and so CAPS LOCK, is on
IF MASTER
  LDA #2 : STA &FE40                    \ the clock's chip off the bus it shares with the keyboard
ENDIF
  LDA #15 : STA &F4 : STA &FE30
  LDA #&7F : STA &FE4E : STA &FE6E
  LDA #&C2 : STA &FE4E                  \ timer 1 and vertical sync
  LDA #&04 : STA &FE4C
  LDA #&40 : STA &FE4B                  \ timer 1 runs on by itself: 10,000 microseconds
  LDA #LO(9998) : STA &FE44
  LDA #HI(9998) : STA &FE45
  LDX #3
.quiet
  LDA silent,X : JSR chip : DEX : BPL quiet
ENDIF
IF ELECTRON
  LDA #6
ELSE
  LDA #7
ENDIF
  JSR setmode
  LDX #0
.hello
  LDA banner,X : BEQ ready : JSR oswrch : INX : BNE hello
.ready
  CLI

.prompt
  LDX #&FF : TXS : CLD
  LDA #'>' : JSR oswrch
  LDX #LO(line) : LDY #HI(line) : LDA #0 : JSR &FFF1
  BCC typed
  LDA #&7E : JSR &FFF4
  LDX #17 : JSR error
.typed
  LDA &0700 : CMP #13 : BEQ prompt
  CMP #'*' : BNE notstar
  LDX #0 : LDY #7 : JSR &FFF7 : JMP prompt
.notstar
  CMP #'C' : BNE mistake
  LDA #0 : STA wt : STA wt+1
  LDX #6                                \ CALL &hhhh
.digit
  LDA &0700,X : SEC : SBC #'0' : BCC go : CMP #10 : BCC isdigit
  SBC #7 : CMP #16 : BCS go
.isdigit
  LDY #4
.shift
  ASL wt : ROL wt+1 : DEY : BNE shift
  ORA wt : STA wt : INX : BNE digit
.go
  JSR call : JMP prompt
.call JMP (wt)
.mistake
  BRK : EQUB 4 : EQUS "Mistake" : EQUB 0
.error
  BRK : EQUB 17 : EQUS "Escape" : EQUB 0
.line EQUW &0700 : EQUB 80, 32, 126

IF ELECTRON
.banner EQUS "Acorn Electron test", 13, 10, 13, 10, 0
ELSE
.banner EQUS "BBC Computer test", 13, 10, 13, 10, 0
ENDIF

\ ---- characters ----

.oswrch JMP &FFEE

.wrch
  PHA : STA wc
  TXA : PHA : TYA : PHA
  LDA qleft : BEQ fresh
  LDX qn : LDA wc : STA queue,X : INC qn
  DEC qleft : BNE wrchdone
  LDA qcode : JSR control
  JMP wrchdone
.fresh
  LDA wc
  CMP #127 : BEQ delete
  CMP #32 : BCS printable
  TAX : STA qcode : LDA #0 : STA qn
  LDA params,X : STA qleft : BNE wrchdone
  TXA : JSR control : JMP wrchdone
.delete
  JSR back : LDA #32 : STA wc : JSR draw : JMP wrchdone
.printable
  JSR draw : JSR forward
.wrchdone
  JSR putcursor
  PLA : TAY : PLA : TAX : PLA
  RTS

.params
  EQUB 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0
  EQUB 0, 1, 2, 5, 0, 0, 1, 9, 8, 5, 0, 0, 4, 4, 0, 2

.control
  CMP #8 : BNE c9
.back
  DEC col : BPL cret
  LDX vmode : LDA lastcol,X : STA col
  LDA row : BEQ cret : DEC row
.cret RTS
.c9
  CMP #9 : BNE c10
.forward
  INC col : LDX vmode : LDA lastcol,X : CMP col : BCS cret
  LDA #0 : STA col
.down
  LDX vmode : LDA row : CMP lastrow,X : BCC inrow : JMP scroll
.inrow INC row : RTS
.c10 CMP #10 : BEQ down
  CMP #11 : BNE c12 : LDA row : BEQ cret : DEC row : RTS
.c12 CMP #12 : BEQ cls
  CMP #13 : BNE c17 : LDA #0 : STA col : RTS
.c17 CMP #17 : BNE c19
  LDA queue : BMI setbg : AND #15 : STA fg : RTS
.setbg AND #15 : STA bg : RTS
.c19 CMP #19 : BNE c20
  LDX queue : LDA queue+1 : JMP setpal
.c20 CMP #20 : BNE c22 : JMP defaults
.c22 CMP #22 : BNE c23 : LDA queue : JMP setmode
.c23 CMP #23 : BNE c30 : JMP vdu23
.c30 CMP #30 : BNE c31 : LDA #0 : STA col : STA row : RTS
.c31 CMP #31 : BEQ tab : RTS
.tab
  LDA queue : STA col : LDA queue+1 : STA row : RTS

.cls
  LDA #0 : STA col : STA row
  LDA #0 : STA startlo : LDA himem : STA starthi
  LDA #0 : STA wd : LDA himem : STA wd+1
  LDA vmode : CMP #7 : BNE clsg : LDA #32 : BNE clsf
.clsg LDA bg : JSR colourbyte
.clsf
  LDY #0
.clsl
  STA (wd),Y : INY : BNE clsl
  INC wd+1 : BPL clsl
  JMP setstart

\ The screen goes up a row by moving its start, and the row that comes in is cleared.
.scroll
  LDX vmode
  CLC : LDA startlo : ADC rowlo,X : STA startlo
  LDA starthi : ADC rowhi,X : BPL nowrap
  SEC : SBC #&80 : CLC : ADC himem
.nowrap
  STA starthi : JSR setstart
  LDA col : PHA : LDA wc : PHA
  LDA #0 : STA col : LDA #32 : STA wc
.clrow
  JSR draw : INC col : LDX vmode : LDA lastcol,X : CMP col : BCS clrow
  PLA : STA wc : PLA : STA col
  RTS

\ wd = the address of the cell at col, row.
.cell
  LDX vmode
  LDA startlo : STA wd : LDA starthi : STA wd+1
  LDY row : BEQ gotrow
.rowadd
  CLC : LDA wd : ADC rowlo,X : STA wd : LDA wd+1 : ADC rowhi,X : STA wd+1
  BPL rowok : SEC : SBC #&80 : CLC : ADC himem : STA wd+1
.rowok
  DEY : BNE rowadd
.gotrow
  LDA #0 : STA wt+1 : LDA col : LDY cellshift,X : BEQ noshift
.cshift
  ASL A : ROL wt+1 : DEY : BNE cshift
.noshift
  CLC : ADC wd : STA wd : LDA wd+1 : ADC wt+1 : BPL cellok
  SEC : SBC #&80 : CLC : ADC himem
.cellok
  STA wd+1 : RTS

.draw
  JSR cell
  LDA vmode : CMP #7 : BNE drawg
  LDA wc : LDY #0
  CMP #'#' : BNE d1 : LDA #&5F : BNE d3
.d1 CMP #&5F : BNE d2 : LDA #&60 : BNE d3
.d2 CMP #&60 : BNE d3 : LDA #&23
.d3 STA (wd),Y : RTS
.drawg
  LDA #0 : STA ws+1 : LDA wc
  CMP #224 : BCC fromrom
  SBC #224 : LDY #&0C : BNE shape
.fromrom
  CMP #128 : BCC d4 : LDA #32
.d4 SEC : SBC #32 : LDY #&C0
.shape
  STY wt
  ASL A : ROL ws+1 : ASL A : ROL ws+1 : ASL A : ROL ws+1
  STA ws : LDA ws+1 : CLC : ADC wt : STA ws+1
  LDA bg : JSR colourbyte : STA &DA
  LDA fg : JSR colourbyte : EOR &DA : STA &DB
  LDA bpp : CMP #1 : BNE two
  LDY #7
.one
  LDA (ws),Y : AND &DB : EOR &DA : STA (wd),Y : DEY : BPL one
  RTS
.two
  CMP #2 : BNE four
  LDY #7
.two1
  LDA (ws),Y : LSR A : LSR A : LSR A : LSR A : TAX : LDA spread2,X
  AND &DB : EOR &DA : STA (wd),Y
  TYA : PHA : CLC : ADC #8 : PHA
  LDA (ws),Y : AND #15 : TAX : PLA : TAY : LDA spread2,X
  AND &DB : EOR &DA : STA (wd),Y
  PLA : TAY : DEY : BPL two1
  RTS
.four
  LDY #0
.four1
  TYA : PHA
  LDA (ws),Y : STA &DC
  LDX #4
.four2
  LDA #0 : ASL &DC : BCC l0 : ORA #&AA
.l0 ASL &DC : BCC l1 : ORA #&55
.l1 AND &DB : EOR &DA : STA (wd),Y
  TYA : CLC : ADC #8 : TAY : DEX : BNE four2
  PLA : TAY : INY : CPY #8 : BNE four1
  RTS

\ A colour as a byte whose pixels are all that colour.
.colourbyte
  LDX bpp : CPX #1 : BNE cb2
  AND #1 : BEQ cbz : LDA #&FF : RTS
.cb2
  CPX #2 : BNE cb4
  AND #3 : TAX : LDA full2,X : RTS
.cb4
  AND #15 : TAX : LDA full4,X
.cbz RTS
.full2 EQUB &00, &0F, &F0, &FF
.full4
FOR c, 0, 15
  EQUB (c AND 1) * 3 + ((c AND 2) DIV 2) * 12 + ((c AND 4) DIV 4) * 48 + ((c AND 8) DIV 8) * 192
NEXT
.spread2
FOR n, 0, 15
  EQUB n * 17
NEXT

.lastcol EQUB 79, 39, 19, 79, 39, 19, 39, 39
.lastrow EQUB 31, 31, 31, 24, 31, 31, 24, 24
.rowlo EQUB LO(640), LO(640), LO(640), LO(640), LO(320), LO(320), LO(320), 40
.rowhi EQUB HI(640), HI(640), HI(640), HI(640), HI(320), HI(320), HI(320), 0
.cellshift EQUB 3, 4, 5, 3, 3, 4, 3, 0
.bits EQUB 1, 2, 4, 1, 1, 2, 1, 0
.tops EQUB &30, &30, &30, &40, &58, &58, &60, &7C
.ulas EQUB &9C, &D8, &F4, &9C, &88, &C4, &88, &4B
.crtcat EQUB 0, 0, 0, 12, 24, 24, 36, 48
.crtc
  EQUB &7F, &50, &62, &28, &26, &00, &20, &23, &01, &07, &67, &08
  EQUB &7F, &50, &62, &28, &1E, &02, &19, &1C, &01, &09, &67, &09
  EQUB &3F, &28, &31, &24, &26, &00, &20, &23, &01, &07, &67, &08
  EQUB &3F, &28, &31, &24, &1E, &02, &19, &1C, &01, &09, &67, &09
  EQUB &3F, &28, &33, &24, &1E, &02, &19, &1C, &93, &12, &72, &13
.wrapa EQUB 13, 13, 13, 5, 13, 13, 5, 13
.wrapb EQUB 4, 4, 4, 4, 12, 12, 12, 12

.setmode
  PHA : AND #7
IF ELECTRON
  CMP #7 : BNE notseven : LDA #6
.notseven
ENDIF
  STA vmode : TAX : PLA : STA mode
  LDA tops,X : STA himem
  LDA bits,X : STA bpp
IF MASTER
  LDA &FE34 : AND #&FC : LDY mode : BPL main : ORA #3
.main STA &FE34
ENDIF
IF ELECTRON
  TXA : ASL A : ASL A : ASL A : STA wt
  LDA elctl : AND #&C0 : ORA wt : STA elctl : STA &FE07
ELSE
  LDA wrapa,X : STA &FE40 : LDA wrapb,X : STA &FE40
  LDA ulas,X : STA ulacopy : STA &FE20
  LDA crtcat,X : TAY : LDX #0
.regs
  STX &FE00 : LDA crtc,Y : STA &FE01 : INY : INX : CPX #12 : BNE regs
ENDIF
  LDA #0 : STA qleft : STA curs
  JSR defaults
  JMP cls

.defaults
  LDA #0 : STA bg : LDA #7 : STA fg
  LDX bpp : CPX #1 : BNE def2
  LDX #0 : LDA #0 : JSR setpal : LDX #1 : LDA #7 : STX fg : JMP setpal
.def2
  CPX #2 : BNE def4 : LDA #3 : STA fg
  LDX #0 : LDA #0 : JSR setpal : LDX #1 : LDA #1 : JSR setpal
  LDX #2 : LDA #3 : JSR setpal : LDX #3 : LDA #7 : JMP setpal
.def4
  CPX #4 : BNE defr
  LDX #15
.def4l
  TXA : JSR setpal : DEX : BPL def4l
.defr RTS

\ Logical colour X shown as actual colour A.
.setpal
  STA wt : TXA : PHA
  LDY bpp : CPY #1 : BNE sp2c
  AND #1 : TAX : LDA wt : STA pal,X
  TXA : ASL A : ASL A : ASL A : TAX : LDY #8
.sp1l JSR penset : INX : DEY : BNE sp1l
  JMP spout
.sp2c
  CPY #2 : BNE sp4c
  AND #3 : TAX : LDA wt : STA pal,X
  LDA pens2,X : TAX
  JSR penset : INX : JSR penset : INX : INX : INX : JSR penset : INX : JSR penset
  JMP spout
.sp4c
  AND #15 : TAX : LDA wt : STA pal,X : JSR penset
.spout
  PLA : TAX : RTS
.pens2 EQUB 0, 2, 8, 10

.penset
IF ELECTRON
  STX wt+1 : TYA : PHA
  TXA : ASL A : CLC : ADC wt+1 : TAX     \ three bits a pen: red, green, blue
  LDA wt : STA &DC
  LDY #3
.pbit
  STY &DD : LDY penreg,X
  LDA penbit,X : EOR #&FF : AND elpal,Y
  LSR &DC : BCS pon : ORA penbit,X       \ a bit that's on turns the gun off
.pon
  STA elpal,Y : STA &FE08,Y
  INX : LDY &DD : DEY : BNE pbit
  PLA : TAY : LDX wt+1 : RTS
.penreg
  EQUB 1,1,0, 7,7,6, 1,1,0, 7,7,6, 3,3,2, 5,5,4, 3,3,2, 5,5,4
  EQUB 1,0,0, 7,6,6, 1,0,0, 7,6,6, 3,2,2, 5,4,4, 3,2,2, 5,4,4
.penbit
  EQUB 1,16,16, 1,16,16, 2,32,32, 2,32,32, 1,16,16, 1,16,16, 2,32,32, 2,32,32
  EQUB 4,4,64, 4,4,64, 8,8,128, 8,8,128, 4,4,64, 4,4,64, 8,8,128, 8,8,128
ELSE
  TXA : ASL A : ASL A : ASL A : ASL A : STA wt+1
  LDA wt : EOR #7 : AND #15 : ORA wt+1 : STA &FE21
  RTS
ENDIF

.vdu23
  LDA queue : CMP #32 : BCC v0
  SEC : SBC #224 : BCC v23r
  ASL A : ASL A : ASL A : TAY : LDX #0
.vchar LDA queue+1,X : STA &0C00,Y : INY : INX : CPX #8 : BNE vchar
.v23r RTS
.v0
  CMP #0 : BNE v1
IF ELECTRON <> 1
  LDA queue+1 : STA &FE00 : LDA queue+2 : STA &FE01
ENDIF
  RTS
.v1
  CMP #1 : BNE v23r
  LDA queue+1 : EOR #1 : AND #1 : STA curs
IF ELECTRON <> 1
  LDA #10 : STA &FE00 : LDA curs : BEQ curon : LDA #&20 : STA &FE01 : RTS
.curon LDX vmode : LDA crtcat,X : TAX : LDA crtc+10,X : STA &FE01
ENDIF
  RTS

.setstart
IF ELECTRON
  LDA starthi : LSR A : STA &FE03 : LDA startlo : ROR A : STA &FE02
  RTS
ELSE
  LDA startlo : LDX starthi : LDY #12

\ Puts address X A in the 6845's registers Y and Y + 1, as it wants it.
.crtcaddress
  STA &DE : LDA vmode : CMP #7 : BNE crtcg
  STY &FE00 : TXA : SEC : SBC #&74 : EOR #&20 : STA &FE01
  INY : STY &FE00 : LDA &DE : STA &FE01 : RTS
.crtcg
  STX &DF : LSR &DF : ROR &DE : LSR &DF : ROR &DE : LSR &DF : ROR &DE
  STY &FE00 : LDA &DF : STA &FE01 : INY : STY &FE00 : LDA &DE : STA &FE01
  RTS
ENDIF

.putcursor
IF ELECTRON <> 1
  JSR cell : LDA wd : LDX wd+1 : LDY #14 : JMP crtcaddress
ELSE
  RTS
ENDIF

\ ---- OSBYTE ----

.byte
  CMP #&A6 : BCC bytes
  CMP #&EA : BNE notea
  LDX #0 : LDY #0 : RTS
.notea
  CMP #&F2 : BCS bytenone
  LDX #0 : LDY #0 : RTS
.bytes
  PHA : STA &EF : STX &F0 : STY &F1
  LDX #0
.bytel
  LDA bytelist,X : CMP &EF : BEQ bytefound
  INX : INX : INX : CMP #&A5 : BNE bytel
  PLA : LDX #&FF : RTS
.bytenone
  LDX #&FF : RTS
.bytefound
  LDA bytelist+1,X : STA kp : LDA bytelist+2,X : STA kp+1
  LDX &F0 : LDY &F1 : JSR bytejump
  PLA : RTS
.bytejump JMP (kp)
.bytelist
  EQUB 0 : EQUW b0
  EQUB 4 : EQUW bret
  EQUB 13 : EQUW b13
  EQUB 14 : EQUW b14
  EQUB 15 : EQUW b15
  EQUB 16 : EQUW bret
  EQUB 19 : EQUW b19
  EQUB 21 : EQUW b21
  EQUB 108 : EQUW b108
  EQUB 112 : EQUW b112
  EQUB 113 : EQUW b113
  EQUB 121 : EQUW b121
  EQUB 124 : EQUW b124
  EQUB 125 : EQUW b125
  EQUB 126 : EQUW b126
  EQUB 128 : EQUW b128
  EQUB 129 : EQUW b129
  EQUB 130 : EQUW b130
  EQUB 131 : EQUW b131
  EQUB 132 : EQUW b132
  EQUB 133 : EQUW b133
  EQUB 134 : EQUW b134
  EQUB 143 : EQUW b143
  EQUB 150 : EQUW b150
  EQUB 151 : EQUW b151
  EQUB 154 : EQUW b154
  EQUB 155 : EQUW b155
  EQUB &A5 : EQUW bret

.b0
IF ELECTRON
  LDX #0
ELSE
IF MASTER
  LDX #3
ELSE
  LDX #1
ENDIF
ENDIF
.bret RTS
.b13 LDA #0 : STA enabled,X : RTS
.b14 LDA #1 : STA enabled,X : RTS
.b15 LDA #0 : STA kin : STA kout : RTS
.b19
  LDA vsyncs
.b19w CMP vsyncs : BEQ b19w
  RTS
.b21
  CPX #0 : BEQ b15
  CPX #4 : BCC bret : CPX #8 : BCS bret
  LDA #0 : STA sleft-4,X : STA sn-4,X : TXA : SEC : SBC #4 : TAX : JMP hush
.b108
IF MASTER
  LDA &FE34 : AND #&FB : CPX #0 : BEQ b108a : ORA #4
.b108a STA &FE34
ENDIF
  RTS
.b112
IF MASTER
  LDY #2 : JMP b112a
ELSE
  RTS
ENDIF
.b113
IF MASTER
  LDY #1
.b112a
  STY wt : TYA : EOR #&FF : AND &FE34
  CPX #0 : BNE b112b : LDX mode : BMI b112on : BPL b112off
.b112b CPX #2 : BNE b112off
.b112on ORA wt
.b112off STA &FE34
ENDIF
  RTS
.b124 LDA #0 : STA escape : RTS
.b125 LDA #&80 : STA escape : RTS
.b126
  LDX #0 : LDA escape : BPL b126r : LDX #&FF : LDA #0 : STA escape : STA kin : STA kout
.b126r RTS
.b130 LDX #&FF : LDY #&FF : RTS
.b131 LDX #0 : LDY #&19 : RTS
.b132 LDX #0 : LDY himem : RTS
.b133 TXA : AND #7 : TAX : LDY tops,X : LDX #0 : RTS
.b134 LDX col : LDY row : RTS
.b143 JMP service
.b150 LDA &FE00,X : TAY : RTS
.b151 TYA : STA &FE00,X : RTS
.b154
IF ELECTRON <> 1
  STX ulacopy : STX &FE20
ENDIF
  RTS
.b155
IF ELECTRON <> 1
  TXA : EOR #7 : STA palcopy : STA &FE21
ENDIF
  RTS

\ ADVAL: X 1 to 4 a channel, X 0 the fire buttons.
.b128
IF ELECTRON
  LDX #0 : LDY #0 : RTS
ELSE
  CPX #0 : BEQ buttons
  LDY adval-1,X : LDX #0 : RTS          \ as the last reading left it: they're made all the time
.buttons
  LDA &FE40 : LSR A : LSR A : LSR A : LSR A : EOR #3 : AND #3 : TAX : LDY #4 : RTS
ENDIF

.b121
  CPX #&80 : BCC b121scan
  TXA : AND #&7F : TAX : JSR iskey : LDX #0 : BCC b121r : LDX #&80
.b121r RTS
.b121scan
  JSR iskey : BCS b121g : INX : BPL b121scan : LDX #&FF
.b121g RTS

.b129
  CPY #&FF : BEQ inkeyneg
  STX &EC : STY &ED
.inkeyw
  LDA escape : BMI inkeye
  JSR getkey : BCC inkeyg
  LDA &EC : ORA &ED : BEQ inkeyt
  LDA clock
.inkeyc CMP clock : BEQ inkeyc
  LDA &EC : BNE inkeyd : DEC &ED
.inkeyd DEC &EC : JMP inkeyw
.inkeyg TAX : LDY #0 : CLC : RTS
.inkeyt LDY #&FF : LDX #&FF : SEC : RTS
.inkeye LDY #&1B : SEC : RTS
.inkeyneg
  CPX #0 : BEQ inkeyos
  TXA : EOR #&FF : TAX : JSR iskey : BCC inkeyno
  LDX #&FF : LDY #&FF : RTS
.inkeyno LDX #0 : LDY #0 : RTS
.inkeyos
IF ELECTRON
  LDX #1 : RTS
ELSE
IF MASTER
  LDX #&FD : RTS
ELSE
  LDX #&FF : RTS
ENDIF
ENDIF

\ ---- the keyboard ----

\ C set if internal key X is down. Keeps X.
.iskey
  PHP : SEI
IF ELECTRON
  TYA : PHA : TXA : PHA
  LDY #55
.ikf CMP elkeys,Y : BEQ ikg : DEY : BPL ikf
  PLA : TAX : PLA : TAY : PLP : CLC : RTS
.ikg
  TYA : AND #3 : TAX : LDA keybit,X : PHA
  TYA : LSR A : LSR A : TAY : JSR elline
  TSX : AND &0101,X : STA &EE : PLA
  PLA : TAX : PLA : TAY : PLP
  LDA &EE : CMP #1 : RTS
ELSE
  LDA #3 : STA &FE40 : LDA #&7F : STA &FE43
  STX &FE4F : LDA &FE4F : STA &EE
  LDA #11 : STA &FE40
  PLP : LDA &EE : ASL A : RTS
ENDIF

IF ELECTRON
\ A = keyboard line Y's four keys.
.elline
  LDA &F4 : PHA
  LDA #8 : STA &F4 : STA &FE05
  LDA elhigh,Y : STA &E5 : LDA ellow,Y : STA &E4
  LDY #0 : LDA (&E4),Y : STA &EE
  LDA #12 : STA &F4 : STA &FE05 : PLA : STA &F4 : STA &FE05
  LDA &EE : AND #15 : RTS
.keybit EQUB 1, 2, 4, 8
.ellow EQUB &FE,&FD,&FB,&F7,&EF,&DF,&BF,&7F,&FF,&FF,&FF,&FF,&FF,&FF
.elhigh EQUB &BF,&BF,&BF,&BF,&BF,&BF,&BF,&BF,&BE,&BD,&BB,&B7,&AF,&9F
.elkeys                                 \ right copy . space / left down return delete / - up : . and so on
  EQUB &79,&69,&FE,&62, &19,&29,&49,&59, &17,&39,&48,&FE, &27,&37,&57,&68
  EQUB &26,&36,&56,&67, &15,&25,&46,&66, &24,&35,&45,&65, &34,&44,&54,&55
  EQUB &13,&23,&53,&64, &12,&33,&43,&63, &11,&22,&32,&52, &31,&21,&51,&42
  EQUB &30,&10,&41,&61, &70,&40,&01,&00
ENDIF

\ The first key down but SHIFT and CTRL, or &FF, in A.
.anykey
IF ELECTRON
  LDY #0
.akl
  TYA : PHA : JSR elline : STA wt+2 : PLA : TAY
  LDA wt+2 : BNE akf
.akn INY : CPY #14 : BNE akl
  LDA #&FF : RTS
.akf
  TYA : ASL A : ASL A : TAX : LDA wt+2
.akb LSR A : BCS akh : INX : BNE akb
.akh LDA elkeys,X : CMP #&10 : BCC akn2 : RTS
.akn2 LDA #&FF : RTS
ELSE
  LDX #&10
  LDA #3 : STA &FE40 : LDA #&7F : STA &FE43
.akl STX &FE4F : BIT &FE4F : BMI akh : INX : BPL akl
  LDX #&FF
.akh LDA #11 : STA &FE40 : TXA : RTS
ENDIF

\ Fifty times a second: a key that's newly down goes in the buffer.
.keyboard
  JSR anykey : CMP keydown_now : BEQ kbr
  STA keydown_now : CMP #&FF : BEQ kbr
  CMP #&70 : BNE notesc
  LDA #&80 : STA escape : LDY #27 : LDA #6 : JMP event
.notesc
  PHA : LDX #0 : JSR iskey : PLA : TAX
  LDA key_plain,X : BCC unshifted : LDA key_shifted,X
.unshifted
  CMP #0 : BEQ kbr
  TAY : LDX kin : STA kbuf,X : INX : TXA : AND #31 : STA kin
  LDX #0 : LDA #2 : JMP event
.kbr RTS

.getkey
  LDX kout : CPX kin : BEQ gknone
  LDA kbuf,X : PHA : INX : TXA : AND #31 : STA kout : PLA : CLC : RTS
.gknone SEC : RTS

.rdch
  TXA : PHA : TYA : PHA
.rdw
  LDA escape : BMI rdesc
  JSR getkey : BCS rdw
  STA &EC : PLA : TAY : PLA : TAX : LDA &EC : CLC : RTS
.rdesc PLA : TAY : PLA : TAX : LDA #&1B : SEC : RTS

.key_plain SKIP 128
.key_shifted SKIP 128

\ ---- OSWORD ----

.word
  STX &F0 : STY &F1
  CMP #0 : BEQ w0
  CMP #1 : BNE wn1
  LDY #4
.w1 LDA clock,Y : STA (&F0),Y : DEY : BPL w1
  RTS
.wn1 CMP #2 : BNE wn2
  LDY #4
.w2 LDA (&F0),Y : STA clock,Y : DEY : BPL w2
  RTS
.wn2 CMP #7 : BNE wn7 : JMP sound
.wn7 CMP #8 : BNE wn8
  LDY #0 : LDA (&F0),Y : AND #15 : ASL A : ASL A : ASL A : ASL A : TAX
.w8 LDA (&F0),Y : STA envs,X : INX : INY : CPY #14 : BNE w8
  RTS
.wn8 CMP #12 : BNE wret
  LDY #0 : LDA (&F0),Y : TAX : INY : LDA (&F0),Y : JMP setpal
.wret RTS

.w0
  LDY #0 : LDA (&F0),Y : STA &E6 : INY : LDA (&F0),Y : STA &E7
  INY : LDA (&F0),Y : STA &EB
  LDY #0
.w0l
  JSR &FFE0 : BCS w0r
  CMP #127 : BEQ w0d
  CMP #13 : BEQ w0e
  CPY &EB : BCS w0l
  STA (&E6),Y : INY : JSR &FFEE : JMP w0l
.w0d CPY #0 : BEQ w0l : DEY : JSR &FFEE : JMP w0l
.w0e STA (&E6),Y : JSR &FFE7 : CLC
.w0r RTS

\ ---- sound: each channel plays its notes in turn, at a steady level ----

.sound
  LDY #0 : LDA (&F0),Y : AND #3 : TAX : STX &EC
  LDA (&F0),Y : AND #&F0 : BEQ noflush
  LDA #0 : STA sn,X : STA sleft,X
.noflush
  LDA sn,X : CMP #4 : BCS noflush       \ a full queue waits, as the real one does
  ASL A : ASL A : STA &ED : TXA : ASL A : ASL A : ASL A : ASL A : ORA &ED : TAX
  PHP : SEI
  LDY #2 : LDA (&F0),Y : STA squeue,X
  LDY #4 : LDA (&F0),Y : STA squeue+1,X
  LDY #6 : LDA (&F0),Y : STA squeue+2,X
  LDX &EC : INC sn,X : PLP : RTS

\ A hundred times a second.
.sounds
  LDX #3
.sdl
  LDA sleft,X : BEQ sdnext
  CMP #&FF : BEQ sdn2
  DEC flags,X : BNE sdn2
  LDA #5 : STA flags,X : DEC sleft,X : BNE sdn2
.sdnext
  LDA sn,X : BNE sdplay : JSR hush : JMP sdn2
.sdplay
  DEC sn,X
  TXA : PHA : ASL A : ASL A : ASL A : ASL A : TAY
  LDA squeue,Y : STA samp,X : LDA squeue+1,Y : STA spit,X : LDA squeue+2,Y : STA sleft,X
  LDA #5 : STA flags,X
  LDX #12                               \ the rest move down
.sdm LDA squeue+4,Y : STA squeue,Y : INY : DEX : BNE sdm
  PLA : TAX : JSR play
.sdn2 DEX : BPL sdl
  RTS

.hush
  LDA samp,X : BEQ hushed
  LDA #0 : STA samp,X
IF ELECTRON
  JMP elquiet
ELSE
  LDA silent,X : JMP chip
ENDIF
.hushed RTS
.silent EQUB &FF, &DF, &BF, &9F         \ channels 0 (noise) to 3

IF ELECTRON
.play
  LDA samp,X : BEQ elquiet
  TXA : PHA : LDA spit,X : JSR pitch
  LSR wt+1 : ROR wt : LSR wt+1 : ROR wt
  LDA wt : SEC : SBC #1 : STA &FE06
  LDA elctl : AND #&F9 : ORA #2 : STA elctl : STA &FE07
  PLA : TAX : RTS
.elquiet
  LDA elctl : AND #&F9 : STA elctl : STA &FE07 : RTS
ELSE
.play
  LDA samp,X : BEQ plq : BMI steady     \ 0 to -15, or an envelope, played at its attack's target
  ASL A : ASL A : ASL A : ASL A : TAY : LDA envs+12,Y
  LSR A : LSR A : LSR A : EOR #15 : JMP plv
.plq
.steady CLC : ADC #15
.plv
  AND #15 : STA &EE : LDA silent,X : AND #&F0 : ORA &EE : JSR chip
  CPX #0 : BNE tone
  LDA spit : AND #7 : ORA #&E0 : JMP chip
.tone
  TXA : PHA : LDA spit,X : JSR pitch : PLA : TAX
  LDA wt : AND #15 : STA &EE : LDA silent,X : AND #&E0 : ORA &EE : JSR chip
  LDY #4
.tsh LSR wt+1 : ROR wt : DEY : BNE tsh
  LDA wt : AND #63 : JMP chip

\ A byte to the sound chip, on the slow data bus. Keeps X and Y.
.chip
  PHP : SEI : PHA : LDA #&FF : STA &FE43 : PLA : STA &FE4F
  LDA #0 : STA &FE40
  NOP : NOP : NOP : NOP : NOP : NOP : NOP : NOP
  LDA #8 : STA &FE40
  LDA #&7F : STA &FE43 : PLP : RTS
ENDIF

\ Pitch A, in quarter semitones (88 is the A of 440 Hz), as how many 125,000ths of a second a cycle lasts, in wt.
.pitch
  LDY #0
.pl CMP #48 : BCC pg : SBC #48 : INY : BNE pl
.pg
  TAX : LDA periods_lo,X : STA wt : LDA periods_hi,X : STA wt+1
.ps CPY #0 : BEQ pr : LSR wt+1 : ROR wt : DEY : JMP ps
.pr RTS
.periods_lo
FOR n, 0, 47
  EQUB LO(INT(125000 / (440 * 2 ^ ((n - 88) / 48)) + 0.5))
NEXT
.periods_hi
FOR n, 0, 47
  EQUB HI(INT(125000 / (440 * 2 ^ ((n - 88) / 48)) + 0.5))
NEXT

\ ---- events and interrupts ----

.event                                  \ A = its number, X and Y with it
  STX &E2 : TAX : PHA : LDA enabled,X : BEQ evoff
  LDX &E2 : PLA : JMP (&0220)
.evoff PLA
.evret RTS

.interrupt
  STA &FC : PLA : PHA : AND #&10 : BNE isbrk
  JMP (&0204)
.isbrk
  TXA : PHA : TSX
  LDA &0103,X : SEC : SBC #1 : STA &FD : LDA &0104,X : SBC #0 : STA &FE
  PLA : TAX : LDA &FC : CLI
  JMP (&0202)

.irq1
  CLD : TXA : PHA : TYA : PHA
  LDX #5                                \ what it shares with the calls it may have interrupted
.keep LDY shared,X : LDA 0,Y : PHA : DEX : BPL keep
IF ELECTRON
  LDA &FE00 : AND #4 : BEQ notend
  LDA &F4 : AND #15 : ORA #&10 : STA &FE05
  INC vsyncs : JSR keyboard : LDY #0 : LDX #0 : LDA #4 : JSR event
  JMP tickboth
.notend
  LDA &FE00 : AND #8 : BEQ notours
  LDA &F4 : AND #15 : ORA #&20 : STA &FE05
.tickboth JSR tick
ELSE
  LDA &FE4D : AND &FE4E : AND #2 : BEQ notv
  STA &FE4D : INC vsyncs
  LDX adchan : LDA adc+1 : STA adval,X  \ the reading that's ready, and the next channel's started
  INX : TXA : AND #3 : STA adchan : ORA #8 : STA adc
  LDY #0 : LDX #0 : LDA #4 : JSR event : JSR keyboard : JMP irqout
.notv
  BIT &FE4D : BVC notours
  LDA #&40 : STA &FE4D : JSR tick
ENDIF
.irqout
  LDX #0
.back1 PLA : LDY shared,X : STA 0,Y : INX : CPX #6 : BNE back1
  PLA : TAY : PLA : TAX : LDA &FC : RTI
.notours
  LDX #0
.back2 PLA : LDY shared,X : STA 0,Y : INX : CPX #6 : BNE back2
  PLA : TAY : PLA : TAX : JMP (&0206)
.shared EQUB wt, wt+1, wt+2, &EE, &E4, &E5
.irq2
  LDA &FC : RTI

.tick
  LDX #0
.tk INC clock,X : BNE tks : INX : CPX #5 : BNE tk
.tks JMP sounds

\ ---- errors, commands, ROMs and the one file ----

.brk
  LDX #&FF : TXS : JSR &FFE7
  LDY #1
.brkl LDA (&FD),Y : BEQ brkd : JSR &FFE3 : INY : BNE brkl
.brkd JSR &FFE7 : CLI : JMP prompt

.cli
  STX &F2 : STY &F3 : LDY #0
.cls1 LDA (&F2),Y : CMP #'*' : BEQ cln : CMP #32 : BNE clg
.cln INY : BNE cls1
.clg
  TYA : CLC : ADC &F2 : STA &F2 : BCC clh : INC &F3
.clh
  LDY #0
.clhl LDA (&F2),Y : CMP helpword,Y : BNE other : INY : CPY #4 : BNE clhl
  JSR &FFE7 : LDX #0
.clhm LDA version,X : BEQ clhs : JSR &FFE3 : INX : BNE clhm
.clhs LDX #9 : JMP service
.other
  LDY #0 : LDX #4 : JSR service : CPX #0 : BEQ clr
  BRK : EQUB 254 : EQUS "Bad command" : EQUB 0
.clr RTS
.helpword EQUS "HELP"
.version EQUS "Test OS", 13, 0

\ Offers service call X to each ROM, the highest first, Y as it is. X = 0 if one took it.
.service
  STX &EC : STY &ED
  LDA &F4 : PHA
  LDX #15
.svl
  TXA : PHA : JSR selectrom
  LDY &8007 : LDA &8000,Y : BNE svn
  LDA &8001,Y : CMP #'(' : BNE svn : LDA &8002,Y : CMP #'C' : BNE svn
  BIT &8006 : BPL svn
  LDA &EC : LDY &ED : JSR &8003 : STA &EC : STY &ED
.svn
  PLA : TAX : LDA &EC : BEQ svd
  DEX : BPL svl
.svd
  PLA : TAX : JSR selectrom : LDX &EC : LDY &ED : RTS

.selectrom
IF ELECTRON
  LDA #12 : STA &F4 : STA &FE05 : STX &F4 : STX &FE05 : RTS
ELSE
  STX &F4 : STX &FE30 : RTS
ENDIF

\ OSFILE for one file, kept at &6000: 0 saves it, 5 reads its addresses, 6 deletes it, &FF loads it.
.file
  STA &EE : STX &F0 : STY &F1 : TXA : PHA : TYA : PHA
  LDY #0 : LDA (&F0),Y : STA &E6 : INY : LDA (&F0),Y : STA &E7
  LDA &EE : BNE notsave : JMP save
.notsave
  LDY #0
.fname LDA (&E6),Y : CMP store,Y : BNE fnone : INY : CMP #13 : BNE fname
  LDA &EE : CMP #6 : BNE fnotdel : LDA #0 : STA store : JMP fdone
.fnotdel
  CMP #&FF : BNE finfo
  LDY #6 : LDA (&F0),Y : BNE fown
  LDY #2 : LDA (&F0),Y : STA wd : INY : LDA (&F0),Y : STA wd+1 : JMP fcopy
.fown LDA store+16 : STA wd : LDA store+17 : STA wd+1
.fcopy
  LDA #LO(store+32) : STA ws : LDA #HI(store+32) : STA ws+1
  LDX store+25 : LDY #0
.fcl CPX #0 : BNE fcb : CPY store+24 : BEQ finfo
.fcb LDA (ws),Y : STA (wd),Y : INY : BNE fcl : INC ws+1 : INC wd+1 : DEX : JMP fcl
.finfo
  LDX #0 : LDY #2
.fil LDA store+16,X : STA (&F0),Y : INY : INX : CPX #12 : BNE fil
.fdone PLA : TAY : PLA : TAX : LDA #1 : RTS
.fnone
  LDA &EE : CMP #&FF : BNE fzero
  BRK : EQUB &D6 : EQUS "File not found" : EQUB 0
.fzero PLA : TAY : PLA : TAX : LDA #0 : RTS
.save
  LDY #0
.snm LDA (&E6),Y : STA store,Y : INY : CMP #13 : BNE snm
  LDY #2 : LDX #0
.sad LDA (&F0),Y : STA store+16,X : INY : INX : CPX #8 : BNE sad
  LDY #10 : LDA (&F0),Y : STA ws : INY : LDA (&F0),Y : STA ws+1
  SEC : LDY #14 : LDA (&F0),Y : SBC ws : STA store+24 : INY : LDA (&F0),Y : SBC ws+1 : STA store+25
  LDA #0 : STA store+26 : STA store+27
  LDA #LO(store+32) : STA wd : LDA #HI(store+32) : STA wd+1
  LDX store+25 : LDY #0
.scl CPX #0 : BNE scb : CPY store+24 : BEQ fdone
.scb LDA (ws),Y : STA (wd),Y : INY : BNE scl : INC ws+1 : INC wd+1 : DEX : JMP scl

.nothing RTS

.vectors
  EQUW nothing, brk, irq1, irq2, cli, byte, word, wrch, rdch, file, nothing, nothing, nothing, nothing, nothing, nothing
  EQUW evret, nothing, nothing, nothing, nothing, nothing, nothing, nothing, nothing, nothing, nothing
CLEAR &E000, &E000
GUARD &FC00

ORG &FFCE
.osfind JMP (&021C)
  JMP (&021A)
  JMP (&0218)
  JMP (&0216)
  JMP (&0214)
  JMP (&0212)
  JMP (&0210)                           \ &FFE0 OSRDCH
.osasci CMP #13 : BNE asis              \ &FFE3
.osnewl LDA #10 : JSR &FFEE             \ &FFE7
  LDA #13                               \ &FFEC
.asis JMP (&020E)                       \ &FFEE OSWRCH
  JMP (&020C)                           \ &FFF1 OSWORD
  JMP (&020A)                           \ &FFF4 OSBYTE
  JMP (&0208)                           \ &FFF7 OSCLI
  EQUW interrupt, reset, interrupt
