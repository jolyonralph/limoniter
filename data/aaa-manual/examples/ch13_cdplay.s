; ch13_cdplay.s - says what's on the disc in the CD-ROM drive, and plays its first track of sound for ten seconds.
;
; Run it from a Shell. It works by cd.device alone, with Commodore's own numbers for the CD32, so it's fair to other
; programs, and to the drive.
;
; The AAA Programming Manual, chapter 13. CC0: use it for anything.

	include	"os.i"

	MACHINE	68030
CD_CHANGESTATE	equ	14		; 0 in io_Actual if there's a disc
CD_TOCLSN	equ	35
CD_PLAYTRACK	equ	37
io_Device	equ	20
io_Command	equ	28
io_Error	equ	31
io_Actual	equ	32
io_Length	equ	36
io_Data		equ	40
io_Offset	equ	44
io_SIZE		equ	48

	SECTION	code,CODE
Start:	movem.l	d2-d7/a2-a6,-(sp)
	moveq	#20,d7
	move.l	4.w,a6
	lea	DosName,a1
	moveq	#36,d0
	jsr	_LVOOpenLibrary(a6)
	move.l	d0,DosBase
	beq	.end
	jsr	_LVOCreateMsgPort(a6)
	move.l	d0,Port
	beq	.noport
	move.l	d0,a0
	moveq	#io_SIZE,d0
	jsr	_LVOCreateIORequest(a6)
	move.l	d0,Request
	beq	.norequest
	move.l	d0,a1
	lea	CdName,a0
	moveq	#0,d0			; unit 0, and no flags
	moveq	#0,d1
	jsr	_LVOOpenDevice(a6)
	lea	T_NoDrive,a0
	tst.b	d0
	bne	.sayso
	move.l	Request,a2

	move.w	#CD_CHANGESTATE,io_Command(a2)
	bsr	Do
	lea	T_NoDisc,a0
	tst.l	io_Actual(a2)
	bne	.close

	; What's on it: entries of six bytes, the first of which is about the whole disc: byte 0 the first track, byte 1
	; the last, and the longword from 2 where the last one ends. The rest are a track each: byte 0 has bit 6 set for
	; data, byte 1 is its number, and the longword from 2 is where it begins.
	move.w	#CD_TOCLSN,io_Command(a2)
	move.l	#Toc,io_Data(a2)
	move.l	#0,io_Offset(a2)
	move.l	#100,io_Length(a2)
	bsr	Do
	lea	T_NoToc,a0
	tst.b	d0
	bne	.close
	moveq	#0,d6			; the first track of sound
	move.l	io_Actual(a2),d5
	lea	Toc+6,a3
	subq.w	#2,d5
	bmi	.listed
.track:	moveq	#0,d0
	move.b	1(a3),d0
	move.l	d0,Values
	move.l	2(a3),Values+4
	move.l	#T_Data,Values+8
	btst	#6,(a3)
	bne	.say
	move.l	#T_Sound,Values+8
	tst.w	d6
	bne	.say
	move.w	d0,d6
.say:	lea	T_Track,a0
	bsr	Print
	addq.l	#6,a3
	dbra	d5,.track
.listed:
	moveq	#0,d7
	tst.w	d6
	beq	.closed
	move.l	d6,Values
	lea	T_Playing,a0
	bsr	Print
	; A play's answered when it's over, so it's sent and not waited for. AbortIO ends it.
	move.l	4.w,a6
	move.l	a2,a1
	move.w	#CD_PLAYTRACK,io_Command(a1)
	move.l	#0,io_Data(a1)
	move.l	d6,io_Offset(a1)	; from this track
	move.l	#1,io_Length(a1)	; for so many
	jsr	_LVOSendIO(a6)
	move.l	DosBase,a6
	move.l	#500,d1			; fiftieths of a second
	jsr	_LVODelay(a6)
	move.l	4.w,a6
	move.l	a2,a1
	jsr	_LVOAbortIO(a6)
	move.l	a2,a1
	jsr	_LVOWaitIO(a6)
	bra	.closed

.close:	bsr	Print
.closed: move.l	4.w,a6
	move.l	Request,a1
	jsr	_LVOCloseDevice(a6)
	bra	.done
.sayso:	bsr	Print
.done:	move.l	4.w,a6
	move.l	Request,a0
	jsr	_LVODeleteIORequest(a6)
.norequest:
	move.l	4.w,a6
	move.l	Port,a0
	jsr	_LVODeleteMsgPort(a6)
.noport:
	move.l	4.w,a6
	move.l	DosBase,a1
	jsr	_LVOCloseLibrary(a6)
.end:	move.l	d7,d0
	movem.l	(sp)+,d2-d7/a2-a6
	rts

; The request at a2 done, and its error: d0.
Do:	move.l	4.w,a6
	move.l	a2,a1
	jmp	_LVODoIO(a6)
; The words at a0, with Values in them.
Print:	move.l	a0,d1
	move.l	#Values,d2
	move.l	DosBase,a6
	jmp	_LVOVPrintf(a6)

	SECTION	data,DATA
DosName: dc.b	"dos.library",0
CdName:	dc.b	"cd.device",0
T_NoDrive: dc.b	"There's no cd.device here.",10,0
T_NoDisc: dc.b	"There's no disc in the drive.",10,0
T_NoToc: dc.b	"What's on the disc can't be read.",10,0
T_Track: dc.b	"Track %ld begins at block %ld: %s",10,0
T_Data:	dc.b	"data",0
T_Sound: dc.b	"sound",0
T_Playing: dc.b	"Playing track %ld.",10,0
	EVEN

	SECTION	variables,BSS
DosBase: ds.l	1
Port:	ds.l	1
Request: ds.l	1
Values:	ds.l	3
Toc:	ds.b	100*6
