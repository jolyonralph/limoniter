; ch10_sprites.s - wide sprites, a sprite that repeats, a pair joined for fifteen colours, and an overlay: a plane
; of its own in front of a chunky picture.
;
; The AAA Programming Manual, chapter 10. CC0: use it for anything.

	include	"aaa.i"
	include	"start.i"

Init:	move.l	#Room+15,d0		; the first multiple of sixteen there
	and.w	#$FFF0,d0
	move.l	d0,Aligned

	; The picture: a chequer in two dark blues, eight bits to a pixel.
	lea	Picture,a0
	moveq	#0,d1
.line:	moveq	#0,d0
.long:	moveq	#0,d2
	move.w	d0,d2
	lsr.w	#3,d2			; 32 pixels to a square, four to a longword
	move.w	d1,d3
	lsr.w	#5,d3
	eor.w	d3,d2
	and.w	#1,d2
	addq.w	#1,d2
	mulu.l	#$01010101,d2
	move.l	d2,(a0)+
	addq.w	#1,d0
	cmp.w	#160,d0
	bne	.long
	addq.w	#1,d1
	cmp.w	#480,d1
	bne	.line
	; The overlay: 640 pixels of one plane, 16 bytes more to a line than it needs. Slanted stripes, for 39 lines, and
	; then one with nothing in it, since the last that's fetched goes on showing when its DMA's off.
	move.l	Aligned,a0
	add.l	#OVERLAY,a0
	move.l	#$FF00FF00,d0
	moveq	#38,d1
.stripe: moveq	#23,d2
.along:	move.l	d0,(a0)+
	dbra	d2,.along
	ror.l	#1,d0
	dbra	d1,.stripe

	; The colours: the chequer's, the overlay's at 9, and the sprites', from 16. A joined pair has all of those.
	move.l	#$000000,COLORNW(a5)
	move.l	#$101840,COLORNW+(1*4)(a5)
	move.l	#$182860,COLORNW+(2*4)(a5)
	move.l	#$FFE060,COLORNW+(9*4)(a5)
	lea	COLORNW+(17*4)(a5),a0
	move.l	#$C02010,(a0)+		; sprites 0 and 1 have three colours, from 17
	move.l	#$FF7030,(a0)+
	move.l	#$FFE0A0,(a0)+
	addq.l	#4,a0
	move.l	#$20A040,(a0)+		; 2 and 3 from 21
	move.l	#$60FF80,(a0)+
	move.l	#$FFFFFF,(a0)+
	lea	COLORNW+(24*4)(a5),a0	; and the rest of a joined pair's fifteen
	moveq	#1,d0
.shade:	move.l	d0,d1
	mulu.l	#$1F1C10,d1
	move.l	d1,(a0)+
	addq.w	#1,d0
	cmp.w	#9,d0
	bne	.shade

	bsr	Pictures

	lea	List,a0
	move.w	#HIRES|PLANES1|DUAL|ENBPLCN3,d0
	move.w	#HALF8|CLOCK28|BRDBLNK,d1
	bsr	Top
	CWORD	BPLCON2,#$0064		; the overlay's in front of the picture, and the sprites of both
	CLONG	BPL1PTX,#Picture
	move.l	Aligned,a1
	add.l	#OVERLAY,a1
	CLONG	BPL1PTX+4,a1
	move.l	Aligned,a1
	lea	WIDE(a1),a2		; see the end for where each is
	; Where each sprite's picture is. The ones that aren't there have one with nothing in it.
	CLONG	SPRPTX,a2
	lea	NOTHING(a1),a2
	CLONG	SPRPTX+4,a2
	lea	MANY(a1),a2
	CLONG	SPRPTX+8,a2
	lea	NOTHING(a1),a2
	CLONG	SPRPTX+12,a2
	lea	EVENS(a1),a2
	CLONG	SPRPTX+16,a2
	lea	ODDS(a1),a2
	CLONG	SPRPTX+20,a2
	lea	NOTHING(a1),a2
	CLONG	SPRPTX+24,a2
	lea	NOTHING(a1),a2
	CLONG	SPRPTX+28,a2
	; How wide each is has to be known before the first of it's fetched, so it's said here as well.
	CLONG	SPRPOSX,#1<<28		; 128 pixels
	CLONG	SPRPOSX+8,#0
	CLONG	SPRPOSX+16,#0
	CLONG	SPRPOSX+24,#0
	CLONG	SPRPOSX+32,#1<<27	; 64
	CLONG	SPRPOSX+40,#1<<27
	CLONG	SPRPOSX+48,#0
	CLONG	SPRPOSX+56,#0
	; The overlay's DMA is on for the lines it has something on, and off for the rest: it's sixteen bytes at a time.
	CWAIT	400,12
	CLONG	DMACONX,#SETCLRX|OVRLAYEN
	CWAIT	440,12
	CLONG	DMACONX,#OVRLAYEN
	CEND
	move.l	#List,COP1LCX(a5)
	move.l	#0,CLOCK
	move.l	#SETCLRX|SPRENX,DMACONX(a5)
	rts

; The large one goes across and back.
Frame:	addq.l	#1,CLOCK
	move.l	CLOCK,d0
	and.w	#1023,d0
	cmp.w	#512,d0
	blo	.right
	move.w	#1023,d1
	sub.w	d0,d1
	move.w	d1,d0
.right:	add.w	#258,d0
	move.l	Aligned,a0
	move.w	d0,WIDE+18(a0)		; its first pixel is the lower half of its control longword
	rts

; A sprite in memory: its position (first line, and the line after its last), then its control, and then for each line
; its two planes. Each of those takes up as much as a line of one plane does, so 4, 8 or 16 bytes.
Pictures:
	move.l	Aligned,a2
	; 128 across and 100 down: a disc of three colours. Four longwords for the position, and four for the control.
	lea	WIDE(a2),a0
	move.l	#(1<<28)|(90<<16)|190,(a0)
	move.l	#(1<<16)|258,16(a0)	; bit 16: its pixels are as fine as the screen's
	lea	32(a0),a0
	moveq	#-50,d1
.line:	moveq	#-64,d0
	moveq	#3,d6
.long:	moveq	#0,d3
	moveq	#0,d4
	moveq	#31,d7
.pixel:	move.w	d0,d2
	muls.w	d2,d2
	move.w	d1,d5
	muls.w	d5,d5
	add.l	d5,d2
	add.l	d3,d3
	add.l	d4,d4
	cmp.w	#48*48,d2		; 1 at the edge, 2 inside and 3 in the middle
	bhi	.next
	cmp.w	#40*40,d2
	bhi	.one
	addq.l	#1,d4
	cmp.w	#20*20,d2
	bhi	.next
.one:	addq.l	#1,d3
.next:	addq.w	#1,d0
	dbra	d7,.pixel
	move.l	d4,16(a0)		; its second plane
	move.l	d3,(a0)+		; and its first
	dbra	d6,.long
	lea	16(a0),a0
	addq.w	#1,d1
	cmp.w	#50,d1
	bne	.line

	; One 32 across, shown eight times running, each other one the other way round: bits 17 to 22 are how many more,
	; and bit 24 the turning. Its pixels are two of the screen's.
	lea	MANY(a2),a0
	move.l	#(230<<16)|262,(a0)+
	move.l	#(1<<24)|(7<<17)|322,(a0)+
	moveq	#31,d1
	move.l	#$80000000,d0
.slope:	move.l	d0,(a0)+
	move.l	d0,d2
	lsr.l	#1,d2
	move.l	d2,(a0)+
	asr.l	#1,d0
	dbra	d1,.slope

	; Sixty-four across in fifteen colours: four planes, two from each of a pair. Bit 23 of the odd one's control
	; joins them.
	lea	EVENS(a2),a0
	lea	ODDS(a2),a1
	move.l	#(1<<27)|(300<<16)|364,d0
	move.l	d0,(a0)
	move.l	d0,(a1)
	move.l	#(1<<16)|546,8(a0)
	move.l	#(1<<23)|(1<<16)|546,8(a1)
	lea	16(a0),a0
	lea	16(a1),a1
	moveq	#63,d1
.row:	; Every line has all fifteen, four pixels to each: the planes count.
	move.l	#$0F0F0F0F,(a0)+
	move.l	#$0F0F0F0F,(a0)+
	move.l	#$00FF00FF,(a0)+
	move.l	#$00FF00FF,(a0)+
	move.l	#$0000FFFF,(a1)+
	move.l	#$0000FFFF,(a1)+
	move.l	#$00000000,(a1)+
	move.l	#$FFFFFFFF,(a1)+
	dbra	d1,.row
	rts

	SECTION	variables,BSS
CLOCK:	ds.l	1
Aligned: ds.l	1

	SECTION	pictures,BSS_C
; Sprites of 64 and 128 pixels, and the overlay, are fetched sixteen bytes at a time, from an address that's a multiple
; of sixteen. A section begins at a multiple of eight, so what needs it is in one room, sixteen bytes larger than it
; has to be, and is found by how far it is from the first right address in that.
WIDE	equ	0
MANY	equ	WIDE+32+(100*32)+32
EVENS	equ	MANY+8+(32*8)+8
ODDS	equ	EVENS+16+(64*16)+16
NOTHING	equ	ODDS+16+(64*16)+16
OVERLAY	equ	NOTHING+32
Room:	ds.b	OVERLAY+(96*40)+16
Picture: ds.b	640*480
List:	ds.l	128
