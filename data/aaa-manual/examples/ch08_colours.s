; ch08_colours.s - a picture of only sixteen pens, with 4,800 colours in it: the copper fills all sixteen again on
; each of 300 lines, by a single MOVE.
;
; Below it are four bars that are one list, called four times: its WAITs are for a place along a line, whichever line.
;
; The AAA Programming Manual, chapter 8. CC0: use it for anything.

	include	"aaa.i"
	include	"start.i"

; The picture: 16 columns of 40 pixels, four bits to a pixel, and every line the same: so there's only one line of
; it, and a modulo that goes back.
Init:	lea	Line,a0
	moveq	#0,d1
.column: move.l	d1,d0
	mulu.l	#$11111111,d0
	moveq	#4,d2			; 40 pixels of four bits are five longwords
.long:	move.l	d0,(a0)+
	dbra	d2,.long
	addq.w	#1,d1
	cmp.w	#16,d1
	bne	.column

	bsr	BuildBar
	lea	List,a0
	move.w	#HIRES|PLANES1|ENBPLCN3,d0
	move.w	#HALF4|CLOCK28|BRDBLNK,d1
	bsr	Top
	CWORD	BPL1MOD,#-320
	CLONG	BPL1PTX,#Line

	; 300 lines whose colours are all different: a WAIT and one MOVE to a line.
	moveq	#40,d7			; the line
.line:	moveq	#0,d0
	move.w	d7,d0
	swap	d0
	addq.w	#1,d0			; line d7, pixel 0
	move.l	d0,(a0)+
	move.l	#$07FF87FC,(a0)+
	CLONG	DMACONX,#SETCLRX|COPPRI	; every bus cycle there is, till the next WAIT
	move.w	d7,d5
	sub.w	#40,d5
	mulu.w	#218,d5			; 0 to 299 made 0 to 255
	lsr.l	#8,d5
	bsr	Pens
	addq.w	#1,d7
	cmp.w	#340,d7
	bne	.line

	; Then four bars, which are one list called four times: where to come back to, what to call, and go.
.bar:	moveq	#0,d0
	move.w	d7,d0
	swap	d0
	addq.w	#1,d0
	move.l	d0,(a0)+
	move.l	#$07FF87FC,(a0)+
	lea	24(a0),a1		; the instruction after these three
	CLONG	COP2LCX,a1
	CLONG	COP3LC,#Bar		; after the WAIT, which puts COP3LC and COP4LC back as they were
	CLONG	COPJMP3,#0
	add.w	#46,d7
	cmp.w	#340+(4*46),d7
	bne	.bar
	CEND
	move.l	#List,COP1LCX(a5)
	rts

; The bar: 32 lines, lighter to the middle, then black. Its WAITs are for pixel 12 of a line and no other, but any
; line: with bit 31 of the second half set the beam has to be right there, and the mask leaves the line out.
BuildBar:
	lea	Bar,a0
	moveq	#0,d7
.line:	move.l	#12|1,(a0)+
	move.l	#$800087FC,(a0)+
	CLONG	DMACONX,#SETCLRX|COPPRI
	move.w	d7,d5
	lsl.w	#4,d5
	cmp.w	#16,d7
	blo	.half
	move.w	#31*16,d0
	sub.w	d5,d0
	move.w	d0,d5
.half:	bsr	Pens
	addq.w	#1,d7
	cmp.w	#32,d7
	bne	.line
	move.l	#12|1,(a0)+
	move.l	#$800087FC,(a0)+
	CMANY	COLORNW,16
	moveq	#15,d0
.black:	clr.l	(a0)+
	dbra	d0,.black
	CLONG	COPJMP2,#0		; back
	rts

; The MOVE at a0 that fills sixteen pens: red by the pen, green by d5 (0 to 255) and blue the other way.
Pens:	CMANY	COLORNW,16
	moveq	#0,d6
.pen:	move.w	d6,d2
	mulu.w	#17,d2
	move.w	#255,d4
	sub.w	d5,d4
	lsl.l	#8,d2
	or.w	d5,d2
	lsl.l	#8,d2
	or.b	d4,d2
	move.l	d2,(a0)+
	addq.w	#1,d6
	cmp.w	#16,d6
	bne	.pen
	rts

Frame:	rts

	SECTION	pictures,BSS_C
Line:	ds.l	80
Bar:	ds.l	(33*21)+8
List:	ds.l	64+(300*21)+(4*8)
