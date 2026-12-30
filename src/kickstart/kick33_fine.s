; ==== 3.1's screens in fine pixels: super-high resolution, and all of DblPAL's, Multiscan's and the like. ====
; AAA has no pixels of half its clock's length, but its clock may be twice as fast. Then there are twice as many of
; everything across a line, and the old registers and the old kind of list can't say where most of it is. So the copy
; that's made of 3.1's list is made again, of longwords. Three things follow from there being more room in it: the
; colours are in it, not written by an interrupt; and every frame it's begun again, on the right one of two if
; they're interlaced; and the pointer has to be a new sprite, made from the old one each frame.
; Pixels of 140 ns, which is a television's low resolution, can't be had beside these, and show as background.

; What a television's told when its pixels are fine.
FinePal: dc.w	1815,$90,$118,64,348,312,0,25,3,6,$0430
FineNtsc: dc.w	1819,$90,$118,64,348,262,0,20,3,6,$0C10

; Whether the view at a1 is of that sort: d0. What its monitor's to be told goes to G_MON, but where it isn't a
; television's what's across is only settled when there's a list. a1's kept, and so are all but d0, d1 and a0.
FineView:
	movem.l	d2/a1-a3,-(sp)
	moveq	#0,d2
	tst.w	G_AA(a6)
	beq	.end
	move.l	a1,d0
	beq	.end
	move.l	a1,a2
	lea	FinePal(pc),a3
	btst	#4,$DFF000+VPOSR
	beq	.special
	lea	FineNtsc(pc),a3
.special:
	btst	#4,16(a2)		; is there more to it?
	beq	.tv
	move.l	a2,a0
	jsr	-702(a6)		; GfxLookUp
	tst.l	d0
	beq	.tv
	move.l	d0,a0
	move.l	28(a0),d0		; its monitor
	beq	.tv
	move.l	d0,a0
	btst	#2,25(a0)		; one with timing of its own
	beq	.tv
	moveq	#1,d2
	lea	G_MON(a6),a1
	move.w	36(a0),d0		; colour clocks
	lsl.w	#3,d0
	subq.w	#1,d0
	move.w	d0,(a1)+
	move.l	#$0048008C,(a1)+
	move.l	#$00180102,(a1)+
	move.w	34(a0),d0		; lines
	subq.w	#1,d0
	move.w	d0,(a1)+
	clr.w	(a1)+
	move.w	42(a0),(a1)+		; the first there may be a picture on
	move.l	#$00030006,(a1)+
	move.w	#$0410,G_BEAM(a6)
	bra	.end
.tv:	clr.w	G_SHIFT(a6)
	move.l	(a2),d0
.port:	beq	.end
	move.l	d0,a0
	move.w	vp_Modes(a0),d1
	btst	#13,d1			; hidden
	bne	.next
	btst	#5,d1
	bne	.fine
.next:	move.l	(a0),d0
	bra	.port
.fine:	moveq	#1,d2
	lea	G_MON(a6),a1
	moveq	#4,d0
.copy:	move.l	(a3)+,(a1)+
	dbra	d0,.copy
	move.w	(a3),G_BEAM(a6)
.end:	move.l	d2,d0
	movem.l	(sp)+,d2/a1-a3
	rts

; The view at a1 is one.
ShowFine:
	movem.l	d2/a2-a5,-(sp)
	move.l	a1,a3
	move.l	G_WIDE(a6),d0
	bne	.room
	move.l	a6,a2
	move.l	G_EXEC(a2),a6
	move.l	#4*WIDELONG,d0
	move.l	#$10002,d1
	jsr	AllocMem(a6)
	move.l	a2,a6
	move.l	d0,G_WIDE(a6)
	bne	.room
	clr.w	G_FINE(a6)		; there's no memory for it: it's shown as it is
	bra	.as
.room:	move.l	a3,a1
	bsr	CopyView
.as:	move.l	a3,a1
	CALLOLD	LoadView
	move.l	a3,G_NATIVE(a6)
	tst.w	G_FINE(a6)
	beq	.end
	jsr	-WaitTOF(a6)
	move.l	G_NONE(a6),d0
	move.l	d0,GB_LOFlist(a6)
	move.l	d0,GB_SHFlist(a6)
	lea	$DFF000,a4
	move.w	#$00A0,DMACON(a4)
	lea	G_MON(a6),a5
	move.w	G_BEAM(a6),d0
	bsr	Monitor
	move.l	G_LONG(a6),COP1LCX(a4)
	move.w	d0,COPJMP1(a4)		; or it'd go on with the old list, in the new one's form
	move.l	#$80000BA0,DMACONX(a4)
.end:	movem.l	(sp)+,d2/a2-a5
	rts

; Each frame, from the vertical blank, a1 being GfxBase: its list and its pointer. d0, d1 and a0 are lost.
FineFrame:
	movem.l	d2-d6/a2-a4,-(sp)
	lea	$DFF000,a4
	move.l	G_LONG(a1),d0
	tst.w	VPOSR(a4)
	bmi	.long
	move.l	G_SHORT(a1),d0
.long:	move.l	d0,COP1LCX(a4)
	move.w	d0,COPJMP1(a4)
	; Where 3.1 has its first sprite.
	move.l	GB_copinit(a1),a0
	moveq	#63,d1
.look:	cmp.w	#$120,(a0)
	beq	.found
	addq.l	#4,a0
	dbra	d1,.look
	bra	.end
.found:	move.w	2(a0),d0
	swap	d0
	move.w	6(a0),d0
	beq	.end
	move.l	d0,a3
	move.w	(a3)+,d0		; SPRxPOS and SPRxCTL
	move.w	(a3)+,d1
	move.w	d0,d3			; its first line, and its last
	lsr.w	#8,d3
	btst	#2,d1
	beq	.v1
	add.w	#256,d3
.v1:	move.w	d1,d4
	lsr.w	#8,d4
	btst	#1,d1
	beq	.v2
	add.w	#256,d4
.v2:	sub.w	d3,d4
	bpl	.v3
	moveq	#0,d4
.v3:	cmp.w	#64,d4
	bls	.v4
	moveq	#64,d4
.v4:	and.w	#$FF,d0			; and how far across, in 35 ns
	add.w	d0,d0
	btst	#0,d1
	beq	.h1
	addq.w	#1,d0
.h1:	lsl.w	#2,d0
	lsr.w	#3,d1
	and.w	#3,d1
	add.w	d1,d0
	sub.w	G_SHIFT(a1),d0
	bpl	.h2
	moveq	#0,d0
.h2:	and.l	#$7FF,d0
	tst.b	G_THIN(a1)
	beq	.thick
	bset	#16,d0
.thick:	move.l	G_SPRITE(a1),a0
	move.w	d3,(a0)+
	add.w	d4,d3
	move.w	d3,(a0)+
	move.l	d0,(a0)+
	move.b	G_DOUBLE(a1),d5
	moveq	#0,d6
	bra	.rows
.row:	move.w	(a3),(a0)+
	clr.w	(a0)+
	move.w	2(a3),(a0)+
	clr.w	(a0)+
	tst.b	d5
	beq	.on
	not.b	d6
	bne	.rows			; the same one again
.on:	addq.l	#4,a3
.rows:	dbra	d4,.row
	clr.l	(a0)+
	clr.l	(a0)+
.end:	movem.l	(sp)+,d2-d6/a2-a4
	rts

WIDELONG EQU	8192

; Both copies made again, into the same half of G_WIDE as they have of G_LISTS, and G_LONG and G_SHORT are those.
WidenBoth:
	bsr	.centre
	move.l	G_WIDE(a6),a1
	tst.w	G_BUFFER(a6)
	beq	.first
	add.l	#2*WIDELONG,a1
.first:	move.l	G_LONG(a6),d2
	move.l	G_SHORT(a6),d3
	move.l	d2,a0
	move.l	a1,G_LONG(a6)
	move.l	a1,G_SHORT(a6)
	bsr	Widen
	cmp.l	d2,d3
	beq	.end
	move.l	d3,a0
	move.l	G_LONG(a6),a1
	add.l	#WIDELONG,a1
	move.l	a1,G_SHORT(a6)
	bra	Widen
.end:	rts
; How far to the left the picture goes, so it's in the middle of a monitor of its own. 3.1 counts from some way
; before a line begins, so as it is it could be over the end.
.centre: cmp.w	#$0410,G_BEAM(a6)
	bne	.set
	move.l	G_LONG(a6),a0
	move.w	#200,d3
.look:	move.w	(a0)+,d0
	move.w	(a0)+,d1
	cmp.w	#DIWSTRT,d0
	beq	.found
	dbra	d3,.look
	rts
.found:	moveq	#0,d2
	move.b	d1,d2			; from
	moveq	#8,d3
.stop:	move.w	(a0)+,d0
	move.w	(a0)+,d1
	cmp.w	#DIWSTOP,d0
	beq	.to
	dbra	d3,.stop
	; Its stop's within a few of its start, but there may be fetching between.
	moveq	#24,d3
.more:	move.w	(a0)+,d0
	move.w	(a0)+,d1
	cmp.w	#DIWSTOP,d0
	beq	.to
	dbra	d3,.more
	rts
.to:	moveq	#0,d3
	move.b	d1,d3
	cmp.w	d2,d3			; its ninth bit's in DIWHIGH, but it's after its start whatever that says
	bhi	.after
	add.w	#256,d3
.after:	sub.w	d2,d3
	lsl.w	#2,d2
	lsl.w	#2,d3			; so wide
	move.w	G_MON(a6),d0
	addq.w	#1,d0			; what there is, less what has to be blank
	move.w	d0,d1
	sub.w	#234,d0
	sub.w	d3,d0
	asr.w	#1,d0
	add.w	#258,d0
	sub.w	d3,d1			; and no further than would end in the line
	subq.w	#4,d1
	cmp.w	d1,d0
	ble	.within
	move.w	d1,d0
.within: cmp.w	#40,d0
	bge	.in
	moveq	#40,d0
.in:	sub.w	d0,d2
	and.w	#$FFFE,d2
	move.w	d2,G_SHIFT(a6)
.set:	rts

; The old list at a0, which CopyList made, as longwords at a1.
Widen:	movem.l	d2-d7/a2-a4,-(sp)
	lea	WIDELONG-80(a1),a4	; how far it may go
	clr.l	W_DIW(a5)
	clr.w	W_DIW+4(a5)
	clr.w	W_TURN(a5)
	clr.l	W_BASE(a5)
	; The clock comes first, and the sprites.
	; (A register whose number's an odd one of words has the lower half.)
	move.l	#BPLCON2,(a1)+
	move.l	#$0024<<16,(a1)+
	move.l	#BPLCON3,(a1)+
	move.l	#$0200,(a1)+
	move.l	#BPLCON0,(a1)+
	move.l	#$02010000,(a1)+
	move.l	#BPLCON4,(a1)+
	move.l	#$0011<<16,(a1)+
	move.l	#SPRPTX+(7<<16),(a1)+
	move.l	G_SPRITE(a6),d0
	move.l	d0,(a1)+
	add.l	#552,d0
	moveq	#6,d2
.sprite: move.l	d0,(a1)+
	dbra	d2,.sprite
.next:	cmp.l	a4,a1
	bhs	.full
	moveq	#0,d0
	move.w	(a0)+,d0
	move.w	(a0)+,d1
	btst	#0,d0
	bne	.wait
	cmp.w	#$E0,d0
	blo	.early
	cmp.w	#$100,d0
	blo	.pointer
	cmp.w	#BPLCON0,d0
	beq	.con0
	cmp.w	#BPLCON2,d0
	beq	.con2
	cmp.w	#BPL1MOD,d0
	beq	.mod1
	cmp.w	#BPL1MOD+2,d0
	beq	.mod2
	cmp.w	#BPLCON4,d0
	beq	.con4
	cmp.w	#$180,d0
	blo	.next
	cmp.w	#$1C0,d0
	blo	.colour
	cmp.w	#$1E4,d0
	bne	.next
	move.w	d1,W_DIW+4(a5)
	bra	.window
.early:	cmp.w	#DIWSTRT,d0
	beq	.from
	cmp.w	#DIWSTOP,d0
	beq	.to
	cmp.w	#DDFSTRT,d0
	beq	.fetch
	cmp.w	#INTREQ,d0
	bne	.next
	cmp.w	#$8010,d1
	bne	.next
	; A set of colours, all in one.
	moveq	#0,d2
	move.w	W_TURN(a5),d2
	addq.w	#1,W_TURN(a5)
	cmp.w	#PALS,d2
	bhs	.next
	moveq	#10,d3
	lsl.l	d3,d2
	add.l	G_SETS(a6),d2
	move.l	d2,a2
	lea	1100(a1),a3
	cmp.l	a4,a3
	bhs	.next
	move.l	#COLORNW+(255<<16),(a1)+
	move.w	#255,d2
.set:	move.l	(a2)+,(a1)+
	dbra	d2,.set
	bra	.next
.full:	moveq	#-1,d0
	moveq	#-2,d1
.wait:	move.w	d0,d2
	lsr.w	#8,d2			; the line
	move.w	d1,d3
	and.w	d0,d3
	cmp.w	#$FFFE,d3
	beq	.last
	cmp.w	#$FFFF,d0
	beq	.last
	cmp.w	#255,W_LAST(a5)		; past the 255th they're counted from nought again
	bne	.lines
	cmp.w	#255,d2
	beq	.lines
	add.w	#256,W_BASE(a5)
.lines:	move.w	d2,W_LAST(a5)
	add.w	W_BASE(a5),d2
	and.w	#$FE,d0			; and the place on it
	lsl.w	#3,d0
	cmp.w	G_MON(a6),d0
	blo	.across
	move.w	G_MON(a6),d0
.across: and.w	#$7FC,d0
	or.w	#1,d0
	move.w	d2,(a1)+
	move.w	d0,(a1)+
	move.w	d1,d2			; which bits of it count
	lsr.w	#8,d2
	or.w	#$FF80,d2
	cmp.w	#$FFFF,d2
	beq	.all
	and.w	#$FF,d2
.all:	and.w	#$7FF,d2
	move.w	d2,(a1)+
	move.w	d1,d2
	and.w	#$FE,d2
	lsl.w	#3,d2
	cmp.w	#$FE<<3,d2
	bne	.some
	move.w	#$7FC,d2
.some:	move.w	d1,d3
	and.w	#$8001,d3		; whether it's for the blitter too, and whether it's to skip
	or.w	d3,d2
	move.w	d2,(a1)+
	bra	.next
.last:	move.l	#$07FF07FD,(a1)+
	move.l	#$07FF87FC,(a1)+
	movem.l	(sp)+,d2-d7/a2-a4
	rts
.pointer: move.w	d0,d2
	sub.w	#$E0,d2
	move.w	d1,W_POINTS(a5,d2.w)
	btst	#1,d2
	beq	.next
	and.w	#$1C,d2
	move.l	W_POINTS(a5,d2.w),d3
	ext.l	d2
	cmp.w	#24,d2
	blo	.six
	add.l	#BPL7PTX-BPL1PTX-24,d2
.six:	add.l	#BPL1PTX,d2
	move.l	d2,(a1)+
	move.l	d3,(a1)+
	bra	.next
.mod2:	move.l	d0,(a1)+
	clr.w	(a1)+
	move.w	d1,(a1)+
	bra	.next
.mod1:
.con2:
.con4:	move.l	d0,(a1)+
	move.w	d1,(a1)+
	clr.w	(a1)+
	bra	.next
.con0:	move.w	d1,T_CON0(a5)
	btst	#6,d1
	bne	.super
	tst.w	d1
	bmi	.high
	and.w	#$8FEF,d1		; too coarse: no planes of it
.high:	and.w	#$7FFF,d1
	bra	.kind
.super:	and.w	#$FFBF,d1
	or.w	#$8000,d1
.kind:	or.w	#1,d1
	move.l	d0,(a1)+
	move.w	d1,(a1)+
	clr.w	(a1)+			; and BPLCON1: what scrolling there is is in the fetching
	bra	.next
.fetch:	move.w	(a0)+,d2		; DDFSTOP comes with it, and that's how many
	move.w	(a0)+,d2
	sub.w	G_SHIFT(a6),d1
	sub.w	#18,d1
	btst	#6,T_CON0+1(a5)
	bne	.near
	sub.w	#16,d1
.near:	tst.w	d1
	bgt	.there
	moveq	#2,d1
.there:	add.w	d1,d2
	sub.w	#32,d2
	move.l	#DDFSTRT,(a1)+
	clr.w	(a1)+
	bsr	.places
	move.l	#DDFSTRT+2,(a1)+
	move.w	d2,d1
	bsr	.places
	clr.w	(a1)+
	bra	.next
.places: move.w	d1,d3
	lsr.w	#2,d3
	btst	#1,d1
	beq	.even
	or.w	#$8000,d3
.even:	move.w	d3,(a1)+
	rts
.colour: sub.w	#$180,d0
	add.w	d0,d0
	add.l	#COLORNW,d0
	move.l	d0,(a1)+
	moveq	#0,d2
	move.w	d1,d2
	and.w	#$0F00,d2
	lsl.l	#8,d2
	move.w	d1,d3
	and.w	#$00F0,d3
	lsl.w	#4,d3
	or.w	d3,d2
	and.w	#$000F,d1
	or.w	d1,d2
	move.l	d2,d3
	lsl.l	#4,d3
	or.l	d3,d2
	move.l	d2,(a1)+
	bra	.next
; The window. Without DIWHIGH its stop's ninth bits are by the old chips' rules.
.from:	move.w	d1,W_DIW(a5)
	and.w	#$FF00,W_DIW+4(a5)
	bra	.window
.to:	move.w	d1,W_DIW+2(a5)
	and.w	#$00FF,W_DIW+4(a5)
	or.w	#$2000,W_DIW+4(a5)
	tst.w	d1
	bmi	.window
	or.w	#$0100,W_DIW+4(a5)
.window: move.w	W_DIW+4(a5),d2
	move.w	W_DIW(a5),d1
	move.l	#DIWSTRTX,(a1)+
	bsr	.edge
	move.w	W_DIW+4(a5),d2
	lsr.w	#8,d2
	move.w	W_DIW+2(a5),d1
	move.l	#DIWSTOPX,(a1)+
	bsr	.edge
	bra	.next
; An edge: d1 the old register, and d2 the byte of DIWHIGH that goes with it.
.edge:	moveq	#7,d3
	and.w	d2,d3
	lsl.w	#8,d3
	move.w	d1,d4
	lsr.w	#8,d4
	or.w	d4,d3
	move.w	d3,(a1)+		; the line
	and.w	#$FF,d1
	btst	#5,d2
	beq	.near2
	add.w	#256,d1
.near2:	lsl.w	#2,d1
	lsr.w	#3,d2
	and.w	#3,d2
	add.w	d2,d1
	sub.w	G_SHIFT(a6),d1
	bpl	.on
	moveq	#0,d1
.on:	and.w	#$7FF,d1
	move.w	d1,(a1)+
	rts
