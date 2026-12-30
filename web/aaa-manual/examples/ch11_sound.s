; ch11_sound.s - all eight channels at once: a chord of sixteen-bit sound that comes and goes, each note at a place of
; its own between the left and right.
;
; The AAA Programming Manual, chapter 11. CC0: use it for anything.

	include	"aaa.i"
	include	"start.i"

SAMPLES	equ	256			; to a wave

; A colour clock is 3,546,894 a second on the PAL machine. With FINE, a period counts 64ths of one, so a note's period
; is 64 times 3,546,894 over (its frequency times SAMPLES).
FINE	equ	$20
SIXTEEN	equ	$10
LEFT	equ	2
RIGHT	equ	1

Init:	; One wave: a sine by turning a point round, with half as much of the note an octave up, which is the same wave
	; read twice as fast.
	lea	Round,a0
	move.l	#$3FFFFFFF,d0		; the cosine, and the sine
	moveq	#0,d1
	move.w	#SAMPLES-1,d7
.turn:	move.l	d1,d2
	swap	d2
	move.w	d2,(a0)+
	; By a 256th of a turn: 6.283185/256, in 2^32nds, is 105414357.
	move.l	d1,d3
	bsr	.part
	sub.l	d3,d0
	move.l	d0,d3
	bsr	.part
	add.l	d3,d1
	dbra	d7,.turn
	lea	Round,a0
	lea	Wave,a1
	moveq	#0,d7
.mix:	move.w	(a0,d7.w*2),d0
	move.w	d7,d1
	add.w	d1,d1
	and.w	#SAMPLES-1,d1
	move.w	(a0,d1.w*2),d2
	asr.w	#1,d2
	add.w	d2,d0
	move.w	d0,(a1)+
	addq.w	#1,d7
	cmp.w	#SAMPLES,d7
	bne	.mix

	; The channels, all but their volumes, which Frame sees to. Even ones are on the left and odd ones on the right:
	; each note has one of each, and how loud they are beside each other is where it seems to be.
	lea	Notes(pc),a1
	lea	AUD0LCX(a5),a0
	bsr	.pair
	bsr	.pair
	lea	AUD4LCX(a5),a0
	bsr	.pair
	bsr	.pair
	move.l	#0,Now
	; Longword fetches for all eight, and they're off together.
	move.l	#SETCLRX|$000F000F,DMACONX(a5)

	lea	List,a0			; a screen with nothing on it, whose border shows how loud it is
	move.w	#HIRES|ENBPLCN3,d0
	move.w	#CLOCK28,d1
	bsr	Top
	CEND
	move.l	#List,COP1LCX(a5)
	rts

.pair:	move.w	(a1)+,d2
	moveq	#FINE|SIXTEEN|LEFT,d3
	bsr	.channel
	moveq	#FINE|SIXTEEN|RIGHT,d3
.channel:
	move.l	#Wave,aud_LC(a0)
	move.l	#SAMPLES,aud_LEN(a0)	; in words
	move.w	d2,d0
	swap	d0			; a period's in the upper half
	clr.w	d0
	move.l	d0,aud_PER(a0)
	move.l	#0,aud_VOL(a0)
	move.l	d3,aud_CTL(a0)
	lea	aud_SIZE(a0),a0
	rts

; d3 is d3 times 105414357, over 2^32.
.part:	move.l	#105414357,d4
	muls.l	d4,d5:d3
	move.l	d5,d3
	rts

; A3, E4, A4 and C sharp 5: 220, 329.63, 440 and 554.37 a second.
Notes:	dc.w	4031,2690,2015,1599

; Each note swells and fades in a time of its own, from none to a fifth of the most, and the other way on the other side.
Frame:	addq.l	#1,Now
	lea	AUD0LCX(a5),a0
	moveq	#0,d6			; how loud it is all together
	moveq	#0,d7
.note:	move.l	Now,d0
	lea	Speeds(pc),a1
	mulu.w	(a1,d7.w*2),d0
	lsr.l	#1,d0
	and.w	#511,d0
	cmp.w	#256,d0
	blo	.up
	move.w	#511,d1
	sub.w	d0,d1
	move.w	d1,d0
.up:	add.w	d0,d6
	bsr	.volume
	move.w	#255,d1
	sub.w	d0,d1
	move.w	d1,d0
	bsr	.volume
	cmp.w	#1,d7			; the second four are elsewhere
	bne	.next
	lea	AUD4LCX(a5),a0
.next:	addq.w	#1,d7
	cmp.w	#4,d7
	bne	.note
	lsr.w	#2,d6
	move.l	d6,COLORNW(a5)
	rts
; A volume is of twelve bits with a sign, 2047 the most, at the very top of its longword.
.volume: moveq	#0,d1
	move.w	d0,d1
	mulu.w	#409,d1
	lsr.l	#8,d1
	moveq	#20,d2
	lsl.l	d2,d1
	move.l	d1,aud_VOL(a0)
	lea	aud_SIZE(a0),a0
	rts
Speeds:	dc.w	3,4,5,7

	SECTION	variables,BSS
Now:	ds.l	1
Round:	ds.w	SAMPLES

	SECTION	samples,BSS_C
Wave:	ds.w	SAMPLES
List:	ds.l	64
