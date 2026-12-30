; ==== Arrays of pixels. ====
; How one's pixels are written: a byte, its pen; three, of red, green and blue; four, with one before them that isn't
; looked at; or a word, with five bits of each.
A_PENS	EQU	0
A_RGB	EQU	1
A_ARGB	EQU	2
A_WORDS	EQU	3
; The RastPort at a0, from d0 and d1 to d2 and d3, and the array at a2, d4 bytes from row to row.
ARRAY	MACRO
	move.l	a0,a1
	JOB
	move.w	#\1,J_FORM(a5)
	move.w	#\2,J_READ(a5)
	ENDM

NReadPixelLine8:
	FOROURS	ReadPixelLine8,a0
	ARRAY	A_PENS,1
	bra	OneLine
NWritePixelLine8:
	FOROURS	WritePixelLine8,a0
	ARRAY	A_PENS,0
; d2 is how many.
OneLine: move.w	d1,J_Y1(a5)
	add.w	d0,d2
	subq.w	#1,d2
	move.w	d2,J_X1(a5)
	moveq	#0,d4
	bra	DoArray
NReadPixelArray8:
	FOROURS	ReadPixelArray8,a0
	ARRAY	A_PENS,1
	bra	EvenRows
NWritePixelArray8:
	FOROURS	WritePixelArray8,a0
	ARRAY	A_PENS,0
; Rows are sixteens of bytes, whatever's in them.
EvenRows: move.w d2,d4
	sub.w	d0,d4
	add.w	#16,d4
	and.w	#$FFF0,d4
	bra	DoArray
NWriteChunkyPixels:
	FOROURS	WriteChunkyPixels,a0
	ARRAY	A_PENS,0
	bra	DoArray

; ---- The new ones: a0 the RastPort, d0 to d3 the corners, a2 the array and d4 its bytes from row to row. The answer
; is how many pixels, or 0 if the RastPort isn't on a bitmap that this can be done to.
NReadChunkyPixels:
	OURS	rp_BitMap(a0)
	bne	OneByOne
	ARRAY	A_PENS,1
	bra	DoArray
; From planes, as slowly as that is.
OneByOne:
	movem.l	d2-d7/a2-a4,-(sp)
	move.l	a0,a3
	move.w	d0,d5
	move.w	d1,d6
.row:	move.l	a2,a4
	move.w	d5,d7
.pixel:	move.l	a3,a1
	move.w	d7,d0
	move.w	d6,d1
	jsr	-ReadPixel(a6)
	move.b	d0,(a4)+
	addq.w	#1,d7
	cmp.w	d2,d7
	ble	.pixel
	add.l	d4,a2
	addq.w	#1,d6
	cmp.w	d3,d6
	ble	.row
	movem.l	(sp)+,d2-d7/a2-a4
	moveq	#1,d0
	rts
; And these have how the array's written in d5: 0 three bytes to a pixel, 1 four, and 2 a word.
NWriteRGBPixels:
	OURS	rp_BitMap(a0)
	bne	NotOurs
	ARRAY	0,0
	bra	Colouring
NReadRGBPixels:
	OURS	rp_BitMap(a0)
	bne	NotOurs
	ARRAY	0,1
Colouring:
	addq.w	#1,d5
	move.w	d5,J_FORM(a5)
	cmp.w	#A_WORDS,d5
	bls	DoArray
	moveq	#0,d0
	ENDJOB
NotOurs: moveq	#0,d0
	rts
; FillRGB: d4 is $00RRGGBB.
NFillRGB:
	OURS	rp_BitMap(a0)
	bne	NotOurs
	move.l	a0,a1
	JOB
	bsr	Pens
	move.l	d4,d0
	bsr	Fifteen
	move.l	rp_BitMap(a2),a0
	btst	#1,bm_Pad+1(a0)
	bne	.word
	bsr	PenOf
	bsr	Pen
	bra	.have
.word:	move.w	d0,d1
	swap	d0
	move.w	d1,d0
.have:	move.l	d0,J_FG(a5)
	clr.w	J_KIND(a5)
	PIECES	FillPiece
	moveq	#1,d0
	ENDJOB
; LockChunky: a0 a bitmap, a1 five longwords to be filled: its first pixel, the bytes from row to row, its width, its
; height, and the bytes to a pixel. The answer's its first pixel too, or 0 if it's no bitmap of ours. The blitter's
; done with it, and until UnlockChunky nothing else has it.
NLockChunky:
	OURS	a0
	bne	NotOurs
	movem.l	a0-a1,-(sp)
	jsr	-OwnBlitter(a6)
	jsr	-WaitBlit(a6)
	movem.l	(sp)+,a0-a1
	move.l	bm_Planes(a0),(a1)+
	moveq	#0,d0
	move.w	bm_BytesPerRow(a0),d0
	move.l	d0,(a1)+
	btst	#1,bm_Pad+1(a0)
	beq	.bytes
	lsr.l	#1,d0
.bytes:	move.l	d0,(a1)+
	move.w	bm_Rows(a0),d0
	move.l	d0,(a1)+
	moveq	#3,d0
	and.w	bm_Pad(a0),d0
	move.l	d0,(a1)
	move.l	bm_Planes(a0),d0
	rts
NUnlockChunky:
	OURS	a0
	bne	NotOurs
	jsr	-DisownBlitter(a6)
	rts

DoArray: move.l	a2,J_SRC(a5)
	ext.l	d4
	move.l	d4,J_MOD(a5)
	PIECES	ArrayPiece
	movem.w	J_X0(a5),d0-d3
	sub.w	d0,d2
	addq.w	#1,d2
	sub.w	d1,d3
	addq.w	#1,d3
	move.w	d2,d0
	mulu.w	d3,d0
	ENDJOB

ArrayPiece:
	move.l	J_SRC(a5),a3
	ext.l	d5
	muls.l	J_MOD(a5),d5
	add.l	d5,a3
	move.w	J_FORM(a5),d5
	move.b	.sizes(pc,d5.w),d5
	mulu.w	d5,d4
	add.l	d4,a3			; its first pixel in the array
	bsr	Place
	movem.l	a0-a1,-(sp)
	jsr	-WaitBlit(a6)
	movem.l	(sp)+,a0-a1
	subq.w	#1,d2
	subq.w	#1,d3
	PENS	a0,a4
	moveq	#3,d7			; which way, and what it's to or from
	and.w	bm_Pad(a0),d7
	subq.w	#1,d7
	tst.w	J_READ(a5)
	beq	.write
	addq.w	#2,d7
.write:	add.w	d7,d7
	add.w	d7,d7
	move.w	J_FORM(a5),d6
	beq	.row
	moveq	#4*4,d7			; all colours are done one way, by asking each time
.row:	movem.l	d2/a1/a3,-(sp)
	jmp	.ways(pc,d7.w)
.ways:	bra.w	.pens8
	bra.w	.pens16
	bra.w	.read8
	bra.w	.read16
	bra.w	.colours
.sizes:	dc.b	1,3,4,2
.next:	movem.l	(sp)+,d2/a1/a3
	add.w	bm_BytesPerRow(a0),a1
	add.l	J_MOD(a5),a3
	dbra	d3,.row
	rts
	; To where a longword begins first: the screen's memory takes twice as long to write across two.
.pens8:	addq.w	#1,d2
	move.l	a1,d0
	neg.w	d0
	and.w	#3,d0
	cmp.w	d2,d0
	bls	.least
	move.w	d2,d0
.least:	sub.w	d0,d2
	bra	.lead
.leads:	move.b	(a3)+,(a1)+
.lead:	dbra	d0,.leads
	move.w	d2,d0
	lsr.w	#4,d0
	bra	.four
.longs:	move.l	(a3)+,(a1)+
	move.l	(a3)+,(a1)+
	move.l	(a3)+,(a1)+
	move.l	(a3)+,(a1)+
.four:	dbra	d0,.longs
	and.w	#15,d2
	bra	.last
.last:	subq.w	#4,d2
	bmi	.few
	move.l	(a3)+,(a1)+
	bra	.last
.few:	addq.w	#4,d2
	bra	.ends
.end:	move.b	(a3)+,(a1)+
.ends:	dbra	d2,.end
	bra	.next
.read8:	addq.w	#1,d2
	move.w	d2,d0
	lsr.w	#2,d0
	bra	.rfour
.rlongs: move.l	(a1)+,(a3)+
.rfour:	dbra	d0,.rlongs
	and.w	#3,d2
	bra	.rlast
.rbytes: move.b	(a1)+,(a3)+
.rlast:	dbra	d2,.rbytes
	bra	.next
.pens16: moveq	#0,d0
	addq.w	#1,d2
	move.l	a1,d1
	btst	#1,d1
	beq	.evens
	move.b	(a3)+,d0
	move.w	(a4,d0.w*2),(a1)+
	subq.w	#1,d2
.evens:	move.w	d2,d5
	lsr.w	#1,d5
	bra	.pair
.pairs:	move.b	(a3)+,d0
	move.w	(a4,d0.w*2),d1
	swap	d1
	move.b	(a3)+,d0
	move.w	(a4,d0.w*2),d1
	move.l	d1,(a1)+
.pair:	dbra	d5,.pairs
	btst	#0,d2
	beq	.next
	move.b	(a3)+,d0
	move.w	(a4,d0.w*2),(a1)+
	bra	.next
.read16: move.w	(a1)+,d0
	bsr	PenOf
	move.b	d0,(a3)+
	dbra	d2,.read16
	bra	.next
.colours:
	tst.w	J_READ(a5)
	bne	.out
.in:	moveq	#0,d0
	cmp.w	#A_WORDS,d6
	bne	.guns
	move.w	(a3)+,d0
	and.w	#$7FFF,d0
	bra	.have
.guns:	cmp.w	#A_RGB,d6
	beq	.three
	addq.l	#1,a3
.three:	move.b	(a3)+,d0
	swap	d0
	move.b	(a3)+,d1
	lsl.w	#8,d1
	move.b	(a3)+,d1
	move.w	d1,d0
	bsr	Fifteen
.have:	btst	#1,bm_Pad+1(a0)
	bne	.word
	bsr	PenOf
	move.b	d0,(a1)+
	dbra	d2,.in
	bra	.next
.word:	move.w	d0,(a1)+
	dbra	d2,.in
	bra	.next
.out:	btst	#1,bm_Pad+1(a0)
	bne	.from
	moveq	#0,d0
	move.b	(a1)+,d0
	move.w	(a4,d0.w*2),d0
	bra	.got
.from:	move.w	(a1)+,d0
.got:	cmp.w	#A_WORDS,d6
	bne	.apart
	move.w	d0,(a3)+
	dbra	d2,.out
	bra	.next
.apart:	cmp.w	#A_RGB,d6
	beq	.red
	clr.b	(a3)+
.red:	move.w	d0,d1
	lsr.w	#7,d1
	bsr	.gun
	move.w	d0,d1
	lsr.w	#2,d1
	bsr	.gun
	move.w	d0,d1
	lsl.w	#3,d1
	bsr	.gun
	dbra	d2,.out
	bra	.next
.gun:	and.w	#$F8,d1			; five bits as eight
	move.w	d1,d4
	lsr.w	#5,d4
	or.w	d4,d1
	move.b	d1,(a3)+
	rts

; ==== Bitmap to bitmap. ====
; a0 from, d0 and d1 where in it, a1 to, d2 and d3 where, d4 by d5 of them, d6 the minterm and d7 the planes. If they
; have pixels alike the AAA blitter does it. If not it's done by the processor, as pens, a row at a time.
NBltBitMap:
	OURS	a1
	beq	.ours
	OURS	a0
	beq	Unlike
	OLD	BltBitMap
.ours:	tst.w	d4
	ble	.none
	tst.w	d5
	ble	.none
	; Nothing's read if what's written doesn't depend on it.
	movem.l	d0-d1,-(sp)
	move.w	d6,d0
	lsr.w	#2,d0
	move.w	d6,d1
	eor.w	d0,d1
	and.w	#$30,d1
	bne	.reads
	movem.l	(sp)+,d0-d1
	btst	#1,bm_Pad+1(a1)
	beq	.same
	move.w	d6,d0			; all noughts or all ones are a pen, whose colour needn't be black or white:
	and.w	#$F0,d0			; layers clear what's behind a window so
	beq	.pen
	cmp.w	#$F0,d0
	beq	.pen
.same:	move.l	a1,a0
	move.w	d2,d0
	move.w	d3,d1
	bra	.alike
.pen:	movem.l	d2-d4/a2,-(sp)
	lea	-rp_SIZEOF(sp),sp
	move.l	sp,a2
	moveq	#rp_SIZEOF/4-1,d1
.clean:	clr.l	(a2)+
	dbra	d1,.clean
	move.l	a1,rp_BitMap(sp)
	st	rp_Mask(sp)
	move.w	d2,d1			; its right-hand side
	add.w	d4,d1
	subq.w	#1,d1
	tst.b	d0
	sne	d4			; pen 0, or 255
	move.w	d2,d0
	move.w	d1,d2
	move.w	d3,d1
	add.w	d5,d3
	subq.w	#1,d3
	move.l	sp,a1
	bsr	Solid
	lea	rp_SIZEOF(sp),sp
	movem.l	(sp)+,d2-d4/a2
	moveq	#8,d0
	rts
.reads:	movem.l	(sp)+,d0-d1
	OURS	a0
	bne	Unlike
	movem.l	d0-d1,-(sp)
	move.w	bm_Pad(a0),d0
	cmp.w	bm_Pad(a1),d0
	movem.l	(sp)+,d0-d1
	bne	Unlike
.alike:	movem.l	d2-d7/a2-a4,-(sp)
	move.l	a0,a3
	move.l	a1,a2
	movem.w	d0-d3,-(sp)
	jsr	-OwnBlitter(a6)
	jsr	-WaitBlit(a6)
	movem.w	(sp)+,d0-d3
	lea	$DFF000,a4
	; The planes, as each pixel's bits.
	and.l	#$FF,d7
	move.w	d7,a0
	lsl.w	#8,d7
	add.w	a0,d7
	move.w	d7,a0
	swap	d7
	move.w	a0,d7
	btst	#1,bm_Pad+1(a2)
	beq	.planes
	move.l	#$7FFF7FFF,d7
.planes: move.l	d7,BLTPMSKX(a4)
	; The minterm: A's the source and C what's there, and B doesn't matter.
	move.w	d6,d7
	and.l	#$C0,d6			; what's become of a source's ones, twice
	move.w	d6,a0
	lsr.w	#2,d6
	add.w	a0,d6
	and.w	#$30,d7			; and of its noughts
	move.w	d7,a0
	lsr.w	#2,d7
	add.w	a0,d7
	lsr.w	#2,d7
	or.w	d7,d6
	add.l	#$43000000+$D00,d6
	move.w	d6,d7
	lsr.w	#1,d7
	eor.w	d6,d7
	and.w	#$55,d7			; is C looked at?
	bne	.three
	and.w	#$FBFF,d6
.three:	btst	#1,bm_Pad+1(a2)
	beq	.size
	add.l	#$41000000,d6
.size:	; Backwards if it'd run over what it's still to read.
	move.l	bm_Planes(a3),d7
	cmp.l	bm_Planes(a2),d7
	bne	.forward
	cmp.w	d1,d3
	blt	.forward
	bgt	.backward
	cmp.w	d0,d2
	ble	.forward
.backward:
	add.w	#$7000,d6
	add.w	d4,d0
	subq.w	#1,d0
	add.w	d4,d2
	subq.w	#1,d2
	add.w	d5,d1
	subq.w	#1,d1
	add.w	d5,d3
	subq.w	#1,d3
	bra	.way
.forward:
	add.w	#$4000,d6
.way:	move.l	d6,-(sp)
	move.l	bm_Planes(a3),d6
	lsl.l	#3,d6
	move.l	d6,BLTASRCPTX(a4)
	swap	d0
	move.w	d1,d0
	move.l	d0,BLTAORGX(a4)
	exg	a2,a3
	bsr	Across
	exg	a2,a3
	move.l	d6,BLTASRCWDX(a4)
	move.w	d2,d0
	move.w	d3,d1
	bsr	ToD
	swap	d5
	move.w	d4,d5
	move.l	d5,BLTSIZEX(a4)
	move.l	(sp)+,BLTFUNCX(a4)
	jsr	-DisownBlitter(a6)
	movem.l	(sp)+,d2-d7/a2-a4
.none:	moveq	#8,d0
	rts

; Through a mask, a plane as wide as the source: 3.1's own does it in three goes, which only planes allow. All that's
; asked for in practice is the source itself, or that turned over.
NBltMaskBitMapRastPort:
	FOROURS	BltMaskBitMapRastPort,a1
	JOB
	move.l	a0,J_BM(a5)
	move.l	a2,J_SHAPE(a5)
	movem.w	d0-d1,J_SX(a5)
	bsr	Rectangle
	moveq	#-$40,d0		; $C0
	and.w	#$C0,d6
	bne	.asis
	moveq	#$30,d0
.asis:	move.w	d0,J_KIND(a5)
	move.l	J_RP(a5),a2
	move.b	rp_Mask(a2),d0
	move.w	d0,J_FORM(a5)
	PIECES	.piece
	ENDJOB
.piece:	move.l	a0,a1
	move.l	J_BM(a5),a0
	move.w	d2,d6
	move.w	d3,d7
	move.w	d0,d2
	move.w	d1,d3
	movem.w	J_SX(a5),d0-d1
	add.w	d4,d0
	add.w	d5,d1
	move.w	d6,d4
	move.w	d7,d5
	move.w	J_KIND(a5),d6
	move.w	J_FORM(a5),d7
	move.l	J_SHAPE(a5),a2
	bra	Through

; ---- By the processor.
	RSRESET
C_FROM	RS.L	1
C_TO	RS.L	1
C_SX	RS.W	1
C_SY	RS.W	1
C_DX	RS.W	1
C_DY	RS.W	1
C_W	RS.W	1
C_H	RS.W	1
C_PLANES RS.W	1
C_MANY	RS.W	1		; pixels in this piece of a row
C_MASK	RS.L	1
C_AND1	RS.L	1		; what's written is what's there, with one of these, turned over by one of those
C_AND0	RS.L	1
C_EOR1	RS.L	1
C_EOR0	RS.L	1
C_PENS	RS.B	64
C_THRU	RS.B	64
C_SIZE	RS.B	0
; As BltBitMap, and with a mask at a2 if that's not 0.
Unlike:	sub.l	a2,a2
Through: tst.w	d4
	ble	.no
	tst.w	d5
	bgt	.yes
.no:	moveq	#8,d0
	rts
.yes:	movem.l	d2-d7/a2-a5,-(sp)
	lea	-C_SIZE(sp),sp
	move.l	sp,a5
	move.l	a0,C_FROM(a5)
	move.l	a1,C_TO(a5)
	movem.w	d0-d5,C_SX(a5)
	move.w	d7,C_PLANES(a5)
	move.l	a2,C_MASK(a5)
	; The minterm's four upper bits: 7 and 6 for a source of one, with what's there one and nought, and 5 and 4 for
	; a source of nought.
	btst	#6,d6
	sne	d0
	extb.l	d0
	move.l	d0,C_EOR1(a5)
	btst	#7,d6
	sne	d1
	extb.l	d1
	eor.l	d1,d0
	move.l	d0,C_AND1(a5)
	btst	#4,d6
	sne	d0
	extb.l	d0
	move.l	d0,C_EOR0(a5)
	btst	#5,d6
	sne	d1
	extb.l	d1
	eor.l	d1,d0
	move.l	d0,C_AND0(a5)
	jsr	-WaitBlit(a6)
.row:	movem.w	C_SX(a5),d0-d5
	movem.w	d0/d2/d4,-(sp)
.piece:	moveq	#64,d4
	cmp.w	C_W(a5),d4
	ble	.full
	move.w	C_W(a5),d4
.full:	move.w	d4,C_MANY(a5)
	bsr	PensFrom
	moveq	#-1,d0
	lea	C_THRU(a5),a1
	moveq	#15,d1
.all:	move.l	d0,(a1)+
	dbra	d1,.all
	move.l	C_MASK(a5),d0
	beq	.unmasked
	bsr	MaskFrom
.unmasked:
	move.l	C_TO(a5),a0
	OURS	a0
	bne	.planes
	btst	#1,bm_Pad+1(a0)
	bne	.words
	bsr	ToBytes
	bra	.done
.words:	bsr	ToWords
	bra	.done
.planes: bsr	ToPlanes
.done:	moveq	#64,d0
	add.w	d0,C_SX(a5)
	add.w	d0,C_DX(a5)
	sub.w	d0,C_W(a5)
	bgt	.piece
	movem.w	(sp)+,d0/d2/d4
	move.w	d0,C_SX(a5)
	move.w	d2,C_DX(a5)
	move.w	d4,C_W(a5)
	addq.w	#1,C_SY(a5)
	addq.w	#1,C_DY(a5)
	subq.w	#1,C_H(a5)
	bgt	.row
	lea	C_SIZE(sp),sp
	movem.l	(sp)+,d2-d7/a2-a5
	moveq	#8,d0
	rts

; The pens of the next piece of a row of the source.
PensFrom:
	move.l	C_FROM(a5),a0
	move.w	C_SX(a5),d0
	move.w	C_SY(a5),d1
	lea	C_PENS(a5),a2
	OURS	a0
	bne	.planes
	bsr	Place
	move.w	C_MANY(a5),d2
	subq.w	#1,d2
	btst	#1,bm_Pad+1(a0)
	bne	.words
.byte:	move.b	(a1)+,(a2)+
	dbra	d2,.byte
	rts
.words:	move.w	(a1)+,d0
	bsr	PenOf
	move.b	d0,(a2)+
	dbra	d2,.words
	rts
.planes: moveq	#15,d2
	moveq	#0,d3
.clear:	move.l	d3,(a2)+
	dbra	d2,.clear
	mulu.w	bm_BytesPerRow(a0),d1
	move.l	d1,d5
	moveq	#0,d6
	move.b	bm_Depth(a0),d6
	cmp.w	#8,d6
	bls	.few
	moveq	#8,d6
.few:	lea	bm_Planes(a0),a3
	move.l	#$01010101,d7
	bra	.on
.plane:	move.l	(a3)+,d0
	beq	.empty			; a plane that isn't there is all noughts, and at -1 all ones
	moveq	#-1,d1
	cmp.l	d1,d0
	beq	.ones
	add.l	d5,d0
	move.l	d0,a1
	bsr	Spread
	bra	.empty
.ones:	lea	C_PENS(a5),a2
	moveq	#15,d2
.one:	or.l	d7,(a2)+
	dbra	d2,.one
.empty:	add.l	d7,d7
.on:	dbra	d6,.plane
	rts
; The bits at a1, from C_SX on, as d7 in each pen they're set for.
Spread:	lea	C_PENS(a5),a2
Spread2: lea	Nibbles(pc),a4
	move.w	C_SX(a5),d0
	ext.l	d0
	move.w	C_MANY(a5),d2
.more:	bfextu	(a1){d0:32},d1
	add.l	#32,d0
	moveq	#7,d3
.four:	rol.l	#4,d1
	moveq	#15,d4
	and.w	d1,d4
	move.l	(a4,d4.w*4),d4
	and.l	d7,d4
	or.l	d4,(a2)+
	dbra	d3,.four
	sub.w	#32,d2
	bgt	.more
	rts
; And the mask's, a byte of ones each.
MaskFrom:
	lea	C_THRU(a5),a2
	moveq	#15,d1
	moveq	#0,d2
.clear:	move.l	d2,(a2)+
	dbra	d1,.clear
	move.l	C_FROM(a5),a0
	move.w	C_SY(a5),d1
	move.w	bm_BytesPerRow(a0),d0
	OURS	a0
	bne	.planes
	btst	#1,bm_Pad+1(a0)	; a plane as wide as one of ours
	beq	.bytes
	lsr.w	#1,d0
.bytes:	lsr.w	#3,d0
.planes: mulu.w	d0,d1
	move.l	C_MASK(a5),a1
	add.l	d1,a1
	lea	C_THRU(a5),a2
	moveq	#-1,d7
	bra	Spread2

ToBytes: move.w	C_DX(a5),d0
	move.w	C_DY(a5),d1
	bsr	Place
	lea	C_PENS(a5),a2
	lea	C_THRU(a5),a3
	move.w	C_MANY(a5),d2
	subq.w	#1,d2
	move.w	C_PLANES(a5),d7
	move.l	C_AND1(a5),d5
	or.l	C_AND0(a5),d5
	bne	.logic
	tst.b	C_EOR1(a5)
	beq	.logic
	tst.b	C_EOR0(a5)
	bne	.logic
	; The source itself.
.copy:	move.b	(a2)+,d0
	move.b	(a1),d1
	eor.b	d1,d0
	and.b	(a3)+,d0
	and.b	d7,d0
	eor.b	d0,d1
	move.b	d1,(a1)+
	dbra	d2,.copy
	rts
.logic:	move.b	(a2)+,d0
	move.b	(a1),d1
	bsr	Logic
	eor.b	d1,d0
	and.b	(a3)+,d0
	and.b	d7,d0
	eor.b	d0,d1
	move.b	d1,(a1)+
	dbra	d2,.logic
	rts
; What becomes of d0 on d1: d0. d3 to d5 are lost.
Logic:	move.l	C_AND1(a5),d3		; where the source is one
	and.l	d1,d3
	move.l	C_EOR1(a5),d4
	eor.l	d4,d3
	move.l	C_AND0(a5),d4		; and where it isn't
	and.l	d1,d4
	move.l	C_EOR0(a5),d5
	eor.l	d5,d4
	and.l	d0,d3
	not.l	d0
	and.l	d4,d0
	or.l	d3,d0
	rts

ToWords: move.w	C_DX(a5),d0
	move.w	C_DY(a5),d1
	bsr	Place
	lea	C_PENS(a5),a2
	lea	C_THRU(a5),a3
	PENS	a0,a4
	move.w	C_MANY(a5),d2
	subq.w	#1,d2
.pixel:	moveq	#0,d0
	move.b	(a2)+,d0
	tst.b	(a3)+
	beq	.over
	move.w	(a4,d0.w*2),d0
	move.w	(a1),d1
	bsr	Logic
	and.w	#$7FFF,d0
	move.w	d0,(a1)+
	dbra	d2,.pixel
	rts
.over:	addq.l	#2,a1
	dbra	d2,.pixel
	rts

; Onto planes: thirty-two bits of each at a time, picked out of the pens.
ToPlanes:
	move.w	C_DY(a5),d5
	mulu.w	bm_BytesPerRow(a0),d5
	moveq	#0,d6
.plane:	cmp.b	bm_Depth(a0),d6
	bhs	.end
	cmp.w	#8,d6
	bhs	.end
	move.w	C_PLANES(a5),d0
	btst	d6,d0
	beq	.next
	move.l	bm_Planes(a0,d6.w*4),d0
	beq	.next
	moveq	#-1,d1
	cmp.l	d1,d0
	beq	.next
	add.l	d5,d0
	move.l	d0,a1
	movem.l	d5-d6,-(sp)
	move.w	C_DX(a5),d7
	ext.l	d7
	lea	C_PENS(a5),a2
	lea	C_THRU(a5),a3
	move.w	C_MANY(a5),d2
.more:	bsr	.gather			; the source's, in d0
	exg	a2,a3
	move.l	d0,-(sp)
	move.l	d6,-(sp)
	moveq	#0,d6
	bsr	.gather			; and the mask's
	move.l	(sp)+,d6
	exg	a2,a3
	move.l	d0,a4
	cmp.w	#32,d2
	bge	.wide
	moveq	#-1,d1			; no further than the end
	lsr.l	d2,d1
	not.l	d1
	and.l	d1,d0
	move.l	d0,a4
.wide:	move.l	(sp)+,d0
	bfextu	(a1){d7:32},d1
	bsr	Logic
	eor.l	d1,d0
	move.l	a4,d3
	and.l	d3,d0
	eor.l	d0,d1
	bfins	d1,(a1){d7:32}
	add.l	#32,d7
	sub.w	#32,d2
	bgt	.more
	movem.l	(sp)+,d5-d6
.next:	addq.w	#1,d6
	bra	.plane
.end:	rts
; Bit d6 of each of the thirty-two bytes at a2: d0. Four are brought together by a multiplication.
.gather: moveq	#0,d0
	moveq	#7,d3
.four:	move.l	(a2)+,d1
	lsr.l	d6,d1
	and.l	#$01010101,d1
	mulu.l	#$01020408,d1
	rol.l	#8,d1
	and.w	#15,d1
	lsl.l	#4,d0
	or.b	d1,d0
	dbra	d3,.four
	rts
