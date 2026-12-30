; ==== The AA chips' screens. ====
; 3.1 takes these chips for AA's, and it may: programs that ask are told of 256 colours and HAM8, on planes, and get
; them. Everything about such a screen is 3.1's own, down to the list it makes for the copper. But a few registers
; are something else in AAA, so each list is copied before it's shown, with those put as they are here. 3.1 goes on
; changing its own copy, for colours and for scrolling, and whenever it has the next frame's is made again.
;
;   FMODE    isn't there: how much is fetched is in DDFSTOP alone, whatever way it was going to be fetched
;   BPLCON0  HAM8 has a bit of its own, and the lowest is AAA's modes, which these aren't
;   BPLCON1  has no more than fifteen pixels of scrolling, so what's over goes to DDFSTRT
;   BPLCON3  isn't AA's at all. What it chose were banks of colours, and all 256 are in one place here, too far up for
;            a list of this form. So an interrupt from the copper writes them, where the list would have.
LISTLONG EQU	8192
PALS	EQU	4			; screens of colours down a display

; As words of a frame of its own, while a list's copied.
	RSRESET
T_CON0	RS.W	1
T_CON1	RS.W	1
T_CON3	RS.W	1
T_FMODE	RS.W	1
T_START	RS.W	1
T_STOP	RS.W	1
T_ROOM	RS.W	1
T_BANKS	RS.W	1			; this group of colours chooses banks
T_COUNT	RS.W	1			; how many sets there are so far
T_HELD	RS.W	1			; colours to be written as they were, if it turns out not to
T_KEEP	RS.L	64
W_DIW	RS.W	3			; DIWSTRT, DIWSTOP and DIWHIGH, for Widen
W_POINTS RS.L	8
W_TURN	RS.W	1
W_BASE	RS.W	1
W_LAST	RS.W	1
T_SIZE	RS.B	0

NSetChipRev:
	CALLOLD	SetChipRev
	move.l	d0,-(sp)
	btst	#3,$EC(a6)		; Lisa, it says, by Monica's number
	beq	.end
	or.b	#$0F,$EC(a6)		; Andrea's isn't one it knows, but she does what Alice does. Programs look for both
	move.l	#$0F,(sp)
	tst.w	G_AA(a6)
	bne	.end
	bsr	BeginAA
.end:	move.l	(sp)+,d0
	rts

BeginAA: movem.l	d2/a2/a5,-(sp)
	move.l	a6,a5
	move.l	G_EXEC(a5),a6
	move.l	#4*LISTLONG,d0
	move.l	#$10002,d1
	jsr	AllocMem(a6)
	move.l	d0,G_LISTS(a5)
	beq	.end
	move.l	#PALS*1024,d0
	move.l	#$10001,d1
	jsr	AllocMem(a6)
	move.l	d0,G_SETS(a5)
	beq	.end
	clr.w	$DFF000+BPLCON3
	lea	G_COPPER(a5),a1
	move.b	#2,8(a1)
	move.b	#100,9(a1)
	lea	GfxName(pc),a0
	move.l	a0,10(a1)
	move.l	a5,14(a1)
	lea	Colours(pc),a0
	move.l	a0,18(a1)
	moveq	#4,d0
	jsr	AddIntServer(a6)
	move.w	#$8010,$DFF000+INTENA
	move.w	#1,G_AA(a5)
	move.l	a5,a6
	; What's shown already was made for lesser chips, and will do.
.end:	move.l	a5,a6
	movem.l	(sp)+,d2/a2/a5
	rts

; The list each frame begins with has some of AA's in it as well. It's short, and 3.1 keeps the sprites' places there,
; so that one's mended where it is, each frame. a1 is GfxBase, and d0, d1 and a0 are lost.
Mend:	move.l	GB_copinit(a1),a0
	move.l	d2,-(sp)
	moveq	#0,d2			; whether it's the lower bits of colours
.next:	move.w	(a0)+,d0
	move.w	(a0)+,d1
	btst	#0,d0
	bne	.end			; it's come to the waiting for its second half
	cmp.w	#BPLCON0,d0
	beq	.con0
	cmp.w	#BPLCON3,d0
	beq	.con3
	cmp.w	#$180,d0
	blo	.next
	cmp.w	#$1C0,d0
	bhs	.next
	tst.w	d2
	beq	.next
	move.w	#$1FE,-4(a0)
	bra	.next
.con0:	bclr	#0,-1(a0)
	bra	.next
.con3:	move.w	d1,d2
	and.w	#$200,d2
	bra	.next
.end:	move.l	(sp)+,d2
	rts

; The copper's interrupt, with a1 GfxBase: the next set of colours. It's only one that's asked for by these lists.
Colours: tst.l	G_NATIVE(a1)
	beq	.end
	move.w	G_TURN(a1),d0
	cmp.w	G_COUNT(a1),d0
	bhs	.end
	addq.w	#1,G_TURN(a1)
	cmp.w	#1,G_COUNT(a1)
	bne	.write
	tst.w	G_MIXED(a1)
	bne	.write
	tst.w	G_NEWSET(a1)		; one that's there already
	beq	.end
	clr.w	G_NEWSET(a1)
.write:	moveq	#10,d1
	lsl.l	d1,d0
	move.l	G_SETS(a1),a0
	add.l	d0,a0
	lea	$DFF000+COLORNW,a5
	moveq	#31,d0
.eight:	move.l	(a0)+,(a5)+
	move.l	(a0)+,(a5)+
	move.l	(a0)+,(a5)+
	move.l	(a0)+,(a5)+
	move.l	(a0)+,(a5)+
	move.l	(a0)+,(a5)+
	move.l	(a0)+,(a5)+
	move.l	(a0)+,(a5)+
	dbra	d0,.eight
.end:	moveq	#0,d0
	rts

; The view at a1 is 3.1's, and its lists are copied to the buffers that aren't being shown. a1's kept.
CopyView:
	movem.l	d2-d7/a1-a5,-(sp)
	lea	-T_SIZE(sp),sp
	move.l	sp,a5
	move.l	a1,a4
	move.l	G_LISTS(a6),a3
	eor.w	#1,G_BUFFER(a6)
	beq	.first
	add.l	#2*LISTLONG,a3
.first:	clr.w	T_COUNT(a5)
	clr.w	G_MIXED(a6)
	move.l	8(a4),d0		; the short frames' first, so the sets of colours are the long ones'
	beq	.noshort
	move.l	d0,a0
	move.l	4(a0),d0
	beq	.noshort
	move.l	d0,a0
	lea	LISTLONG(a3),a1
	move.l	a1,G_SHORT(a6)
	bsr	CopyList
	bra	.long
.noshort: move.l	a3,G_SHORT(a6)
.long:	clr.w	T_COUNT(a5)
	move.l	a3,G_LONG(a6)
	move.l	#$FFFFFFFE,(a3)
	move.l	4(a4),d0
	beq	.done
	move.l	d0,a0
	move.l	4(a0),d0
	beq	.done
	move.l	d0,a0
	move.l	a3,a1
	bsr	CopyList
.done:	tst.w	G_FINE(a6)
	beq	.coarse
	bsr	WidenBoth
.coarse: move.w	T_COUNT(a5),G_COUNT(a6)
	move.w	#1,G_NEWSET(a6)
	lea	T_SIZE(sp),sp
	movem.l	(sp)+,d2-d7/a1-a5
	rts

; The list at a0, to a1.
CopyList:
	movem.l	a3-a4,-(sp)
	clr.l	T_CON0(a5)
	clr.l	T_CON3(a5)
	move.w	#$38,T_START(a5)
	move.w	#$D0,T_STOP(a5)
	move.w	#(LISTLONG/4)-80,T_ROOM(a5)
	clr.w	T_BANKS(a5)
	clr.w	T_HELD(a5)
.next:	subq.w	#1,T_ROOM(a5)
	bmi	.full
	move.w	(a0)+,d0
	move.w	(a0)+,d1
	btst	#0,d0
	bne	.wait
	and.w	#$1FE,d0
	cmp.w	#$180,d0
	blo	.other
	cmp.w	#$1C0,d0
	blo	.colour
	cmp.w	#$1FC,d0
	bne	.as
	move.w	d1,T_FMODE(a5)
	smi	G_DOUBLE(a6)
	bra	.fetch
.other:	cmp.w	#BPLCON0,d0
	beq	.con0
	cmp.w	#BPLCON1,d0
	beq	.con1
	cmp.w	#BPLCON3,d0
	beq	.con3
	cmp.w	#DDFSTRT,d0
	beq	.start
	cmp.w	#DDFSTOP,d0
	beq	.stop
.as:	move.w	d0,(a1)+
	move.w	d1,(a1)+
	bra	.next
.full:	moveq	#-1,d0
	moveq	#-2,d1
.wait:	bsr	.group			; whatever colours there were are all there
	move.w	d0,(a1)+
	move.w	d1,(a1)+
	and.w	d1,d0			; $FFFF, $FFFE
	cmp.w	#$FFFE,d0
	bne	.next
	movem.l	(sp)+,a3-a4
	rts
.con0:	move.w	d1,T_CON0(a5)
	move.w	d1,d2
	and.w	#$FF5E,d2
	move.w	d1,d3
	and.w	#$0810,d3
	cmp.w	#$0810,d3		; HAM with eight planes
	bne	.six
	and.w	#$F7FF,d2
	or.w	#$0080,d2
.six:	move.w	d0,(a1)+
	move.w	d2,(a1)+
	bra	.fetch
.start:	move.w	d1,T_START(a5)
	bra	.fetch
.stop:	move.w	d1,T_STOP(a5)
	bra	.fetch
.con1:	move.w	d1,T_CON1(a5)
.fetch:	; How much is fetched, and from when. A block of it was longer the more came at a time, and shorter the finer.
	tst.w	G_FINE(a6)
	bne	.fine
	move.w	T_CON0(a5),d0
	moveq	#8,d2
	moveq	#3,d3
	and.w	T_FMODE(a5),d3
	beq	.one
	add.w	d2,d2
	cmp.w	#3,d3
	bne	.one
	add.w	d2,d2
.one:	btst	#6,d0
	bne	.super
	tst.w	d0
	bpl	.low
	lsr.w	#1,d2
	bra	.low
.super:	lsr.w	#2,d2
.low:	cmp.w	#8,d2
	bge	.block
	moveq	#8,d2
.block:	move.w	#$FC,d0
	move.w	d0,d3
	and.w	T_START(a5),d0
	and.w	T_STOP(a5),d3
	sub.w	d0,d3
	bpl	.some
	moveq	#0,d3
.some:	add.w	d2,d3			; one that's begun is finished, and there's another
	subq.w	#1,d3
	ext.l	d3
	divu.w	d2,d3
	addq.w	#1,d3
	mulu.w	d2,d3			; colour clocks of it
	tst.w	T_CON0(a5)
	bpl	.lined
	cmp.w	#8,d2			; in high resolution so long a one begins half as much sooner
	beq	.lined
	addq.w	#4,d0
.lined:
	move.w	T_CON1(a5),d1
	move.w	d1,d2
	and.w	#$0C00,d2		; sixteens of pixels to scroll by
	lsr.w	#7,d2			; and eight clocks each
	add.w	d2,d0
	tst.w	T_CON0(a5)
	bpl	.slow
	btst	#3,d1			; high resolution has only seven of them
	beq	.slow
	addq.w	#4,d0
	and.w	#$FF77,d1
.slow:	move.w	#DDFSTRT,(a1)+
	move.w	d0,(a1)+
	add.w	d3,d0
	subq.w	#8,d0
	move.w	#DDFSTOP,(a1)+
	move.w	d0,(a1)+
	and.w	#$FF,d1
	move.w	#BPLCON1,(a1)+
	move.w	d1,(a1)+
	subq.w	#2,T_ROOM(a5)
	bra	.next
; For fine pixels only where the line's first one is, and how many of them are fetched, both counted in 35 ns: Widen
; has the rest to do.
.fine:	move.w	T_CON0(a5),d0
	moveq	#8,d2			; colour clocks between a plane's fetches: twice or four times that, by FMODE,
	moveq	#3,d3
	and.w	T_FMODE(a5),d3
	beq	.f1
	add.w	d2,d2
	cmp.w	#3,d3
	bne	.f1
	add.w	d2,d2
.f1:	btst	#6,d0
	bne	.f4
	tst.w	d0
	bpl	.f0
	lsr.w	#1,d2			; and a half or a quarter for the finer kinds
	bra	.f0
.f4:	lsr.w	#2,d2
.f0:	move.w	d2,d4
	cmp.w	#8,d2
	bhs	.f8
	moveq	#8,d2			; but it's fetched by no less than eight
	bra	.fd
.f8:	moveq	#8,d4
.fd:	move.w	#$FC,d0
	move.w	d0,d3
	and.w	T_START(a5),d0
	and.w	T_STOP(a5),d3
	sub.w	d0,d3
	bpl	.fs
	moveq	#0,d3
.fs:	add.w	d2,d3
	subq.w	#1,d3
	ext.l	d3
	divu.w	d2,d3
	addq.w	#1,d3
	mulu.w	d2,d3
	lsl.w	#3,d3
	add.w	d4,d0			; it's seen so long after, and a half
	add.w	d0,d0
	addq.w	#1,d0
	move.w	T_CON1(a5),d1		; the scrolling: sixteenths of clocks at the top, then its lowest bits, then its first
	moveq	#15,d2
	and.w	d1,d2
	add.w	d2,d0
	lsl.w	#2,d0
	move.w	d1,d2
	and.w	#$300,d2
	lsr.w	#8,d2
	add.w	d2,d0
	and.w	#$C00,d1
	lsr.w	#4,d1
	add.w	d1,d0
	move.w	#DDFSTRT,(a1)+
	move.w	d0,(a1)+
	move.w	#DDFSTOP,(a1)+
	move.w	d3,(a1)+
	subq.w	#1,T_ROOM(a5)
	bra	.next

.con3:	move.w	d1,T_CON3(a5)
	move.w	d1,d2
	and.w	#$C0,d2
	cmp.w	#$C0,d2
	seq	G_THIN(a6)
	and.w	#$E200,d1		; a bank, or the lower bits of each gun: 3.1's own, and not a program's
	beq	.next
	move.w	#1,T_BANKS(a5)
	bra	.next
.colour: ; Kept until it's known if they're a screen's.
	move.w	T_HELD(a5),d2
	cmp.w	#64,d2
	bhs	.lost
	lea	T_KEEP(a5),a3
	move.w	d0,(a3,d2.w*4)
	move.w	d1,2(a3,d2.w*4)
	addq.w	#1,T_HELD(a5)
.lost:	; And put in the set being made.
	move.w	T_COUNT(a5),d2
	cmp.w	#PALS,d2
	bhs	.next
	ext.l	d2
	moveq	#10,d3
	lsl.l	d3,d2
	move.l	G_SETS(a6),a3
	add.l	d2,a3
	move.w	T_CON3(a5),d2
	move.w	d2,d3
	and.w	#$E000,d2
	lsr.w	#6,d2			; the bank, of thirty-two longwords
	and.w	#$3E,d0
	add.w	d0,d0
	add.w	d2,d0
	add.w	d0,a3
	; Its twelve bits, spread out as the upper half of twenty-four.
	move.w	d1,d2
	and.l	#$0F00,d2
	lsl.l	#8,d2
	move.w	d1,d4
	and.w	#$00F0,d4
	lsl.w	#4,d4
	or.w	d4,d2
	and.w	#$000F,d1
	or.w	d1,d2			; $0R0G0B
	btst	#9,d3
	bne	.lower
	move.l	d2,d4
	lsl.l	#4,d4
	or.l	d4,d2
	move.l	d2,(a3)
	bra	.next
.lower:	move.l	(a3),d4
	and.l	#$F0F0F0,d4
	or.l	d4,d2
	move.l	d2,(a3)
	bra	.next

; A wait ends a group of colours: either it was a screen's, and is now a set, or they're put back.
.group:	tst.w	T_HELD(a5)
	beq	.nogroup
	movem.l	d0-d1,-(sp)
	tst.w	T_BANKS(a5)
	beq	.plain
	move.w	T_COUNT(a5),d0
	cmp.w	#PALS,d0
	bhs	.over
	move.l	#$009C8010,(a1)+	; the copper's interrupt
	addq.w	#1,T_COUNT(a5)
	; The next begins as this one is.
	cmp.w	#PALS-1,d0
	bhs	.over
	ext.l	d0
	moveq	#10,d1
	lsl.l	d1,d0
	move.l	G_SETS(a6),a3
	add.l	d0,a3
	lea	1024(a3),a4
	move.w	#255,d0
.same:	move.l	(a3)+,(a4)+
	dbra	d0,.same
	bra	.over
.plain:	move.w	#1,G_MIXED(a6)
	lea	T_KEEP(a5),a3
	move.w	T_HELD(a5),d0
	subq.w	#1,d0
.put:	move.l	(a3)+,(a1)+
	subq.w	#1,T_ROOM(a5)
	dbra	d0,.put
.over:	clr.w	T_HELD(a5)
	clr.w	T_BANKS(a5)
	movem.l	(sp)+,d0-d1
.nogroup: rts

; 3.1 has changed the lists of what's shown, if it's its own.
Changed: tst.l	G_NATIVE(a6)
	beq	.end
	move.w	#1,G_DIRTY(a6)
.end:	rts
