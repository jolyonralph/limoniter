; ch16_before.s - a piece of a game for the A1200 and A4000, which goes to the AA chips: ten balls of 192 colours drawn
; by the blitter over a background, a sky by the copper, and a sprite 64 pixels wide.
;
; It's here to be converted: ch16_after.s is the same for AAA. The border's white while it draws, to see how long that
; takes. Run it on the Amiga 1200; an AAA machine isn't one, and it says so and stops.
;
; The AAA Programming Manual, chapter 16. CC0: use it for anything.

	MACHINE	68020
	ifnd	AUTOEXIT
AUTOEXIT	equ	0
	endc

	SECTION	code,CODE
Start:	movem.l	d2-d7/a2-a6,-(sp)
	lea	$DFF000,a5
	moveq	#20,d7
	move.w	$7C(a5),d0		; LISAID
	cmp.b	#$F8,d0
	bne	.end
	move.l	4.w,a6
	lea	GfxName(pc),a1
	moveq	#39,d0
	jsr	-552(a6)		; OpenLibrary
	move.l	d0,GfxBase
	beq	.end
	bsr	Artwork
	bsr	Lists

	move.l	GfxBase,a6
	move.l	34(a6),-(sp)		; ActiView
	sub.l	a1,a1
	jsr	-222(a6)		; LoadView: none
	jsr	-270(a6)		; WaitTOF, twice
	jsr	-270(a6)
	jsr	-456(a6)		; OwnBlitter
	jsr	-228(a6)		; WaitBlit
	move.l	4.w,a6
	jsr	-120(a6)		; Disable
	move.w	$02(a5),-(sp)
	move.w	#$03FF,$96(a5)
	bsr	Colours
	move.l	#List,$80(a5)
	move.w	#0,$88(a5)
	move.w	#$83E0,$96(a5)		; planes, copper, blitter and sprites
	move.w	#AUTOEXIT,-(sp)
.loop:	move.w	#$0020,$9C(a5)
.wait:	btst	#5,$1F(a5)
	beq	.wait
	bsr	Frame
	subq.w	#1,(sp)
	beq	.over
	btst	#6,$BFE001
	bne	.loop
.over:	addq.l	#2,sp
	bsr	WaitBlitter
	move.w	#$03FF,$96(a5)
	move.w	(sp)+,d0
	or.w	#$8000,d0
	move.w	#0,$1FC(a5)
	move.w	#$0C00,$106(a5)
	move.w	#$0011,$10C(a5)
	move.l	GfxBase,a6
	move.l	38(a6),$80(a5)		; the system's own list
	move.w	d0,$96(a5)
	move.l	4.w,a6
	jsr	-126(a6)		; Enable
	move.l	GfxBase,a6
	jsr	-462(a6)		; DisownBlitter
	move.l	(sp)+,a1
	jsr	-222(a6)		; LoadView
	jsr	-270(a6)
	move.l	4.w,a6
	move.l	GfxBase,a1
	jsr	-414(a6)		; CloseLibrary
	moveq	#0,d7
.end:	move.l	d7,d0
	movem.l	(sp)+,d2-d7/a2-a6
	rts
GfxName: dc.b	"graphics.library",0
	EVEN

WaitBlitter:
	tst.w	$02(a5)
.busy:	btst	#6,$02(a5)
	bne	.busy
	rts

; The colours: eight banks of 32, and each bank twice, for the upper four bits of each gun and then the lower.
Colours: lea	Palette,a0
	moveq	#0,d6			; BPLCON3's bank
.bank:	move.w	d6,$106(a5)
	lea	$180(a5),a1
	moveq	#31,d7
.high:	move.l	(a0)+,d0
	lsr.l	#4,d0
	bsr	Pack
	move.w	d0,(a1)+
	dbra	d7,.high
	lea	-32*4(a0),a0
	move.w	d6,d0
	or.w	#$0200,d0		; LOCT
	move.w	d0,$106(a5)
	lea	$180(a5),a1
	moveq	#31,d7
.low:	move.l	(a0)+,d0
	bsr	Pack
	move.w	d0,(a1)+
	dbra	d7,.low
	add.w	#$2000,d6
	bne	.bank
	rts
; The lower four bits of each byte of d0, side by side in d0. Changes d1 and d2.
Pack:	move.l	d0,d1
	move.w	d0,d2
	and.w	#$000F,d0
	lsr.w	#4,d2
	and.w	#$00F0,d2
	or.w	d2,d0
	lsr.l	#8,d1
	and.w	#$0F00,d1
	or.w	d1,d0
	rts

Lists:	; The mask: a line of the ball's planes together, for each of the eight.
	lea	Ball,a0
	lea	Mask,a1
	moveq	#31,d1
.mask:	moveq	#0,d0
	moveq	#7,d2
.or:	or.l	(a0)+,d0
	dbra	d2,.or
	moveq	#7,d2
.same:	move.l	d0,(a1)+
	dbra	d2,.same
	dbra	d1,.mask
	; The background on both screens, to begin with.
	lea	Back,a0
	lea	Screen0,a1
	lea	Screen1,a2
	move.w	#(320*256/4)-1,d0
.back:	move.l	(a0),(a1)+
	move.l	(a0)+,(a2)+
	dbra	d0,.back
	; And where the balls were on each: anywhere.
	lea	Were,a0
	moveq	#(2*BALLS)-1,d0
.were:	clr.l	(a0)+
	dbra	d0,.were

	; The sprite: 64 across by 32. Its words are followed by as many as the fetch brings with them.
	lea	Ship,a0
	clr.l	(a0)+
	clr.l	(a0)+
	clr.l	(a0)+
	clr.l	(a0)+
	moveq	#31,d0
	move.l	#$80000000,d1
.ship:	move.l	d1,(a0)+		; a wing, and the other one's its likeness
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
	clr.l	(a0)+
	clr.l	(a0)+
	clr.l	(a0)+
	clr.l	(a0)+

	lea	List,a0
	lea	Fixed(pc),a1
.fixed:	move.l	(a1)+,(a0)+
	cmp.l	#FixedEnd,a1
	bne	.fixed
	; Eight planes, whose places Frame sees to.
	move.l	a0,Pointers
	move.w	#$E0,d0
	moveq	#15,d1
.plane:	move.w	d0,(a0)+
	clr.w	(a0)+
	addq.w	#2,d0
	dbra	d1,.plane
	; The sprites: one, and seven with nothing in them.
	move.l	#Ship,d2
	move.w	#$120,d0
	moveq	#7,d1
.sprite: move.w	d0,(a0)+
	swap	d2
	move.w	d2,(a0)+
	addq.w	#2,d0
	move.w	d0,(a0)+
	swap	d2
	move.w	d2,(a0)+
	addq.w	#2,d0
	move.l	#Nothing,d2
	dbra	d1,.sprite
	; The sky: a colour of 24 bits a line, which is two banks and two halves to write for every one.
	moveq	#0,d3
.sky:	move.w	d3,d0
	add.w	#$2C,d0
	lsl.w	#8,d0
	or.w	#$07,d0
	move.w	d0,(a0)+
	move.w	#$FFFE,(a0)+
	move.l	d3,d0
	mulu.l	#$050203,d0
	add.l	#$101050,d0
	move.l	d0,d4
	lsr.l	#4,d0
	bsr	Pack
	move.l	#$01060000,(a0)+
	move.w	#$182,(a0)+
	move.w	d0,(a0)+
	move.l	d4,d0
	bsr	Pack
	move.l	#$01060200,(a0)+
	move.w	#$182,(a0)+
	move.w	d0,(a0)+
	addq.w	#1,d3
	cmp.w	#SKY,d3
	bne	.sky
	move.l	#$01060000,(a0)+
	move.l	#$FFFFFFFE,(a0)+
	clr.l	Now
	rts

Fixed:	dc.w	$1FC,$000F		; FMODE: planes and sprites by 64 bits
	dc.w	$08E,$2C81,$090,$2CC1	; the window
	dc.w	$092,$0038,$094,$00B8	; the fetch: five of 64 pixels, the last at $B8
	dc.w	$100,$0211		; eight planes, in low resolution
	dc.w	$102,$0000,$104,$0024,$106,$0000,$10C,$0011
	dc.w	$108,280,$10A,280	; past the other seven planes' lines
FixedEnd:

Frame:	move.w	#$0000,$106(a5)
	move.w	#$0FFF,$180(a5)
	addq.l	#1,Now
	; One screen's shown while the other's drawn on.
	move.l	#Screen1,a2
	lea	Were,a3
	btst	#0,Now+3
	beq	.this
	move.l	#Screen0,a2
	lea	BALLS*4(a3),a3
.this:
	; The background back where the balls were: all eight planes at once, being interleaved.
	bsr	WaitBlitter
	move.l	#$09F00000,$40(a5)	; D = A
	move.l	#$FFFFFFFF,$44(a5)
	move.w	#34,$64(a5)		; 40 bytes less three words
	move.w	#34,$66(a5)
	moveq	#BALLS-1,d7
	move.l	a3,a4
.restore: move.l (a4)+,d0
	bsr	WaitBlitter
	lea	Back,a0
	add.l	d0,a0
	move.l	a0,$50(a5)
	lea	(a2,d0.l),a0
	move.l	a0,$54(a5)
	move.w	#(256<<6)|3,$58(a5)	; 32 lines of eight planes
	dbra	d7,.restore
	; And the balls: two words and the one they're shifted into, by a mask.
	bsr	WaitBlitter
	move.l	#$FFFF0000,$44(a5)	; that third word isn't theirs
	move.w	#-2,$64(a5)
	move.w	#-2,$62(a5)
	move.w	#34,$60(a5)
	moveq	#0,d7
.draw:	bsr	Place
	mulu.w	#320,d1
	move.w	d0,d2
	lsr.w	#4,d2
	add.w	d2,d2
	ext.l	d2
	add.l	d2,d1
	move.l	d1,(a3)+
	and.w	#15,d0
	ror.w	#4,d0
	bsr	WaitBlitter
	move.w	d0,$42(a5)		; the shift is in both control words
	or.w	#$0FCA,d0
	move.w	d0,$40(a5)
	move.l	#Mask,$50(a5)
	move.l	#Ball,$4C(a5)
	lea	(a2,d1.l),a0
	move.l	a0,$48(a5)
	move.l	a0,$54(a5)
	move.w	#(256<<6)|3,$58(a5)
	addq.w	#1,d7
	cmp.w	#BALLS,d7
	bne	.draw

	; The sprite, along the bottom.
	move.l	Now,d0
	and.w	#255,d0
	add.w	#$81,d0
	move.w	d0,d1
	lsr.w	#1,d0
	or.w	#(($2C+215)&255)<<8,d0
	move.w	d0,Ship
	and.w	#1,d1
	or.w	#(((($2C+215+32)&255)<<8)|6),d1	; both lines are past 255
	move.w	d1,Ship+8		; the second word is after the first's 64 bits
	bsr	WaitBlitter
	; It's done, so it's the one to show from the next frame on.
	move.l	a2,d0
	move.l	Pointers,a0
	moveq	#7,d1
.plane:	swap	d0
	move.w	d0,2(a0)
	swap	d0
	move.w	d0,6(a0)
	addq.l	#8,a0
	add.l	#40,d0			; the next plane's first line is after this one's
	dbra	d1,.plane
	move.w	#$0000,$180(a5)
	rts

	include	"ch16_art.i"

	SECTION	variables,BSS
GfxBase: ds.l	1
Now:	ds.l	1
Pointers: ds.l	1
Were:	ds.l	2*BALLS
Palette: ds.l	256
Pixels:	ds.b	320

	SECTION	pictures,BSS_C
Back:	ds.b	320*256
Screen0: ds.b	320*256
Screen1: ds.b	320*256
Ball:	ds.b	32*32
Mask:	ds.b	32*32
Ship:	ds.b	16*34
Nothing: ds.l	8
List:	ds.l	600
