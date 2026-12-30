; ch09_chain.s - blits that start each other: twenty-four balls taken off and put on again every frame, by a list that the
; copper gives the blitter. The processor only writes where the balls go.
;
; Two screens are used in turn. The list for a frame wipes the balls that were on the hidden one two frames ago and
; draws them in their new places, and COPBLITLC says where the copper goes on each time the blitter's done.
;
; The AAA Programming Manual, chapter 9. CC0: use it for anything.

	include	"aaa.i"
	include	"start.i"

BALLS	equ	24
SIZE	equ	32
WIPE	equ	PIXEL8|COPY1|USED|$F0			; D = A's constant
THROUGH	equ	PIXEL8|COPY3|USEA|USEB|USEC|USED|$CA	; D = B where A is 1, else D as it was
; All of them, and the picture, have to come to less than a frame. In 32,768 colours they don't, quite.

Init:	bsr	BuildBall
	; What doesn't change is written once: the size of each picture, and where A and B begin in theirs.
	BITS	Mask,BLTASRCPTX
	BITS	Ball,BLTBSRCPTX
	move.l	#SIZE<<16,d0
	move.l	d0,BLTASRCWDX(a5)
	move.l	d0,BLTBSRCWDX(a5)
	move.l	#640<<16,BLTDSRCWDX(a5)
	move.l	#(SIZE<<16)|SIZE,BLTSIZEX(a5)
	move.l	#0,BLTAORGX(a5)
	move.l	#0,BLTBORGX(a5)
	move.l	#0,BLTADATX(a5)			; the wipe's colour
	; Two frame lists alike but for the screen they show, and two of places, all far enough off to start with.
	lea	List0,a0
	lea	Screen0,a2
	bsr	FrameList
	lea	List1,a0
	lea	Screen1,a2
	bsr	FrameList
	lea	Places0,a0
	moveq	#(2*BALLS)-1,d0
.place:	move.l	#(8<<16)|8,(a0)+
	dbra	d0,.place
	clr.l	Number
	move.l	#0,GENERALW(a5)
	move.l	#List0,COP1LCX(a5)
	rts

FrameList:
	move.w	#HIRES|PLANES1|ENBPLCN3,d0
	move.w	#HALF8|CLOCK28|BRDBLNK,d1
	bsr	Top
	CLONG	BPL1PTX,a2
	CEND
	rts

Frame:	addq.l	#1,Number
	; One screen's shown while the other's drawn on, and that one's shown from the next frame: COP1LCX isn't looked at
	; until then.
	lea	List1,a0
	lea	Screen1,a2
	lea	Places1,a3
	btst	#0,Number+3
	beq	.this
	lea	List0,a0
	lea	Screen0,a2
	lea	Places0,a3
.this:	move.l	a0,COP1LCX(a5)
	; The last frame's blits have to be over. The blitter not being busy won't do: it isn't between two of them either.
	; So the list's last instruction puts the frame's number in GENERALW, for the processor to look for.
	move.l	Number,d0
	subq.l	#1,d0
.last:	cmp.l	GENERALR(a5),d0
	bne	.last
	; The blitter's list. It begins as COINTREW asks for it, for the blitter to be going.
	lea	Blits,a0
	move.l	a2,d0
	lsl.l	#3,d0
	CLONG	BLTDSRCPTX,d0
	; Wipe them all from where they were on this screen...
	moveq	#BALLS-1,d7
	move.l	a3,a4
.wipe:	move.l	(a4)+,d0
	move.l	#WIPE,d1
	bsr	.blit
	dbra	d7,.wipe
	; ...and draw them where they're to be.
	moveq	#0,d7
.draw:	bsr	Place
	move.l	d0,(a3)+
	move.l	#THROUGH,d1
	bsr	.blit
	addq.w	#1,d7
	cmp.w	#BALLS,d7
	bne	.draw
	CLONG	GENERALW,Number
	CLONG	COPRETC,#0			; no more of them
	move.l	#Blits,COPBLITLC(a5)
	move.l	#$00010001,COINTREW(a5)		; the blitter's finishing may start the copper, and it's to start now
	rts

; One blit: d0 is where, and d1 what. The copper goes on after it once the blitter's done.
.blit:	lea	32(a0),a1
	CLONG	COPBLITLC,a1
	CLONG	BLTDORGX,d0
	CLONG	BLTFUNCX,d1			; and this starts it
	CLONG	COPRET,#0			; back to the picture's list till then
	rts

; Where ball d7 is: d0. Two sines of its own, by the frame.
Place:	move.l	Number,d0
	add.w	d0,d0
	move.w	d7,d1
	mulu.w	#23,d1
	add.w	d1,d0
	bsr	.sine
	muls.w	#290,d0
	asr.l	#8,d0
	add.w	#304,d0
	move.w	d0,d2
	move.l	Number,d0
	mulu.w	#3,d0
	move.w	d7,d1
	mulu.w	#31,d1
	add.w	d1,d0
	bsr	.sine
	muls.w	#210,d0
	asr.l	#8,d0
	add.w	#224,d0
	swap	d2
	move.w	d0,d2
	move.l	d2,d0
	rts
; A sine good enough for this, of d0 (512 to a turn): two parabolas, -256 to 256.
.sine:	and.w	#511,d0
	move.w	d0,d1
	and.w	#255,d1
	move.w	#256,d3
	sub.w	d1,d3
	mulu.w	d3,d1				; 16384 in the middle
	lsr.l	#6,d1
	btst	#8,d0
	beq	.up
	neg.w	d1
.up:	move.w	d1,d0
	rts

; A ball and its mask, a byte to a pixel in both, and its 32 greens.
BuildBall:
	lea	Ball,a0
	lea	Mask,a1
	moveq	#-SIZE/2,d1
.line:	moveq	#-SIZE/2,d0
.pixel:	move.w	d0,d2
	muls.w	d2,d2
	move.w	d1,d3
	muls.w	d3,d3
	add.w	d3,d2
	moveq	#0,d5
	cmp.w	#15*15,d2
	bhi	.out
	moveq	#-1,d5
.out:	lsr.w	#4,d2
	moveq	#31,d3
	sub.w	d2,d3
	sub.w	d2,d3
	bpl	.lit
	moveq	#0,d3
.lit:	move.b	d3,(a0)+
	move.b	d5,(a1)+
	addq.w	#1,d0
	cmp.w	#SIZE/2,d0
	bne	.pixel
	addq.w	#1,d1
	cmp.w	#SIZE/2,d1
	bne	.line
	lea	COLORNW(a5),a0
	moveq	#0,d0
.green:	move.l	d0,d1
	mulu.l	#$000804,d1
	move.l	d1,(a0)+
	addq.w	#1,d0
	cmp.w	#32,d0
	bne	.green
	rts

	SECTION	variables,BSS
Number:	ds.l	1
Places0: ds.l	BALLS			; where the balls are on each screen
Places1: ds.l	BALLS

	SECTION	pictures,BSS_C
Screen0: ds.b	640*480
Screen1: ds.b	640*480
Ball:	ds.b	SIZE*SIZE
Mask:	ds.b	SIZE*SIZE
List0:	ds.l	64
List1:	ds.l	64
Blits:	ds.l	(BALLS*2*8)+16
