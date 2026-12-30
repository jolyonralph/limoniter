; ch16_after.s - ch16_before.s for the AAA chips: the same game, pictures and 50 frames a second, its planes made into
; pixels as they're loaded.
;
; The border's white while it draws, as there. A click ends it.
;
; The AAA Programming Manual, chapter 16. CC0: use it for anything.

TELEVISION equ	1
	include	"aaa.i"
	include	"start.i"

COPY	equ	PIXEL8|COPY1|USEA|USED|$F0		; D = A
THROUGH	equ	PIXEL8|COPY3|USEA|USEB|USEC|USED|$CA	; D = B where A is 1, else D as it was

Init:	bsr	Artwork				; the game's own, in planes
	; Its pictures as pixels, a byte to each. The screens are the background to begin with.
	lea	Back,a0
	lea	Clean,a1
	moveq	#320/8,d0
	move.w	#256,d1
	bsr	PlanesToPixels
	lea	Ball,a0
	lea	Pieces,a1
	moveq	#32/8,d0
	moveq	#32,d1
	bsr	PlanesToPixels
	; A mask of pixels: all ones where the ball isn't pen 0.
	lea	Pieces,a0
	lea	Mask,a1
	move.w	#(32*32)-1,d0
.mask:	tst.b	(a0)+
	sne	(a1)+
	dbra	d0,.mask
	lea	Clean,a0
	lea	Screen0,a1
	lea	Screen1,a2
	move.w	#(320*256/4)-1,d0
.back:	move.l	(a0),(a1)+
	move.l	(a0)+,(a2)+
	dbra	d0,.back
	lea	Were,a0
	moveq	#(2*BALLS)-1,d0
.were:	clr.l	(a0)+
	dbra	d0,.were
	; The colours: 256 longwords, each a whole colour.
	lea	Palette,a0
	lea	COLORNW(a5),a1
	move.w	#255,d0
.colour: move.l	(a0)+,(a1)+
	dbra	d0,.colour

	; The sprite's picture is as it was, but that its position and control are a longword each, with room after them;
	; and that it has to begin at a multiple of sixteen, where eight did for AA.
	move.l	#ShipRoom+15,d0
	and.w	#$FFF0,d0
	move.l	d0,Ship
	move.l	d0,a0
	clr.l	(a0)+
	clr.l	(a0)+
	clr.l	(a0)+
	clr.l	(a0)+
	moveq	#31,d0
	move.l	#$80000000,d1
.ship:	move.l	d1,(a0)+
	move.l	d1,d2
	moveq	#31,d3
	moveq	#0,d4
.turn:	lsr.l	#1,d2
	addx.l	d4,d4
	dbra	d3,.turn
	move.l	d4,(a0)+
	move.l	d1,d2
	lsr.l	#3,d2
	move.l	d2,(a0)+
	lsl.l	#3,d4
	move.l	d4,(a0)+
	asr.l	#1,d1
	dbra	d0,.ship

	; The list, by longwords.
	lea	List,a0
	CLONG	DIWSTRTX,#($2C<<16)|258
	CLONG	DIWSTOPX,#($12C<<16)|898
	CWORD	DDFSTRT,#$8036
	CWORD	DDFSTOP,#$80CE
	CWORD	BPLCON1,#0
	CWORD	BPLCON2,#$0024
	CWORD	BPLCON3,#HALF8
	CWORD	BPLCON4,#$0011
	CWORD	BPL1MOD,#0			; there are no other planes to go past
	CWORD	BPLCON0,#PLANES1|ENBPLCN3
	move.l	a0,Pointers
	CLONG	BPL1PTX,#0
	CLONG	SPRPOSX,#1<<27			; 64 pixels: there's no FMODE to say it
	CLONG	SPRPTX,Ship
	lea	SPRPTX+4,a1
	moveq	#6,d1
.none:	move.l	a1,(a0)+
	move.l	#Nothing,(a0)+
	addq.l	#4,a1
	dbra	d1,.none
	; The sky: a MOVE to a line.
	moveq	#0,d3
.sky:	move.w	d3,d0
	add.w	#$2C,d0
	swap	d0
	move.w	#1,d0
	move.l	d0,(a0)+
	move.l	#$07FF87FC,(a0)+
	move.l	d3,d0
	mulu.l	#$050203,d0
	add.l	#$101050,d0
	CLONG	COLORNW+4,d0
	addq.w	#1,d3
	cmp.w	#SKY,d3
	bne	.sky
	CEND
	clr.l	Now

	; What the blits have in common.
	move.l	#320<<16,BLTDSRCWDX(a5)
	move.l	#(32<<16)|32,BLTSIZEX(a5)
	BITS	Pieces,BLTBSRCPTX
	move.l	#32<<16,BLTBSRCWDX(a5)
	move.l	#0,BLTBORGX(a5)
	move.l	#List,COP1LCX(a5)
	move.l	#SETCLRX|SPRENX,DMACONX(a5)
	rts

; A picture of interleaved planes at a0, d0 bytes by d1 lines, as pixels of eight bits at a1.
PlanesToPixels:
	movem.l	d2-d6/a2,-(sp)
.line:	move.w	d0,d2
	subq.w	#1,d2
.byte:	moveq	#7,d3				; eight pixels, from the left
.pixel:	move.l	a0,a2
	moveq	#0,d5
	moveq	#0,d4
.plane:	btst	d3,(a2)
	beq	.clear
	bset	d4,d5
.clear:	add.l	d0,a2				; the same line of the next plane
	addq.w	#1,d4
	cmp.w	#8,d4
	bne	.plane
	move.b	d5,(a1)+
	dbra	d3,.pixel
	addq.l	#1,a0
	dbra	d2,.byte
	move.l	d0,d2
	mulu.w	#7,d2
	add.l	d2,a0
	subq.w	#1,d1
	bne	.line
	movem.l	(sp)+,d2-d6/a2
	rts

Frame:	move.l	#$FFFFFF,COLORNW(a5)
	addq.l	#1,Now
	move.l	#Screen1,a2
	lea	Were,a3
	btst	#0,Now+3
	beq	.this
	move.l	#Screen0,a2
	lea	BALLS*4(a3),a3
.this:
	; Clean from where the balls were. Both pictures are the same shape, so one place does for both.
	move.l	a2,d0
	lsl.l	#3,d0
	move.l	d0,BLTDSRCPTX(a5)
	BITS	Clean,BLTASRCPTX
	move.l	#320<<16,BLTASRCWDX(a5)
	moveq	#BALLS-1,d7
	move.l	a3,a4
.restore: move.l (a4)+,d0
	bsr	WaitBlitter
	move.l	d0,BLTAORGX(a5)
	move.l	d0,BLTDORGX(a5)
	move.l	#COPY,BLTFUNCX(a5)
	dbra	d7,.restore
	; And the balls. No shift, no third word, no word address.
	bsr	WaitBlitter
	BITS	Mask,BLTASRCPTX
	move.l	#32<<16,BLTASRCWDX(a5)
	move.l	#0,BLTAORGX(a5)
	moveq	#0,d7
.draw:	bsr	Place
	swap	d0
	move.w	d1,d0				; across in the upper half, and down
	move.l	d0,(a3)+
	bsr	WaitBlitter
	move.l	d0,BLTDORGX(a5)
	move.l	#THROUGH,BLTFUNCX(a5)
	addq.w	#1,d7
	cmp.w	#BALLS,d7
	bne	.draw

	; The sprite. Across is in the finest pixels, two to one of these.
	move.l	Ship,a0
	move.l	#(1<<27)|(($2C+215)<<16)|($2C+215+32),(a0)
	move.l	Now,d0
	and.l	#255,d0
	add.w	d0,d0
	add.w	#258,d0
	move.l	d0,8(a0)
	bsr	WaitBlitter
	move.l	Pointers,a0			; shown from the next frame on
	move.l	a2,4(a0)
	move.l	#0,COLORNW(a5)
	rts

	include	"ch16_art.i"

	SECTION	variables,BSS
Now:	ds.l	1
Pointers: ds.l	1
Ship:	ds.l	1
Were:	ds.l	2*BALLS
Palette: ds.l	256
Pixels:	ds.b	320
Back:	ds.b	320*256			; only looked at by the processor now, so it can be anywhere
Ball:	ds.b	32*32

	SECTION	pictures,BSS_C
Clean:	ds.b	320*256
Screen0: ds.b	320*256
Screen1: ds.b	320*256
Pieces:	ds.b	32*32
Mask:	ds.b	32*32
ShipRoom: ds.b	(16*34)+16
Nothing: ds.l	8
List:	ds.l	600
