; ==== A disk in the ROM. ====
; If there's one, it's from the person's own floppy, packed in pieces, and it's 48 KB into this ROM: rom.device shows
; it to the system as a hard disk that can't be written to, called ROM:. It's started from when no floppy can be, as
; any hard disk is, so with a Workbench disk there an Amiga with empty drives comes up with its Workbench.
;
; At DISKAT are the longwords "LIMR", how many blocks of 512 bytes it has, its first longword (the kind of disk), and
; where each piece begins, from DISKAT, with one more for the end. A piece is 32 KB (the last can be less), packed as
; the "deflate" of RFC 1951, or as it is if it would be no smaller.
;
; And a hard disk, if the machine has one at its port: unit 1 of the same device, called DH0:, which can be written to
; and is started from before the one in the ROM.
DISKAT	EQU	$F0C000
PORT	EQU	$D80000			; "AAAD", how many blocks, and the first longword on it
P_BLOCK	EQU	$0C			; where from, how many, the address, and what to do, which then says if it failed
P_COUNT	EQU	$10
P_WHERE	EQU	$14
P_DO	EQU	$18
ATONCE	EQU	16			; blocks, as the processor waits for them
PIECE	EQU	15			; a piece is two to this
KEPT	EQU	12			; pieces kept unpacked, in memory that's had when it's wanted

OpenLibrary	EQU	-552
CloseLibrary	EQU	-414
AddDevice	EQU	-432
FindResident	EQU	-96
CopyMem		EQU	-624
; expansion.library
AddBootNode	EQU	-36
AllocConfigDev	EQU	-48
MakeDosNode	EQU	-144

; A kept piece.
	RSRESET
k_Piece	RS.L	1			; which, or -1
k_At	RS.L	1
k_Used	RS.L	1			; when it was last wanted
k_SIZE	RS.B	0
; What a code is read by: how many there are of each length, them in order, and a quick way for those up to nine bits.
QUICK	EQU	9
	RSRESET
c_Count	RS.W	16
c_Sym	RS.W	288
c_Quick	RS.W	1<<QUICK
c_SIZE	RS.B	0
; The device's own, after a library's.
	RSSET	34
d_Exec	RS.L	1
d_Clock	RS.L	1
d_Lock	RS.B	46
d_Kept	RS.B	k_SIZE*KEPT
d_Long	RS.B	c_SIZE			; letters and lengths
d_Dist	RS.B	c_SIZE			; distances
d_Lens	RS.B	320
d_Next	RS.W	16
d_SIZE	RS.B	0

DiskTag: dc.w	$4AFC
	dc.l	DiskTag,DiskEnd
	dc.b	1,43,3,10
	dc.l	DiskName,DiskId,DiskInit
DiskName: dc.b	"rom.device",0
DiskId:	dc.b	"rom.device 43.1 (27.12.2026)",13,10,0
ExpName: dc.b	"expansion.library",0
DosName: dc.b	"dos.library",0
UnitName: dc.b	"ROM",0
HardName: dc.b	"DH0",0
	EVEN
DiskCalls:
	dc.w	-1,DiskOpen-DiskCalls,DiskClose-DiskCalls,DiskNone-DiskCalls,DiskNone-DiskCalls
	dc.w	DiskBegin-DiskCalls,DiskAbort-DiskCalls,-1

DiskInit: movem.l d2-d7/a2-a6,-(sp)
	cmp.l	#"LIMR",DISKAT
	beq	.any
	cmp.l	#"AAAD",PORT
	bne	.end
.any:
	lea	DiskCalls(pc),a0		; a table of words, from itself
	sub.l	a1,a1
	sub.l	a2,a2
	move.l	#d_SIZE,d0
	moveq	#0,d1
	jsr	MakeLibrary(a6)
	tst.l	d0
	beq	.end
	move.l	d0,a3
	move.l	a6,d_Exec(a3)
	move.b	#3,8(a3)			; a device
	lea	DiskName(pc),a0
	move.l	a0,10(a3)
	move.b	#6,14(a3)			; its sum's worked out when it changes
	move.l	#(43<<16)+1,20(a3)
	lea	DiskId(pc),a0
	move.l	a0,24(a3)
	lea	d_Lock(a3),a0
	jsr	InitSemaphore(a6)
	lea	d_Kept(a3),a0
	moveq	#KEPT-1,d0
.empty:	move.l	#-1,k_Piece(a0)
	lea	k_SIZE(a0),a0
	dbra	d0,.empty
	move.l	a3,a1
	jsr	AddDevice(a6)

	lea	ExpName(pc),a1
	moveq	#36,d0
	jsr	OpenLibrary(a6)
	tst.l	d0
	beq	.end
	move.l	a6,a5
	move.l	d0,a6
	cmp.l	#"AAAD",PORT
	bne	.rom
	lea	HardName(pc),a0
	moveq	#1,d3
	movem.l	PORT+4,d4-d5
	moveq	#0,d6
	bsr	AddDisk
.rom:	lea	DISKAT,a1
	cmp.l	#"LIMR",(a1)+
	bne	.close
	lea	UnitName(pc),a0
	moveq	#0,d3
	movem.l	(a1),d4-d5
	moveq	#-20,d6				; after the floppies and any hard disk
	bsr	AddDisk
.close:	move.l	a6,a1
	move.l	a5,a6
	jsr	CloseLibrary(a6)
.end:	movem.l	(sp)+,d2-d7/a2-a6
	moveq	#0,d0
	rts

; What the system's to know of one as a disk: its name at a0, unit d3, d4 blocks of kind d5, to be started from with
; the priority d6. a6 is expansion.library.
AddDisk: tst.l	d4
	beq	.end
	lea	-88(sp),sp
	move.l	sp,a2
	move.l	a0,(a2)+
	lea	DiskName(pc),a0
	move.l	a0,(a2)+
	move.l	d3,(a2)+
	clr.l	(a2)+
	lea	Shape(pc),a0
	moveq	#16,d0
.shape:	move.l	(a0)+,(a2)+
	dbra	d0,.shape
	move.l	sp,a0
	; Its file system counts cylinders in 16 bits, so they have as many blocks as leaves no more than that of them, and
	; none over: the middle of the disk, where its root is, has to stay where it was.
	moveq	#1,d0
	cmp.l	#$FFFF,d4
	bls	.fits
	move.l	d4,d0
	swap	d0
	and.l	#$FFFF,d0
.try:	addq.l	#1,d0
	cmp.l	#$FFFF,d0
	bhi	.never
	move.l	d4,d1
	divul.l	d0,d2:d1
	tst.l	d2
	bne	.try
	move.l	d1,d4
	bra	.fits
.never:	moveq	#1,d0
.fits:	move.l	d0,16+(5*4)(a0)
	subq.l	#1,d4
	move.l	d4,16+(10*4)(a0)
	move.l	d6,16+(15*4)(a0)
	move.l	d5,16+(16*4)(a0)
	jsr	MakeDosNode(a6)
	lea	88(sp),sp
	move.l	d0,d2
	beq	.end
	move.l	d0,a0
	move.l	#4096,20(a0)			; its file system's stack
	move.l	#10,24(a0)
	move.l	#-1,36(a0)			; written in C or assembler
	; The system starts from a disk by the ROM of its card: this is all it looks at of one.
	jsr	AllocConfigDev(a6)
	tst.l	d0
	beq	.end
	move.l	d0,a1
	move.b	#$D0,16(a1)			; a card with a ROM that's been copied, which is
	lea	Boot(pc),a0
	move.l	a0,16+12(a1)			; here
	move.l	d2,a0
	move.l	d6,d0
	moveq	#0,d1
	jsr	AddBootNode(a6)
.end:	rts
; As a DosEnvec: longwords to a block, where it starts, sides, blocks to a cylinder and so on.
Shape:	dc.l	16,128,0,1,1,1,2,0,0,0,0,20,1,$7FFFFFFF,$7FFFFFFC,0,0
Boot:	dc.b	$90,0
	dc.w	BootEnd-Boot,0,Begins-Boot,0,0,0
Begins:	lea	DosName(pc),a1
	jsr	FindResident(a6)
	tst.l	d0
	beq	.end
	move.l	d0,a0
	move.l	22(a0),a0
	jmp	(a0)
.end:	rts
BootEnd:

; ---- The device's calls: a6 is its base, a1 what's asked.
DiskOpen: addq.w #1,32(a6)
	clr.b	31(a1)
	move.l	d0,24(a1)
	beq	.end				; the ROM's, and the hard disk's
	cmp.l	#"AAAD",PORT
	bne	.not
	subq.l	#1,d0
	beq	.end
.not:
	subq.w	#1,32(a6)
	move.b	#-1,31(a1)
.end:	rts
DiskClose: subq.w #1,32(a6)
DiskNone: moveq	#0,d0
	rts
DiskAbort: moveq #-3,d0
	rts
; Everything's done at once, by who asks.
DiskBegin: movem.l d2-d3/a2-a3,-(sp)
	move.l	a1,a2
	move.b	#5,8(a2)
	clr.b	31(a2)
	move.w	28(a2),d0
	and.w	#$7FFF,d0			; and with the disk's number of changes, which has none
	moveq	#0,d1
	cmp.w	#2,d0
	beq	.read
	cmp.w	#3,d0
	beq	.write
	cmp.w	#11,d0
	beq	.write
	cmp.w	#22,d0
	beq	.shape
	cmp.w	#15,d0				; whether it's write-protected
	beq	.kept
	cmp.w	#13,d0				; how often it's been changed
	beq	.one
	cmp.w	#1,d0
	blo	.what
	cmp.w	#21,d0
	bhi	.what
	cmp.w	#20,d0				; to be told when it changes: never, so it isn't answered
	bne	.said
	bra	.out
.what:	move.b	#-3,31(a2)
	bra	.said
.kept:	tst.l	24(a2)
	bne	.said
	bra	.one
.write:	tst.l	24(a2)
	bne	.hard
	move.b	#28,31(a2)			; write-protected
	bra	.said
.one:	moveq	#1,d1
.said:	move.l	d1,32(a2)
.done:	btst	#0,30(a2)
	bne	.out
	move.l	a2,a1
	move.l	a6,-(sp)
	move.l	d_Exec(a6),a6
	jsr	ReplyMsg(a6)
	move.l	(sp)+,a6
.out:	movem.l	(sp)+,d2-d3/a2-a3
	rts
.shape:	move.l	40(a2),a0
	move.l	#512,(a0)+
	bsr	HowMany
	move.l	d0,(a0)+
	move.l	d0,(a0)+
	moveq	#1,d0
	move.l	d0,(a0)+
	move.l	d0,(a0)+
	move.l	d0,(a0)+
	move.l	d0,(a0)+
	clr.l	(a0)+
	moveq	#32,d1
	bra	.said
.read:	tst.l	24(a2)
	bne	.hard
	move.l	44(a2),d2
	move.l	36(a2),d3
	move.l	d2,d0
	add.l	d3,d0
	bcs	.past
	bsr	HowMany
	move.l	d0,d1
	moveq	#9,d0
	lsl.l	d0,d1
	move.l	d2,d0
	add.l	d3,d0
	cmp.l	d1,d0
	bhi	.past
	move.l	40(a2),a3
	lea	d_Lock(a6),a0
	move.l	a6,-(sp)
	move.l	d_Exec(a6),a6
	jsr	ObtainSemaphore(a6)
	move.l	(sp)+,a6
.more:	tst.l	d3
	beq	.all
	move.l	d2,d0
	moveq	#PIECE,d1
	lsr.l	d1,d0
	bsr	PieceOf
	tst.l	d0
	beq	.none
	move.l	d0,a0
	move.l	d2,d1
	and.l	#(1<<PIECE)-1,d1
	add.l	d1,a0
	move.l	#1<<PIECE,d0
	sub.l	d1,d0				; what's left of it
	cmp.l	d3,d0
	bls	.some
	move.l	d3,d0
.some:	add.l	d0,d2
	sub.l	d0,d3
	move.l	a3,a1
	add.l	d0,a3
	move.l	a6,-(sp)
	move.l	d_Exec(a6),a6
	jsr	CopyMem(a6)
	move.l	(sp)+,a6
	bra	.more
.none:	move.b	#31,31(a2)			; no memory
.all:	lea	d_Lock(a6),a0
	move.l	a6,-(sp)
	move.l	d_Exec(a6),a6
	jsr	ReleaseSemaphore(a6)
	move.l	(sp)+,a6
	move.l	36(a2),d1
	sub.l	d3,d1
	bra	.said
.past:	move.b	#-5,31(a2)			; there's no such place
	moveq	#0,d1
	bra	.said

.hard:	; The hard disk's port, for one at a time. Addresses are whole longwords, or it says no.
	move.l	44(a2),d2
	move.l	36(a2),d3
	moveq	#9,d0
	lsr.l	d0,d2
	lsr.l	d0,d3
	move.l	40(a2),a3
	lea	d_Lock(a6),a0
	move.l	a6,-(sp)
	move.l	d_Exec(a6),a6
	jsr	ObtainSemaphore(a6)
	lea	PORT,a0
.some16: tst.l	d3
	beq	.moved
	moveq	#ATONCE,d0
	cmp.l	d3,d0
	bls	.few
	move.l	d3,d0
.few:	move.l	d2,P_BLOCK(a0)
	move.l	d0,P_COUNT(a0)
	move.l	a3,P_WHERE(a0)
	moveq	#1,d1
	cmp.b	#2,29(a2)
	beq	.do
	moveq	#2,d1
.do:	move.l	d1,P_DO(a0)
	tst.l	P_DO(a0)
	bne	.failed
	add.l	d0,d2
	sub.l	d0,d3
	moveq	#9,d1
	lsl.l	d1,d0
	add.l	d0,a3
	bra	.some16
.failed: move.b	#-5,31(a2)
.moved:	jsr	-636(a6)			; CacheClearU: it wrote to memory behind the processor's back
	move.l	(sp)+,a6
	lea	d_Lock(a6),a0
	move.l	a6,-(sp)
	move.l	d_Exec(a6),a6
	jsr	ReleaseSemaphore(a6)
	move.l	(sp)+,a6
	move.l	36(a2),d1
	moveq	#9,d0
	lsl.l	d0,d3
	sub.l	d3,d1
	bra	.said
; d0 is how many blocks what's asked, at a2, is of; only that's changed.
HowMany: move.l	DISKAT+4,d0
	tst.l	24(a2)
	beq	.end
	move.l	PORT+4,d0
.end:	rts

; Where the piece d0 is, unpacked: d0, or 0 if there's no memory.
PieceOf: movem.l	d2-d7/a2-a6,-(sp)
	addq.l	#1,d_Clock(a6)
	lea	d_Kept(a6),a0
	move.l	a0,a2				; the one that was wanted longest ago
	moveq	#KEPT-1,d1
.look:	cmp.l	k_Piece(a0),d0
	beq	.there
	move.l	k_Used(a0),d2
	cmp.l	k_Used(a2),d2
	bhs	.later
	move.l	a0,a2
.later:	lea	k_SIZE(a0),a0
	dbra	d1,.look
	move.l	d0,d2
	move.l	k_At(a2),d0
	bne	.room
	move.l	a6,a3
	move.l	#1<<PIECE,d0
	moveq	#1,d1
	move.l	d_Exec(a3),a6
	jsr	AllocMem(a6)
	move.l	a3,a6
	move.l	d0,k_At(a2)
	bne	.room
	; No more memory: one that there is, then, the longest unused.
	lea	d_Kept(a6),a0
	sub.l	a2,a2
	moveq	#KEPT-1,d1
.any:	tst.l	k_At(a0)
	beq	.not
	move.l	a2,d3
	beq	.this
	move.l	k_Used(a0),d3
	cmp.l	k_Used(a2),d3
	bhs	.not
.this:	move.l	a0,a2
.not:	lea	k_SIZE(a0),a0
	dbra	d1,.any
	move.l	a2,d0
	beq	.end
.room:	move.l	d2,k_Piece(a2)
	move.l	k_At(a2),a1
	lea	DISKAT,a0
	lea	12(a0,d2.l*4),a3
	move.l	4(a3),d1
	sub.l	(a3),d1
	add.l	(a3),a0
	cmp.l	#1<<PIECE,d1
	beq	.asis
	move.l	a2,-(sp)
	move.l	a6,a5
	bsr	Unpack
	move.l	(sp)+,a2
	bra	.have
.asis:	lsr.l	#2,d1
.copy:	move.l	(a0)+,(a1)+
	subq.l	#1,d1
	bne	.copy
.have:	move.l	a2,a0
.there:	move.l	d_Clock(a6),k_Used(a0)
	move.l	k_At(a0),d0
.end:	movem.l	(sp)+,d2-d7/a2-a6
	rts

; ---- Unpacks what's at a0 to a1, with the device's room at a5. d6 has bits to come, the next lowest, and d7 how many.
FILL	MACRO
.fill\@: cmp.w	#24,d7
	bhi	.full\@
	moveq	#0,d0
	move.b	(a0)+,d0
	lsl.l	d7,d0
	or.l	d0,d6
	addq.w	#8,d7
	bra	.fill\@
.full\@:
	ENDM
; \2 bits to the data register \1.
BITS	MACRO
	moveq	#1,\1
	lsl.l	\2,\1
	subq.l	#1,\1
	and.l	d6,\1
	lsr.l	\2,d6
	sub.w	\2,d7
	ENDM
Unpack:	moveq	#0,d6
	moveq	#0,d7
.block:	FILL
	lsr.l	#1,d6				; whether it's the last
	scs	d5
	moveq	#3,d0
	and.w	d6,d0
	lsr.l	#2,d6
	subq.w	#3,d7
	movem.l	d5,-(sp)
	tst.w	d0
	beq	.plain
	subq.w	#1,d0
	beq	.fixed
	bsr	Codes
	bra	.codes
.fixed:	; The codes that are always the same.
	lea	d_Lens(a5),a3
	move.l	a3,a4
	moveq	#8,d1
	move.w	#144-1,d0
	bsr	.same
	moveq	#9,d1
	moveq	#112-1,d0
	bsr	.same
	moveq	#7,d1
	moveq	#24-1,d0
	bsr	.same
	moveq	#8,d1
	moveq	#8-1,d0
	bsr	.same
	moveq	#5,d1
	moveq	#30-1,d0
	bsr	.same
	move.l	a4,a3
	lea	d_Long(a5),a2
	move.w	#288,d0
	bsr	Order
	lea	d_Lens+288(a5),a3
	lea	d_Dist(a5),a2
	moveq	#30,d0
	bsr	Order
.codes:	lea	d_Long(a5),a2
	lea	d_Dist(a5),a3
	lea	Lengths(pc),a4
.next:	FILL
	move.w	#(1<<QUICK)-1,d0
	and.w	d6,d0
	move.w	c_Quick(a2,d0.w*2),d0
	beq	.slow
	moveq	#15,d1
	and.w	d0,d1
	lsr.l	d1,d6
	sub.w	d1,d7
	lsr.w	#4,d0
.got:	cmp.w	#256,d0
	bhs	.other
	move.b	d0,(a1)+
	bra	.next
.slow:	move.l	a2,d4
	bsr	Slow
	bra	.got
.other:	beq	.over
	move.w	(LengthMore-Lengths-(257*2))(a4,d0.w*2),d1
	move.w	(Lengths-Lengths-(257*2))(a4,d0.w*2),d3
	BITS	d2,d1
	add.w	d2,d3				; so many bytes
	FILL
	move.w	#(1<<QUICK)-1,d0
	and.w	d6,d0
	move.w	c_Quick(a3,d0.w*2),d0
	beq	.slowd
	moveq	#15,d1
	and.w	d0,d1
	lsr.l	d1,d6
	sub.w	d1,d7
	lsr.w	#4,d0
	bra	.dist
.slowd:	move.l	a3,d4
	bsr	Slow
.dist:	move.w	d0,d4
	FILL
	move.w	(DistMore-Lengths)(a4,d4.w*2),d1
	moveq	#0,d5
	move.w	(Distances-Lengths)(a4,d4.w*2),d5
	BITS	d2,d1
	add.l	d2,d5				; from so far back
	move.l	a1,d0
	sub.l	d5,d0
	exg	d0,a2
	subq.w	#1,d3
.back:	move.b	(a2)+,(a1)+
	dbra	d3,.back
	move.l	d0,a2
	bra	.next
.plain:	; As it is, from the next whole byte: those that were read too soon are given back.
	moveq	#7,d0
	and.w	d7,d0
	sub.w	d0,d7
	lsr.w	#3,d7
	sub.w	d7,a0
	moveq	#0,d6
	moveq	#0,d7
	move.b	1(a0),d0
	lsl.w	#8,d0
	move.b	(a0),d0
	addq.l	#4,a0
	bra	.whole
.byte:	move.b	(a0)+,(a1)+
.whole:	dbra	d0,.byte
.over:	movem.l	(sp)+,d5
	tst.b	d5
	beq	.block
	rts
.same:	move.b	d1,(a3)+
	dbra	d0,.same
	rts

; A code longer than nine bits, a bit at a time: d4 is what it's read by, and d0 what it says.
Slow:	movem.l	d2-d3/d5/a2,-(sp)
	move.l	d4,a2
	addq.l	#2,a2				; how many there are of one bit
	move.l	d4,-(sp)
	moveq	#0,d1				; the code
	moveq	#0,d2				; the first of its length
	moveq	#0,d3				; and which that is in order
.bit:	lsr.l	#1,d6
	addx.w	d1,d1
	subq.w	#1,d7
	add.w	d2,d2
	move.w	(a2)+,d5
	move.w	d1,d0
	sub.w	d2,d0
	cmp.w	d5,d0
	blo	.is
	add.w	d5,d3
	add.w	d5,d2
	bra	.bit
.is:	add.w	d3,d0
	move.l	(sp)+,a2
	move.w	c_Sym(a2,d0.w*2),d0
	movem.l	(sp)+,d2-d3/d5/a2
	rts

; What a code's read by, at a2, from the d0 lengths at a3.
Order:	movem.l	d2-d7/a1/a4,-(sp)
	move.w	d0,d7
	move.l	a2,a1
	move.w	#(16/2)-1,d1
.zero:	clr.l	(a1)+
	dbra	d1,.zero
	lea	c_Quick(a2),a1
	move.w	#(1<<QUICK)/2-1,d1
.zeroq:	clr.l	(a1)+
	dbra	d1,.zeroq
	move.l	a3,a1
	moveq	#0,d1
	subq.w	#1,d0
.count:	move.b	(a1)+,d1
	addq.w	#1,c_Count(a2,d1.w*2)
	dbra	d0,.count
	clr.w	c_Count(a2)
	lea	d_Next(a5),a4			; where the next of each length goes
	moveq	#0,d1
	moveq	#0,d2
.first:	move.w	d1,(a4,d2.w*2)
	add.w	c_Count(a2,d2.w*2),d1
	addq.w	#1,d2
	cmp.w	#16,d2
	bne	.first
	moveq	#0,d2
	moveq	#0,d1
.sym:	move.b	(a3,d2.w),d1
	beq	.unused
	move.w	(a4,d1.w*2),d3
	addq.w	#1,(a4,d1.w*2)
	move.w	d2,c_Sym(a2,d3.w*2)
.unused: addq.w	#1,d2
	cmp.w	d7,d2
	bne	.sym
	; The quick way: each code backwards, as its bits come, with everything that can be after it.
	lea	c_Sym(a2),a1
	moveq	#1,d2				; the length
	moveq	#0,d3				; the code
.length: move.w	c_Count(a2,d2.w*2),d4
	bra	.each
.code:	move.w	d3,d0
	moveq	#0,d5
	move.w	d2,d1
	subq.w	#1,d1
.turn:	lsr.w	#1,d0
	addx.w	d5,d5
	dbra	d1,.turn
	move.w	(a1)+,d0
	lsl.w	#4,d0
	or.w	d2,d0
	moveq	#1,d1
	lsl.w	d2,d1
.put:	move.w	d0,c_Quick(a2,d5.w*2)
	add.w	d1,d5
	cmp.w	#1<<QUICK,d5
	blo	.put
	addq.w	#1,d3
.each:	dbra	d4,.code
	add.w	d3,d3
	addq.w	#1,d2
	cmp.w	#QUICK,d2
	bls	.length
	movem.l	(sp)+,d2-d7/a1/a4
	rts

; The codes a block has of its own, whose lengths are in a code too.
Codes:	FILL
	moveq	#5,d1
	BITS	d2,d1
	add.w	#257,d2
	BITS	d3,d1
	addq.w	#1,d3
	moveq	#4,d1
	BITS	d4,d1
	addq.w	#4-1,d4
	lea	d_Lens(a5),a3
	moveq	#19-1,d0
.zero:	clr.b	(a3,d0.w)
	dbra	d0,.zero
	lea	Places(pc),a4
	moveq	#0,d5
.three:	FILL
	move.b	(a4)+,d5
	moveq	#7,d0
	and.w	d6,d0
	lsr.l	#3,d6
	subq.w	#3,d7
	move.b	d0,(a3,d5.w)
	dbra	d4,.three
	lea	d_Dist(a5),a2
	moveq	#19,d0
	bsr	Order
	lea	d_Lens(a5),a3
	move.w	d2,d4
	add.w	d3,d4				; how many there are
	move.l	a3,a4
	add.w	d4,a4				; and their end
.next:	cmp.l	a4,a3
	bhs	.all
	FILL
	move.w	#(1<<QUICK)-1,d0		; none is longer than seven bits
	and.w	d6,d0
	move.w	c_Quick(a2,d0.w*2),d0
	moveq	#15,d1
	and.w	d0,d1
	lsr.l	d1,d6
	sub.w	d1,d7
	lsr.w	#4,d0
	cmp.w	#16,d0
	bhs	.again
	move.b	d0,(a3)+
	bra	.next
.again:	bne	.zeros
	moveq	#2,d1				; the last one three to six times more
	BITS	d5,d1
	addq.w	#3-1,d5
	move.b	-1(a3),d0
	bra	.fill
.zeros:	cmp.w	#17,d0
	bne	.many
	moveq	#3,d1
	BITS	d5,d1
	addq.w	#3-1,d5
	bra	.none
.many:	moveq	#7,d1
	BITS	d5,d1
	add.w	#11-1,d5
.none:	moveq	#0,d0
.fill:	move.b	d0,(a3)+
	dbra	d5,.fill
	bra	.next
.all:	lea	d_Lens(a5),a3
	lea	d_Long(a5),a2
	move.w	d2,d0
	bsr	Order
	add.w	d2,a3
	lea	d_Dist(a5),a2
	move.w	d3,d0
	bra	Order

Places:	dc.b	16,17,18,0,8,7,9,6,10,5,11,4,12,3,13,2,14,1,15,0
Lengths: dc.w	3,4,5,6,7,8,9,10,11,13,15,17,19,23,27,31,35,43,51,59,67,83,99,115,131,163,195,227,258
LengthMore: dc.w 0,0,0,0,0,0,0,0,1,1,1,1,2,2,2,2,3,3,3,3,4,4,4,4,5,5,5,5,0
Distances: dc.w	1,2,3,4,5,7,9,13,17,25,33,49,65,97,129,193,257,385,513,769,1025,1537,2049,3073,4097,6145
	dc.w	8193,12289,16385,24577
DistMore: dc.w	0,0,0,0,1,1,2,2,3,3,4,4,5,5,6,6,7,7,8,8,9,9,10,10,11,11,12,12,13,13
DiskEnd:
