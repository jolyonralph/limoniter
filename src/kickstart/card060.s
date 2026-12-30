; THE 68060 CARD'S ROM
;
; What an Amiga's Kickstart doesn't know of a 68060, in a ROM on the card, so that nobody has to look for a
; 68060.library. Kickstart 2.04 and later find it at $F00000, and Kickstart 3.3's own extension, which is there on the
; AAA machine, finds it at $E00000.
;
; It is two libraries, 68060.library and 68040.library. The second is only a name: SetPatch wants it for anything that
; looks like a 68040, and Commodore's own would stop this one. What they do is done as the first begins:
;   - the instructions, addresses and numbers the chip leaves out, by Motorola's own software package
;   - the FPU turned on, and saved with each task in this chip's own frames
;   - both pipelines, the store buffer and the branch cache turned on
;   - the card's own memory kept by the data cache with its writes (copyback), and nothing the chips can reach
;
; Written for Limoniter, and given away under CC0: do as you like with it. Motorola's package (isp.sa and fpsp.sa) is
; Motorola's, and its notice is in each.

	MACHINE	68060
	SECTION	card060,CODE

BASE:	dc.l	$33333360		; what Kickstart 3.3's extension looks for

Supervisor	EQU	-30
Dispatch	EQU	-60
MakeLibrary	EQU	-84
Disable		EQU	-120
Enable		EQU	-126
AllocMem	EQU	-198
AddLibrary	EQU	-396
SetFunction	EQU	-420
CacheClearU	EQU	-636
CacheControl	EQU	-648

ThisTask	EQU	$114
IDNestCnt	EQU	$126
AttnFlags	EQU	$128
MemList		EQU	$142
TaskReady	EQU	$196
TaskWait	EQU	$1A4
LaunchPoint	EQU	$230
tc_Flags	EQU	$E
tc_IDNestCnt	EQU	$10
tc_SPReg	EQU	$36
tc_Switch	EQU	$42

Tag:	dc.w	$4AFC
	dc.l	Tag,End
	dc.b	1,43,9,103		; after the memory's been found, and before there's a task but the first
	dc.l	Name,Id,Init
Name:	dc.b	"68060.library",0
Id:	dc.b	"68060 43.1 (28.12.2026) with Motorola's M68060 Software Package",13,10,0
	EVEN

; Everything after this runs from memory, which is quicker than a ROM and can be written to.
Init:	movem.l	d2-d7/a2-a6,-(sp)
	cmp.w	#37,20(a6)
	blo	.end
	btst	#3,AttnFlags+1(a6)
	beq	.end
	move.l	#End-Copied+16,d0
	moveq	#1,d1			; public, and the quickest there is
	jsr	AllocMem(a6)
	tst.l	d0
	beq	.end
	add.l	#15,d0
	and.w	#$FFF0,d0
	move.l	d0,a3
	lea	Copied(pc),a0
	move.l	a3,a1
	move.l	#(End-Copied+3)/4,d0
.copy:	move.l	(a0)+,(a1)+
	subq.l	#1,d0
	bne	.copy
	jsr	CacheClearU(a6)
	jsr	(a3)
.end:	movem.l	(sp)+,d2-d7/a2-a6
	moveq	#0,d0
	rts

	CNOP	0,16
Copied:	lea	Name60(pc),a4
	bsr	Library
	lea	Name40(pc),a4
	bsr	Library
	bsr	Map
	jsr	Disable(a6)
	lea	Install(pc),a5
	jsr	Supervisor(a6)
	lea	Float(pc),a0
	tst.w	(a0)
	beq	.whole
	; The tasks' own registers: exec's two halves of a change of tasks.
	move.w	#-54,a0			; Switch
	lea	Switch(pc),a3
	move.l	a3,d0
	move.l	a6,a1
	jsr	SetFunction(a6)
	lea	Launch(pc),a0
	move.l	a0,LaunchPoint(a6)
	tst.b	AttnFlags(a6)		; the top bit's exec's own, for tasks having a frame of the FPU's
	bmi	.framed
	lea	TaskReady(a6),a0
	bsr	Frames
	lea	TaskWait(a6),a0
	bsr	Frames
.framed: or.w	#$8070,AttnFlags(a6)	; 68881, 68882 and a 68040's
.whole:	or.w	#$80,AttnFlags(a6)	; 68060
	move.w	#CacheControl,a0
	lea	Control(pc),a3
	move.l	a3,d0
	move.l	a6,a1
	jsr	SetFunction(a6)
	lea	OldControl(pc),a0
	move.l	d0,(a0)
	jsr	Enable(a6)
	moveq	#0,d0
	moveq	#0,d1
	jmp	CacheControl(a6)	; which turns on what's ours

; ---- A library with nothing in it but its name, at a4.
Library: lea	Calls(pc),a0
	sub.l	a1,a1
	sub.l	a2,a2
	moveq	#34,d0
	moveq	#0,d1
	jsr	MakeLibrary(a6)
	tst.l	d0
	beq	.end
	move.l	d0,a1
	move.b	#9,8(a1)
	move.l	a4,10(a1)
	move.b	#6,14(a1)		; to be summed again when it's changed
	move.l	#43<<16+1,20(a1)
	lea	Id60(pc),a0
	move.l	a0,24(a1)
	jmp	AddLibrary(a6)
.end:	rts
; From here, each.
Calls:	dc.w	-1,Open-Calls,Close-Calls,Nothing-Calls,Nothing-Calls,-1
Open:	addq.w	#1,32(a6)
	move.l	a6,d0
	rts
Close:	subq.w	#1,32(a6)
Nothing: moveq	#0,d0
	rts
Name60:	dc.b	"68060.library",0
Name40:	dc.b	"68040.library",0
Id60:	dc.b	"68060 43.1 (28.12.2026)",13,10,0
	EVEN

; ---- What memory's to be kept in the data cache, writes and all: every piece in exec's list that isn't the chips'.
; Where all of it's above the first 16 MB, two registers say so. Otherwise it's among the chips, and it takes tables:
; pages of 8 KB for the first 16 MB, and one page that isn't there for any other address.
CHIPS	EQU	$59			; there, used, written to, and never kept
KEPT	EQU	$39			; kept, with its writes
READ	EQU	$19			; kept, and written through
TABLES	EQU	512*3+64*128+128
Map:	move.l	MemList(a6),a0
	moveq	#0,d2
.look:	tst.l	(a0)
	beq	.looked
	btst	#1,15(a0)
	bne	.next
	cmp.l	#$1000000,20(a0)
	bhs	.above
	moveq	#1,d2
.next:	move.l	(a0),a0
	bra	.look
.above:	rts				; Ordinary's as it should be
.looked: tst.l	d2
	beq	.none
	move.l	#TABLES+512,d0
	moveq	#1,d1
	jsr	AllocMem(a6)
	tst.l	d0
	beq	.none
	add.l	#511,d0
	and.w	#$FE00,d0
	move.l	d0,a2			; the root, the first 32 MB's, the rest's, then pages from a4
	lea	512*3(a2),a4
	; the root
	move.l	a2,a0
	lea	512+3(a2),a1
	move.l	a1,(a0)+
	lea	1024+3(a2),a1
	moveq	#127-1,d0
.root:	move.l	a1,(a0)+
	dbra	d0,.root
	; the first 32 MB's: 64 tables of pages, and then the one
	lea	3(a4),a1
	moveq	#64-1,d0
.first:	move.l	a1,(a0)+
	lea	128(a1),a1
	dbra	d0,.first
	move.w	#64+128-1,d0
.rest:	move.l	a1,(a0)+
	dbra	d0,.rest
	; the pages
	move.l	a4,a0
	moveq	#CHIPS,d1
	move.w	#2048-1,d0
.page:	move.l	d1,(a0)+
	add.l	#$2000,d1
	dbra	d0,.page
	moveq	#32-1,d0
.one:	move.l	#$F60000+CHIPS,(a0)+
	dbra	d0,.one
	; ROMs
	lea	$F00000/8192*4(a4),a0
	move.w	#128-1,d0
	bsr	Mark
	; and memory
	move.l	MemList(a6),a1
.piece:	tst.l	(a1)
	beq	.done
	btst	#1,15(a1)
	bne	.after
	move.l	20(a1),d0
	moveq	#13,d2
	lsr.l	d2,d0
	move.l	24(a1),d1
	add.l	#8191,d1
	lsr.l	d2,d1
	cmp.w	#2048,d1
	bhi	.after
	lea	(a4,d0.l*4),a0
	sub.l	d0,d1
	bls	.after
.keep:	moveq	#0,d0
	move.b	#KEPT,3(a0)
	addq.l	#4,a0
	subq.l	#1,d1
	bne	.keep
.after:	move.l	(a1),a1
	bra	.piece
.done:	lea	Root(pc),a0
	move.l	a2,(a0)
	rts
.none:	lea	Kept(pc),a0
	clr.w	(a0)
	rts
Mark:	move.b	#READ,3(a0)
	addq.l	#4,a0
	dbra	d0,Mark
	rts

; ---- As supervisor: the vectors, the FPU, and what's kept.
Install: or.w	#$700,sr
	movec	vbr,a0
	lea	Vectors(pc),a1
	lea	Old(pc),a2
	; every one that anything here goes on to
	moveq	#0,d0
.old:	move.l	(a0,d0.w*4),(a2)+
	addq.w	#1,d0
	cmp.w	#64,d0
	bne	.old
	lea	Whole(pc),a2
	move.l	a2,61*4(a0)
	movec	pcr,d0
	btst	#16,d0
	bne	.pcr
	lea	Float(pc),a2
	move.w	#1,(a2)
.vector: move.w	(a1)+,d1
	beq	.vectors
	move.w	(a1)+,d2
	lea	FloatTop(pc),a2
	add.w	d2,a2
	move.l	a2,(a0,d1.w)
	bra	.vector
.vectors: bclr	#1,d0			; the FPU on
.pcr:	bset	#0,d0			; and two instructions at once
	movec	d0,pcr
	nop
	cpusha	bc
	move.l	Root(pc),d0
	beq	.ordinary
	movec	d0,srp
	movec	d0,urp
	pflusha
	move.l	#$C000,d0
	movec	d0,tc
	moveq	#0,d0
	movec	d0,dtt0
	movec	d0,dtt1
	bra	.set
.ordinary: tst.w Kept(pc)
	beq	.set
	move.l	#$00FFC020,d0
	movec	d0,dtt1
.set:	nop
	rte
Vectors: dc.w	54*4,$80,52*4,$88,53*4,$90,51*4,$98,50*4,$A0,49*4,$A8,11*4,$B0,55*4,$B8,60*4,$C0,0

; ---- Tasks. A frame is this chip's, of three long words, but for an empty one, which is one, as exec makes them for a
; new task and as they are on every other chip.
Frames:	move.l	(a0),a0
	tst.l	(a0)
	beq	.end
	subq.l	#4,tc_SPReg(a0)
	move.l	tc_SPReg(a0),a1
	clr.l	(a1)
	bra	Frames
.end:	rts

Switch:	move.w	#$2000,sr
	move.l	a5,-(sp)
	move.l	usp,a5
	movem.l	d0-d7/a0-a6,-(a5)
	move.l	4.w,a6
	move.w	IDNestCnt(a6),d0
	move.w	#-1,IDNestCnt(a6)
	move.w	#$C000,$DFF09A
	move.l	(sp)+,$34(a5)
	move.w	(sp)+,-(a5)
	move.l	(sp)+,-(a5)
	addq.l	#2,sp
	fsave	-(a5)
	tst.b	2(a5)
	bne	.used
	addq.l	#8,a5
	clr.l	(a5)
	bra	.saved
.used:	move.w	#-1,-(a5)
	fmovem.x fp0-fp7,-(a5)
	fmovem.l fpcr/fpsr/fpiar,-(a5)
	move.w	#-1,-(a5)
.saved:	move.l	ThisTask(a6),a3
	move.w	d0,tc_IDNestCnt(a3)
	move.l	a5,tc_SPReg(a3)
	btst	#6,tc_Flags(a3)
	beq	.go
	move.l	tc_Switch(a3),a5
	jsr	(a5)
.go:	jmp	Dispatch(a6)

Launch:	tst.b	(a5)
	beq	.unused
	addq.l	#2,a5
	fmovem.l (a5)+,fpcr/fpsr/fpiar
	fmovem.x (a5)+,fp0-fp7
	addq.l	#2,a5
	frestore (a5)+
	bra	.whole
.unused: addq.l	#4,a5
	frestore Empty(pc)
.whole:	lea	$42(a5),a2
	move.l	a2,usp
	move.w	#$20,-(sp)
	move.l	(a5)+,-(sp)
	move.w	(a5)+,-(sp)
	movem.l	(a5),d0-d7/a0-a6
	rte
Empty:	dc.l	0,0,0

; ---- CacheControl, whose exec's own knows of two bits, and puts out the rest: the store buffer, and the branch cache
; with the instruction cache.
Control: pea	.more(pc)
	move.l	OldControl(pc),-(sp)
	rts
.more:	btst	#8,d0			; what it was: the data cache on, and with it copyback if there's any
	beq	.was
	tst.w	Kept(pc)
	beq	.was
	bset	#31,d0
.was:	movem.l	d0/a5,-(sp)
	lea	.super(pc),a5
	jsr	Supervisor(a6)
	movem.l	(sp)+,d0/a5
	rts
.super:	movec	cacr,d0
	bset	#29,d0
	tst.w	d0
	bpl	.off
	or.l	#$00C00000,d0
.off:	movec	d0,cacr
	rte

; ---- An instruction for whole numbers that the chip hasn't got. MULS.L and MULU.L to 64 bits are what compilers make by the
; thousand, and a program's are done here, but for the rarer addresses; Motorola's package does all of them, but takes its
; time.
WHOLE_SR EQU	64			; the frame, above the sixteen registers
WHOLE_PC EQU	66
	CNOP	0,16
Whole:	btst	#5,(sp)			; the system's own aren't, whose stack this is
	bne	WholeTop+128
	btst	#7,(sp)			; nor are traced ones
	bne	WholeTop+128
	subq.l	#4,sp
	movem.l	d0-d7/a0-a6,-(sp)
	move.l	usp,a1
	move.l	a1,60(sp)
	move.l	WHOLE_PC(sp),a0
	move.l	(a0)+,d0
	move.l	d0,d2
	and.l	#$FFC087F8,d2
	cmp.l	#$4C000400,d2
	bne	.other
	bfextu	d0{17:3},d1		; where the low half goes, and one of the numbers is
	bfextu	d0{29:3},d6		; where the high half goes
	cmp.l	d1,d6
	beq	.other
	bfextu	d0{13:3},d2		; where the other is, and how
	bfextu	d0{10:3},d3
	move.l	32(sp,d2.l*4),a1	; (if it's by an address register)
	jmp	.ways(pc,d3.l*4)
.ways:	bra.w	.register
	bra.w	.other
	bra.w	.there
	bra.w	.other
	bra.w	.other
	bra.w	.offset
	bra.w	.index
	subq.w	#1,d2
	bmi	.other			; an address in a word
	beq	.long
	subq.w	#3,d2
	bne	.other			; from the program counter
	move.l	(a0)+,d3		; the number itself
	bra	.both
.long:	move.l	(a0)+,a1
	bra	.there
.index:	move.w	(a0)+,d3
	btst	#8,d3
	bne	.other			; the longer kind
	bfextu	d3{16:4},d4
	move.l	(sp,d4.l*4),d4
	btst	#11,d3
	bne	.whole
	ext.l	d4
.whole:	bfextu	d3{21:2},d5
	lsl.l	d5,d4
	add.l	d4,a1
	extb.l	d3
	add.l	d3,a1
	bra	.there
.offset: add.w	(a0)+,a1
.there:	move.l	(a1),d3
	bra	.both
.register: move.l (sp,d2.l*4),d3
.both:	move.l	a0,WHOLE_PC(sp)
	move.l	d6,a0
	move.l	(sp,d1.l*4),d4
	move.l	d3,d5
	swap	d5
	move.l	d4,d6
	swap	d6
	move.w	d5,d2
	mulu.w	d6,d2
	mulu.w	d3,d6
	mulu.w	d4,d5
	move.w	d3,d7
	mulu.w	d4,d7
	add.l	d5,d6
	bcc	.middle
	add.l	#$10000,d2
.middle: swap	d6
	moveq	#0,d5
	move.w	d6,d5
	clr.w	d6
	add.l	d6,d7
	addx.l	d5,d2
	btst	#11,d0
	beq	.made
	tst.l	d3
	bpl	.first
	sub.l	d4,d2
.first:	tst.l	d4
	bpl	.made
	sub.l	d3,d2
.made:	move.l	d7,(sp,d1.l*4)
	move.l	d2,(sp,a0.l*4)
	move.w	WHOLE_SR(sp),d0
	and.w	#$FFF0,d0
	tst.l	d2
	bmi	.minus
	or.l	d2,d7
	bne	.flags
	addq.w	#4,d0
	bra	.flags
.minus:	addq.w	#8,d0
.flags:	move.w	d0,WHOLE_SR(sp)
	movem.l	(sp)+,d0-d7/a0-a6
	addq.l	#4,sp
	rte
.other:	movem.l	(sp)+,d0-d7/a0-a6
	addq.l	#4,sp
	bra	WholeTop+128

; ---- What Motorola's package asks of a system. Memory's the same for everyone here.
Copy:	move.b	(a0)+,(a1)+
	subq.l	#1,d0
	bne	Copy
	moveq	#0,d1
	rts
GetB:	moveq	#0,d0
	move.b	(a0),d0
	moveq	#0,d1
	rts
GetW:	moveq	#0,d0
	move.w	(a0),d0
	moveq	#0,d1
	rts
GetL:	move.l	(a0),d0
	moveq	#0,d1
	rts
PutB:	move.b	d0,(a0)
	moveq	#0,d1
	rts
PutW:	move.w	d0,(a0)
	moveq	#0,d1
	rts
PutL:	move.l	d0,(a0)
	moveq	#0,d1
	rts
Locked:	moveq	#0,d0
	rts
Return:	rte
; What a program asked to be told of goes on to where it would have gone, with the FPU's part of it done with.
GOESON	MACRO
	fsave	-(sp)
	move.w	#$6000,2(sp)
	frestore (sp)+
	move.l	Old+(\1*4)(pc),-(sp)
	rts
	ENDM
Unordered:	GOESON	48
Inexact:	GOESON	49
Divided:	GOESON	50
Small:	GOESON	51
Operand:	GOESON	52
Large:	GOESON	53
Signal:	GOESON	54
PASSED	MACRO
	move.l	Old+(\1*4)(pc),-(sp)
	rts
	ENDM
Access:	PASSED	2
Zero:	PASSED	5
Check:	PASSED	6
Trapped:	PASSED	7
Trace:	PASSED	9
LineF:	PASSED	11
Swap:	jmp	WholeTop+$88(pc)
Swap2:	jmp	WholeTop+$90(pc)

	CNOP	0,4
Old:	ds.l	64
Root:	dc.l	0
OldControl: dc.l 0
Float:	dc.w	0
Kept:	dc.w	1

	CNOP	0,16
WholeTop:
	dc.l	Check-WholeTop,Zero-WholeTop,Trace-WholeTop,Access-WholeTop,Return-WholeTop
	dc.l	Swap-WholeTop,Swap2-WholeTop,Locked-WholeTop,Locked-WholeTop
	dc.l	0,0,0,0,0,0,0
	dc.l	Copy-WholeTop,Copy-WholeTop,Copy-WholeTop,GetW-WholeTop,GetL-WholeTop,GetB-WholeTop,GetW-WholeTop,GetL-WholeTop
	dc.l	PutB-WholeTop,PutW-WholeTop,PutL-WholeTop,0,0,0,0,0
	INCLUDE	"isp.sa"

	CNOP	0,16
FloatTop:
	dc.l	Unordered-FloatTop,Signal-FloatTop,Operand-FloatTop,Large-FloatTop,Small-FloatTop,Divided-FloatTop,Inexact-FloatTop
	dc.l	LineF-FloatTop,LineF-FloatTop,Trapped-FloatTop,Trace-FloatTop,Access-FloatTop,Return-FloatTop,0,0,0
	dc.l	Copy-FloatTop,Copy-FloatTop,Copy-FloatTop,GetW-FloatTop,GetL-FloatTop,GetB-FloatTop,GetW-FloatTop,GetL-FloatTop
	dc.l	PutB-FloatTop,PutW-FloatTop,PutL-FloatTop,0,0,0,0,0
	INCLUDE	"fpsp.sa"
	CNOP	0,4
End:
