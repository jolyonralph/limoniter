; ch09_sort.s - the blitter as a counter of pixels: it sorts a row of them, and then says how many there are of each.
;
; At the top are 128 values as they came, in the middle the same ones sorted, and below how many of each value there
; were. That's a histogram made with no processor, which is what choosing the best 256 colours begins with.
;
; The AAA Programming Manual, chapter 9. CC0: use it for anything.

	include	"aaa.i"
	include	"start.i"

COUNT	equ	128
SORTING	equ	PIXEL8|SORT|USEA|USED		; A, by itself
COUNTING equ	PIXEL8|TALLY|USEA|USED		; runs of the same pixel in A, to D

; The bars are drawn by the blitter too, as blocks of one pen.
BLOCK	equ	PIXEL8|COPY1|USED|$F0

Init:	; Values from 0 to 31, by a simple way of getting ones that look like chance.
	lea	Values,a0
	move.l	#$1234567,d0
	moveq	#COUNT-1,d1
.value:	mulu.l	#1103515245,d0
	add.l	#12345,d0
	move.l	d0,d2
	swap	d2
	and.w	#31,d2
	move.b	d2,(a0)+
	dbra	d1,.value

	move.l	#$FF4030,COLORNW+4(a5)
	move.l	#$40C0FF,COLORNW+8(a5)
	move.l	#$FFD040,COLORNW+12(a5)
	move.l	#$181828,COLORNW(a5)

	moveq	#1,d6				; the pen
	move.w	#150,d5				; the line they stand on
	bsr	Bars

	; Sorted where they are: one row of COUNT pixels.
	bsr	WaitBlitter
	BITS	Values,BLTASRCPTX
	move.l	#COUNT<<16,BLTASRCWDX(a5)
	move.l	#0,BLTAORGX(a5)
	move.l	#(1<<16)|COUNT,BLTSIZEX(a5)
	move.l	#SORTING,BLTFUNCX(a5)
	bsr	WaitBlitter
	moveq	#2,d6
	move.w	#300,d5
	bsr	Bars

	; Counted: two longwords for each run, the pixel and how many.
	bsr	WaitBlitter
	BITS	Values,BLTASRCPTX
	move.l	#COUNT<<16,BLTASRCWDX(a5)
	move.l	#0,BLTAORGX(a5)
	BITS	Runs,BLTDSRCPTX
	move.l	#0,BLTDORGX(a5)
	move.l	#(1<<16)|COUNT,BLTSIZEX(a5)
	move.l	#COUNTING,BLTFUNCX(a5)
	bsr	WaitBlitter
	lea	Runs,a3
	moveq	#0,d7
	moveq	#3,d6
.run:	move.l	(a3)+,d0			; the pixel, which says where the bar goes
	mulu.w	#20,d0
	move.w	d0,d3
	move.l	(a3)+,d0			; how many of it
	add.w	d0,d7
	mulu.w	#12,d0
	move.w	#470,d5
	moveq	#16,d4
	bsr	Bar
	cmp.w	#COUNT,d7			; till they're all accounted for
	blo	.run

	lea	List,a0
	move.w	#HIRES|PLANES1|ENBPLCN3,d0
	move.w	#HALF8|CLOCK28|BRDBLNK,d1
	bsr	Top
	CLONG	BPL1PTX,#Picture
	CEND
	move.l	#List,COP1LCX(a5)
	rts

Frame:	rts

; The values as bars of the pen d6, standing on line d5.
Bars:	lea	Values,a3
	moveq	#0,d3
.each:	moveq	#0,d0
	move.b	(a3)+,d0
	addq.w	#1,d0
	lsl.w	#2,d0
	moveq	#4,d4
	bsr	Bar
	addq.w	#5,d3
	cmp.w	#COUNT*5,d3
	bne	.each
	rts

; A bar d3 across, d4 wide and d0 high, on line d5, of the pen d6.
Bar:	move.w	d0,d2
	bsr	WaitBlitter
	BITS	Picture,BLTDSRCPTX
	move.l	#640<<16,BLTDSRCWDX(a5)
	move.l	d6,d0
	mulu.l	#$01010101,d0
	move.l	d0,BLTADATX(a5)
	move.w	d2,d0
	swap	d0
	move.w	d4,d0
	move.l	d0,BLTSIZEX(a5)
	move.w	d3,d0
	swap	d0
	move.w	d5,d0
	sub.w	d2,d0
	move.l	d0,BLTDORGX(a5)
	move.l	#BLOCK,BLTFUNCX(a5)
	rts

	SECTION	pictures,BSS_C
Picture: ds.b	640*480
Values:	ds.b	COUNT
Runs:	ds.l	2*COUNT
List:	ds.l	64
