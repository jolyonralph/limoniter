; ch16_art.i - what ch16_before.s and ch16_after.s have in common: the game's pictures and colours, as they'd come from
; its disk, and where its balls go. The pictures are in planes, for that's how the game has them.
;
; The AAA Programming Manual, chapter 16. CC0: use it for anything.

BALLS	equ	10
BACKWIDE equ	320
BACKHIGH equ	256
SKY	equ	40			; its first lines are pen 1, which the copper gives a colour to on each

; The pictures at Back and Ball: planes interleaved, so a line of plane 1, the same line of plane 2, and so to 8.
Artwork:
	lea	Back,a0
	moveq	#0,d1
.line:	lea	Pixels,a1
	moveq	#0,d0
.pixel:	moveq	#1,d2
	cmp.w	#SKY,d1
	blo	.put
	move.w	d0,d2			; tiles of eight pixels, in slanting stripes of 32 shades of two colours
	add.w	d1,d2
	lsr.w	#3,d2
	and.w	#31,d2
	move.w	d0,d3
	sub.w	d1,d3
	and.w	#64,d3
	lsr.w	#1,d3
	or.w	d3,d2
	add.w	#64,d2
.put:	move.b	d2,(a1)+
	addq.w	#1,d0
	cmp.w	#BACKWIDE,d0
	bne	.pixel
	move.w	#BACKWIDE,d2
	bsr	Planes
	addq.w	#1,d1
	cmp.w	#BACKHIGH,d1
	bne	.line
	; The ball, 32 across and down, of pens 128 to 191, and 0 for none of it.
	lea	Ball,a0
	moveq	#-16,d1
.row:	lea	Pixels,a1
	moveq	#-16,d0
.dot:	move.w	d0,d2
	muls.w	d2,d2
	move.w	d1,d3
	muls.w	d3,d3
	add.w	d3,d2
	moveq	#0,d4
	cmp.w	#15*15,d2
	bhi	.none
	move.w	d0,d2			; lit from up there on the left
	addq.w	#5,d2
	muls.w	d2,d2
	move.w	d1,d3
	addq.w	#5,d3
	muls.w	d3,d3
	add.w	d3,d2
	lsr.w	#3,d2
	move.w	#191,d4
	sub.w	d2,d4
	cmp.w	#128,d4
	bhs	.none
	move.w	#128,d4
.none:	move.b	d4,(a1)+
	addq.w	#1,d0
	cmp.w	#16,d0
	bne	.dot
	moveq	#32,d2
	bsr	Planes
	addq.w	#1,d1
	cmp.w	#16,d1
	bne	.row

	; 256 colours: stripes, the ball's, and the sprite's three from 17.
	lea	Palette,a0
	moveq	#0,d0
	move.w	#255,d1
.clear:	clr.l	(a0)+
	dbra	d1,.clear
	lea	Palette+(64*4),a0
	moveq	#31,d0
	moveq	#0,d1
.stripe: move.l	d1,d2			; blue, and 32 on from it green
	mulu.l	#$010204,d2
	add.l	#$101840,d2
	move.l	d2,(a0)
	move.l	d1,d2
	mulu.l	#$010402,d2
	add.l	#$103020,d2
	move.l	d2,32*4(a0)
	addq.l	#4,a0
	addq.w	#1,d1
	dbra	d0,.stripe
	lea	Palette+(128*4),a0
	moveq	#0,d1
.ball:	move.l	d1,d2
	mulu.l	#$020301,d2
	add.l	#$7F1808,d2
	move.l	d2,(a0)+
	addq.w	#1,d1
	cmp.w	#64,d1
	bne	.ball
	move.l	#$FFFFFF,Palette+(17*4)
	move.l	#$60C0FF,Palette+(18*4)
	move.l	#$2060C0,Palette+(19*4)
	rts

; d2 pixels at Pixels as a line of each of eight planes, to a0, which is moved on.
Planes:	movem.l	d0-d4/a1,-(sp)
	moveq	#0,d0			; the plane
.plane:	lea	Pixels,a1
	move.w	d2,d3
	lsr.w	#3,d3
	subq.w	#1,d3
.byte:	moveq	#7,d4
.bit:	btst	d0,(a1)+
	sne	d1
	add.b	d1,d1			; its top bit to the X flag, and into the byte
	addx.w	d5,d5
	dbra	d4,.bit
	move.b	d5,(a0)+
	dbra	d3,.byte
	addq.w	#1,d0
	cmp.w	#8,d0
	bne	.plane
	movem.l	(sp)+,d0-d4/a1
	rts

; Where ball d7 is in frame Now: d0 across and d1 down.
Place:	move.l	Now,d0
	move.w	d7,d1
	mulu.w	#45,d1
	add.w	d1,d0
	bsr	.sine
	muls.w	#140,d0
	asr.l	#8,d0
	add.w	#144,d0
	move.w	d0,-(sp)
	move.l	Now,d0
	add.w	d0,d0
	move.w	d7,d1
	mulu.w	#29,d1
	add.w	d1,d0
	bsr	.sine
	muls.w	#88,d0
	asr.l	#8,d0
	add.w	#132,d0
	move.w	d0,d1
	move.w	(sp)+,d0
	rts
.sine:	and.w	#511,d0
	move.w	d0,d1
	and.w	#255,d1
	move.w	#256,d2
	sub.w	d1,d2
	mulu.w	d2,d1
	lsr.l	#6,d1
	btst	#8,d0
	beq	.up
	neg.w	d1
.up:	move.w	d1,d0
	rts
