; ==== Views. ====
; Screens of ours have the monitor to themselves: the first viewport of a view that isn't hidden says which kind it is,
; and those behind it that are of the same kind show above it when it's pulled down. 3.1's copper lists aren't used for
; them. There's one list, which the copper runs from the top of each frame, and room to make the next one in.

; The bitmap of the viewport at a0: a1, or 0.
BitMapOf:
	move.l	vp_RasInfo(a0),d1
	beq	.none
	move.l	d1,a1
	move.l	ri_BitMap(a1),a1
	rts
.none:	sub.l	a1,a1
	rts

; Equal if the viewport at a0 is ours. d1 and a1 are lost.
OurPort: move.l	a0,d1
	beq	.no
	bsr	BitMapOf
	OURS	a1
	rts
.no:	moveq	#1,d1
	rts

; The viewport that has the view at a1, if it's ours: a0 and d0, or 0.
PortOf:	move.l	a1,d0
	beq	.end
	move.l	(a1),d0
.look:	beq	.end
	move.l	d0,a0
	btst	#5,vp_Modes(a0)		; hidden
	beq	.first
	move.l	(a0),d0
	bra	.look
.first:	move.l	a1,-(sp)
	bsr	OurPort
	beq	.ours
	sub.l	a0,a0
.ours:	move.l	(sp)+,a1
	move.l	a0,d0
.end:	rts

; The record of the mode that the viewport at a0 is in: a2.
ModeOfPort:
	movem.l	d2-d3/a0-a1,-(sp)
	move.l	vp_ColorMap(a0),d1
	beq	.bysize
	move.l	d1,a1
	move.l	36(a1),d0
	move.l	a0,a1
	bsr	ModeOf
	move.l	a0,a2
	bne	.end
	move.l	a1,a0
.bysize: ; It doesn't say. The first that's wide enough, of its kind.
	move.w	24(a0),d2
	bsr	BitMapOf
	moveq	#3,d3
	and.w	bm_Pad(a1),d3
	lea	Modes(pc),a2
.look:	cmp.w	di_Bytes(a2),d3
	bne	.next
	cmp.w	di_Wide(a2),d2
	bls	.end
.next:	lea	di_SIZE(a2),a2
	tst.w	di_Bytes(a2)
	bne	.look
	lea	Modes(pc),a2
.end:	movem.l	(sp)+,d2-d3/a0-a1
	rts

NMakeVPort:
	exg	a0,a1
	move.l	a1,-(sp)
	bsr	OurPort
	bne	.old
	move.l	(sp)+,a1
	bsr	SyncAll
	moveq	#0,d0
	rts
.old:	move.l	(sp)+,a1
	exg	a0,a1
	OLD	MakeVPort

NMrgCop:
	bsr	PortOf
	bne	.ours
	OLD	MrgCop
.ours:	moveq	#0,d0
	rts

NScrollVPort:
	bsr	OurPort
	bne	.old
	bra	Address
.old:	CALLOLD	ScrollVPort
	bra	Changed

; Where the picture of the viewport at a0 begins, into the list if it's one that's shown.
Address: bsr	RecordOf
	bne	.end
	bsr	AddressOf
	move.l	sh_Address(a1),a1
	move.l	d0,(a1)
.end:	rts
; The record of the viewport at a0, if it's in the display: a1, and equal. d1 is lost.
RecordOf:
	lea	G_SHOWN(a6),a1
	moveq	#SHOWNS-1,d1
.look:	cmp.l	(a1),a0
	beq	.end
	lea	sh_SIZE(a1),a1
	dbra	d1,.look
.end:	rts
; A screen that begins above the display, or to the left of it, is seen from where the display begins.
AddressOf:
	movem.l	d2-d3/a0-a1,-(sp)
	move.w	vp_DyOffset(a0),d2
	ble	.above
	moveq	#0,d2
.above:	move.w	vp_DxOffset(a0),d3
	ble	.left
	moveq	#0,d3
.left:	move.l	vp_RasInfo(a0),a0
	move.l	ri_BitMap(a0),a1
	move.w	ri_RxOffset+2(a0),d0
	sub.w	d2,d0
	muls.w	bm_BytesPerRow(a1),d0
	add.l	bm_Planes(a1),d0
	move.w	ri_RxOffset(a0),d1
	sub.w	d3,d1
	moveq	#3,d2
	and.w	bm_Pad(a1),d2
	muls.w	d2,d1
	add.l	d1,d0
	movem.l	(sp)+,d2-d3/a0-a1
	rts

NChangeVPBitMap:
	move.l	a1,-(sp)
	bsr	OurPort
	beq	.ours
	move.l	(sp)+,a1
	CALLOLD	ChangeVPBitMap
	bra	Changed
.ours:	move.l	(sp)+,a1
	move.l	a2,-(sp)
	move.l	vp_RasInfo(a0),a2
	move.l	a1,ri_BitMap(a2)
	jsr	-WaitBlit(a6)
	bsr	Address
	move.l	(sp)+,a2
	move.l	a2,G_DB(a6)
	rts

; The vertical blank, with a1 GfxBase: one of 3.1's views that's been changed is copied again, for the next frame.
Blank:	tst.l	G_VP(a1)
	bne	.longs
	tst.w	G_FINE(a1)
	beq	.theirs
.longs:
	move.l	#$80000020,$DFF000+DMACONX	; 3.1 turns sprites on in the old way now and then
.theirs: clr.w	G_TURN(a1)
	tst.w	G_AA(a1)
	beq	.same
	bsr	Mend
	tst.w	G_DIRTY(a1)
	beq	.same
	clr.w	G_DIRTY(a1)
	move.l	G_NATIVE(a1),d0
	beq	.same
	movem.l	a1/a6,-(sp)
	move.l	a1,a6
	move.l	d0,a1
	bsr	CopyView
	tst.w	G_FINE(a6)
	bne	.finer
	move.l	G_LONG(a6),GB_LOFlist(a6)
	move.l	G_SHORT(a6),GB_SHFlist(a6)
.finer:	movem.l	(sp)+,a1/a6
.same:	tst.w	G_FINE(a1)
	beq	.whole
	bsr	FineFrame
.whole:	; And a bitmap put away is free to be drawn on now, and the other is seen.
	move.l	G_DB(a1),d0
	beq	.end
	clr.l	G_DB(a1)
	movem.l	a2/a6,-(sp)
	move.l	d0,a2
	move.l	G_EXEC(a1),a6
	tst.l	8+14(a2)
	beq	.shown
	lea	8(a2),a1
	jsr	ReplyMsg(a6)
.shown:	tst.l	40+14(a2)
	beq	.told
	lea	40(a2),a1
	jsr	ReplyMsg(a6)
.told:	movem.l	(sp)+,a2/a6
.end:	moveq	#0,d0
	rts

NLoadView:
	bsr	PortOf
	bne	Show
	bsr	FineView		; d0 is whether it's to be in fine pixels
	tst.l	G_VP(a6)
	bne	.leave
	tst.w	G_FINE(a6)
	beq	.old
	tst.w	d0
	bne	.old			; it was already
.leave:	move.l	d0,-(sp)
	bsr	Television
	move.l	(sp)+,d0
.old:	clr.l	G_NATIVE(a6)
	move.w	d0,G_FINE(a6)
	bne	ShowFine
	cmp.w	#0,a1
	beq	.as
	tst.w	G_AA(a6)
	bne	.aa
.as:	OLD	LoadView
.aa:	bsr	CopyView
	move.l	a1,-(sp)
	CALLOLD	LoadView
	move.l	G_LONG(a6),GB_LOFlist(a6)
	move.l	G_SHORT(a6),GB_SHFlist(a6)
	move.l	(sp)+,G_NATIVE(a6)
	rts

; The view at a1, whose viewport at a0 is ours.
Show:	movem.l	d2-d7/a2-a5,-(sp)
	move.l	a1,a4
	bsr	ModeOfPort		; a2
	move.l	a0,-(sp)
	jsr	-WaitTOF(a6)		; the list that was made last is being shown now, so the other's free
	; Which of them can be seen, from the front one back: it has the display from its top to its end, and one behind
	; it what's above, but for the lines the copper needs between.
	lea	-SHOWNS*8(sp),sp
	move.l	sp,a5
	moveq	#0,d7
	move.w	di_High(a2),d6
	move.l	(a4),d0
.port:	beq	.ports
	move.l	d0,a3
	btst	#5,vp_Modes(a3)
	bne	.next
	move.l	a3,a0
	bsr	OurPort
	bne	.next
	move.l	a2,-(sp)
	bsr	ModeOfPort
	move.l	a2,a1
	move.l	(sp)+,a2
	move.w	di_Low(a1),d0
	cmp.w	di_Low(a2),d0
	bne	.next
	move.w	vp_DyOffset(a3),d2
	move.w	d2,d3
	add.w	vp_DHeight(a3),d3
	tst.w	d2
	bpl	.top
	moveq	#0,d2
.top:	cmp.w	d6,d3
	ble	.whole
	move.w	d6,d3
.whole:	cmp.w	d2,d3
	ble	.next
	move.l	a3,(a5)+
	move.w	d2,(a5)+
	move.w	d3,(a5)+
	move.w	d2,d6
	bsr	GapOf
	sub.w	d0,d6
	addq.w	#1,d7
	cmp.w	#SHOWNS,d7
	beq	.ports
.next:	move.l	(a3),d0
	bra	.port
.ports:	move.l	a6,-(sp)		; nobody's to change a colour meanwhile
	move.l	G_EXEC(a6),a6
	jsr	Forbid(a6)
	move.l	(sp)+,a6
	bsr	Forget
	; The list. First the pointer's sprite, and nothing for the others.
	move.l	G_NEXT(a6),a0
	move.l	G_SPRITE(a6),d0
	move.l	#SPRPTX,d1
	move.l	d1,(a0)+
	move.l	d0,(a0)+
	add.l	#552,d0
	moveq	#6,d2
.sprite: addq.l	#4,d1
	move.l	d1,(a0)+
	move.l	d0,(a0)+
	dbra	d2,.sprite
	; Intuition turns the sprites on by the old register after it has moved a screen, which ends their longwords: so
	; they're asked for again in each frame, just before the first is fetched.
	bsr	GapOf
	move.l	di_Monitor(a2),a3
	move.w	mo_Top(a3),d1
	tst.w	di_Low(a2)
	beq	.once
	lsr.w	#1,d1
.once:	sub.w	d0,d1
	subq.w	#1,d1
	move.w	d1,(a0)+
	move.w	#1,(a0)+
	move.l	#$07FF8000,(a0)+
	move.l	#DMACONX,(a0)+
	move.l	#$80000020,(a0)+
	lea	G_SHOWN(a6),a1
	moveq	#0,d6
	move.w	d7,d5
	bne	.each
	move.l	#BPLCON3,(a0)+		; none of them can be seen
	clr.w	(a0)+
	move.l	di_Monitor(a2),a3
	moveq	#$20,d0
	or.w	mo_Clock(a3),d0
	move.w	d0,(a0)+
	move.l	#BPLCON0,(a0)+
	move.l	#$0001<<16,(a0)+
	bra	.built
.each:	subq.l	#8,a5
	move.l	(a5),a3
	move.w	4(a5),d2
	move.w	6(a5),d3
	bsr	OnePort
	lea	sh_SIZE(a1),a1
	moveq	#1,d6
	subq.w	#1,d5
	bne	.each
.built:	move.l	#$07FF07FD,(a0)+
	move.l	#$07FF87FC,(a0)+
	lea	SHOWNS*8(sp),sp
	move.l	(sp)+,a3
	; Their colours, which go in the list alone for now: what's on the screen still has its own.
	lea	G_SHOWN(a6),a5
	move.w	d7,d5
	bra	.last
.colour: move.l	sh_VP(a5),a0
	bsr	SyncAll
	lea	sh_SIZE(a5),a5
.last:	dbra	d5,.colour
	move.w	d7,G_COUNTED(a6)
	move.l	G_NEXT(a6),d1
	move.l	G_LIST(a6),G_NEXT(a6)
	move.l	d1,G_LIST(a6)
	move.l	di_Monitor(a2),a5
	move.w	di_Low(a2),d2
	move.l	a4,a2
	lea	$DFF000,a4
	tst.l	G_VP(a6)
	beq	.monitor
	cmp.l	G_MONITOR(a6),a5
	bne	.monitor
	cmp.w	G_LOW(a6),d2
	bne	.monitor
	move.l	a3,G_VP(a6)		; the beam's as it should be, and the list is taken up from its next frame
	move.l	a2,G_VIEW(a6)
	move.l	a2,GB_ActiView(a6)
	move.l	d1,COP1LCX(a4)
	bra	.on
.monitor:
	move.l	a5,G_MONITOR(a6)
	move.w	d2,G_LOW(a6)
	clr.l	G_NATIVE(a6)
	clr.w	G_FINE(a6)
	move.l	a3,G_VP(a6)
	move.l	a2,G_VIEW(a6)
	move.l	a2,GB_ActiView(a6)
	clr.w	GB_Modes(a6)
	move.l	G_NONE(a6),d0
	move.l	d0,GB_LOFlist(a6)
	move.l	d0,GB_SHFlist(a6)
	move.w	#$01A0,DMACON(a4)
	move.w	#$0410,d0
	bsr	Monitor
	move.l	G_LIST(a6),COP1LCX(a4)
	move.w	d0,COPJMP1(a4)		; or it'd go on with the old list, in the new one's form
.on:	move.l	#$80000BA0,DMACONX(a4)	; the copper and sprites by longwords, and the blitter in bursts
	move.l	G_POINTER(a6),d0
	beq	.nopointer
	move.l	d0,a1
	bsr	PutPointer
.nopointer:
	move.l	a6,-(sp)
	move.l	G_EXEC(a6),a6
	jsr	Permit(a6)
	move.l	(sp)+,a6
	movem.l	(sp)+,d2-d7/a2-a5
	rts
; No viewports are in the display. d0 and a0 are lost.
Forget:	lea	G_SHOWN(a6),a0
	moveq	#(SHOWNS*sh_SIZE/4)-1,d0
.clear:	clr.l	(a0)+
	dbra	d0,.clear
	clr.w	G_COUNTED(a6)
	rts

; The viewport at a3 added to the list at a0, seen from line d2 to line d3, with its record at a1. If d6 isn't 0 there's
; one above it, and all of this is done in the lines between them. a2 is the mode of the front one, whose monitor it's
; shown on. Only a0 is changed.
OnePort: movem.l	d0-d7/a1-a5,-(sp)
	move.l	a0,a4
	move.l	a1,a5
	move.l	a3,sh_VP(a5)
	move.l	a3,a0
	move.l	a2,a1
	bsr	ModeOfPort		; a2
	move.l	a4,a0
	move.w	di_Wide(a1),d5
	move.l	di_Monitor(a1),a1
	move.w	mo_Top(a1),d4
	tst.w	di_Low(a2)
	beq	.lines
	lsr.w	#1,d4			; lines are counted once however often they're sent
.lines:	add.w	d4,d2
	add.w	d4,d3
	tst.w	d6
	beq	.first
	bsr	GapOf
	move.w	d2,d1
	sub.w	d0,d1
	move.w	d1,(a0)+
	move.w	#1,(a0)+
	move.l	#$07FF8000,(a0)+
.first:	move.l	#DMACONX,(a0)+		; every turn of the bus it wants, until it next waits
	move.l	#$81000000,(a0)+
	; Where it is across, and how wide, in the monitor's own pixels.
	move.w	mo_Left(a1),d1
	move.w	vp_DxOffset(a3),d0
	bpl	.right
	moveq	#0,d0
.right:	bclr	#0,d0
	sub.w	d0,d5
	; No wider than what's left of its picture: a screen can be smaller than the monitor.
	move.l	vp_RasInfo(a3),a4
	move.l	ri_BitMap(a4),a4
	moveq	#0,d7
	move.w	bm_BytesPerRow(a4),d7
	divu.w	di_Bytes(a2),d7
	move.w	vp_DxOffset(a3),d4
	bpl	.narrow
	add.w	d4,d7
.narrow: cmp.w	d5,d7
	bge	.wide
	move.w	d7,d5
.wide:	and.w	#$FFF0,d5
	bgt	.some
	moveq	#16,d5
.some:	move.w	d5,d7
	tst.w	di_Low(a2)
	beq	.fine
	add.w	d0,d0
	add.w	d5,d5
.fine:	add.w	d0,d1
	move.l	#DIWSTRTX,(a0)+
	move.w	d2,(a0)+
	move.w	d1,(a0)+
	move.l	#DIWSTOPX,(a0)+
	move.w	d3,(a0)+
	move.w	d1,d4
	add.w	d5,d4
	move.w	d4,(a0)+
	; The fetch is forty pixels before it's seen. Its registers count in fours, with a two in the top bit.
	sub.w	#40,d1
	move.w	d1,d4
	bsr	.places
	move.l	#DDFSTRT,(a0)+
	clr.w	(a0)+
	move.w	d4,(a0)+
	move.w	d1,d4
	add.w	d5,d4
	sub.w	#32,d4
	bsr	.places
	move.l	#DDFSTOP,(a0)+
	move.w	d4,(a0)+
	clr.w	(a0)+
	move.l	#BPLCON1,(a0)+
	clr.l	(a0)+
	move.l	#BPLCON2,(a0)+
	move.l	#$0024<<16,(a0)+	; sprites before the picture
	move.l	#BPLCON4,(a0)+
	move.l	#$0011<<16,(a0)+
	; What's left of a row that's wider than the screen.
	move.l	vp_RasInfo(a3),a4
	move.l	ri_BitMap(a4),a4
	mulu.w	di_Bytes(a2),d7
	neg.w	d7
	add.w	bm_BytesPerRow(a4),d7
	move.l	#BPL1MOD,(a0)+
	move.w	d7,(a0)+
	clr.w	(a0)+
	move.l	#BPL1PTX,(a0)+
	move.l	a0,sh_Address(a5)
	exg	a0,a3
	bsr	AddressOf
	exg	a0,a3
	move.l	d0,(a0)+
	; A colour for each byte, or a word that is one; the border black; and lines sent twice for the low modes.
	move.w	#$5020,d0
	cmp.w	#2,di_Bytes(a2)
	bne	.bytes
	move.w	#$2020,d0
.bytes:	or.w	mo_Clock(a1),d0
	move.l	#$9201<<16,d1
	tst.w	di_Low(a2)
	beq	.once
	or.w	#$8100,d0
	move.l	#$1201<<16,d1
.once:	move.l	#BPLCON3,(a0)+
	clr.w	(a0)+
	move.w	d0,(a0)+
	move.l	#BPLCON0,(a0)+
	move.l	d1,(a0)+
	; The 256 colours, by one move that fills them all.
	move.l	#(255<<16)|COLORNW,(a0)+
	move.l	a0,sh_Colours(a5)
	move.w	#255,d0
.clear:	clr.l	(a0)+
	dbra	d0,.clear
	movem.l	(sp)+,d0-d7/a1-a5
	rts
.places: move.w	d4,-(sp)
	lsr.w	#2,d4
	btst	#1,1(sp)
	beq	.even
	or.w	#$8000,d4
.even:	addq.l	#2,sp
	rts

; The beam, by the table at a5 and with BEAMCON0 to be d0. The registers are let go first, and until they're held again
; nothing may interrupt: 3.1's own servers write them for a television, and mustn't be heard.
Monitor: movem.l	d0/a6,-(sp)
	move.l	G_EXEC(a6),a6
	jsr	-120(a6)		; Disable
	move.w	#$0010,BEAMCON0(a4)
	moveq	#0,d0
	move.w	(a5),d0
	move.l	d0,HTOTALX(a4)
	move.w	mo_HSync(a5),d0
	move.l	d0,HSSTRTX(a4)
	move.w	mo_HSync+2(a5),d0
	move.l	d0,HSSTOPX(a4)
	move.w	mo_HBlank(a5),d0
	move.l	d0,HBSTRTX(a4)
	move.w	mo_HBlank+2(a5),d0
	move.l	d0,HBSTOPX(a4)
	move.w	mo_VTotal(a5),VTOTAL(a4)
	move.w	mo_VBlank(a5),VBSTRT(a4)
	move.w	mo_VBlank+2(a5),VBSTOP(a4)
	move.w	mo_VSync(a5),VSSTRT(a4)
	move.w	mo_VSync+2(a5),VSSTOP(a4)
	move.l	(sp),d0
	move.w	d0,BEAMCON0(a4)
	jsr	-126(a6)		; Enable
	movem.l	(sp)+,d0/a6
	rts
; As the machine starts.
Pal:	dc.w	907,$48,$8C,32,174,312,0,25,3,6
Ntsc:	dc.w	909,$48,$8C,32,174,262,0,20,3,6

; Back to a television's frames and 3.1's own lists.
Television:
	movem.l	d2/a0-a1/a4-a5,-(sp)
	jsr	-WaitTOF(a6)
	clr.l	G_VP(a6)
	clr.l	G_VIEW(a6)
	clr.w	G_FINE(a6)
	bsr	Forget
	lea	$DFF000,a4
	move.w	#$01A0,DMACON(a4)
	lea	Pal(pc),a5
	move.w	#$0430,d2
	move.w	VPOSR(a4),d0
	btst	#12,d0
	beq	.pal
	lea	Ntsc(pc),a5
	move.w	#$0C10,d2
.pal:	move.w	d2,d0
	bsr	Monitor
	clr.w	BPLCON0(a4)
	clr.w	BPLCON3(a4)
	move.w	#$0011,BPLCON4(a4)
	move.l	GB_copinit(a6),COP1LCX(a4)
	move.w	d0,COPJMP1(a4)		; or it'd go on with the old list, in the new one's form
	move.w	#$83A0,DMACON(a4)
	movem.l	(sp)+,d2/a0-a1/a4-a5
	rts

; ==== Colours. ====
NLoadRGB4:
	move.l	a0,-(sp)
	CALLOLD	LoadRGB4
	move.l	(sp)+,a0
	bra	SyncAll
NLoadRGB32:
	move.l	a0,-(sp)
	CALLOLD	LoadRGB32
	move.l	(sp)+,a0
	bra	SyncAll
NSetRGB4:
	movem.l	d0/a0,-(sp)
	CALLOLD	SetRGB4
	movem.l	(sp)+,d0/a0
	bra	SyncOne
NSetRGB32:
	movem.l	d0/a0,-(sp)
	CALLOLD	SetRGB32
	movem.l	(sp)+,d0/a0
SyncOne: moveq	#1,d1
	bra	Sync
; These two are given a colour table, which knows its viewport.
NObtainPen:
	move.l	a0,-(sp)
	CALLOLD	ObtainPen
	move.l	(sp)+,a0
	move.l	d0,-(sp)
	bmi	.none			; there wasn't one
	move.l	20(a0),a0
	bsr	SyncOne
.none:	move.l	(sp)+,d0
	rts
NObtainBestPenA:
	move.l	a0,-(sp)
	CALLOLD	ObtainBestPenA
SyncTable:
	move.l	(sp)+,a0
	move.l	20(a0),a0
	move.l	d0,-(sp)
	bsr	SyncAll
	move.l	(sp)+,d0
	rts

; The colours of the viewport at a0, d1 of them from d0 on, if it's ours: to the copper's list if it's shown, and to the
; chips at once if it has the display to itself; and to its bitmap's table of pens.
SyncAll: moveq	#0,d0
	move.l	#256,d1
Sync:	movem.l	d2-d5/a2-a5,-(sp)
	move.l	d0,d2
	move.l	d1,d3
	bsr	OurPort
	bne	.theirs
	move.l	a0,a2
	move.l	a1,a3
	move.l	vp_ColorMap(a2),d0
	beq	.end
	move.l	d0,a4
	moveq	#0,d0			; no more than it has
	move.w	2(a4),d0
	sub.l	d2,d0
	ble	.end
	cmp.l	d0,d3
	bls	.enough
	move.l	d0,d3
.enough: move.l	a6,-(sp)
	move.l	G_EXEC(a6),a6
	jsr	Forbid(a6)
	move.l	(sp)+,a6
	move.l	a4,a0
	move.l	d2,d0
	move.l	d3,d1
	lea	G_PAL(a6),a1
	jsr	-GetRGB32(a6)
	PENS	a3,a4
	move.l	a2,a0
	sub.l	a2,a2
	bsr	RecordOf
	bne	.unseen
	move.l	sh_Colours(a1),a2
	lea	(a2,d2.w*4),a2
.unseen: lea	G_PAL(a6),a1
	lea	$DFF000+COLORNW,a5
	lea	(a5,d2.w*4),a5
	st	pn_Dirty(a4)
	lea	(a4,d2.w*2),a4
.next:	moveq	#0,d0
	move.b	(a1),d0
	swap	d0
	move.b	4(a1),d1
	lsl.w	#8,d1
	move.b	8(a1),d1
	move.w	d1,d0
	lea	12(a1),a1
	move.l	a2,d1
	beq	.hidden
	move.l	d0,(a2)+
	cmp.w	#1,G_COUNTED(a6)
	bne	.hidden
	move.l	d0,(a5)+
.hidden:
	bsr	Fifteen
	move.w	d0,(a4)+
	subq.l	#1,d3
	bne	.next
	move.l	a6,-(sp)
	move.l	G_EXEC(a6),a6
	jsr	Permit(a6)
	move.l	(sp)+,a6
.end:	movem.l	(sp)+,d2-d5/a2-a5
	rts
.theirs: movem.l	(sp)+,d2-d5/a2-a5
	bra	Changed
; 24 bits of colour in d0 as the 15 of a chunky pixel. d1 is lost.
Fifteen: move.l	d0,d1
	lsr.l	#3,d0
	and.w	#$1F,d0
	lsr.l	#6,d1
	and.w	#$3E0,d1
	or.w	d1,d0
	swap	d0			; red, already five bits
	lsl.w	#8,d0
	lsl.w	#2,d0
	move.w	d0,d1
	swap	d0
	or.w	d1,d0
	and.l	#$7FFF,d0
	rts

; ==== The pointer. ====
; An old sprite's place has too few bits for these screens, so it's a new one, of longwords, made from the old one's
; picture whenever that's moved or changed.
; Where it is is counted from its viewport's corner, which moves when a screen is pulled down while the pointer needn't:
; so it's kept as it is in the display.
NMoveSprite:
	tst.w	10(a1)
	bne	.placed
	movem.l	d0-d1/a0,-(sp)
	move.l	a0,-(sp)
	tst.l	(sp)+
	beq	.whole
	add.w	vp_DxOffset(a0),d0
	add.w	vp_DyOffset(a0),d1
.whole:	movem.w	d0-d1,G_WHERE(a6)
	movem.l	(sp)+,d0-d1/a0
.placed:
	tst.l	G_VP(a6)
	bne	.new
	tst.w	10(a1)			; remembered for when there's one
	bne	.old
	move.l	a1,G_POINTER(a6)
	bra	.old
.new:
	movem.l	d0-d1/a0-a1,-(sp)
	move.l	a0,d1
	beq	.shown			; no viewport means the one that's there
	bsr	OurPort
.shown:	movem.l	(sp)+,d0-d1/a0-a1
	beq	.ours
.old:	OLD	MoveSprite
.ours:	tst.w	10(a1)			; only the first is made anew
	bne	.end
	move.w	d0,6(a1)
	move.w	d1,8(a1)
	move.l	a1,G_POINTER(a6)
	bra	PutPointer
.end:	rts

; Changing its picture moves it too, in 3.1, but a simple one's only pointed to.
NChangeSprite:
	movem.l	a1-a2,-(sp)
	CALLOLD	ChangeSprite
	movem.l	(sp)+,a1-a2
	tst.w	10(a1)
	bne	.end
	move.l	a1,G_POINTER(a6)
	tst.l	G_VP(a6)
	bne	PutPointer
.end:	rts

; The sprite at a1, made into the one the screen of ours has.
PutPointer:
	movem.l	d2-d6/a2-a3,-(sp)
	move.l	(a1),d0
	beq	.end
	move.l	d0,a3
	move.l	a1,a2
	move.l	G_VP(a6),a0
	move.l	a2,-(sp)
	bsr	ModeOfPort
	move.w	di_Low(a2),d6
	move.l	di_Monitor(a2),a0
	move.l	(sp)+,a2
	move.w	mo_Left(a0),d2
	move.w	mo_Top(a0),d3
	move.w	G_WHERE(a6),d0
	move.l	#$10000,d5		; its pixels are as fine as the screen's
	tst.w	d6
	beq	.fine
	add.w	d0,d0
	lsr.w	#1,d3
	moveq	#0,d5
.fine:	add.w	d0,d2
	bpl	.across
	moveq	#0,d2
.across: add.w	G_WHERE+2(a6),d3
	bpl	.down
	moveq	#0,d3
.down:	move.w	4(a2),d4
	cmp.w	#64,d4
	bls	.high
	moveq	#64,d4
.high:	move.w	mo_VTotal(a0),d0	; it has to end before the frame does, or it'd go on into the next
	tst.w	d6
	beq	.lines
	lsr.w	#1,d0
.lines:	subq.w	#1,d0
	sub.w	d3,d0
	bpl	.room
	moveq	#0,d0
.room:	cmp.w	d0,d4
	bls	.fits
	move.w	d0,d4
.fits:	move.l	G_SPRITE(a6),a0
	move.w	d3,d0
	swap	d0
	move.w	d3,d0
	add.w	d4,d0
	move.l	d0,(a0)+
	and.l	#$7FF,d2
	or.l	d5,d2
	move.l	d2,(a0)+
	addq.l	#4,a3
	bra	.rows
.row:	move.w	(a3)+,(a0)+
	clr.w	(a0)+
	move.w	(a3)+,(a0)+
	clr.w	(a0)+
.rows:	dbra	d4,.row
	clr.l	(a0)+
	clr.l	(a0)+
.end:	movem.l	(sp)+,d2-d6/a2-a3
	rts
