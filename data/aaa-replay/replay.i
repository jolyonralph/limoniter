; replay.i - plays a song made by LimTracker for the AAA Amiga, on Mary's eight channels.
;
; CC0: use it for anything.
;
; LimTracker has worked out every note, slide and envelope of the song. What it exports is a list for each tick of what
; is to be written to the chips, and only what's different from the tick before. And the lists are 68020 code: a MOVE
; for each register, with what goes in it, and an RTS. So there's nothing to work out here, nor to copy: LT_Tick finds
; the next list and jumps to it.
;
; Include this among your code. All are called by BSR or JSR, need nothing in the registers but what's said, and change
; only d0, d1, a0, a1 and a2.
;
;   LT_Init     a0 the song, a1 its samples. Once, before anything else. The song can be in any memory, and is
;               quickest in fast RAM. The samples have to be in the chips', at a multiple of 4.
;               With a system there, it's asked to clear the processor's caches, as the song's code is changed.
;   LT_Play     d0 the place in the song's order to start from, 0 for the start.
;   LT_Stop     silence.
;   LT_Volume   d0 0 to 256, for fades. At 256 it costs nothing.
;
; And then one of these, whichever suits you:
;
;   LT_Tick     plays a tick. For a program whose frames are as long as the song's ticks: 60 a second is a tempo of 150,
;               and 50 is one of 125. Call it once a frame.
;   LT_Frame    d0 frames a second. Once a frame too, for a song of any tempo: it plays a tick in those frames that need
;               one. Notes can be up to a frame late.
;   LT_TimerOn  d0 the processor's VBR. Plays the song by itself at its own tempo, by an interrupt of CIA B's timer A,
;               and exactly in time. For programs that have the machine to themselves. LT_TimerOff ends that, and has
;               to be called before the system's let back in.
;   LT_Copper   only in a song that's exported for the copper, whose lists are the copper's own and which has to be in
;               the chips' memory. Have LT_COPPER equ 1 before you include this. It writes nothing: a0 is the tick's
;               list, for you to call from yours. Put it in the CLONG for COP3LC of this, early in your own list:
;                       CLONG   COP2LCX,#after
;                       CLONG   COP3LC,#0       ; its second longword is where a0 goes
;                       CLONG   COPJMP3,#0
;               after:  ...
;               None of the other three is there then, nor LT_Volume.
;
; For your program to look at:
;
;   LT_Mark     a byte: the last E8x that was played. LT_Marks, the byte after it, goes up by one at each.
;   LT_Ended    a byte: not 0 when a song that's played once is over.
;   LT_Once     a byte for you to set: not 0 and the song stops at its end. Otherwise it goes round.
;   LT_Tempo    a word.

LT_CHIPS	equ	$DFF000
LT_DMACONX	equ	$290
	ifnd	LT_CLOCK
LT_CLOCK	equ	1773448		; CIA clocks in two and a half seconds: 1789773 on an NTSC machine
	endc
	ifnd	LT_COPPER
LT_COPPER	equ	0
	endc

; What's in the song's header.
lt_table	equ	8
lt_entries	equ	12
lt_places	equ	16
lt_count	equ	20
lt_addresses	equ	24
lt_number	equ	28

LT_Init:
	movem.l	d2-d3/a3/a6,-(sp)
	lea	LT_Next(pc),a2
	lea	LT_Silence(pc),a3
	move.l	a3,(a2)
	move.l	a0,LT_Song-LT_Next(a2)
	move.l	a0,d2
	move.l	a1,d3
	add.l	d2,lt_table(a0)
	add.l	d2,lt_places(a0)
	add.l	d2,lt_addresses(a0)
	; The addresses of samples in the lists.
	move.l	lt_addresses(a0),a1
	move.l	lt_number(a0),d0
	beq	.table
.sample: move.l	(a1)+,a3
	add.l	d2,a3
	add.l	d3,(a3)
	subq.l	#1,d0
	bne	.sample
	; Those of the lists in the table. The numbers there that are less than 0 are something else.
.table:	move.l	lt_table(a0),a1
	move.l	lt_entries(a0),d0
.entry:	tst.l	(a1)
	bmi	.other
	add.l	d2,(a1)
.other:	addq.l	#4,a1
	subq.l	#1,d0
	bne	.entry
	; And the places in the order: where each is in the table, what to do first, and its tempo.
	move.l	lt_places(a0),a1
	move.l	lt_count(a0),d0
	beq	.end
.place:	tst.l	(a1)
	bmi	.none
	add.l	d2,(a1)
	add.l	d2,4(a1)
.none:	lea	12(a1),a1
	subq.l	#1,d0
	bne	.place
.end:
	ifeq	LT_COPPER
	move.l	4.w,d0
	beq	.bare
	move.l	d0,a6
	jsr	-636(a6)		; CacheClearU
.bare:
	endc
	movem.l	(sp)+,d2-d3/a3/a6
	rts

LT_Play:
	lea	LT_Next(pc),a2
	move.l	LT_Song-LT_Next(a2),a0
	cmp.l	lt_count(a0),d0
	bhs	.not
	move.l	lt_places(a0),a0
	mulu.w	#12,d0
	add.l	d0,a0
	tst.l	(a0)
	bmi	.not			; a place that the song never comes to
	lea	LT_Silence(pc),a1
	move.l	a1,(a2)			; so that an interrupt does nothing meanwhile
	move.l	8(a0),d0
	move.w	d0,LT_Tempo-LT_Next(a2)
	st	LT_Changed-LT_Next(a2)
	sf	LT_Ended-LT_Next(a2)
	move.l	(a0)+,-(sp)
	move.l	(a0),a0
	ifeq	LT_COPPER
	bsr	LT_Do
	else
	lea	LT_CHIPS,a1
.move:	move.l	(a0)+,d0
	cmp.w	#$8A,d0			; COPJMP2, which ends it
	beq	.done
	move.l	(a0)+,(a1,d0.w)
	bra	.move
.done:
	endc
	lea	LT_Next(pc),a2
	move.l	(sp)+,(a2)
.not:	rts

LT_Stop:
	lea	LT_Next(pc),a2
	lea	LT_Silence(pc),a1
	move.l	a1,(a2)
	move.l	#$000F000F,LT_CHIPS+LT_DMACONX
	rts

	ifne	LT_COPPER
LT_Copper:
	move.l	LT_Next(pc),a1
	move.l	(a1)+,d0
	bmi	LT_Order
LT_List:
	move.l	d0,a0
	lea	LT_Next(pc),a2
	move.l	a1,(a2)
	rts

	else

	CNOP	0,4
LT_Tick:
	move.l	LT_Next(pc),a1
	move.l	(a1)+,d0
	bmi	LT_Order
LT_List:
	lea	LT_Next(pc),a2
	move.l	a1,(a2)+		; and a2's at the volumes
	move.l	d0,a0
	lea	LT_CHIPS,a1
	tst.w	(a2)
	bne	LT_Quieter
	jmp	(a0)
	endc

; An entry that isn't a list, in d0: its bits 24 to 30 are 1 for a tempo, 2 a mark, 3 the end and 4 silence.
LT_Order:
	lea	LT_Next(pc),a2
	bfextu	d0{1:7},d1
	subq.w	#2,d1
	bmi	.tempo
	beq	.mark
	subq.w	#1,d1
	bne	.silent
	and.l	#$FFFFFF,d0
	cmp.l	#$FFFFFF,d0
	beq	.over
	tst.b	LT_Once-LT_Next(a2)
	bne	.over
	move.l	LT_Song(pc),a1
	move.l	lt_table(a1),a1
	lsl.l	#2,d0
	add.l	d0,a1
.next:	move.l	(a1)+,d0
	bmi	LT_Order
	bra	LT_List
.mark:	move.b	d0,LT_Mark-LT_Next(a2)
	addq.b	#1,LT_Marks-LT_Next(a2)
	bra	.next
.tempo:	move.w	d0,LT_Tempo-LT_Next(a2)
	st	LT_Changed-LT_Next(a2)
	bra	.next
.over:	st	LT_Ended-LT_Next(a2)
	lea	LT_Silence(pc),a1
	move.l	a1,(a2)
	move.l	#$000F000F,LT_CHIPS+LT_DMACONX
.silent:
	ifne	LT_COPPER
	move.l	LT_Song(pc),a0		; the first list is of nothing
	lea	40(a0),a0
	endc
	rts

	ifeq	LT_COPPER
LT_Volume:
	neg.w	d0
	add.w	#256,d0
	lea	LT_Less(pc),a2
	cmp.w	(a2),d0
	beq	.same
	tst.w	d0
	bne	.is
	moveq	#-1,d0			; full again: the next tick has to say so to the chips, and those after don't
.is:	move.w	d0,(a2)
.same:	rts

; Does the list at a0, whichever way.
LT_Do:	lea	LT_CHIPS,a1
	lea	LT_Less(pc),a2
	tst.w	(a2)
	bne	LT_Quieter
	jmp	(a0)

; With the song turned down, or just turned up again. A list's volumes come first in it, and are each
; MOVE.L #volume,D0, MOVE.L D0,(register,A1) and MOVE.L D0,(place,A2). They're only put in their places here, all eight
; are written as they should be, and then the rest of the list is done.
LT_Quieter:
	movem.l	d2-d3,-(sp)
	bra	.is
.keep:	move.l	(a0),d0
	move.w	10(a0),d1
	move.l	d0,(a2,d1.w)
	lea	12(a0),a0
.is:	cmp.w	#$203C,(a0)+
	beq	.keep
	subq.l	#2,a0
	move.w	#256,d3
	sub.w	(a2),d3
	cmp.w	#257,d3
	bne	.fade
	move.w	#256,d3
	clr.w	(a2)
.fade:	addq.l	#4,a2			; the volumes, of which only the upper 12 bits are anything
	move.l	#$FFF00000,d1
	lea	$2AC(a1),a1
	bsr	.four
	lea	$200-(4*24)(a1),a1
	bsr	.four
	lea	-$50C(a1),a1		; back to the first of the registers
	movem.l	(sp)+,d2-d3
	jmp	(a0)
.four:	moveq	#3,d2
.one:	move.w	(a2),d0
	addq.l	#4,a2
	mulu.w	d3,d0
	lsl.l	#8,d0
	and.l	d1,d0
	move.l	d0,(a1)
	lea	24(a1),a1
	dbra	d2,.one
	rts

; Tempo over 2.5 ticks a second: a tick is due each time that twice the tempo, added up, comes to five times the frames.
LT_Frame:
	mulu.w	#5,d0
	lea	LT_Phase(pc),a2
	move.w	LT_Tempo(pc),d1
	add.w	d1,d1
	add.w	(a2),d1
	cmp.w	d0,d1
	blo	.none
	sub.w	d0,d1
	cmp.w	d0,d1
	bhs	.two
	move.w	d1,(a2)
	bra	LT_Tick
.two:	sub.w	d0,d1			; a song faster than the frames
	move.w	d1,(a2)
	bsr	LT_Tick
	bra	LT_Tick
.none:	move.w	d1,(a2)
	rts

LT_TimerOn:
	lea	LT_Next(pc),a2
	move.l	d0,a0
	lea	$78(a0),a0		; level 6
	move.l	a0,LT_Vector-LT_Next(a2)
	lea	LT_CHIPS,a1
	move.w	$1C(a1),LT_Enabled-LT_Next(a2)
	move.w	#$7FFF,$9A(a1)		; nobody else's interrupts
	move.l	(a0),LT_Old-LT_Next(a2)
	lea	LT_Interrupt(pc),a1
	move.l	a1,(a0)
	move.b	#$01,$BFDD00
	tst.b	$BFDD00
	bsr	LT_SetTimer
	move.b	#$81,$BFDD00
	move.w	#$2000,LT_CHIPS+$9C
	move.w	#$E000,LT_CHIPS+$9A
	rts

LT_TimerOff:
	move.w	#$7FFF,LT_CHIPS+$9A
	move.b	#$01,$BFDD00
	move.b	#$00,$BFDE00
	tst.b	$BFDD00
	move.w	#$2000,LT_CHIPS+$9C
	move.l	LT_Vector(pc),a0
	move.l	LT_Old(pc),(a0)
	move.w	LT_Enabled(pc),d0
	or.w	#$8000,d0
	move.w	d0,LT_CHIPS+$9A
	rts

LT_SetTimer:
	lea	LT_Changed(pc),a2
	sf	(a2)
	moveq	#0,d1
	move.w	LT_Tempo(pc),d1
	bne	.is
	moveq	#125,d1
.is:	move.l	#LT_CLOCK,d0
	divu.w	d1,d0
	move.b	d0,$BFD400
	lsr.w	#8,d0
	move.b	d0,$BFD500
	move.b	#$11,$BFDE00		; from now, and round and round
	rts

LT_Interrupt:
	movem.l	d0-d1/a0-a2,-(sp)
	btst	#0,$BFDD00
	beq	.not
	ifd	LT_SHOW			; for you to see how long it takes, by the colour of the border
	move.l	#$FFFFFF,LT_CHIPS+$C00
	endc
	bsr	LT_Tick
	ifd	LT_SHOW
	move.l	#0,LT_CHIPS+$C00
	endc
	tst.b	LT_Changed(pc)
	beq	.not
	bsr	LT_SetTimer
.not:	move.w	#$2000,LT_CHIPS+$9C
	move.w	#$2000,LT_CHIPS+$9C
	movem.l	(sp)+,d0-d1/a0-a2
	rte

	endc

	CNOP	0,4
LT_Silence:	dc.l	$84000000
LT_Next:	dc.l	LT_Silence	; where in the table the next tick is
; These are together, for the lists have a2 at the first.
LT_Less:	dc.w	0		; how much less than full it's to be, out of 256, or -1 when it's full again
		dc.w	0
LT_Volumes:	ds.l	8		; as the song has them
LT_Song:	dc.l	0
LT_Vector:	dc.l	0
LT_Old:		dc.l	0
LT_Tempo:	dc.w	125
LT_Phase:	dc.w	0
LT_Enabled:	dc.w	0
LT_Mark:	dc.b	0
LT_Marks:	dc.b	0
LT_Ended:	dc.b	0
LT_Once:	dc.b	0
LT_Changed:	dc.b	0
	CNOP	0,4
