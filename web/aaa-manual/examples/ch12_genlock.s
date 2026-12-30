; ch12_genlock.s - titles over a video: holes by a colour of the table, wherever it is on the screen and as many of the
; 256 as you like. The strip at the bottom hides the video, and a disc that isn't there goes to and fro in it.
;
; Fit the genlock in the Amiga's panel, and give it a video. Without one, what's a hole is the colour beneath: purple.
;
; The AAA Programming Manual, chapter 12. CC0: use it for anything.

TELEVISION equ	1			; a genlock goes by a television's timing, and so must we
	include	"aaa.i"
	include	"start.i"

KEY	equ	1<<31			; with a colour in the table: the video shows here

Init:	; The upper 200 lines are pen 0, all hole. The strip is pens 32 to 95, and what isn't there of it pen 1.
	lea	Picture,a0
	move.w	#(320*200/4)-1,d0
.hole:	clr.l	(a0)+
	dbra	d0,.hole
	moveq	#0,d1
.line:	moveq	#0,d0
.pixel:	move.w	d0,d2
	add.w	d1,d2
	lsr.w	#2,d2
	and.w	#63,d2
	add.w	#32,d2
	move.b	d2,(a0)+
	addq.w	#1,d0
	cmp.w	#320,d0
	bne	.pixel
	addq.w	#1,d1
	cmp.w	#56,d1
	bne	.line
	lea	Picture,a0		; and another, to draw on while the first's shown
	lea	Second,a1
	move.w	#(320*256/4)-1,d0
.copy:	move.l	(a0)+,(a1)+
	dbra	d0,.copy

	; The strip by itself, and the disc's shape: 1 where it is.
	lea	Picture+(200*320),a0
	lea	Strip,a1
	move.w	#(320*56/4)-1,d0
.strip:	move.l	(a0)+,(a1)+
	dbra	d0,.strip
	lea	Shape,a0
	moveq	#-24,d1
.row:	moveq	#-24,d0
.dot:	move.w	d0,d2
	muls.w	d2,d2
	move.w	d1,d3
	muls.w	d3,d3
	add.w	d3,d2
	cmp.w	#24*24,d2
	scs	(a0)+
	addq.w	#1,d0
	cmp.w	#24,d0
	bne	.dot
	addq.w	#1,d1
	cmp.w	#24,d1
	bne	.row

	move.l	#KEY|$602060,COLORNW(a5)
	move.l	#KEY|$A040A0,COLORNW+4(a5)
	lea	COLORNW+(32*4)(a5),a0
	moveq	#0,d0
.shade:	move.w	d0,d1			; there and back
	btst	#5,d1
	beq	.up
	not.w	d1
.up:	and.l	#31,d1
	mulu.l	#$020407,d1
	add.l	#$102020,d1
	move.l	d1,(a0)+		; no KEY: solid
	addq.w	#1,d0
	cmp.w	#64,d0
	bne	.shade

	lea	List,a0
	CLONG	DIWSTRTX,#($2C<<16)|258
	CLONG	DIWSTOPX,#($12C<<16)|898
	CWORD	DDFSTRT,#$8036
	CWORD	DDFSTOP,#$80CE
	CWORD	BPLCON1,#0
	CWORD	BPLCON2,#$0400		; ZDCTEN: the table's own bits say where the video is
	CWORD	BPLCON3,#HALF8|$0010	; and never in the border, which is colour 0 too (BRDNTRAN)
	CWORD	BPLCON4,#$0011
	CWORD	BPL1MOD,#0
	CWORD	BPLCON0,#PLANES1|ENBPLCN3
	move.l	a0,Pointer
	CLONG	BPL1PTX,#Picture
	CEND
	move.l	#List,COP1LCX(a5)
	clr.l	Now
	clr.l	Was
	rts

; The disc is only pens changed for others: 1 where it is, and the strip's own put back where it was.
Frame:	addq.l	#1,Now
	lea	Picture,a2
	lea	Was,a3
	btst	#0,Now+3
	beq	.this
	lea	Second,a2
	addq.l	#2,a3
.this:	move.w	(a3),d5
	bsr	PutBack
	move.l	Now,d5
	and.w	#511,d5
	cmp.w	#256,d5
	blo	.right
	not.w	d5
	and.w	#255,d5
.right:	move.w	d5,(a3)
	bsr	Disc
	move.l	Pointer,a0		; shown from the next frame
	move.l	a2,4(a0)
	rts

; On the picture a2, at d5 across. PutBack is the strip as it was, a longword at a time from a copy that's in fast RAM,
; and Disc is pen 1 wherever the shape is.
PutBack: lea	Strip+(4*320),a0
	lea	(200+4)*320(a2),a1
	add.w	d5,a0
	add.w	d5,a1
	moveq	#47,d1
.line:	moveq	#11,d0
.four:	move.l	(a0)+,(a1)+
	dbra	d0,.four
	lea	320-48(a0),a0
	lea	320-48(a1),a1
	dbra	d1,.line
	rts

Disc:	lea	Shape,a0
	lea	(200+4)*320(a2),a1
	add.w	d5,a1
	moveq	#47,d1
.line:	moveq	#47,d0
.pixel:	tst.b	(a0)+
	beq	.next
	move.b	#1,(a1)
.next:	addq.l	#1,a1
	dbra	d0,.pixel
	lea	320-48(a1),a1
	dbra	d1,.line
	rts

	SECTION	variables,BSS
Now:	ds.l	1
Was:	ds.w	2			; where the disc is on each picture
Pointer: ds.l	1
Strip:	ds.b	320*56
Shape:	ds.b	48*48

	SECTION	pictures,BSS_C
Picture: ds.b	320*256
Second:	ds.b	320*256
List:	ds.l	64
