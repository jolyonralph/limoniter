; ch07_kinds.s - four kinds of pixel on one screen: the same colours in each, a band to a kind.
;
; From the top: a byte to a pixel (256 colours of a table), a word (32,768), packed (two of the 256 for each four by
; four), and hybrid (24 bits, in a plane of bytes for each of red, green and blue). The copper changes the kind of
; pixel between bands, in a few lines of border: it takes effect from the line after.
;
; The AAA Programming Manual, chapter 7. CC0: use it for anything.

	include	"aaa.i"
	include	"start.i"

HIGH	equ	112			; lines to a band, a multiple of four for the packed kind
STEP	equ	120			; and with the border after it

Init:	bsr	Table
	bsr	Bytes
	bsr	Words
	bsr	Packed
	bsr	Planes

	lea	List,a0
	move.w	#HIRES|ENBPLCN3,d0	; no planes: border till the first band
	move.w	#HALF8|CLOCK28|BRDBLNK,d1
	bsr	Top
	lea	Bands(pc),a1
	moveq	#40,d2			; the line a band's first is fetched on
.band:	move.w	(a1)+,d1		; its kind, and how many planes that has
	move.w	(a1)+,d3
	; In the border: what it is and where it is. Pixel 12 is past where a line's registers are taken up.
	move.w	d2,d0
	subq.w	#3,d0
	bsr	WaitLine
	CWORD	BPLCON3,d1
	CLONG	BPL1PTX,(a1)+
	CLONG	BPL1PTX+8,(a1)+		; plane 3
	CLONG	BPL1PTX+16,(a1)+	; and plane 5
	move.w	d2,d0
	bsr	WaitLine
	CWORD	BPLCON0,d3
	add.w	#HIGH,d2
	move.w	d2,d0
	bsr	WaitLine
	CWORD	BPLCON0,#HIRES|ENBPLCN3
	add.w	#STEP-HIGH,d2
	cmp.w	#40+(4*STEP),d2
	bne	.band
	CEND
	move.l	#List,COP1LCX(a5)
	rts

Frame:	rts

; Waits for line d0, pixel 12.
WaitLine: swap	d0
	move.w	#12|1,d0
	move.l	d0,(a0)+
	move.l	#$07FF87FC,(a0)+
	rts

Bands:	dc.w	HALF8|CLOCK28|BRDBLNK,HIRES|PLANES1|ENBPLCN3
	dc.l	ByteRows,0,0
	dc.w	CHUNKY|CLOCK28|BRDBLNK,HIRES|PLANES1|ENBPLCN3
	dc.l	WordRows,0,0
	dc.w	PACKLUT|CLOCK28|BRDBLNK,HIRES|PLANES1|ENBPLCN3
	dc.l	PackedRows,0,0
	dc.w	HYBRID|CLOCK28|BRDBLNK,HIRES|PLANES5|ENBPLCN3
	dc.l	Blue,Green,Red		; in planes 1, 3 and 5

; The colour at d0 across (0 to 639) and d1 down (0 to HIGH-1): red d2, green d3 and blue d4, 0 to 255.
Colour:	move.w	d0,d2
	mulu.w	#51,d2			; red grows to the right
	lsr.l	#7,d2
	move.w	d1,d3
	mulu.w	#73,d3			; and green downwards
	lsr.l	#5,d3
	move.w	#254,d4			; blue's what red isn't
	sub.w	d2,d4
	rts

; The 256 colours: three bits of red, three of green and two of blue.
Table:	lea	COLORNW(a5),a0
	moveq	#0,d7
.next:	move.l	d7,d2
	lsr.w	#5,d2
	mulu.w	#36,d2
	move.l	d7,d3
	lsr.w	#2,d3
	and.w	#7,d3
	mulu.w	#36,d3
	move.l	d7,d4
	and.w	#3,d4
	mulu.w	#85,d4
	lsl.l	#8,d2
	or.w	d3,d2
	lsl.l	#8,d2
	or.b	d4,d2
	move.l	d2,(a0)+
	addq.w	#1,d7
	cmp.w	#256,d7
	bne	.next
	rts

; Which of those is nearest below the colour at d0, d1: d5.
Number:	bsr	Colour
	move.w	d2,d5
	and.w	#$E0,d5
	lsr.w	#5,d3
	lsl.w	#2,d3
	or.w	d3,d5
	lsr.w	#6,d4
	or.w	d4,d5
	rts

Bytes:	lea	ByteRows,a0
	moveq	#0,d1
.line:	moveq	#0,d0
.pixel:	bsr	Number
	move.b	d5,(a0)+
	addq.w	#1,d0
	cmp.w	#640,d0
	bne	.pixel
	addq.w	#1,d1
	cmp.w	#HIGH,d1
	bne	.line
	rts

; A bit to spare, then five each of red, green and blue.
Words:	lea	WordRows,a0
	moveq	#0,d1
.line:	moveq	#0,d0
.pixel:	bsr	Colour
	lsr.w	#3,d2
	lsr.w	#3,d3
	lsr.w	#3,d4
	lsl.w	#5,d2
	or.w	d3,d2
	lsl.w	#5,d2
	or.w	d4,d2
	move.w	d2,(a0)+
	addq.w	#1,d0
	cmp.w	#640,d0
	bne	.pixel
	addq.w	#1,d1
	cmp.w	#HIGH,d1
	bne	.line
	rts

; A longword for four by four: the colour where a bit's 0, the colour where it's 1, and the sixteen bits from the top
; left. Here the second's that of three pixels on and three down, in a chequer, which looks like the colour between them.
Packed:	lea	PackedRows,a0
	moveq	#0,d1
.line:	moveq	#0,d0
.block:	bsr	Number
	move.b	d5,(a0)+
	addq.w	#3,d0
	addq.w	#3,d1
	bsr	Number
	move.b	d5,(a0)+
	addq.w	#1,d0
	subq.w	#3,d1
	move.w	#$A5A5,(a0)+
	cmp.w	#640,d0
	bne	.block
	addq.w	#4,d1
	cmp.w	#HIGH,d1
	bne	.line
	rts

Planes:	lea	Red,a0
	lea	Green,a1
	lea	Blue,a2
	moveq	#0,d1
.line:	moveq	#0,d0
.pixel:	bsr	Colour
	move.b	d2,(a0)+
	move.b	d3,(a1)+
	move.b	d4,(a2)+
	addq.w	#1,d0
	cmp.w	#640,d0
	bne	.pixel
	addq.w	#1,d1
	cmp.w	#HIGH,d1
	bne	.line
	rts

	SECTION	pictures,BSS_C
ByteRows: ds.b	640*HIGH
WordRows: ds.b	640*HIGH*2
PackedRows: ds.b 640*HIGH/4
Red:	ds.b	640*HIGH
Green:	ds.b	640*HIGH
Blue:	ds.b	640*HIGH
List:	ds.l	256
