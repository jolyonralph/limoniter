; ==== Drawing in a RastPort. ====
; Everything drawn is a rectangle, solid or with a shape of one bit to a pixel or a picture in it. It's cut into the
; pieces that can be seen, and those kept behind other windows, by EachPiece; what it calls does one piece in one
; bitmap, with nothing left to clip.

; A job, at a5 while it's done.
	RSRESET
J_DO	RS.L	1		; does a piece: a0 its bitmap, d0 and d1 where, d2 and d3 how wide and high, d4 and d5 how
				; far it is into the whole. It may change anything but a5 to a7.
J_RP	RS.L	1
J_X0	RS.W	1		; the whole, in the RastPort's own places, its ends in it
J_Y0	RS.W	1
J_X1	RS.W	1
J_Y1	RS.W	1
J_OX	RS.W	1		; what makes them the screen's
J_OY	RS.W	1
J_DX	RS.W	1		; and that a bitmap's
J_DY	RS.W	1
J_FG	RS.L	1		; colours: what each pixel is, as often as a longword holds it
J_BG	RS.L	1
J_MASK	RS.L	1		; the bits that may change
J_KIND	RS.W	1		; 0 leaves what's behind, 1 puts BG there, and 2 turns over what's drawn on
J_SRC	RS.L	1		; a shape's first byte, or none, and the bytes from row to row
J_MOD	RS.L	1
J_SX	RS.W	1		; and how many bits in it begins
J_SY	RS.W	1
J_PAT	RS.L	1		; or a pattern sixteen bits wide, and its lines, less one
J_HIGH	RS.W	1
J_MANY	RS.W	1		; and whether it's in colours
J_SHAPE	RS.L	1		; a mask over that, or none, and its bytes from row to row
J_SHMOD	RS.L	1
J_BM	RS.L	1		; a bitmap to copy to
J_FORM	RS.W	1		; how an array's pixels are written, and which way they go
J_READ	RS.W	1
J_RESULT RS.L	1
J_NOT	RS.L	1		; the bits a shape's or a pattern's are turned over with
J_XOR	RS.L	1		; FG and BG's difference
J_BIT	RS.L	1		; as a row's expanded: where in the shape and the mask
J_MBIT	RS.L	1
J_ROWS	RS.W	1
J_LEFT	RS.W	1
J_LINE	RS.W	4		; a line's two ends
J_DOTS	RS.L	1
J_FIRST	RS.L	1		; the pixels of a row's first longword that are in it, and that or all, by turns
J_HEAD	RS.L	1
J_TABLE	RS.L	16		; what each four pixels of eight bits are, or each two of sixteen
J_ROW	RS.L	2		; a pattern's row, as if it were a shape's
J_WIDTH	RS.L	1
J_AT	RS.W	4		; a pattern's piece in its bitmap: where, how wide and how high
J_STEP	RS.L	1		; the screen's bytes from row to row
J_SIZE	RS.B	0

; Calls (J_DO) for each piece. a6 GfxBase; everything's kept but d0, d1, a0 and a1.
EachPiece:
	movem.l	d2-d7/a2-a4,-(sp)
	move.l	J_RP(a5),a2
	move.l	(a2),d0
	bne	.layer
	clr.l	J_OX(a5)
	clr.l	J_DX(a5)
	movem.w	J_X0(a5),d0-d3
	move.l	rp_BitMap(a2),a0
	bsr	Piece
	bra	.end
.layer:	move.l	d0,a3
	exg	a3,a5
	jsr	-LockLayerRom(a6)
	exg	a3,a5
	move.w	lr_MinX(a3),d0
	sub.w	lr_ScrollX(a3),d0
	move.w	d0,J_OX(a5)
	move.w	lr_MinX+2(a3),d0
	sub.w	lr_ScrollX+2(a3),d0
	move.w	d0,J_OY(a5)
	move.l	lr_ClipRect(a3),d7
.rect:	tst.l	d7
	beq	.unlock
	move.l	d7,a4
	move.l	(a4),d7
	movem.w	J_X0(a5),d0-d3
	add.w	J_OX(a5),d0
	add.w	J_OY(a5),d1
	add.w	J_OX(a5),d2
	add.w	J_OY(a5),d3
	cmp.w	cr_MinX(a4),d0
	bge	.left
	move.w	cr_MinX(a4),d0
.left:	cmp.w	cr_MinX+2(a4),d1
	bge	.top
	move.w	cr_MinX+2(a4),d1
.top:	cmp.w	cr_MinX+4(a4),d2
	ble	.right
	move.w	cr_MinX+4(a4),d2
.right:	cmp.w	cr_MinX+6(a4),d3
	ble	.bottom
	move.w	cr_MinX+6(a4),d3
.bottom: cmp.w	d0,d2
	blt	.rect
	cmp.w	d1,d3
	blt	.rect
	clr.l	J_DX(a5)
	move.l	rp_BitMap(a2),a0
	tst.l	cr_lobs(a4)
	beq	.seen
	; Behind another window: kept in a bitmap of its own, as far into its first word as it was on the screen.
	move.l	cr_BitMap(a4),d4
	beq	.rect
	move.l	d4,a0
	btst	#2,31(a3)		; but a super bitmap has all the window
	bne	.super
	move.w	cr_MinX(a4),d4
	moveq	#15,d5
	and.w	d4,d5
	sub.w	d4,d5
	move.w	d5,J_DX(a5)
	move.w	cr_MinX+2(a4),d5
	neg.w	d5
	move.w	d5,J_DY(a5)
	bra	.seen
.super:	move.w	J_OX(a5),d5
	neg.w	d5
	move.w	d5,J_DX(a5)
	move.w	J_OY(a5),d5
	neg.w	d5
	move.w	d5,J_DY(a5)
.seen:	movem.l	d7/a2-a3,-(sp)
	bsr	Piece
	movem.l	(sp)+,d7/a2-a3
	bra	.rect
.unlock: exg	a3,a5
	jsr	-UnlockLayerRom(a6)
	exg	a3,a5
.end:	movem.l	(sp)+,d2-d7/a2-a4
	rts

; d0 to d3 on the screen, for the bitmap at a0: no further than its edges.
Piece:	move.l	a0,d4
	beq	.none
	OURS	a0
	bne	.none			; what a window keeps in planes can't be drawn on from here
	add.w	J_DX(a5),d0
	add.w	J_DY(a5),d1
	add.w	J_DX(a5),d2
	add.w	J_DY(a5),d3
	tst.w	d0
	bpl	.left
	moveq	#0,d0
.left:	tst.w	d1
	bpl	.top
	moveq	#0,d1
.top:	move.w	bm_BytesPerRow(a0),d4
	btst	#1,bm_Pad+1(a0)
	beq	.bytes
	lsr.w	#1,d4
.bytes:	cmp.w	d4,d2
	blt	.right
	move.w	d4,d2
	subq.w	#1,d2
.right:	cmp.w	bm_Rows(a0),d3
	blt	.bottom
	move.w	bm_Rows(a0),d3
	subq.w	#1,d3
.bottom: sub.w	d0,d2
	bmi	.none
	sub.w	d1,d3
	bmi	.none
	addq.w	#1,d2
	addq.w	#1,d3
	move.w	d0,d4
	sub.w	J_DX(a5),d4
	sub.w	J_OX(a5),d4
	sub.w	J_X0(a5),d4
	move.w	d1,d5
	sub.w	J_DY(a5),d5
	sub.w	J_OY(a5),d5
	sub.w	J_Y0(a5),d5
	move.l	J_DO(a5),-(sp)
.none:	rts

; A job's room on the stack, and what's common to them: a1 the RastPort, d0 to d3 the rectangle.
JOB	MACRO
	movem.l	d2-d7/a2-a5,-(sp)
	lea	-J_SIZE(sp),sp
	move.l	sp,a5
	move.l	a1,J_RP(a5)
	movem.w	d0-d3,J_X0(a5)
	ENDM
ENDJOB	MACRO
	lea	J_SIZE(sp),sp
	movem.l	(sp)+,d2-d7/a2-a5
	rts
	ENDM

; What the pen d0 is in the bitmap at a0, as often as a longword holds it. a0's kept.
Pen:	and.l	#$FF,d0
	btst	#1,bm_Pad+1(a0)
	beq	.byte
	PENS	a0,a1
	move.w	(a1,d0.w*2),d0
	move.w	d0,d1
	swap	d0
	move.w	d1,d0
	rts
.byte:	move.b	d0,d1
	lsl.w	#8,d0
	move.b	d1,d0
	move.w	d0,d1
	swap	d0
	move.w	d1,d0
	rts

; The RastPort's pens, mask and way of drawing, into the job. JAM2 is 1 of its DrawMode, COMPLEMENT 2, INVERSVID 4.
Pens:	move.l	J_RP(a5),a2
	move.l	rp_BitMap(a2),a0
	move.b	rp_FgPen(a2),d0
	bsr	Pen
	move.l	d0,J_FG(a5)
	move.b	rp_BgPen(a2),d0
	bsr	Pen
	move.l	d0,J_BG(a5)
	moveq	#-1,d0
	btst	#1,bm_Pad+1(a0)
	bne	.all
	move.b	rp_Mask(a2),d0
	bsr	Pen
.all:	move.l	d0,J_MASK(a5)
	move.l	J_FG(a5),d0
	move.l	J_BG(a5),d1
	eor.l	d1,d0
	move.l	d0,J_XOR(a5)
	moveq	#3,d0
	and.b	rp_DrawMode(a2),d0
	cmp.w	#3,d0
	bne	.kind
	moveq	#2,d0
.kind:	move.w	d0,J_KIND(a5)
	cmp.w	#2,d0
	bne	.end
	btst	#1,bm_Pad+1(a0)
	beq	.end
	and.l	#$7FFF7FFF,J_MASK(a5)
.end:	rts

; ---- A solid piece, by the blitter unless it's too small to be worth telling it.
FillPiece:
	move.w	d2,d6
	mulu.w	d3,d6
	cmp.l	#40,d6
	bls	FillSmall
	move.l	a0,a2
	movem.w	d0-d3,-(sp)
	jsr	-OwnBlitter(a6)
	jsr	-WaitBlit(a6)
	movem.w	(sp)+,d0-d3
	lea	$DFF000,a4
	move.l	J_MASK(a5),BLTPMSKX(a4)
	move.l	J_FG(a5),BLTADATX(a4)
	cmp.w	#2,J_KIND(a5)
	bne	.colour
	move.l	#-1,BLTADATX(a4)
.colour: bsr	ToD
	move.w	d3,d6
	swap	d6
	move.w	d2,d6
	move.l	d6,BLTSIZEX(a4)
	move.l	#$43002000+$800+$F0,d6	; D is what A always is
	cmp.w	#2,J_KIND(a5)
	bne	.kind
	move.l	#$43004000+$C00+$5A,d6	; or D with those bits of it turned over
.kind:	btst	#1,bm_Pad+1(a2)
	beq	.bytes
	add.l	#$41000000,d6
.bytes:	move.l	d6,BLTFUNCX(a4)
	jsr	-DisownBlitter(a6)
	rts
; The bitmap at a2 is where the blitter writes, from d0 and d1.
ToD:	move.l	bm_Planes(a2),d6
	lsl.l	#3,d6
	move.l	d6,BLTDSRCPTX(a4)
	bsr	Across
	move.l	d6,BLTDSRCWDX(a4)
	move.w	d0,d6
	swap	d6
	move.w	d1,d6
	move.l	d6,BLTDORGX(a4)
	rts
; Pixels in a row of the bitmap at a2, in the upper half of d6.
Across:	move.w	bm_BytesPerRow(a2),d6
	btst	#1,bm_Pad+1(a2)
	beq	.bytes
	lsr.w	#1,d6
.bytes:	swap	d6
	clr.w	d6
	rts

; The byte in the bitmap at a0 of the pixel d0 along and d1 down: a1. d4 is lost.
Place:	move.w	d1,d4
	mulu.w	bm_BytesPerRow(a0),d4
	move.l	bm_Planes(a0),a1
	add.l	d4,a1
	move.w	d0,d4
	ext.l	d4
	add.l	d4,a1
	btst	#1,bm_Pad+1(a0)
	beq	.end
	add.l	d4,a1
.end:	rts

FillSmall:
	bsr	Place
	movem.l	d0-d1/a0-a1,-(sp)
	jsr	-WaitBlit(a6)
	movem.l	(sp)+,d0-d1/a0-a1
	move.l	J_FG(a5),d0
	move.l	J_MASK(a5),d1
	cmp.w	#2,J_KIND(a5)
	seq	d6
	subq.w	#1,d2
	subq.w	#1,d3
	btst	#1,bm_Pad+1(a0)
	bne	.words
.row:	move.l	a1,a2
	move.w	d2,d4
.pixel:	move.b	(a2),d5
	eor.b	d0,d5
	tst.b	d6
	beq	.plain
	moveq	#-1,d5
.plain:	and.b	d1,d5
	eor.b	d5,(a2)+
	dbra	d4,.pixel
	add.w	bm_BytesPerRow(a0),a1
	dbra	d3,.row
	rts
.words:	move.l	a1,a2
	move.w	d2,d4
.word:	move.w	d0,d5
	tst.b	d6
	beq	.put
	move.w	(a2),d5
	eor.w	#$7FFF,d5
.put:	move.w	d5,(a2)+
	dbra	d4,.word
	add.w	bm_BytesPerRow(a0),a1
	dbra	d3,.words
	rts

; ---- A piece of something with a bit to a pixel: a shape or a pattern, and a mask over either.
Nibbles: dc.l	0,$FF,$FF00,$FFFF,$FF0000,$FF00FF,$FFFF00,$FFFFFF
	dc.l	$FF000000,$FF0000FF,$FF00FF00,$FF00FFFF,$FFFF0000,$FFFF00FF,$FFFFFF00,$FFFFFFFF
Pairs:	dc.l	0,$FFFF,$FFFF0000,$FFFFFFFF
BitPiece:
	movem.w	d0-d3,J_AT(a5)
	bsr	Place
	movem.l	d0-d1/a0-a1,-(sp)
	jsr	-WaitBlit(a6)
	movem.l	(sp)+,d0-d1/a0-a1
	move.w	d3,J_ROWS(a5)
	move.w	d0,d4
	sub.w	J_DX(a5),d4
	sub.w	J_OX(a5),d4
	sub.w	J_X0(a5),d4		; into the whole
	ext.l	d4
	ext.l	d5
	move.l	J_SRC(a5),a2
	move.l	d5,d6
	muls.l	J_MOD(a5),d6
	add.l	d6,a2
	move.w	J_SX(a5),d6
	ext.l	d6
	add.l	d4,d6
	move.l	d6,J_BIT(a5)
	sub.l	a3,a3
	move.l	J_SHAPE(a5),d6
	beq	.nomask
	move.l	d6,a3
	move.l	d5,d6
	muls.l	J_SHMOD(a5),d6
	add.l	d6,a3
.nomask: move.l	d4,J_MBIT(a5)
	add.w	J_Y0(a5),d5
	add.w	J_X0(a5),d4
	tst.w	J_MANY(a5)
	bne	ManyColours
	; Each row's begun where a longword of the screen's memory is: across two it'd take twice as long.
	move.l	a1,d0
	moveq	#3,d6
	and.l	d0,d6
	sub.l	d6,a1
	btst	#1,bm_Pad+1(a0)
	beq	.lead
	lsr.w	#1,d6
.lead:	sub.l	d6,J_BIT(a5)
	sub.l	d6,J_MBIT(a5)
	add.w	d6,d2
	sub.w	d6,d4
	moveq	#-1,d0
	lsr.l	d6,d0
	move.l	d0,J_FIRST(a5)
	move.w	d5,J_SY(a5)		; a pattern goes by the RastPort's own places
	and.w	#15,d4
	move.w	d4,J_LEFT(a5)
	move.l	J_MASK(a5),d7
	lea	Nibbles(pc),a4
	; Most have loops of their own, which the processor's cache has room for: those that change all of a pixel,
	; with a shape or a pattern alone, or a mask on no pattern.
	moveq	#-1,d0
	cmp.l	d7,d0
	bne	.row
	cmp.w	#1,J_KIND(a5)
	bhi	.row
	move.l	J_NOT(a5),d6
	move.l	J_BIT(a5),d5
	move.w	J_KIND(a5),d7
	moveq	#32,d3			; bits on from longword to longword
	move.l	J_PAT(a5),d0
	beq	Stream
	move.l	a3,d1
	bne	.masked
	moveq	#0,d3
	moveq	#0,d5
	; With paper as well, the blitter can do most of it: all but the first of a pattern's repeats down the screen are
	; copies of that, then of two, then of four.
	move.w	J_HIGH(a5),d0
	addq.w	#1,d0
	move.w	d0,d1
	add.w	d1,d1
	cmp.w	J_ROWS(a5),d1
	bhs	Stream
	tst.w	d7
	beq	Stream
	move.w	d0,J_ROWS(a5)
	move.w	d0,-(sp)
	move.l	a0,-(sp)
	bsr	Stream
	move.l	(sp)+,a2
	move.w	(sp)+,d5
	move.w	d5,a3			; how many rows are done
.more:	movem.w	J_AT(a5),d0-d1/d4/d6
	sub.w	a3,d6
	ble	.copied
	cmp.w	d6,d5
	bls	.some
	move.w	d6,d5
.some:	move.w	d0,d2
	move.w	a3,d3
	add.w	d1,d3
	move.w	#$C0,d6
	moveq	#-1,d7
	move.l	a2,a0
	move.l	a2,a1
	move.w	d5,-(sp)
	jsr	-BltBitMap(a6)
	move.w	(sp)+,d5
	add.w	d5,a3
	move.w	a3,d5
	bra	.more
.copied: rts
.masked: lea	Ones(pc),a4
	cmp.l	a4,d0
	bne	.general
	clr.l	J_PAT(a5)		; all pen, where the mask says
	move.l	a3,a2
	move.l	J_SHMOD(a5),J_MOD(a5)
	move.l	J_MBIT(a5),d5
	moveq	#0,d6
	moveq	#0,d7
	bsr	Stream
	lea	Ones(pc),a4		; for the next piece
	move.l	a4,J_PAT(a5)
	rts
.general: moveq	#-1,d7
	lea	Nibbles(pc),a4
.row:	move.w	d2,-(sp)
	move.l	a1,-(sp)
	move.l	J_FIRST(a5),J_HEAD(a5)
	move.l	J_PAT(a5),d0
	beq	.chunk
	move.l	d0,a2
	move.w	J_SY(a5),d0
	and.w	J_HIGH(a5),d0
	move.w	(a2,d0.w*2),d0
	move.w	J_LEFT(a5),d1
	rol.w	d1,d0
	move.w	d0,d1
	swap	d0
	move.w	d1,d0
	move.l	d0,J_DOTS(a5)
.chunk:	; Thirty-two pixels: what each is in d0, and whether it's changed at all in d1.
	tst.l	J_PAT(a5)
	bne	.pattern
	move.l	J_BIT(a5),d0
	bfextu	(a2){d0:32},d0
	bra	.which
.pattern: move.l J_DOTS(a5),d0
.which:	move.l	J_NOT(a5),d1
	eor.l	d1,d0
	moveq	#-1,d1
	move.l	a3,d3
	beq	.all
	move.l	J_MBIT(a5),d3
	bfextu	(a3){d3:32},d1
.all:	cmp.w	#1,J_KIND(a5)
	beq	.both
	and.l	d0,d1
.both:	and.l	J_HEAD(a5),d1
	moveq	#-1,d3
	move.l	d3,J_HEAD(a5)
		cmp.w	#32,d2
	bge	.wide
	moveq	#-1,d3			; not past the end
	lsr.l	d2,d3
	not.l	d3
	and.l	d3,d1
.wide:	moveq	#32,d3
	add.l	d3,J_BIT(a5)
	add.l	d3,J_MBIT(a5)
	btst	#1,bm_Pad+1(a0)
	bne	.words
	moveq	#7,d4
	tst.l	d1
	bne	.four
	lea	32(a1),a1
	bra	.next
.four:	rol.l	#4,d0
	rol.l	#4,d1
	moveq	#15,d5
	and.w	d1,d5
	beq	.none
	move.l	(a4,d5.w*4),d5
	and.l	d7,d5
	btst	#1,J_KIND+1(a5)
	bne	.turn
	moveq	#15,d6
	and.w	d0,d6
	move.l	(a4,d6.w*4),d6
	and.l	J_XOR(a5),d6
	move.l	J_BG(a5),d3
	eor.l	d3,d6
	moveq	#-1,d3
	cmp.l	d3,d5
	beq	.whole
	move.l	(a1),d3
	eor.l	d3,d6
	and.l	d5,d6
	eor.l	d3,d6
.whole:	move.l	d6,(a1)+
	dbra	d4,.four
	bra	.next
.turn:	eor.l	d5,(a1)
.none:	addq.l	#4,a1
	dbra	d4,.four
.next:	sub.w	#32,d2
	bgt	.chunk
	move.l	(sp)+,a1
	move.w	(sp)+,d2
	add.w	bm_BytesPerRow(a0),a1
	moveq	#0,d3
	move.w	d2,d3
	add.w	#31,d3
	and.w	#$FFE0,d3
	sub.l	d3,J_BIT(a5)
	sub.l	d3,J_MBIT(a5)
	add.l	J_MOD(a5),a2
	move.l	a3,d3
	beq	.unmasked
	add.l	J_SHMOD(a5),a3
.unmasked:
	addq.w	#1,J_SY(a5)
	subq.w	#1,J_ROWS(a5)
	bgt	.row
	rts
.words:	moveq	#15,d4
	tst.l	d1
	bne	.two
	lea	64(a1),a1
	bra	.next
.two:	rol.l	#2,d0
	rol.l	#2,d1
	moveq	#3,d5
	and.w	d1,d5
	beq	.nopair
	move.l	Pairs-Nibbles(a4,d5.w*4),d5
	and.l	d7,d5
	btst	#1,J_KIND+1(a5)
	bne	.turnpair
	moveq	#3,d6
	and.w	d0,d6
	move.l	Pairs-Nibbles(a4,d6.w*4),d6
	and.l	J_XOR(a5),d6
	move.l	J_BG(a5),d3
	eor.l	d3,d6
	moveq	#-1,d3
	cmp.l	d3,d5
	beq	.wholepair
	move.l	(a1),d3
	eor.l	d3,d6
	and.l	d5,d6
	eor.l	d3,d6
.wholepair:
	move.l	d6,(a1)+
	dbra	d4,.two
	bra	.next
.turnpair: eor.l	d5,(a1)
.nopair: addq.l	#4,a1
	dbra	d4,.two
	bra	.next

; Rows of bits, each pixel's being its colour: a2 the first row's, d5 the bit in that it begins at, d3 32, or 0 for a
; pattern, whose rows are the same all along; d6 turns bits over; d7 is 1 if there's paper too. a1 is where to, d2 how
; wide, and J_FIRST, J_ROWS and J_MOD the rest.
Stream:	move.l	a6,-(sp)
	move.l	d3,a6
	move.l	d5,J_BIT(a5)
	move.l	d6,a3
	ext.l	d2
	move.l	d2,J_WIDTH(a5)
	lea	Nibbles(pc),a4
	move.w	bm_BytesPerRow(a0),d0
	ext.l	d0
	move.l	d0,J_STEP(a5)
	btst	#1,bm_Pad+1(a0)
	sne	d6
	tst.w	d7
	beq	.pen
	; What every four pixels can be, or every two.
	lea	J_TABLE(a5),a0
	move.l	J_BG(a5),d1
	move.l	J_XOR(a5),d3
	moveq	#15,d4
	tst.b	d6
	beq	.entry
	lea	Pairs(pc),a4
	moveq	#3,d4
.entry:	move.l	(a4)+,d0
	and.l	d3,d0
	eor.l	d1,d0
	move.l	d0,(a0)+
	dbra	d4,.entry
	lea	Nibbles(pc),a4
	lea	Both8(pc),a0
	tst.b	d6
	beq	.go
	lea	Both16(pc),a0
	bra	.go
.pen:	lea	Pen8(pc),a0
	tst.b	d6
	beq	.go
	lea	Pen16(pc),a0
.go:	move.l	J_PAT(a5),d0
	beq	.shape
	move.l	d0,a2			; the pattern's row, twice over in each longword
	move.w	J_SY(a5),d0
	addq.w	#1,J_SY(a5)
	and.w	J_HIGH(a5),d0
	move.w	(a2,d0.w*2),d0
	move.w	J_LEFT(a5),d1
	rol.w	d1,d0
	move.w	d0,d1
	swap	d1
	move.w	d0,d1
	lea	J_ROW(a5),a2
	move.l	d1,(a2)
	move.l	d1,4(a2)
.shape:	move.l	J_WIDTH(a5),d2
	move.l	J_BIT(a5),d5
	movem.l	a0-a1,-(sp)
	jsr	(a0)
	movem.l	(sp)+,a0-a1
	add.l	J_STEP(a5),a1
	add.l	J_MOD(a5),a2
	subq.w	#1,J_ROWS(a5)
	bgt	.go
	move.l	(sp)+,a6
	rts

; The next of a row's bits, and which of them are to be drawn: \1 and \2, with \3 those of the first longword.
BITS	MACRO
	bfextu	(a2){d5:32},\1
	add.l	a6,d5
	move.l	a3,d3
	eor.l	d3,\1
	ENDM
; \1 is left with only those inside the row. d3's lost.
ENDS	MACRO
	moveq	#32,d3
	sub.l	d3,d2
	bpl	.in\@
	move.l	d2,d3
	neg.l	d3
	lsr.l	d3,\1
	lsl.l	d3,\1
.in\@:
	ENDM

Pen8:	move.l	J_FG(a5),d7
	moveq	#60,d4
	move.l	J_FIRST(a5),d0
.chunk:	BITS	d1
	and.l	d0,d1
	ENDS	d1
	not.l	d1
	beq	.solid
	moveq	#-1,d0
	cmp.l	d0,d1
	beq	.nothing
	rol.l	#6,d1
	moveq	#7,d0
.four:	move.w	d1,d3
	and.w	d4,d3
	beq	.whole
	cmp.w	d4,d3
	beq	.none
	move.l	(a1),d6
	eor.l	d7,d6
	and.l	(a4,d3.w),d6
	eor.l	d7,d6
	move.l	d6,(a1)+
	rol.l	#4,d1
	dbra	d0,.four
	bra	.next
.whole:	move.l	d7,(a1)+
	rol.l	#4,d1
	dbra	d0,.four
	bra	.next
.none:	addq.l	#4,a1
	rol.l	#4,d1
	dbra	d0,.four
.next:	moveq	#-1,d0
	tst.l	d2
	bgt	.chunk
	rts
.nothing: lea	32(a1),a1
	bra	.next
.solid:	move.l	d7,(a1)+
	move.l	d7,(a1)+
	move.l	d7,(a1)+
	move.l	d7,(a1)+
	move.l	d7,(a1)+
	move.l	d7,(a1)+
	move.l	d7,(a1)+
	move.l	d7,(a1)+
	bra	.next

Both8:	moveq	#60,d4
	move.l	J_FIRST(a5),d1
.chunk:	BITS	d0
	ENDS	d1
	rol.l	#6,d0
	moveq	#-1,d3
	cmp.l	d3,d1
	bne	.parts
	moveq	#3,d1
.eight:	move.w	d0,d3
	and.w	d4,d3
	move.l	J_TABLE(a5,d3.w),(a1)+
	rol.l	#4,d0
	move.w	d0,d3
	and.w	d4,d3
	move.l	J_TABLE(a5,d3.w),(a1)+
	rol.l	#4,d0
	dbra	d1,.eight
.next:	moveq	#-1,d1
	tst.l	d2
	bgt	.chunk
	rts
.parts:	rol.l	#6,d1
	moveq	#7,d7
.part:	move.w	d1,d6
	and.w	d4,d6
	beq	.none
	move.w	d0,d3
	and.w	d4,d3
	move.l	J_TABLE(a5,d3.w),d3
	cmp.w	d4,d6
	beq	.whole
	move.l	(a4,d6.w),d6
	and.l	d6,d3
	not.l	d6
	and.l	(a1),d6
	or.l	d6,d3
.whole:	move.l	d3,(a1)
.none:	addq.l	#4,a1
	rol.l	#4,d0
	rol.l	#4,d1
	dbra	d7,.part
	bra	.next

Pen16:	move.l	J_FG(a5),d7
	moveq	#12,d4
	move.l	J_FIRST(a5),d0
.chunk:	BITS	d1
	and.l	d0,d1
	ENDS	d1
	tst.l	d1
	beq	.nothing
	moveq	#-1,d0
	cmp.l	d0,d1
	beq	.solid
	rol.l	#4,d1
	moveq	#15,d0
.two:	move.w	d1,d3
	and.w	d4,d3
	beq	.none
	cmp.w	d4,d3
	bne	.one
	move.l	d7,(a1)
.none:	addq.l	#4,a1
	rol.l	#2,d1
	dbra	d0,.two
.next:	moveq	#-1,d0
	tst.l	d2
	bgt	.chunk
	rts
.one:	subq.w	#8,d3
	beq	.left
	move.w	d7,2(a1)
	bra	.none
.left:	move.w	d7,(a1)
	bra	.none
.nothing: lea	64(a1),a1
	bra	.next
.solid:	moveq	#3,d0
.fours:	move.l	d7,(a1)+
	move.l	d7,(a1)+
	move.l	d7,(a1)+
	move.l	d7,(a1)+
	dbra	d0,.fours
	bra	.next

Both16:	moveq	#12,d4
	move.l	J_FIRST(a5),d1
.chunk:	BITS	d0
	ENDS	d1
	rol.l	#4,d0
	moveq	#-1,d3
	cmp.l	d3,d1
	bne	.parts
	moveq	#7,d1
.fours:	move.w	d0,d3
	and.w	d4,d3
	move.l	J_TABLE(a5,d3.w),(a1)+
	rol.l	#2,d0
	move.w	d0,d3
	and.w	d4,d3
	move.l	J_TABLE(a5,d3.w),(a1)+
	rol.l	#2,d0
	dbra	d1,.fours
.next:	moveq	#-1,d1
	tst.l	d2
	bgt	.chunk
	rts
.parts:	rol.l	#4,d1
	moveq	#15,d7
.part:	move.w	d0,d3
	and.w	d4,d3
	move.l	J_TABLE(a5,d3.w),d3
	move.w	d1,d6
	and.w	d4,d6
	beq	.none
	cmp.w	d4,d6
	beq	.whole
	subq.w	#8,d6
	beq	.left
	move.w	d3,2(a1)
	bra	.none
.left:	swap	d3
	move.w	d3,(a1)
	bra	.none
.whole:	move.l	d3,(a1)
.none:	addq.l	#4,a1
	rol.l	#2,d0
	rol.l	#2,d1
	dbra	d7,.part
	bra	.next

; A pattern in colours: a bit of each pixel from one plane of it after another. d4 and d5 are in the RastPort.
ManyColours:
	move.l	J_PAT(a5),a2
.row:	movem.l	d2/d4/a1,-(sp)
	subq.w	#1,d2
.pixel:	move.l	a3,d0
	beq	.wanted
	move.w	d4,d0
	sub.w	J_X0(a5),d0
	ext.l	d0
	bftst	(a3){d0:1}
	beq	.over
.wanted: moveq	#15,d1
	move.w	d4,d0
	not.w	d0
	and.w	d0,d1			; which bit
	move.w	d5,d0
	and.w	J_HIGH(a5),d0
	lea	(a2,d0.w*2),a4
	moveq	#0,d0
	moveq	#0,d6
	move.w	J_HIGH(a5),d3
	addq.w	#1,d3
.plane:	move.w	(a4),d7
	btst	d1,d7
	beq	.clear
	bset	d6,d0
.clear:	lea	(a4,d3.w*2),a4
	addq.w	#1,d6
	cmp.w	#8,d6
	bne	.plane
	move.l	a1,a4
	bsr	Pen
	move.l	a4,a1
	btst	#1,bm_Pad+1(a0)
	bne	.word
	move.b	(a1),d1
	eor.b	d1,d0
	and.b	J_MASK(a5),d0
	eor.b	d0,(a1)
	bra	.over
.word:	move.w	d0,(a1)
.over:	moveq	#3,d0
	and.w	bm_Pad(a0),d0
	add.w	d0,a1
	addq.w	#1,d4
	dbra	d2,.pixel
	movem.l	(sp)+,d2/d4/a1
	add.w	bm_BytesPerRow(a0),a1
	addq.w	#1,d5
	add.l	J_SHMOD(a5),a3
	tst.l	J_SHAPE(a5)
	bne	.masked
	sub.l	a3,a3
.masked: subq.w	#1,J_ROWS(a5)
	bgt	.row
	rts

; Nothing in a job's shape, pattern or mask yet. d0's lost.
NoBits:	moveq	#0,d0
	move.l	d0,J_SRC(a5)
	move.l	d0,J_MOD(a5)
	move.l	d0,J_SX(a5)
	move.l	d0,J_PAT(a5)
	move.l	d0,J_HIGH(a5)
	move.l	d0,J_SHAPE(a5)
	move.l	d0,J_SHMOD(a5)
	move.l	d0,J_NOT(a5)
	rts

; Each piece by the routine there.
PIECES	MACRO
	lea	\1(pc),a0
	move.l	a0,J_DO(a5)
	bsr	EachPiece
	ENDM

; ==== The calls. ====
; To 3.1's, unless the RastPort there is on a bitmap of ours.
FOROURS	MACRO
	OURS	rp_BitMap(\2)
	beq	.ours
	OLD	\1
.ours:
	ENDM

NRectFill:
	FOROURS	RectFill,a1
	tst.l	rp_AreaPtrn(a1)
	bne	PatternFill
	JOB
	bsr	Pens
	btst	#2,rp_DrawMode(a2)	; INVERSVID is the other pen
	beq	.pen
	move.l	J_BG(a5),J_FG(a5)
.pen:	PIECES	FillPiece
; And its edge, if that's asked for by AREAOUTLINE.
Outline: move.l	J_RP(a5),a2
	btst	#3,rp_Flags+1(a2)
	beq	.end
	move.b	rp_AOlPen(a2),d0
	move.l	rp_BitMap(a2),a0
	bsr	Pen
	move.l	d0,J_FG(a5)
	clr.w	J_KIND(a5)
	movem.w	J_X0(a5),d4-d7
	move.w	d5,J_Y1(a5)
	PIECES	FillPiece
	move.w	d7,J_Y0(a5)
	move.w	d7,J_Y1(a5)
	PIECES	FillPiece
	move.w	d5,J_Y0(a5)
	move.w	d4,J_X1(a5)
	PIECES	FillPiece
	move.w	d6,J_X0(a5)
	move.w	d6,J_X1(a5)
	PIECES	FillPiece
.end:	ENDJOB

; a0 a mask or none, d4 its bytes from row to row.
NBltPattern:
	FOROURS	BltPattern,a1
	cmp.w	#0,a0
	bne	.mask
	tst.l	rp_AreaPtrn(a1)
	beq	NRectFill
.mask:	JOB
	bsr	NoBits
	move.l	a0,J_SHAPE(a5)
	ext.l	d4
	move.l	d4,J_SHMOD(a5)
	bra	Patterned
PatternFill:
	JOB
	bsr	NoBits
Patterned:
	bsr	Pens
	move.l	rp_AreaPtrn(a2),d0
	bne	.pattern
	lea	Ones(pc),a0		; none: every bit's set
	move.l	a0,J_PAT(a5)
	bra	.go
.pattern:
	move.b	rp_AreaPtSz(a2),d1
	bpl	.two
	neg.b	d1
	addq.w	#1,J_MANY(a5)
.two:	moveq	#1,d2
	lsl.w	d1,d2
	subq.w	#1,d2
	move.w	d2,J_HIGH(a5)
	move.l	d0,J_PAT(a5)
	bsr	Inverse
.go:	PIECES	BitPiece
	bra	Outline
Ones:	dc.w	-1

; INVERSVID, for what's of bits: they're turned over.
Inverse: btst	#2,rp_DrawMode(a2)
	beq	.end
	moveq	#-1,d0
	move.l	d0,J_NOT(a5)
.end:	rts

; BltTemplate: a0 the shape, d0 how many bits in it begins, d1 its bytes from row to row, and where in d2 to d5.
NBltTemplate:
	FOROURS	BltTemplate,a1
	tst.w	d4
	ble	.no
	tst.w	d5
	ble	.no
	JOB
	bsr	NoBits
	move.l	a0,J_SRC(a5)
	movem.w	J_X0(a5),d0-d1		; those two, till the rectangle's put there
	move.w	d0,J_SX(a5)
	move.l	d1,J_MOD(a5)
	bsr	Rectangle
	bsr	Pens
	moveq	#3,d0
	and.b	rp_DrawMode(a2),d0
	cmp.b	#3,d0
	bne	.shape
	lea	Ones(pc),a0		; JAM2 as well as COMPLEMENT turns over all of it
	move.l	a0,J_PAT(a5)
	bra	.go
.shape:	bsr	Inverse
.go:	PIECES	BitPiece
	ENDJOB
.no:	rts
; d2 and d3 the place and d4 and d5 the size, as a job's.
Rectangle:
	move.w	d2,J_X0(a5)
	move.w	d3,J_Y0(a5)
	add.w	d2,d4
	subq.w	#1,d4
	move.w	d4,J_X1(a5)
	add.w	d3,d5
	subq.w	#1,d5
	move.w	d5,J_Y1(a5)
	rts

; The whole of the RastPort at a1: d0 to d3.
WholeOf: moveq	#0,d0
	moveq	#0,d1
	move.l	(a1),d2
	bne	.layer
	move.l	rp_BitMap(a1),a0
	move.w	bm_BytesPerRow(a0),d2
	btst	#1,bm_Pad+1(a0)
	beq	.bytes
	lsr.w	#1,d2
.bytes:	move.w	bm_Rows(a0),d3
	subq.w	#1,d2
	subq.w	#1,d3
	rts
.layer:	move.l	d2,a0
	move.w	lr_ScrollX(a0),d0
	move.w	lr_ScrollX+2(a0),d1
	move.w	lr_MinX+4(a0),d2
	sub.w	lr_MinX(a0),d2
	add.w	d0,d2
	move.w	lr_MinX+6(a0),d3
	sub.w	lr_MinX+2(a0),d3
	add.w	d1,d3
	rts

NSetRast:
	FOROURS	SetRast,a1
	movem.l	d2-d4,-(sp)
	move.w	d0,d4
	bsr	WholeOf
	bsr	Solid
	movem.l	(sp)+,d2-d4
	rts
; The rectangle d0 to d3 of the RastPort at a1 in the pen d4, whatever it draws with.
Solid:	JOB
	bsr	Pens
	move.b	d4,d0
	bsr	Pen
	move.l	d0,J_FG(a5)
	clr.w	J_KIND(a5)
	PIECES	FillPiece
	ENDJOB

; 3.1's own does all of it but fill what's uncovered with the RastPort's background.
NScrollRaster:
	FOROURS	ScrollRaster,a1
	movem.l	d2-d7/a2,-(sp)
	move.w	d0,d6
	move.w	d1,d7
	move.l	a1,a2
	CALLOLD	ScrollRasterBF
	move.w	d2,d0			; the rectangle, where Solid has it
	move.w	d3,d1
	move.w	d4,d2
	move.w	d5,d3
	moveq	#0,d4
	move.b	rp_BgPen(a2),d4
	tst.w	d6
	beq	.down
	movem.w	d0-d2,-(sp)		; Solid loses d1 as well
	bmi	.left
	sub.w	d6,d2			; from the right
	addq.w	#1,d2
	cmp.w	d2,d0
	bgt	.whole
	move.w	d2,d0
.whole:	move.w	4(sp),d2
	bra	.across
.left:	sub.w	d6,d0
	subq.w	#1,d0
	cmp.w	d0,d2
	blt	.all
	move.w	d0,d2
.all:	move.w	(sp),d0
.across: move.l	a2,a1
	bsr	Solid
	movem.w	(sp)+,d0-d2
.down:	tst.w	d7
	beq	.end
	bmi	.up
	move.w	d3,d5
	sub.w	d7,d5
	addq.w	#1,d5
	cmp.w	d5,d1
	bgt	.last
	move.w	d5,d1
	bra	.last
.up:	move.w	d1,d5
	sub.w	d7,d5
	subq.w	#1,d5
	cmp.w	d5,d3
	blt	.last
	move.w	d5,d3
.last:	move.l	a2,a1
	bsr	Solid
.end:	movem.l	(sp)+,d2-d7/a2
	rts

; ---- Pixels.
; One pixel is found by itself: the one at d0 and d1 of the RastPort at a1, with d2-d3/a2/a5 kept by whoever asks. d2 is
; 0 with its bitmap at a0 and where it is in that at a1, or 1 if it isn't to be seen at all, or -1 if it's behind
; another window. The RastPort's at a2, and its layer, if any, is locked, at a5.
Spot:	move.l	a1,a2
	move.l	(a2),a5
	move.l	a5,d2
	beq	.bitmap
	jsr	-LockLayerRom(a6)
	add.w	lr_MinX(a5),d0
	sub.w	lr_ScrollX(a5),d0
	add.w	lr_MinX+2(a5),d1
	sub.w	lr_ScrollX+2(a5),d1
	lea	lr_ClipRect(a5),a0
.next:	move.l	(a0),d2
	beq	.nowhere
	move.l	d2,a0
	cmp.w	cr_MinX(a0),d0
	blt	.next
	cmp.w	cr_MinX+4(a0),d0
	bgt	.next
	cmp.w	cr_MinX+2(a0),d1
	blt	.next
	cmp.w	cr_MinX+6(a0),d1
	bgt	.next
	moveq	#-1,d2
	tst.l	cr_lobs(a0)
	bne	.end
.bitmap: move.l	rp_BitMap(a2),a0
	cmp.w	bm_Rows(a0),d1
	bhs	.nowhere
	moveq	#0,d3
	move.w	d0,d3
	btst	#1,bm_Pad+1(a0)
	beq	.byte
	add.l	d3,d3
.byte:	moveq	#0,d2
	move.w	bm_BytesPerRow(a0),d2
	cmp.l	d2,d3
	bhs	.nowhere
	mulu.w	d1,d2
	add.l	d3,d2
	move.l	bm_Planes(a0),a1
	add.l	d2,a1
	movem.l	d0-d1/a0-a1,-(sp)
	jsr	-WaitBlit(a6)
	movem.l	(sp)+,d0-d1/a0-a1
	moveq	#0,d2
.end:	rts
.nowhere: moveq	#1,d2
	rts
; Its layer let go, with d0 kept.
Unspot:	move.l	a5,d1
	beq	.end
	move.l	d0,-(sp)
	jsr	-UnlockLayerRom(a6)
	move.l	(sp)+,d0
.end:	rts

NWritePixel:
	FOROURS	WritePixel,a1
	movem.l	d0-d3/a1-a2/a5,-(sp)
	bsr	Spot
	tst.w	d2
	bmi	.hidden
	bne	.nowhere
	move.b	rp_FgPen(a2),d0
	btst	#1,bm_Pad+1(a0)
	bne	.word
	move.b	(a1),d1
	btst	#1,rp_DrawMode(a2)
	beq	.pen
	move.b	d1,d0
	not.b	d0
.pen:	eor.b	d1,d0
	and.b	rp_Mask(a2),d0
	eor.b	d1,d0
	move.b	d0,(a1)
	bra	.done
.word:	btst	#1,rp_DrawMode(a2)
	bne	.turn
	move.l	a1,d1
	PENS	a0,a1
	and.w	#$FF,d0
	move.w	(a1,d0.w*2),d0
	move.l	d1,a1
	move.w	d0,(a1)
	bra	.done
.turn:	eor.w	#$7FFF,(a1)
.done:	moveq	#0,d0
.back:	bsr	Unspot
	addq.l	#8,sp
	movem.l	(sp)+,d2-d3/a1-a2/a5
	rts
.nowhere: moveq	#-1,d0
	bra	.back
.hidden: bsr	Unspot
	movem.l	(sp)+,d0-d3/a1-a2/a5
	movem.l	d2-d3,-(sp)
	move.w	d0,d2
	move.w	d1,d3
	bsr	.do
	movem.l	(sp)+,d2-d3
	rts
.do:	JOB
	bsr	Pens
	moveq	#-1,d0			; unless it's found to be somewhere
	move.l	d0,J_RESULT(a5)
	PIECES	OnePiece
	move.l	J_RESULT(a5),d0
	ENDJOB
OnePiece:
	clr.l	J_RESULT(a5)
	bra	FillSmall

NReadPixel:
	FOROURS	ReadPixel,a1
	movem.l	d0-d3/a1-a2/a5,-(sp)
	bsr	Spot
	tst.w	d2
	bmi	.hidden
	bne	.nowhere
	moveq	#0,d0
	btst	#1,bm_Pad+1(a0)
	bne	.colour
	move.b	(a1),d0
.back:	bsr	Unspot
	addq.l	#8,sp
	movem.l	(sp)+,d2-d3/a1-a2/a5
	rts
.colour: move.w	(a1),d0
	bsr	PenOf
	bra	.back
.nowhere: moveq	#-1,d0
	bra	.back
.hidden: bsr	Unspot
	movem.l	(sp)+,d0-d3/a1-a2/a5
	movem.l	d2-d3,-(sp)
	move.w	d0,d2
	move.w	d1,d3
	bsr	.do
	movem.l	(sp)+,d2-d3
	rts
.do:	JOB
	moveq	#-1,d0
	move.l	d0,J_RESULT(a5)
	PIECES	.read
	move.l	J_RESULT(a5),d0
	ENDJOB
.read:	bsr	Place
	jsr	-WaitBlit(a6)
	moveq	#0,d0
	btst	#1,bm_Pad+1(a0)
	bne	.word
	move.b	(a1),d0
	move.l	d0,J_RESULT(a5)
	rts
.word:	move.w	(a1),d0
	bsr	PenOf
	move.l	d0,J_RESULT(a5)
	rts

; The pen nearest the 15 bits of colour in d0, for the bitmap at a0: d0, and the lowest if there are several. Only
; d1's lost. What's been found is kept, by the colour's lowest twelve bits.
PenOf:	and.l	#$7FFF,d0
	movem.l	d2-d7/a1-a3,-(sp)
	PENS	a0,a1
	tst.l	pn_Dirty(a1)
	beq	.known
	clr.l	pn_Dirty(a1)
	lea	pn_Found(a1),a2
	move.w	#4095,d1
.forget: clr.l	(a2)+
	dbra	d1,.forget
.known:	move.w	d0,d1
	and.w	#$FFF,d1
	lea	pn_Found(a1,d1.w*4),a2
	bset	#15,d0			; marked, for black to be told from nothing
	cmp.w	(a2),d0
	beq	.found
	move.l	d0,a3
	moveq	#31,d7
	move.w	d0,d4			; its three parts
	and.w	d7,d4
	lsr.w	#5,d0
	move.w	d0,d3
	and.w	d7,d3
	lsr.w	#5,d0
	move.w	d0,d2
	and.w	d7,d2
	move.l	#$7FFF0000,d5		; the nearest's distance, and which it is
	moveq	#0,d6
.look:	move.w	(a1)+,d0
	move.w	d0,d1
	and.w	d7,d1
	sub.w	d4,d1
	muls.w	d1,d1
	swap	d6
	move.w	d1,d6
	lsr.w	#5,d0
	move.w	d0,d1
	and.w	d7,d1
	sub.w	d3,d1
	muls.w	d1,d1
	add.w	d1,d1			; green's seen best
	add.w	d1,d6
	lsr.w	#5,d0
	and.w	d7,d0
	sub.w	d2,d0
	muls.w	d0,d0
	add.w	d0,d6
	swap	d5
	cmp.w	d5,d6
	bhs	.further
	move.w	d6,d5
	swap	d6
	swap	d5
	move.w	d6,d5
	bra	.on
.further: swap	d5
	swap	d6
.on:	tst.l	d5
	addq.w	#1,d6
	cmp.w	#256,d6
	bne	.look
	move.l	a3,d0
	swap	d0
	move.w	d5,d0
	move.l	d0,(a2)
.found:	moveq	#0,d0
	move.w	2(a2),d0
	movem.l	(sp)+,d2-d7/a1-a3
	rts

; ---- Lines, which the AAA blitter draws whole, clipped to whatever it's told.
NDraw:
	FOROURS	Draw,a1
	JOB
	move.w	d0,d2
	move.w	d1,d3
	move.w	rp_cp_x(a1),d0
	move.w	rp_cp_y(a1),d1
	move.w	d2,rp_cp_x(a1)
	move.w	d3,rp_cp_y(a1)
	movem.w	d0-d3,J_LINE(a5)
	move.w	d2,d4			; how long it is, and what it's inside
	sub.w	d0,d4
	bpl	.right
	neg.w	d4
	exg	d0,d2
.right:	move.w	d3,d5
	sub.w	d1,d5
	bpl	.down
	neg.w	d5
	exg	d1,d3
.down:	movem.w	d0-d3,J_X0(a5)
	bsr	Pens
	; The pattern, from the dot the last line came to.
	moveq	#15,d0
	sub.b	rp_linpatcnt(a2),d0
	and.w	#15,d0
	move.w	rp_LinePtrn(a2),d1
	rol.w	d0,d1
	move.w	d1,d0
	swap	d1
	move.w	d0,d1
	move.l	d1,J_DOTS(a5)
	move.w	d4,d0
	cmp.w	d5,d0
	bge	.longer
	move.w	d5,d0
.longer: sub.b	d0,rp_linpatcnt(a2)
	and.b	#15,rp_linpatcnt(a2)
	; Turning over the pixel two lines share would do it twice, so only the first of them has it.
	bclr	#0,rp_Flags+1(a2)
	seq	d6
	cmp.w	#2,J_KIND(a5)
	seq	d0
	and.b	d0,d6
	ext.w	d6
	move.w	d6,J_LEFT(a5)
	bne	.slanted
	moveq	#-1,d0
	cmp.l	J_DOTS(a5),d0
	bne	.slanted
	tst.w	d4
	beq	.straight
	tst.w	d5
	bne	.slanted
.straight:
	PIECES	FillPiece
	ENDJOB
.slanted:
	PIECES	LinePiece
	ENDJOB

LinePiece:
	move.l	a0,a2
	movem.w	d0-d3,-(sp)
	jsr	-OwnBlitter(a6)
	jsr	-WaitBlit(a6)
	movem.w	(sp)+,d0-d3
	lea	$DFF000,a4
	move.w	d0,d6
	swap	d6
	move.w	d1,d6
	move.l	d6,BLTLCLPAX(a4)
	add.w	d2,d0
	subq.w	#1,d0
	add.w	d3,d1
	subq.w	#1,d1
	move.w	d0,d6
	swap	d6
	move.w	d1,d6
	move.l	d6,BLTLCLPBX(a4)
	move.l	bm_Planes(a2),d6
	lsl.l	#3,d6
	move.l	d6,BLTLMAPPTX(a4)
	bsr	Across
	move.l	d6,BLTLMAPWDX(a4)
	move.l	J_MASK(a5),BLTLPMSKX(a4)
	move.l	#$43808000,d5		; a line, and only inside the rectangle
	btst	#1,bm_Pad+1(a2)
	beq	.bytes
	add.l	#$41000000,d5
.bytes:	move.l	J_DOTS(a5),d4
	tst.w	J_LEFT(a5)
	beq	.first
	bset	#20,d5
	rol.l	#1,d4
.first:	move.l	J_FG(a5),d6
	cmp.w	#2,J_KIND(a5)
	bne	.draw
	moveq	#-1,d6
	or.w	#$66,d5			; what's there, but for those bits
	bra	.go
.draw:	or.w	#$CA,d5
.go:	bsr	.line
	; JAM2 has the background between the dots.
	cmp.w	#1,J_KIND(a5)
	bne	.end
	not.l	d4
	beq	.end
	move.l	J_BG(a5),d6
	jsr	-WaitBlit(a6)
	bsr	.line
.end:	jsr	-DisownBlitter(a6)
	rts
.line:	move.l	d6,BLTLCOLORX(a4)
	move.l	d4,BLTLPATRNX(a4)
	movem.w	J_LINE(a5),d0-d3
	move.w	J_OX(a5),d6
	add.w	J_DX(a5),d6
	add.w	d6,d0
	add.w	d6,d2
	move.w	J_OY(a5),d6
	add.w	J_DY(a5),d6
	add.w	d6,d1
	add.w	d6,d3
	swap	d0
	move.w	d1,d0
	move.l	d0,BLTLEND1X(a4)
	swap	d2
	move.w	d3,d2
	move.l	d2,BLTLEND2X(a4)
	move.l	d5,BLTLFUNCX(a4)
	rts

; ---- Curves: 3.1 draws one on a plane by itself, and that's a shape.
	RSRESET
E_BM	RS.B	40
E_RP	RS.B	100
E_MEM	RS.L	1
E_LONG	RS.L	1
E_RAD	RS.W	2
E_SIZE	RS.B	0
NDrawEllipse:
	FOROURS	DrawEllipse,a1
	movem.l	d2-d7/a2-a5,-(sp)
	lea	-E_SIZE(sp),sp
	move.l	sp,a4
	move.l	a1,a3
	move.w	d0,d6
	move.w	d1,d7
	tst.w	d2
	ble	.end
	tst.w	d3
	ble	.end
	movem.w	d2-d3,E_RAD(a4)
	sub.w	d2,d6
	sub.w	d3,d7
	move.l	a4,a0
	moveq	#1,d0
	moveq	#0,d1
	move.w	d2,d1
	add.l	d1,d1
	addq.l	#1,d1
	move.l	d1,d4
	moveq	#0,d2
	move.w	d3,d2
	add.l	d2,d2
	addq.l	#1,d2
	move.l	d2,d5
	jsr	-InitBitMap(a6)
	move.w	bm_BytesPerRow(a4),d0
	mulu.w	d5,d0
	move.l	d0,E_LONG(a4)
	move.l	#$10002,d1
	move.l	a6,a5
	move.l	G_EXEC(a5),a6
	jsr	AllocMem(a6)
	move.l	a5,a6
	move.l	d0,E_MEM(a4)
	beq	.end
	move.l	d0,bm_Planes(a4)
	lea	E_RP(a4),a1
	jsr	-InitRastPort(a6)
	lea	E_RP(a4),a1
	move.l	a4,rp_BitMap(a1)
	movem.w	E_RAD(a4),d2-d3
	move.w	d2,d0
	move.w	d3,d1
	CALLOLD	DrawEllipse
	jsr	-WaitBlit(a6)
	move.b	rp_DrawMode(a3),-(sp)
	and.b	#2,rp_DrawMode(a3)	; only the curve, and no paper to it
	move.l	E_MEM(a4),a0
	moveq	#0,d0
	move.w	bm_BytesPerRow(a4),d1
	move.l	a3,a1
	move.w	d6,d2
	move.w	d7,d3
	jsr	-BltTemplate(a6)
	move.b	(sp)+,rp_DrawMode(a3)
	move.l	E_MEM(a4),a1
	move.l	E_LONG(a4),d0
	move.l	G_EXEC(a5),a6
	jsr	FreeMem(a6)
	move.l	a5,a6
.end:	lea	E_SIZE(sp),sp
	movem.l	(sp)+,d2-d7/a2-a5
	rts

; AreaEnd's 3.1's, whose last act is to give BltPattern a mask. Its outline isn't: the corners are kept to draw it
; by once that's done.
NAreaEnd:
	FOROURS	AreaEnd,a1
	btst	#3,rp_Flags+1(a1)
	bne	.edge
	OLD	AreaEnd
.edge:	movem.l	d2-d7/a2-a5,-(sp)
	move.l	a1,a3
	move.l	rp_AreaInfo(a3),a2
	moveq	#0,d6
	move.w	16(a2),d6
	sub.l	a4,a4
	move.l	d6,d7
	beq	.go
	mulu.w	#6,d7
	move.l	a6,a5
	move.l	G_EXEC(a5),a6
	move.l	d7,d0
	moveq	#1,d1
	jsr	AllocMem(a6)
	move.l	a5,a6
	move.l	d0,a4
	tst.l	d0
	beq	.go
	move.l	(a2),a0			; the corners, then what each is
	move.l	a4,a1
	move.l	d6,d0
.corner: move.l	(a0)+,(a1)+
	subq.l	#1,d0
	bne	.corner
	move.l	8(a2),a0
	move.l	d6,d0
.kind:	move.b	(a0)+,(a1)+
	subq.l	#1,d0
	bne	.kind
	move.l	20(a2),d5		; where the last shape began, for closing it
.go:	bclr	#3,rp_Flags+1(a3)
	move.l	a3,a1
	CALLOLD	AreaEnd
	move.l	d0,-(sp)
	bset	#3,rp_Flags+1(a3)
	move.l	a4,d0
	beq	.end
	move.b	rp_FgPen(a3),-(sp)
	move.l	rp_cp_x(a3),-(sp)
	move.b	rp_AOlPen(a3),rp_FgPen(a3)
	lea	(a4,d6.w*4),a2
	move.l	a4,a5
	moveq	#0,d4			; no shape begun
.next:	move.b	(a2)+,d3
	movem.w	(a5)+,d0-d1
	btst	#7,d3
	bne	.curve
	btst	#1,d3
	bne	.draw
	bsr	.close
	movem.w	-4(a5),d0-d1
	movem.w	d0-d1,rp_cp_x(a3)
	move.l	-4(a5),d5
	moveq	#1,d4
	bra	.on
.draw:	move.l	a3,a1
	jsr	-Draw(a6)
.on:	subq.l	#1,d6
	bne	.next
	bsr	.close
	move.l	(sp)+,rp_cp_x(a3)
	move.b	(sp)+,rp_FgPen(a3)
	move.l	a4,a1
	move.l	d7,d0
	move.l	a6,a5
	move.l	G_EXEC(a5),a6
	jsr	FreeMem(a6)
	move.l	a5,a6
.end:	move.l	(sp)+,d0
	movem.l	(sp)+,d2-d7/a2-a5
	rts
.curve:	movem.w	(a5)+,d2-d3		; its middle, and its size
	addq.l	#1,a2
	subq.l	#1,d6
	move.l	a3,a1
	jsr	-DrawEllipse(a6)
	bra	.on
.close:	tst.w	d4
	beq	.closed
	cmp.l	rp_cp_x(a3),d5
	beq	.closed
	move.w	d5,d1
	move.l	d5,d0
	swap	d0
	move.l	a3,a1
	jsr	-Draw(a6)
.closed: moveq	#0,d4
	rts

; Flood goes looking for its edges by planes, so it's given a copy that has some. A screen of words has no pens to
; look for, and it's refused there.
	RSRESET
F_X	RS.W	2
F_BM	RS.L	1
F_RP	RS.B	100
F_SIZE	RS.B	0
NFlood:
	FOROURS	Flood,a1
	move.l	rp_BitMap(a1),a0
	btst	#1,bm_Pad+1(a0)
	beq	.can
	moveq	#0,d0
	rts
.can:	movem.l	d2-d7/a2-a5,-(sp)
	lea	-F_SIZE(sp),sp
	move.l	sp,a4
	move.l	a1,a3
	movem.w	d0-d1,F_X(a4)
	move.l	d2,d7
	bsr	WholeOf
	move.w	d2,d4
	addq.w	#1,d4
	move.w	d3,d5
	addq.w	#1,d5
	moveq	#0,d0
	move.w	d4,d0
	moveq	#0,d1
	move.w	d5,d1
	; The caller's room to work in has to have a bit for each of its pixels: with less, 3.1 writes over what's after it.
	moveq	#15,d2
	add.l	d0,d2
	lsr.l	#4,d2
	add.l	d2,d2
	mulu.l	d1,d2
	move.l	12(a3),d3			; rp_TmpRas
	beq	.cannot
	move.l	d3,a0
	cmp.l	4(a0),d2
	bls	.room
.cannot: moveq	#0,d0
	bra	.end
.room:	moveq	#8,d2
	moveq	#1,d3
	sub.l	a0,a0
	CALLOLD	AllocBitMap
	move.l	d0,F_BM(a4)
	beq	.end
	move.l	d0,a2
	bsr	CopyOut
	move.l	a3,a0
	lea	F_RP(a4),a1
	moveq	#24,d0
.copy:	move.l	(a0)+,(a1)+
	dbra	d0,.copy
	lea	F_RP(a4),a1
	clr.l	(a1)
	move.l	a2,rp_BitMap(a1)
	move.l	d7,d2
	movem.w	F_X(a4),d0-d1
	CALLOLD	Flood
	move.l	d0,d7
	move.l	a2,a0
	moveq	#0,d0
	moveq	#0,d1
	move.l	a3,a1
	moveq	#0,d2
	moveq	#0,d3
	move.l	#$C0,d6
	jsr	-BltBitMapRastPort(a6)
	jsr	-WaitBlit(a6)
	move.l	a2,a0
	CALLOLD	FreeBitMap
	move.l	d7,d0
.end:	lea	F_SIZE(sp),sp
	movem.l	(sp)+,d2-d7/a2-a5
	rts
; All of the RastPort at a3, d4 by d5, into the bitmap at a2.
CopyOut: move.l	a3,a1
	moveq	#0,d0
	moveq	#0,d1
	move.w	d4,d2
	subq.w	#1,d2
	move.w	d5,d3
	subq.w	#1,d3
	JOB
	move.l	a2,J_BM(a5)
	PIECES	.piece
	ENDJOB
.piece:	move.w	d4,d6
	move.w	d5,d7
	move.w	d2,d4
	move.w	d3,d5
	move.w	d6,d2
	move.w	d7,d3
	ext.l	d2
	ext.l	d3
	move.l	J_BM(a5),a1
	move.l	#$C0,d6
	moveq	#-1,d7
	sub.l	a2,a2
	jmp	-BltBitMap(a6)

