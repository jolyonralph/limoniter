; ch14_dsp.s - a picture drawn by the DSP3210 of the Amiga 5000: rings round two places that move, as many times a
; second as it can. The 68040 only says where, and shows each picture as it's done.
;
; ch14_rings.dsp is the DSP's program, and ch14_load.dsp what puts it in its place. INCDSP assembles them here.
;
; The AAA Programming Manual, chapter 14. CC0: use it for anything.

LEAVE	equ	1
	include	"aaa.i"
	include	"start.i"

DSPSTATUS equ	$DD005C			; a longword: all ones if nothing's there
DSPCONTROL equ	$DD0080			; a byte: 0 holds it in reset, and $81 lets it go

SIDE	equ	256
LEFT	equ	258+192			; the picture's in the middle of the 640x480
TOP	equ	40+112

; The job, as ch14_rings.dsp has it.
	RSRESET
j_Asked	RS.L	1
j_Done	RS.L	1
j_Picture RS.L	1
j_Across1 RS.L	1
j_Down1	RS.L	1
j_Across2 RS.L	1
j_Down2	RS.L	1
j_SIZE	RS.B	0

Init:	lea	List,a0
	move.w	#HIRES|PLANES1|ENBPLCN3,d0
	move.w	#CHUNKY|CLOCK28|BRDBLNK,d1
	bsr	Top
	; Top is for all of the screen, so what's different for a small one comes after it.
	CLONG	DIWSTRTX,#(TOP<<16)|LEFT
	CLONG	DIWSTOPX,#((TOP+SIDE)<<16)|(LEFT+SIDE)
	CWORD	DDFSTRT,#((LEFT-40)>>2)|(((LEFT-40)&2)<<14)
	CWORD	DDFSTOP,#((LEFT-40+SIDE-32)>>2)|(((LEFT-40+SIDE-32)&2)<<14)
	move.l	a0,Pointer
	CLONG	BPL1PTX,#Picture0
	CEND
	move.l	#List,COP1LCX(a5)
	move.l	#Picture1,Hidden
	clr.l	Now

	clr.w	Here
	move.l	DSPSTATUS,d0
	addq.l	#1,d0
	beq	.none
	move.w	#1,Here
	move.b	#0,DSPCONTROL
	lea	Job,a4
	clr.l	j_Asked(a4)
	clr.l	j_Done(a4)
	move.l	a4,DspJob
	; Its program goes to video RAM first. What's in this program is in fast RAM, and may still be in the 68040's
	; cache and nowhere else, which the DSP can't see into.
	lea	DspProgram,a0
	lea	Program,a1
	move.w	#((DspEnd-DspProgram)/4)-1,d0
.copy:	move.l	(a0)+,(a1)+
	dbra	d0,.copy
	bsr	Ask
	move.l	0.w,Vector
	move.l	#Program,0.w		; it begins at the address that's at 0
	move.b	#$81,DSPCONTROL
.none:	rts

; The next picture, on the one that isn't shown. Asking is the last thing written.
Ask:	lea	Job,a4
	addq.l	#1,Now
	move.l	Hidden,j_Picture(a4)
	move.l	Now,d0
	bsr	.sine
	move.l	d1,j_Across1(a4)
	move.l	Now,d0
	mulu.w	#3,d0
	add.w	#100,d0
	bsr	.sine
	move.l	d1,j_Down1(a4)
	move.l	Now,d0
	add.w	d0,d0
	add.w	#250,d0
	bsr	.sine
	move.l	d1,j_Across2(a4)
	move.l	Now,d0
	add.w	#380,d0
	bsr	.sine
	move.l	d1,j_Down2(a4)
	move.l	Now,j_Asked(a4)
	rts
; Near enough 128 and as much as 100 either way: d1, by d0 (512 to a turn).
.sine:	lsl.w	#3,d0
	and.w	#511,d0
	moveq	#0,d1
	move.w	d0,d1
	and.w	#255,d1
	move.w	#256,d2
	sub.w	d1,d2
	mulu.w	d2,d1
	mulu.w	#100,d1
	swap	d1			; 16384 times 100 is 25 times 65536
	ext.l	d1
	lsl.l	#2,d1
	btst	#8,d0
	beq	.up
	neg.l	d1
.up:	add.l	#128,d1
	rts

Frame:	tst.w	Here
	beq	.none
	lea	Job,a4
	move.l	j_Asked(a4),d0
	cmp.l	j_Done(a4),d0
	bne	.none			; still at it
	; The new one's shown from the next frame. One that's asked for now is drawn on what's shown for the rest of
	; this one, so that waits till then.
	move.l	Pointer,a0
	move.l	Hidden,d0
	cmp.l	4(a0),d0
	beq	.shown
	move.l	d0,4(a0)
	rts
.shown:	move.l	#Picture0,d1
	cmp.l	d0,d1
	bne	.other
	move.l	#Picture1,d1
.other:	move.l	d1,Hidden
	bsr	Ask
.none:	rts

Leave:	tst.w	Here
	beq	.none
	move.b	#0,DSPCONTROL
	move.l	Vector,0.w
.none:	rts

	SECTION	program,DATA
; What takes the job's address, and the program, into the DSP's own memory and goes to it.
DspProgram:
	INCDSP	"ch14_load.dsp"
DspJob:	dc.l	0,((DspEnd-Rings)/4)-1		; and how many longwords there are, less one
Rings:	INCDSP	"ch14_rings.dsp"
DspEnd:

	SECTION	variables,BSS
Now:	ds.l	1
Hidden:	ds.l	1
Pointer: ds.l	1
Vector:	ds.l	1
Here:	ds.w	1

	SECTION	pictures,BSS_C
Job:	ds.b	j_SIZE
	ds.l	1
Program: ds.b	DspEnd-DspProgram
Picture0: ds.w	SIDE*SIDE
Picture1: ds.w	SIDE*SIDE
List:	ds.l	64
