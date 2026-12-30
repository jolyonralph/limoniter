; Plays a song made by LimTracker, with a line down the border for the time that it takes: from where the border turns
; white to where it's black again is one tick. F9 runs it on the AAA Amiga, and a click ends it.
;
; CC0: use it for anything.

LEAVE	equ	1
; 1 for a song whose ticks are as long as this screen's frames, which are 60 a second: then one's played in each. 0 for
; any other, which the timer plays.
FRAMES	equ	1
LT_COPPER	equ	0			; 1 for a song exported for the copper, which does the writing then
LT_SHOW	equ	1			; the line, when it's the timer
	include	"aaa.i"
	include	"start.i"

Init:	lea	Song,a0
	lea	Samples,a1
	bsr	LT_Init
	moveq	#0,d0
	bsr	LT_Play

	lea	List,a0			; a screen with nothing on it
	move.w	#HIRES|ENBPLCN3,d0
	move.w	#CLOCK28,d1
	bsr	Top
	ifne	LT_COPPER
	CWAIT	60,0
	lea	24(a0),a1		; past these three
	CLONG	COP2LCX,a1
	move.l	a0,Slot
	CLONG	COP3LC,#Song+40		; the first list in it is of nothing
	CLONG	COPJMP3,#0
	endc
	CEND
	move.l	#List,COP1LCX(a5)

	ifeq	FRAMES|LT_COPPER
	; By the timer. Where the vectors are is only for the system's side of the processor to ask.
	moveq	#0,d0
	move.l	4.w,d1
	beq	.bare
	move.l	a5,-(sp)
	move.l	d1,a6
	lea	.vbr(pc),a5
	jsr	-30(a6)			; Supervisor
	move.l	(sp)+,a5
	bra	.on
.vbr:	movec	vbr,d0
	and.w	#$F8FF,(sp)		; and let interrupts in
	rte
.bare:	movec	vbr,d0
	move.w	#$2000,sr
.on:	bsr	LT_TimerOn
	endc
	rts

Frame:
	ifne	LT_COPPER
	; Before the copper's come to line 60, where it's to be told which list to play.
	bsr	LT_Copper
	move.l	Slot(pc),a1
	move.l	a0,4(a1)
	rts
Slot:	dc.l	0
	endc
	ifne	FRAMES
	; The song's ticks are as long as this screen's frames, so there's one in each. A little way down, to be seen.
.wait:	move.l	VHPOSRX(a5),d0		; the line's in its upper half
	swap	d0
	cmp.w	#60,d0
	blo	.wait
	move.l	#$FFFFFF,COLORNW(a5)
	bsr	LT_Tick
	move.l	#$000000,COLORNW(a5)
	endc
	rts

Leave:
	ifeq	FRAMES|LT_COPPER
	bsr	LT_TimerOff
	endc
	bra	LT_Stop

	include	"replay.i"

	ifne	LT_COPPER
	SECTION	song,DATA_C
	else
	SECTION	song,DATA
	endc
	CNOP	0,4
Song:	incbin	"song.lta"
	SECTION	samples,DATA_C
	CNOP	0,4
Samples: incbin	"song.smp"
	SECTION	list,BSS_C
List:	ds.l	64
