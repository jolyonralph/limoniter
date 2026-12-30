; ==== The display database: ours come after 3.1's. ====
; A handle is where a mode's record is. It begins as 3.1's own do, with nothing in most of it, for its calls that
; look there; what's ours is after that.
di_Major	EQU	8
di_ID		EQU	64
di_Wide		EQU	68
di_High		EQU	70
di_Bytes	EQU	72
di_Low		EQU	74		; a pixel is two wide and two high
di_Monitor	EQU	76
di_Name		EQU	80
di_SIZE		EQU	84
; What a monitor's told.
mo_HTotal	EQU	0
mo_HSync	EQU	2		; on, and off
mo_HBlank	EQU	6
mo_VTotal	EQU	10
mo_VBlank	EQU	12
mo_VSync	EQU	16
mo_Clock	EQU	20		; where BPLCON3 has it
mo_Left		EQU	22		; the picture's first pixel and line
mo_Top		EQU	24
mo_Ticks	EQU	26		; how large a pixel is, across and down, as the database counts it
mo_Speed	EQU	30		; nanoseconds of one

MODE	MACRO
	dc.l	0,0
	dc.l	\1
	dcb.b	64-12,0
	dc.l	\1
	dc.w	\2,\3,\4,\5
	dc.l	\6,\7
	ENDM
Modes:
	MODE	$00AA9000,640,480,1,0,Vga,Name1
	MODE	$00AB9000,640,480,2,0,Vga,Name2
	MODE	$00AC9000,800,560,1,0,Svga,Name3
	MODE	$00AD9000,800,560,2,0,Svga,Name4
	MODE	$00AE9000,1024,768,1,0,Xga,Name5
	MODE	$00BA1000,320,240,1,1,Vga,Name7
	MODE	$00BB1000,320,240,2,1,Vga,Name8
ModesEnd:
	MODE	1,0,0,0,0,Vga,Name1		; no mode's, for the end
; (Not 1024x768 of 32K: the bus can't bring 2048 bytes in a line of it, and then no line is ever finished.)
; The three monitors, by the document's own table of them: their lines, their frames and their clocks.
Vga:	dc.w	909,$48,$8C,24,258,524,0,36,10,12,$0200,258,40,22,22,35
Svga:	dc.w	1033,$48,$8C,24,226,591,0,28,4,8,$0400,226,28,18,18,28
Xga:	dc.w	1323,$48,$B0,24,276,807,0,36,4,10,$0800,276,36,14,14,16
SpecName: dc.b	"aaa.monitor",0
Name1:	dc.b	"AAA:640x480 256 Colours",0
Name2:	dc.b	"AAA:640x480 32K Colours",0
Name3:	dc.b	"AAA:800x560 256 Colours",0
Name4:	dc.b	"AAA:800x560 32K Colours",0
Name5:	dc.b	"AAA:1024x768 256 Colours",0
Name7:	dc.b	"AAA:320x240 256 Colours",0
Name8:	dc.b	"AAA:320x240 32K Colours",0
	EVEN

; The record of the mode d0: a0, or 0; and the flags say which.
ModeOf:	lea	Modes(pc),a0
.look:	cmp.l	di_ID(a0),d0
	beq	.found
	lea	di_SIZE(a0),a0
	tst.w	di_Bytes(a0)
	bne	.look
	sub.l	a0,a0
.found:	exg	d0,a0
	tst.l	d0
	exg	d0,a0
	rts

NFindDisplayInfo:
	bsr	ModeOf
	beq	.old
	move.l	a0,d0
	rts
.old:	OLD	FindDisplayInfo

NModeNotAvailable:
	bsr	ModeOf
	beq	.old
	moveq	#0,d0
	rts
	; AA draws a television's lines twice for its double-scanned modes, which these chips do for a whole frame or not at
	; all: they say it's the chips that are wanting.
.old:	btst	#3,d0
	beq	.may
	move.l	d0,d1
	clr.w	d1
	swap	d1
	cmp.w	#2,d1
	bhi	.may
	moveq	#1,d0
	rts
.may:	OLD	ModeNotAvailable

; GetColorMap: OpenScreen asks for as many colours as a screen's planes would have, which for one of 15 is 32,768. There
; are 256 pens whatever a pixel is. And it makes the pictures of the screen's gadgets with that many planes, for which its
; records have no room past eight: so if it's the ROM that asks, and what's in OpenScreen's frame as the depth is what
; was asked for, it's told eight there as well.
NGetColorMap:
	cmp.l	#256,d0
	bls	.old
	movem.l	d1-d2,-(sp)
	move.l	8(sp),d1
	cmp.l	#$F80000,d1
	blo	.cap
	cmp.l	#$FFFFFF,d1
	bhi	.cap
	move.l	-4(a5),d1
	moveq	#24,d2
	cmp.l	d2,d1
	bhi	.cap
	moveq	#1,d2
	lsl.l	d1,d2
	cmp.l	d2,d0
	bne	.cap
	moveq	#8,d1
	move.l	d1,-4(a5)
.cap:	movem.l	(sp)+,d1-d2
	move.l	#256,d0
.old:	OLD	GetColorMap
; AttachPalExtra: and as many to share out as the mode's planes would have, each of which Intuition then takes in turn.
NAttachPalExtra:
	move.l	a0,-(sp)
	CALLOLD	AttachPalExtra
	move.l	(sp)+,a0
	tst.l	d0
	bne	.end
	move.l	40(a0),a0		; cm_PalExtra
	cmp.w	#255,66(a0)		; pe_SharableColors, the last one's number
	bls	.end
	move.w	#255,66(a0)
.end:	tst.l	d0
	rts

; Whether the one that asks how deep a mode is, from the address d0, is to hear of more than eight planes (Z): the ROM,
; which opens the screens, and the ScreenMode preferences. Programs made before there were such modes think nothing of
; one that says 15, and open an old screen instead: they're told eight, and have their 256 colours in it.
Deeper:	movem.l	d0-d1/a0-a1/a6,-(sp)
	cmp.l	#$F80000,d0
	blo	.program
	cmp.l	#$FFFFFF,d0
	bls	.yes
.program:
	move.l	G_EXEC(a6),a6
	sub.l	a1,a1
	jsr	FindTask(a6)
	move.l	d0,a0
	cmp.b	#13,8(a0)		; a process, which may have been started by its name in a Shell
	bne	.task
	move.l	172(a0),d0		; pr_CLI
	beq	.task
	lsl.l	#2,d0
	move.l	d0,a1
	move.l	16(a1),d0		; cli_CommandName
	lsl.l	#2,d0
	beq	.task
	move.l	d0,a1
	moveq	#0,d0
	move.b	(a1)+,d0
	sub.w	#10,d0			; the last ten letters of it
	bmi	.task
	add.w	d0,a1
	bsr	.same
	beq	.yes
.task:	move.l	10(a0),d0
	beq	.no
	move.l	d0,a1
	bsr	.same
	bne	.no
	tst.b	10(a1)
	bne	.no
.yes:	moveq	#0,d0
	bra	.end
.no:	moveq	#1,d0
.end:	movem.l	(sp)+,d0-d1/a0-a1/a6
	rts
.same:	movem.l	a0-a1,-(sp)		; whether a1's letters are these: Z
	lea	.name(pc),a0
	moveq	#9,d1
.letter: cmpm.b	(a0)+,(a1)+
	dbne	d1,.letter
	movem.l	(sp)+,a0-a1
	rts
.name:	dc.b	"ScreenMode"
	EVEN

; Colour clocks in a line of the monitor at a4, by which ScreenMode says how fast it is: d0.
Clocks:	move.w	mo_HTotal(a4),d0
	addq.w	#1,d0
	mulu.w	mo_Speed(a4),d0
	divu.w	#280,d0
	ext.l	d0
	rts
; A MonitorSpec for the monitor at a4, made from the one at d0 with its own lines and clocks: d0.
SpecOf:	movem.l	d1/a0-a1,-(sp)
	move.l	d0,a0
	move.l	a4,d1			; 32 bytes to a monitor, from the first. Its address is from the table, as a4 is:
	sub.l	Modes+di_Monitor(pc),d1	; that's where it is in the ROM, and this may be a copy in memory
	mulu.w	#SPECSIZE/32,d1
	lea	G_SPECS(a6),a1
	add.l	d1,a1
	move.l	a1,-(sp)
	tst.w	34(a1)			; ms_total_rows
	bne	.made
	moveq	#(SPECSIZE/4)-1,d1
.copy:	move.l	(a0)+,(a1)+
	dbra	d1,.copy
	move.l	(sp),a1
	move.w	mo_VTotal(a4),d0
	addq.w	#1,d0
	move.w	d0,34(a1)
	bsr	Clocks
	move.w	d0,36(a1)
	; Its own name, lock and list, and a place among the system's monitors: programs go along those to find it.
	lea	SpecName(pc),a0
	move.l	a0,10(a1)
	clr.w	48(a1)			; nobody has it open
	lea	88(a1),a0
	move.l	a0,8(a0)
	addq.l	#4,a0
	clr.l	(a0)
	move.l	a0,-(a0)
	move.l	a6,-(sp)
	move.l	a1,-(sp)
	lea	102(a1),a0
	move.l	G_EXEC(a6),a6
	jsr	-558(a6)		; InitSemaphore
	jsr	Forbid(a6)
	move.l	(sp),a1
	move.l	4(sp),a0
	lea	$180(a0),a0		; gb_MonitorList
	jsr	-246(a6)		; AddTail
	jsr	Permit(a6)
	addq.l	#4,sp
	move.l	(sp)+,a6
.made:	move.l	(sp)+,d0
	movem.l	(sp)+,d1/a0-a1
	rts

; CoerceMode: the mode the viewport at a0 would have on the monitor that d0 is of. Intuition asks it of every screen
; behind the one in front, and hides those that can't be shown with it. Ours go together if lines are sent as often:
; then they're as they were, on the front one's monitor whichever their own is.
NCoerceMode:
	movem.l	d0-d2/a0-a3,-(sp)
	bsr	OurPort
	bne	.old
	move.l	d0,-(sp)
	bsr	ModeOfPort
	move.l	(sp)+,d0
	and.l	#$FFFF1000,d0
	lea	Modes(pc),a3
.look:	move.l	di_ID(a3),d1
	and.l	#$FFFF1000,d1		; the part of a mode that's its monitor's
	cmp.l	d1,d0
	beq	.found
	lea	di_SIZE(a3),a3
	tst.w	di_Bytes(a3)
	bne	.look
.no:	moveq	#-1,d0
	bra	.end
.found:	move.w	di_Low(a3),d1
	cmp.w	di_Low(a2),d1
	bne	.no
	move.l	di_ID(a2),d0
.end:	addq.l	#4,sp
	movem.l	(sp)+,d1-d2/a0-a3
	rts
.old:	movem.l	(sp)+,d0-d2/a0-a3
	OLD	CoerceMode

; CalcIVG: how many lines the viewport at a1 needs above it, for the copper to change everything from the one before.
NCalcIVG:
	exg	a0,a1
	movem.l	d1/a0-a2,-(sp)
	bsr	OurPort
	bne	.old
	bsr	ModeOfPort
	bsr	GapOf
	movem.l	(sp)+,d1/a0-a2
	exg	a0,a1
	rts
.old:	movem.l	(sp)+,d1/a0-a2
	exg	a0,a1
	OLD	CalcIVG
; For the mode whose record is at a2: d0. It's 257 longwords of colours and some thirty more, and a line is shorter the
; faster the monitor.
GapOf:	moveq	#3,d0
	tst.w	di_Low(a2)
	bne	.end
	moveq	#4,d0
	move.l	a0,-(sp)
	move.l	di_Monitor(a2),a0
	cmp.w	#1200,(a0)
	movem.l	(sp)+,a0
	blo	.end
	moveq	#6,d0
.end:	rts

; 3.1's, then ours, then -1.
NNextDisplayInfo:
	bsr	ModeOf
	beq	.old
	lea	di_SIZE(a0),a0
	tst.w	di_Bytes(a0)
	beq	.end
	move.l	di_ID(a0),d0
	rts
.end:	moveq	#-1,d0
	rts
.old:	CALLOLD	NextDisplayInfo
	moveq	#-1,d1
	cmp.l	d1,d0
	bne	.its
	move.l	Modes+di_ID(pc),d0
.its:	rts

; GetDisplayInfoData: a0 a handle, or 0 and d2 the mode; a1 where to put it, d0 how much of it at most, d1 what's
; asked for. Which mode a program last asked about is remembered: 3.1's Intuition asks just before it wants a
; bitmap for a screen, and says nothing of the mode then.
NGetDisplayInfoData:
	movem.l	d2-d7/a2-a4,-(sp)
	move.l	a0,a2
	move.l	d0,d3
	move.l	d1,d4
	move.l	a1,a3
	move.l	a2,d0
	beq	.by
	lea	Modes(pc),a0
	cmp.l	a0,a2
	blo	.not
	lea	ModesEnd(pc),a0
	cmp.l	a0,a2
	blo	.ours
.not:	move.l	a2,a0
	bra	.old
.by:	move.l	d2,d0
	bsr	ModeOf
	beq	.old
	move.l	a0,a2
.ours:	move.l	a2,d0
	bsr	Asked
	lea	-96(sp),sp
	move.l	sp,a0
	moveq	#(96/4)-1,d0
.clear:	clr.l	(a0)+
	dbra	d0,.clear
	move.l	sp,a0
	move.l	d4,(a0)
	move.l	di_ID(a2),4(a0)
	move.l	#3,8(a0)		; what's not there is to be skipped, if it's read as tags
	move.l	di_Monitor(a2),a4
	move.w	di_Wide(a2),d5
	move.w	di_High(a2),d6
	cmp.l	#$80000000,d4
	beq	.display
	cmp.l	#$80001000,d4
	beq	.size
	cmp.l	#$80002000,d4
	beq	.monitor
	cmp.l	#$80003000,d4
	beq	.name
	moveq	#0,d0
	bra	.done
.display:
	move.l	#$00004142,18(a0)	; sprites, for the Workbench, and as many colours in them as there are
	and.l	#$FFFFFFFD,18(a0)
	or.l	#$80000300,18(a0)	; not made of bitplanes; and it can be dragged
	bsr	.ticks
	move.l	d0,22(a0)
	move.w	mo_Speed(a4),26(a0)
	move.w	#1,28(a0)
	move.w	#-1,30(a0)
	bsr	.ticks
	move.l	d0,32(a0)
	move.l	#$08080800,40(a0)
	moveq	#56,d0
	bra	.copy
.size:	move.w	#8,16(a0)
	cmp.w	#2,di_Bytes(a2)
	bne	.deep
	move.l	96+9*4(sp),d0		; who's asking
	bsr	Deeper
	bne	.deep
	move.w	#15,16(a0)
.deep:
	move.w	#16,18(a0)
	move.w	#16,20(a0)
	move.w	#2048,22(a0)
	move.w	#2048,24(a0)
	lea	26(a0),a1
	moveq	#4,d0
	subq.w	#1,d5
	subq.w	#1,d6
.rect:	clr.l	(a1)+
	move.w	d5,(a1)+
	move.w	d6,(a1)+
	dbra	d0,.rect
	moveq	#88,d0
	bra	.copy
.monitor:
	move.l	$17C(a6),d0		; what's being used, or the one it starts with
	bne	.spec
	move.l	$1E8(a6),d0
.spec:	bsr	SpecOf
	move.l	d0,16(a0)
	move.l	#1,24(a0)
	addq.w	#1,24(a0)
	move.w	mo_VTotal(a4),36(a0)
	addq.w	#1,36(a0)
	bsr	Clocks
	move.w	d0,38(a0)
	move.w	mo_VBlank+2(a4),40(a0)
	move.w	#1,42(a0)		; it shares its monitor with its own kind
	bsr	.ticks
	move.l	d0,76(a0)
	move.l	di_ID(a2),84(a0)
	moveq	#96,d0
	bra	.copy
.name:	lea	16(a0),a1
	move.l	di_Name(a2),a4
	moveq	#31,d0
.letter: move.b	(a4)+,(a1)+
	dbeq	d0,.letter
	moveq	#56,d0
.copy:	move.l	d0,d1
	lsr.l	#3,d1
	move.l	d1,12(a0)		; its length, in pairs of longwords
	cmp.l	d3,d0
	bls	.some
	move.l	d3,d0
.some:	move.l	d0,d1
	beq	.done
.byte:	move.b	(a0)+,(a3)+
	subq.l	#1,d1
	bne	.byte
.done:	lea	96(sp),sp
	movem.l	(sp)+,d2-d7/a2-a4
	tst.l	d0
	rts
.ticks:	move.l	mo_Ticks(a4),d0
	tst.w	di_Low(a2)
	beq	.one
	add.l	d0,d0
.one:	rts
.old:	moveq	#0,d0
	bsr	Asked
	move.l	d3,d0
	move.l	d4,d1
	move.l	a2,a0
	move.l	a3,a1
	movem.l	(sp)+,d2-d7/a2-a4
	OLD	GetDisplayInfoData

; This task has asked about the mode whose record is d0, or one of 3.1's if that's 0.
Asked:	movem.l	d2/a6,-(sp)
	move.l	d0,d2
	move.l	a6,-(sp)
	move.l	G_EXEC(a6),a6
	sub.l	a1,a1
	jsr	FindTask(a6)
	move.l	(sp)+,a6
	tst.l	d2
	bne	.ours
	cmp.l	G_ASKER(a6),d0
	bne	.end
.ours:	move.l	d2,G_ASKED(a6)
	move.l	d0,G_ASKER(a6)
.end:	movem.l	(sp)+,d2/a6
	rts

; ==== Bitmaps ====
; AllocBitMap: d0 by d1 of d2 planes, flags d3, and a0 one it's to go well with. If that's ours so is this; and so is
; a screen's, when the last mode its program asked about was one of ours.
NAllocBitMap:
	movem.l	d2-d7/a2-a4,-(sp)
	move.l	d0,d4
	move.l	d1,d5
	move.l	a0,a2
	OURS	a2
	bne	.stranger
	cmp.b	#1,d2			; a mask is a plane whoever its friends are
	bls	.old
	moveq	#3,d6
	and.w	bm_Pad(a2),d6
	bra	.make
.stranger:
	btst	#1,d3			; to be shown?
	beq	.old
	move.l	G_ASKED(a6),d0
	beq	.old
	move.l	d0,a3
	sub.l	a1,a1
	move.l	a6,-(sp)
	move.l	G_EXEC(a6),a6
	jsr	FindTask(a6)
	move.l	(sp)+,a6
	cmp.l	G_ASKER(a6),d0
	bne	.old
	clr.l	G_ASKED(a6)
	move.w	di_Bytes(a3),d6
	sub.l	a2,a2
.make:	; d6 bytes to a pixel. After it is a table of what each pen is, unless its friend's will do.
	moveq	#40,d7
	move.l	a2,d0
	bne	.small
	move.l	#40+PENSIZE,d7
.small:	move.l	a6,a4
	move.l	G_EXEC(a4),a6
	move.l	d7,d0
	move.l	#$10001,d1
	jsr	AllocMem(a6)
	tst.l	d0
	beq	.none
	move.l	d0,a3
	add.l	#15,d4
	and.l	#$FFF0,d4
	mulu.w	d6,d4
	move.w	d4,bm_BytesPerRow(a3)
	move.w	d5,bm_Rows(a3)
	mulu.w	d5,d4
	moveq	#BEFORE,d0
	add.l	d4,d0
	moveq	#2,d1
	btst	#0,d3
	beq	.asitis
	or.l	#$10000,d1
.asitis: jsr	AllocMem(a6)
	tst.l	d0
	beq	.nopicture
	add.l	#BEFORE,d0
	lea	bm_Planes(a3),a0
	moveq	#7,d1
.plane:	move.l	d0,(a0)+
	dbra	d1,.plane
	moveq	#2,d0
	and.b	d3,d0
	move.b	d0,bm_Flags(a3)
	; As many planes as were asked for, since 3.1 makes a table of pens as large as that; but no more than eight
	; whatever a pixel is, which is what programs have room for.
	moveq	#8,d0
	cmp.l	d0,d2
	bhs	.deep
	move.b	d2,d0
.deep:	move.b	d0,bm_Depth(a3)
	or.w	#MAGIC,d6
	move.w	d6,bm_Pad(a3)
	lea	40(a3),a0
	move.l	a2,d0
	beq	.pens
	PENS	a2,a0
.pens:	move.l	bm_Planes(a3),a1
	move.l	a0,-BEFORE(a1)
	move.l	a3,d0
	bra	.end
.nopicture:
	move.l	a3,a1
	move.l	d7,d0
	jsr	FreeMem(a6)
.none:	moveq	#0,d0
.end:	move.l	a4,a6
	movem.l	(sp)+,d2-d7/a2-a4
	rts
.old:	move.l	d4,d0
	move.l	d5,d1
	move.l	a2,a0
	movem.l	(sp)+,d2-d7/a2-a4
	OLD	AllocBitMap

NFreeBitMap:
	OURS	a0
	beq	.ours
	OLD	FreeBitMap
.ours:	movem.l	a2/a6,-(sp)
	move.l	a0,a2
	jsr	-WaitBlit(a6)
	move.l	G_EXEC(a6),a6
	moveq	#0,d0
	move.w	bm_BytesPerRow(a2),d0
	mulu.w	bm_Rows(a2),d0
	add.l	#BEFORE,d0
	move.l	bm_Planes(a2),a1
	sub.w	#BEFORE,a1
	move.l	(a1),-(sp)
	jsr	FreeMem(a6)
	move.l	(sp)+,a1
	moveq	#40,d0
	lea	40(a2),a0
	cmp.l	a1,a0
	bne	.small
	move.l	#40+PENSIZE,d0
.small:	move.l	a2,a1
	clr.w	bm_Pad(a1)
	jsr	FreeMem(a6)
	movem.l	(sp)+,a2/a6
	rts

NGetBitMapAttr:
	OURS	a0
	beq	.ours
	OLD	GetBitMapAttr
.ours:	cmp.l	#8,d1
	bne	.other
	moveq	#0,d0
	move.w	bm_BytesPerRow(a0),d0
	btst	#1,bm_Pad+1(a0)
	beq	.end
	lsr.l	#1,d0
.end:	rts
.other:	cmp.l	#12,d1
	bne	.old
	moveq	#0,d0
	move.b	bm_Flags(a0),d0		; and never that it's a standard one
	rts
.old:	OLD	GetBitMapAttr
