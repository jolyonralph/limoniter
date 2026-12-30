; ch09_blits.s - what the new blitter does, each once: a block, a copy through a mask, light added and taken away,
; an average, and lines with a pattern, inside a rectangle and outside one.
;
; Everything's given in pixels, and the blitter finds its own shifts and masks.
;
; The AAA Programming Manual, chapter 9. CC0: use it for anything.

	include	"aaa.i"
	include	"start.i"

WIDE	equ	640
BLOCK	equ	PIXEL16|COPY1|USED|$F0			; D = A, and A's one colour
COPY	equ	PIXEL16|COPY1|USED|USEA|$F0
THROUGH	equ	PIXEL16|COPY3|USED|USEC|USEB|USEA|$CA	; B where A is 1, else C
SUMS	equ	PIXEL16|COPY2|ARITHMETIC|PARTS|USED|USEA|USEB
ADD	equ	SUMS|4					; each gun of A and B, and no more than full
TAKE	equ	SUMS|6					; A less B, and no less than none
MEAN	equ	SUMS|7
PLAIN	equ	PIXEL16|LINE|$CA
INSIDE	equ	PIXEL16|LINE|(4<<21)|$CA		; only inside the clip rectangle
OUTSIDE	equ	PIXEL16|LINE|(7<<21)|$CA		; only outside it

; A block: its colour, then how far across and down it is, then how wide and high. An origin has across in its upper
; half, and a size has the height there.
FILL	MACRO
	move.l	#\1<<16|\1,d0
	move.l	#(\5<<16)|\4,d1
	move.l	#(\2<<16)|\3,d2
	bsr	Block
	ENDM

Init:	BITS	Picture,BLTDSRCPTX		; the blitter's addresses are of bits
	move.l	#WIDE<<16,BLTDSRCWDX(a5)
	bsr	Backdrop

	; The ball's picture, made by the processor once.
	bsr	BuildBall
	bsr	WaitBlitter
	BITS	Ball,BLTASRCPTX
	move.l	#64<<16,BLTASRCWDX(a5)
	move.l	#0,BLTAORGX(a5)
	move.l	#(64<<16)|64,BLTSIZEX(a5)
	; 1: as it is, black corners and all.
	move.l	#(40<<16)|24,BLTDORGX(a5)
	move.l	#COPY,BLTFUNCX(a5)
	; 2: through a mask. B is the picture, A the mask and C what's there: $CA is "B where A is 1, else C".
	bsr	WaitBlitter
	BITS	Mask,BLTASRCPTX
	BITS	Ball,BLTBSRCPTX
	move.l	#64<<16,BLTBSRCWDX(a5)
	move.l	#0,BLTBORGX(a5)
	move.l	#(160<<16)|24,BLTDORGX(a5)
	move.l	#THROUGH,BLTFUNCX(a5)
	; 3, 4 and 5: with what's on the screen, which is A, at the same place as D. B's the ball.
	bsr	WaitBlitter
	BITS	Picture,BLTASRCPTX
	move.l	#WIDE<<16,BLTASRCWDX(a5)
	move.l	#(280<<16)|24,d0
	move.l	#ADD,d1
	bsr	Sum
	move.l	#(400<<16)|24,d0
	move.l	#TAKE,d1
	bsr	Sum
	move.l	#(520<<16)|24,d0
	move.l	#MEAN,d1
	bsr	Sum

	; Lines: a fan, a fan inside a rectangle, and what of one is outside it.
	bsr	WaitBlitter
	BITS	Picture,BLTLMAPPTX
	move.l	#WIDE<<16,BLTLMAPWDX(a5)
	move.l	#-1,BLTLPMSKX(a5)
	move.l	#$7FFF7FFF,BLTLCOLORX(a5)
	move.l	#-1,BLTLPATRNX(a5)
	moveq	#40,d3
	move.l	#PLAIN,d4
	bsr	Fan
	bsr	WaitBlitter
	move.l	#(260<<16)|160,BLTLCLPAX(a5)	; a corner, across and then down, and the one opposite
	move.l	#(380<<16)|230,BLTLCLPBX(a5)
	move.l	#$7FE07FE0,BLTLCOLORX(a5)
	move.l	#240,d3
	move.l	#INSIDE,d4
	bsr	Fan
	bsr	WaitBlitter
	move.l	#(460<<16)|160,BLTLCLPAX(a5)
	move.l	#(580<<16)|230,BLTLCLPBX(a5)
	move.l	#$F0F0F0F0,BLTLPATRNX(a5)
	move.l	#$03FF03FF,BLTLCOLORX(a5)
	move.l	#440,d3
	move.l	#OUTSIDE,d4
	bsr	Fan

	lea	List,a0
	move.w	#HIRES|PLANES1|ENBPLCN3,d0
	move.w	#CHUNKY|CLOCK28|BRDBLNK,d1
	bsr	Top
	CLONG	BPL1PTX,#Picture
	CEND
	move.l	#List,COP1LCX(a5)
	rts

Frame:	rts

Sum:	bsr	WaitBlitter
	move.l	d0,BLTAORGX(a5)
	move.l	d0,BLTDORGX(a5)
	move.l	d1,BLTFUNCX(a5)
	rts

; Bars of colour for the rest to be drawn on.
Backdrop:
	FILL	$1084,0,0,640,480
	FILL	$2108,8,8,624,464
	FILL	$4210,20,56,600,8
	FILL	$3000,40,300,170,150
	FILL	$0180,235,300,170,150
	FILL	$000C,430,300,170,150
	rts
Block:	bsr	WaitBlitter
	move.l	d0,BLTADATX(a5)
	move.l	d1,BLTSIZEX(a5)
	move.l	d2,BLTDORGX(a5)
	move.l	#BLOCK,BLTFUNCX(a5)
	rts

; Nine lines from a point d3 across, of the kind d4.
Fan:	moveq	#0,d5
.line:	bsr	WaitBlitter
	move.l	d3,d0
	swap	d0
	move.w	#130,d0
	move.l	d0,BLTLEND1X(a5)
	move.w	d5,d1
	mulu.w	#20,d1
	add.l	d3,d1
	swap	d1
	move.w	#260,d1
	move.l	d1,BLTLEND2X(a5)
	move.l	d4,BLTLFUNCX(a5)
	addq.w	#1,d5
	cmp.w	#9,d5
	bne	.line
	rts

; A ball lit from the upper left, 64 across, and its mask: all ones where it is.
BuildBall:
	lea	Ball,a0
	lea	Mask,a1
	moveq	#-32,d1
.line:	moveq	#-32,d0
.pixel:	move.w	d0,d2
	muls.w	d2,d2
	move.w	d1,d3
	muls.w	d3,d3
	add.l	d3,d2
	moveq	#0,d4
	moveq	#0,d5
	cmp.w	#31*31,d2
	bhi	.out
	moveq	#-1,d5
	move.w	d0,d2			; how far from where the light falls
	add.w	#12,d2
	muls.w	d2,d2
	move.w	d1,d3
	add.w	#12,d3
	muls.w	d3,d3
	add.l	d3,d2
	divu.w	#64,d2
	moveq	#31,d4
	sub.w	d2,d4
	bpl	.lit
	moveq	#0,d4
.lit:	move.w	d4,d3			; red full, green a half of it and blue a quarter
	lsl.w	#5,d3
	lsr.w	#1,d4
	or.w	d4,d3
	lsl.w	#5,d3
	lsr.w	#1,d4
	or.w	d4,d3
	move.w	d3,d4
.out:	move.w	d4,(a0)+
	move.w	d5,(a1)+
	addq.w	#1,d0
	cmp.w	#32,d0
	bne	.pixel
	addq.w	#1,d1
	cmp.w	#32,d1
	bne	.line
	rts

	SECTION	pictures,BSS_C
Picture: ds.b	WIDE*480*2
Ball:	ds.b	64*64*2
Mask:	ds.b	64*64*2
List:	ds.l	64
