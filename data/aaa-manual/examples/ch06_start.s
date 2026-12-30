; ch06_start.s - the smallest whole program on the hardware: a picture of 640x480 in 32,768 colours.
;
; The AAA Programming Manual, chapter 6. CC0: use it for anything.
; Press F9 to run it, with the Amiga set to one of the AAA models. A click ends it.

	include	"aaa.i"
	include	"start.i"

; Red across, green down, and blue where they meet. A word to a pixel: 0RRRRRGG GGGBBBBB.
Init:	lea	Picture,a0
	moveq	#0,d1			; down
.line:	moveq	#0,d0			; across
.pixel:	move.w	d0,d2
	mulu.w	#51,d2			; 0 to 639 made 0 to 31
	lsr.w	#8,d2
	lsr.w	#2,d2
	move.w	d1,d3
	mulu.w	#17,d3			; 0 to 479 made 0 to 31
	lsr.w	#8,d3
	move.w	d2,d4
	and.w	d3,d4
	lsl.w	#5,d2
	or.w	d3,d2
	lsl.w	#5,d2
	or.w	d4,d2
	move.w	d2,(a0)+
	addq.w	#1,d0
	cmp.w	#640,d0
	bne	.pixel
	addq.w	#1,d1
	cmp.w	#480,d1
	bne	.line

	lea	List,a0
	move.w	#HIRES|PLANES1|ENBPLCN3,d0
	move.w	#CHUNKY|CLOCK28|BRDBLNK,d1
	bsr	Top
	CLONG	BPL1PTX,#Picture
	CEND
	move.l	#List,COP1LCX(a5)
	rts

Frame:	rts

	SECTION	pictures,BSS_C
Picture: ds.b	640*480*2
List:	ds.l	64
