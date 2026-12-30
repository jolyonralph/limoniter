; ==== A CD-ROM drive. ====
; If the machine has one at its port, cd.device reads it, and CD0: is what's on the disc: an ISO 9660 file system that's
; read only, with the long names of Rock Ridge or else of Joliet if the disc has them. A disc can go in or out at any
; time, and the Workbench is told. The system can start from one that's in when it's turned on or reset. Written from ECMA-119, Joliet's specification, IEEE P1281 and P1282, and the "AS" field
; Amiga discs have, and from the packets and structures in Commodore's books.
CDPORT	EQU	$D80100			; "CDRM", and see SPEC.md
C_BLOCKS EQU	4
C_STATE	EQU	8
C_CHANGES EQU	$0C
C_BLOCK	EQU	$10
C_COUNT	EQU	$14
C_WHERE	EQU	$18
C_DO	EQU	$1C
C_LISTEN EQU	$20
C_TRACKS EQU	$24			; and for sound
C_TRACK	EQU	$28
C_KIND	EQU	$2C
C_BEGIN	EQU	$30
C_END	EQU	$34
C_PLAY	EQU	$38
C_AT	EQU	$3C
C_LOUD	EQU	$40
CDATONCE EQU	32			; blocks

; exec.library
XCause	EQU	-180
XSignal	EQU	-324
XWait	EQU	-318
XAllocSignal EQU -330
XPutMsg	EQU	-366
XGetMsg	EQU	-372
XWaitPort EQU	-384
XOpenDevice EQU	-444
XCloseDevice EQU -450
XDoIO	EQU	-456
XSendIO	EQU	-462
XCreateIORequest EQU -654
XCreateMsgPort EQU -666
XDeleteIORequest EQU -660
XDeleteMsgPort EQU -672
XAllocVec EQU	-684
XFreeVec EQU	-690
XDisable EQU	-120
XEnable	EQU	-126
XForbid	EQU	-132
XPermit	EQU	-138
XAddTask EQU	-282
XRemTask EQU	-288
XFindTask EQU	-294
XCheckIO EQU	-468
XWaitIO	EQU	-474
XAbortIO EQU	-480
XCacheClearU EQU -636
; dos.library
DUnLockDosList EQU -660
DAttemptLockDosList EQU -666
DRemDosEntry EQU -672
DAddDosEntry EQU -678
DMakeDosEntry EQU -696
DFreeDosEntry EQU -702

; ---- The device's own, after a library's.
	RSSET	34
cd_Exec	RS.L	1
cd_Queue RS.B	14				; reads: the first's the one that's being done
cd_Step	RS.L	1				; the bytes the drive's been asked for
cd_List	RS.B	14				; who's to be told of a change
cd_Int	RS.B	22
cd_Play	RS.L	1				; the request that's playing
cd_Task	RS.L	1				; the player's, once there's been one
cd_Show	RS.L	1				; it's there
cd_Shown RS.L	1				; the change of disc it was last there for
cd_SIZE	RS.B	0

EX	MACRO
	move.l	4.w,a6
	jsr	\1(a6)
	ENDM
DO	MACRO
	move.l	h_Dos(a5),a6
	jsr	\1(a6)
	ENDM

CdTag:	dc.w	$4AFC
	dc.l	CdTag,CdEnd
	dc.b	1,43,4,9
	dc.l	CdName,CdId,CdInit
CdName:	dc.b	"cd.device",0
CdId:	dc.b	"cd.device 43.4 (29.12.2026)",13,10,0
CdExpName: dc.b	"expansion.library",0
CdDrive: dc.b	"CD0",0
	EVEN
CdCalls: dc.w	-1,CdOpen-CdCalls,CdClose-CdCalls,CdNone-CdCalls,CdNone-CdCalls
	dc.w	CdBegin-CdCalls,CdAbort-CdCalls,-1

CdInit:	movem.l	d2-d7/a2-a6,-(sp)
	cmp.l	#"CDRM",CDPORT
	bne	.end
	lea	CdCalls(pc),a0
	sub.l	a1,a1
	sub.l	a2,a2
	move.l	#cd_SIZE,d0
	moveq	#0,d1
	jsr	MakeLibrary(a6)
	tst.l	d0
	beq	.end
	move.l	d0,a3
	move.l	a6,cd_Exec(a3)
	move.b	#3,8(a3)
	lea	CdName(pc),a0
	move.l	a0,10(a3)
	move.b	#6,14(a3)
	move.l	#(43<<16)+4,20(a3)
	lea	CdId(pc),a0
	move.l	a0,24(a3)
	lea	cd_Queue(a3),a0
	lea	4(a0),a1
	move.l	a1,(a0)
	clr.l	4(a0)
	move.l	a0,8(a0)
	lea	cd_List(a3),a0
	lea	4(a0),a1
	move.l	a1,(a0)
	clr.l	4(a0)
	move.l	a0,8(a0)
	move.l	a3,a1
	jsr	AddDevice(a6)
	lea	cd_Int(a3),a1
	move.b	#2,8(a1)
	lea	CdName(pc),a0
	move.l	a0,10(a1)
	move.l	a3,14(a1)
	lea	CdServer(pc),a0
	move.l	a0,18(a1)
	moveq	#3,d0				; the ports'
	jsr	AddIntServer(a6)
	moveq	#7,d0
	move.l	d0,CDPORT+C_LISTEN

	lea	CdExpName(pc),a1
	moveq	#37,d0
	jsr	OpenLibrary(a6)
	tst.l	d0
	beq	.end
	move.l	a6,a5
	move.l	d0,a6
	lea	-88(sp),sp
	move.l	sp,a2
	lea	CdDrive(pc),a0
	move.l	a0,(a2)+
	lea	CdName(pc),a0
	move.l	a0,(a2)+
	clr.l	(a2)+
	clr.l	(a2)+
	lea	CdShape(pc),a0
	moveq	#16,d0
.shape:	move.l	(a0)+,(a2)+
	dbra	d0,.shape
	move.l	sp,a0
	jsr	MakeDosNode(a6)
	lea	88(sp),sp
	tst.l	d0
	beq	.close
	move.l	d0,a0
	move.l	#4096,20(a0)
	moveq	#10,d0
	move.l	d0,24(a0)
	lea	CdSegment(pc),a1
	move.l	a1,d0
	lsr.l	#2,d0
	move.l	d0,32(a0)
	moveq	#-1,d0
	move.l	d0,36(a0)
	move.l	a0,a2
	sub.l	a4,a4
	moveq	#-128,d2			; never started from
	bsr	CdStarts
	tst.l	d0
	beq	.add
	move.l	d0,d3
	jsr	AllocConfigDev(a6)
	tst.l	d0
	beq	.add
	move.l	d0,a4
	move.b	#$D0,16(a4)			; by its card's ROM, as a hard disk is
	lea	CdBoot(pc),a0
	move.l	a0,16+12(a4)
	moveq	#2,d2				; after the first floppy, and before the hard disk
	subq.l	#1,d3
	beq	.add
	moveq	#-10,d2				; but music is after both, and before the disk in the ROM
.add:	move.l	a2,a0
	move.l	a4,a1
	move.l	d2,d0
	moveq	#1,d1				; its process is begun at once
	jsr	AddBootNode(a6)
.close:	move.l	a6,a1
	move.l	a5,a6
	jsr	CloseLibrary(a6)
.end:	movem.l	(sp)+,d2-d7/a2-a6
	moveq	#0,d0
	rts
; Blocks of 512 longwords, and CD01, which is what others call the kind.
CdShape: dc.l	16,512,0,1,1,1,0,0,0,0,0,8,1,$7FFFFFFF,$7FFFFFFC,-128,$43443031

; Whether there's a disc in that the system can start from: one with a boot block, or with S/Startup-Sequence. d0 is 0 if
; there isn't, and 2 if it's one of music.
CdStarts: movem.l d2-d7/a2-a6,-(sp)
	moveq	#0,d7
	move.l	#h_SIZE,d0
	move.l	#$10001,d1
	EX	XAllocVec
	tst.l	d0
	beq	.end
	move.l	d0,a5
	lea	h_Tags(a5),a0
	moveq	#CDKEPT-1,d0
.none:	move.l	#-1,(a0)+
	dbra	d0,.none
	lea	CdName(pc),a0
	moveq	#0,d0
	bsr	CdAsker
	move.l	d0,h_Io(a5)
	beq	.free
	bsr	CdMusic
	beq	.data
	moveq	#2,d7
	bra	.close
.data:	moveq	#0,d0
	bsr	CdBlock
	beq	.close
	bsr	CdSum
	beq	.yes
	bsr	CdScan
	move.l	d0,h_Vol(a5)
	beq	.close
	moveq	#0,d0
	lea	CdSequence(pc),a0
	move.l	a0,d1
	lsr.l	#2,d1
	bsr	CdFind
	bne	.volume
	tst.l	h_Is+8(a5)
	bne	.volume
	moveq	#1,d7
.volume: move.l	h_Vol(a5),a1
	EX	XFreeVec
	bra	.close
.yes:	moveq	#1,d7
.close:	move.l	h_Io(a5),a2
	move.l	14(a2),a3
	move.l	a2,a1
	EX	XCloseDevice
	move.l	a2,a0
	EX	XDeleteIORequest
	move.l	a3,a0
	EX	XDeleteMsgPort
.free:	move.l	a5,a1
	EX	XFreeVec
.end:	move.l	d7,d0
	movem.l	(sp)+,d2-d7/a2-a6
	rts
	CNOP	0,4
CdSequence: dc.b 18,"S/Startup-Sequence",0
	EVEN
; Whether the disc's first track is sound: d0 (and Z) is 0 if it isn't, or there's no disc.
CdMusic: movem.l d1/a0-a1/a6,-(sp)
	EX	XForbid
	lea	CDPORT,a0
	moveq	#1,d0
	move.l	d0,C_TRACK(a0)
	move.l	C_KIND(a0),d0
	lsr.l	#1,d0
	move.l	d0,-(sp)
	EX	XPermit
	move.l	(sp)+,d0
	movem.l	(sp)+,d1/a0-a1/a6
	rts

; Z if what's at a0 is a boot block.
CdSum:	move.l	(a0),d0
	clr.b	d0
	cmp.l	#"DOS"<<8,d0
	bne	.end
	move.w	#256-1,d1
	moveq	#0,d0
.add:	add.l	(a0)+,d0
	bcc	.next
	addq.l	#1,d0
.next:	dbra	d1,.add
	addq.l	#1,d0
.end:	rts

; What the system starts from a disc by.
CdBoot:	dc.b	$90,0
	dc.w	CdBootEnd-CdBoot,0,CdBoots-CdBoot,0,0,0
CdBoots: movem.l d2-d7/a2-a6,-(sp)
	lea	CdName(pc),a0
	moveq	#0,d0
	bsr	CdAsker
	tst.l	d0
	beq	.dos
	move.l	d0,a3
	bsr	CdMusic
	beq	.block
	move.l	20(a3),a4			; the device
	move.l	14(a3),a2
	move.l	a3,a1
	EX	XCloseDevice
	move.l	a3,a0
	EX	XDeleteIORequest
	move.l	a2,a0
	EX	XDeleteMsgPort
	bsr	CdShowNow			; and then on to whatever else there is to start
	bra	.back
.block:	move.l	#2048,d0
	move.l	#$10003,d1
	EX	XAllocVec
	tst.l	d0
	beq	.dos
	move.l	d0,a2
	move.l	a3,a1
	move.w	#2,28(a1)
	move.l	#2048,36(a1)
	move.l	a2,40(a1)
	clr.l	44(a1)
	EX	XDoIO
	tst.b	d0
	bne	.dos
	move.l	a2,a0
	bsr	CdSum
	bne	.dos
	move.l	a3,a1				; as a floppy's is: with the drive to ask, and the system
	jsr	12(a2)
	tst.l	d0
	bne	.back
.go:	movem.l	(sp)+,d2-d7/a2-a6
	jmp	(a0)
.dos:	move.l	4.w,a6
	lea	DosName(pc),a1
	jsr	FindResident(a6)
	tst.l	d0
	beq	.back
	move.l	d0,a0
	move.l	22(a0),a0
	bra	.go
.back:	movem.l	(sp)+,d2-d7/a2-a6
	rts
CdBootEnd:

; The interrupt, which others share: a1 is the device.
CdServer: moveq	#14,d0
	and.l	CDPORT+C_STATE,d0
	beq	.not
	movem.l	d2-d3/a2-a3/a6,-(sp)
	move.l	d0,CDPORT+C_STATE		; taken back
	move.l	d0,d3
	move.l	a1,a3
	move.l	cd_Exec(a3),a6
	btst	#3,d3
	beq	.end
	bsr	CdCame
.end:	btst	#2,d3
	beq	.disc
	; It's come to the end of what it was playing, or couldn't go on.
	move.l	cd_Play(a3),d0
	beq	.disc
	clr.l	cd_Play(a3)
	move.l	d0,a1
	moveq	#29,d0				; the disc's gone
	btst	#0,CDPORT+C_STATE+3
	beq	.say
	moveq	#0,d0
	moveq	#4,d1
	cmp.l	CDPORT+C_PLAY,d1
	bne	.say
	moveq	#36,d0				; that isn't sound
.say:	move.b	d0,31(a1)
	jsr	ReplyMsg(a6)
.disc:	btst	#1,d3
	beq	.all
	move.l	cd_List(a3),a2
.next:	move.l	(a2),d2
	beq	.all
	move.l	40(a2),a1
	jsr	XCause(a6)
	move.l	d2,a2
	bra	.next
.all:	movem.l	(sp)+,d2-d3/a2-a3/a6
.not:	moveq	#0,d0
	rts

; The calls: a6 is the device, a1 what's asked.
CdOpen:	addq.w	#1,32(a6)
	clr.b	31(a1)
	clr.l	24(a1)
	tst.l	d0
	beq	.end
	subq.w	#1,32(a6)
	move.b	#-1,31(a1)
.end:	rts
CdClose: subq.w	#1,32(a6)
CdNone:	moveq	#0,d0
	rts
; A play or a read may still be to be answered.
CdAbort: movem.l a2-a3/a6,-(sp)
	move.l	a1,a2
	move.l	a6,a3
	move.l	cd_Exec(a3),a6
	jsr	XDisable(a6)
	cmp.l	cd_Play(a3),a2
	bne	.read
	clr.l	CDPORT+C_PLAY
	bsr	CdUnplay
	bra	.done
.read:	move.l	cd_Queue(a3),a0
	moveq	#-3,d0
	cmp.l	a0,a2
	beq	.first
.look:	move.l	(a0),d1
	beq	.not
	cmp.l	a0,a2
	beq	.this
	move.l	d1,a0
	bra	.look
.first:	clr.l	CDPORT+C_DO			; given up
	moveq	#8,d0
	move.l	d0,CDPORT+C_STATE
	move.b	#-2,31(a2)
	bsr	CdReplied
	bsr	CdNext
	bra	.done
.this:	move.b	#-2,31(a2)
	bsr	CdReplied
.done:	moveq	#0,d0
.not:	move.l	d0,-(sp)
	jsr	XEnable(a6)
	move.l	(sp)+,d0
	movem.l	(sp)+,a2-a3/a6
	rts
; What the device at a3 is playing is answered as cut short. a6 is the system, whose interrupts are off.
CdUnplay: move.l cd_Play(a3),d0
	beq	.end
	clr.l	cd_Play(a3)
	moveq	#4,d1
	move.l	d1,CDPORT+C_STATE
	move.l	d0,a1
	move.b	#-2,31(a1)
	jsr	ReplyMsg(a6)
.end:	rts

; ---- Reads, which are done in turn, a piece at a time, as the drive says that it's done the last. The system's
; interrupts are off for all of these; a3 is the device and a6 the system.
; The drive's done what it was asked, or couldn't.
CdCame:	move.l	cd_Queue(a3),a2
	tst.l	(a2)
	beq	CdIdle
	moveq	#4,d0
	cmp.l	CDPORT+C_DO,d0
	bne	.is
	moveq	#3,d0				; it's there, so it's to be moved
	move.l	d0,CDPORT+C_DO
.is:	move.l	CDPORT+C_DO,d0
	beq	.well
	subq.l	#2,d0
	bhi	CdIdle				; it's at the next already
	beq	.gone
	move.b	#-4,31(a2)			; there's no such place on it
	bra	.answer
.gone:	move.b	#29,31(a2)			; there's no disc
	bra	.answer
.well:	move.l	cd_Step(a3),d0
	add.l	d0,32(a2)
	move.l	36(a2),d0
	cmp.l	32(a2),d0
	bhi	CdPiece
.answer: bsr	CdReplied
CdNext:	move.l	cd_Queue(a3),a2
	tst.l	(a2)
	bne	CdPiece
CdIdle:	rts
; a2's taken from the list and answered.
CdReplied: move.l (a2),a0
	move.l	4(a2),a1
	move.l	a0,(a1)
	move.l	a1,4(a0)
	jsr	XCacheClearU(a6)
	move.l	a2,a1
	jmp	ReplyMsg(a6)
; The next piece of a2.
CdPiece: movem.l d2-d4,-(sp)
	lea	CDPORT,a1
	move.l	32(a2),d0
	move.l	40(a2),d1
	add.l	d0,d1
	move.l	d1,C_WHERE(a1)
	move.l	36(a2),d3
	sub.l	d0,d3
	move.l	44(a2),d1
	move.w	28(a2),d2
	and.w	#$7FFF,d2
	cmp.w	#64,d2
	bne	.data
	move.l	#2352,d2
	moveq	#2,d4
	divu.l	d2,d0
	add.l	d1,d0
	bra	.begin
.data:	move.l	#2048,d2
	moveq	#1,d4
	add.l	d1,d0
	divu.l	d2,d0
.begin:	move.l	d0,C_BLOCK(a1)
	divu.l	d2,d3
	moveq	#CDATONCE,d0
	cmp.l	d3,d0
	bls	.few
	move.l	d3,d0
.few:	move.l	d0,C_COUNT(a1)
	mulu.l	d2,d0
	move.l	d0,cd_Step(a3)
	move.l	d4,C_DO(a1)
	movem.l	(sp)+,d2-d4
	rts
; From CdBegin, whose registers these are: a2's put at the end of the list, and begun on if it's alone there.
CdQueue: bclr	#0,30(a2)
	clr.l	32(a2)
	move.l	a6,a3
	move.l	cd_Exec(a3),a6
	jsr	XCacheClearU(a6)
	jsr	XDisable(a6)
	lea	cd_Queue+4(a3),a0
	move.l	4(a0),a1
	move.l	a0,(a2)
	move.l	a1,4(a2)
	move.l	a2,(a1)
	move.l	a2,4(a0)
	cmp.l	cd_Queue(a3),a2
	bne	.later
	bsr	CdPiece
.later:	jsr	XEnable(a6)
	move.l	a3,a6
	bra	CdOut

; All but reads and plays are done at once, by who asks.
CdBegin: movem.l d2-d4/a2-a4,-(sp)
	move.l	a1,a2
	lea	CDPORT,a3
	move.b	#5,8(a2)
	clr.b	31(a2)
	moveq	#0,d1
	move.w	28(a2),d0
	and.w	#$7FFF,d0
	cmp.w	#23,d0
	bhs	CdSound
	move.b	.how(pc,d0.w),d0
	jmp	.what(pc,d0.w)
.how:	dc.b	.what-.what,.said-.what,.read-.what,.write-.what,.said-.what,.said-.what,.what-.what,.what-.what
	dc.b	.what-.what,.said-.what,.said-.what,.write-.what,.what-.what,.changes-.what,.state-.what,.one-.what
	dc.b	.what-.what,.what-.what,.what-.what,.what-.what,.tell-.what,.untell-.what,.shape-.what,0
	EVEN
.what:	move.b	#-3,31(a2)
	bra	.said
.write:	move.b	#28,31(a2)			; write-protected
	bra	.said
.changes: move.l C_CHANGES(a3),d1
	bra	.said
.state:	btst	#0,C_STATE+3(a3)
	bne	.said
.one:	moveq	#1,d1
.said:	move.l	d1,32(a2)
.done:	btst	#0,30(a2)
	bne	.out
	move.l	a2,a1
	move.l	a6,a4
	move.l	cd_Exec(a6),a6
	jsr	ReplyMsg(a6)
	move.l	a4,a6
.out:	movem.l	(sp)+,d2-d4/a2-a4
	rts
.tell:	; Not answered till it's no longer wanted.
	move.l	a6,a4
	move.l	cd_Exec(a4),a6
	jsr	XDisable(a6)
	lea	cd_List+4(a4),a0
	move.l	4(a0),a1
	move.l	a0,(a2)
	move.l	a1,4(a2)
	move.l	a2,(a1)
	move.l	a2,4(a0)
	jsr	XEnable(a6)
	move.l	a4,a6
	bra	.out
.untell: move.l	a6,a4
	move.l	cd_Exec(a4),a6
	jsr	XDisable(a6)
	move.l	cd_List(a4),a0
.look:	move.l	(a0),d0
	beq	.gone
	cmp.l	a0,a2
	beq	.this
	move.l	d0,a0
	bra	.look
.this:	move.l	(a2),a0
	move.l	4(a2),a1
	move.l	a0,(a1)
	move.l	a1,4(a0)
.gone:	jsr	XEnable(a6)
	move.l	a4,a6
	moveq	#0,d1
	bra	.said
.shape:	move.l	40(a2),a0
	move.l	#2048,(a0)+
	move.l	C_BLOCKS(a3),d0
	move.l	d0,(a0)+
	move.l	d0,(a0)+
	moveq	#1,d0
	move.l	d0,(a0)+
	move.l	d0,(a0)+
	move.l	d0,(a0)+
	move.l	d0,(a0)+
	move.l	#$05010000,(a0)+		; a CD-ROM's, and it can be taken out
	moveq	#32,d1
	bra	.said
.read:	move.l	44(a2),d2
	move.l	36(a2),d3
	move.l	d2,d0
	or.l	d3,d0
	and.w	#2047,d0
	bne	.length
	move.l	40(a2),d4
	moveq	#3,d0
	and.l	d4,d0
	bne	.address
	tst.l	d3
	bne	CdQueue
	bra	.said
.length: move.b	#-4,31(a2)
	bra	.said
.address: move.b #-5,31(a2)
	bra	.said

; ---- Sound: the calls Commodore's own cd.device had for it, and one of ours. As CdBegin: a2 is what's asked, a3 the
; port and a6 the device, and it goes back by CdSaid with d1 what's done, d1 0 and an error, or not at all yet.
CdSound: moveq	#0,d1
	cmp.w	#64,d0
	beq	CdHear
	sub.w	#32,d0
	bcs	CdNot
	cmp.w	#12,d0
	bhi	CdNot
	move.w	.how(pc,d0.w*2),d0
	jmp	.how(pc,d0.w)
.how:	dc.w	CdState-.how,CdSaid-.how,CdToc-.how,CdToc-.how,CdNot-.how,CdTrack-.how,CdMsf-.how,CdLsn-.how
	dc.w	CdPause-.how,CdNot-.how,CdWhere-.how,CdWhere-.how,CdLoud-.how
CdNot:	moveq	#-3,d0
CdErr:	move.b	d0,31(a2)
	moveq	#0,d1
CdSaid:	move.l	d1,32(a2)
	btst	#0,30(a2)
	bne	CdOut
	move.l	a2,a1
	move.l	a6,a4
	move.l	cd_Exec(a6),a6
	jsr	ReplyMsg(a6)
	move.l	a4,a6
CdOut:	movem.l	(sp)+,d2-d4/a2-a4
	rts
CdGone:	moveq	#29,d0
	bra	CdErr

; The state of things, as many bytes as there's room for.
CdState: lea	-34(sp),sp
	move.l	sp,a0
	lea	.fixed(pc),a1
	moveq	#34/2-1,d0
.copy:	move.w	(a1)+,(a0)+
	dbra	d0,.copy
	moveq	#1,d0
	btst	#0,C_STATE+3(a3)
	beq	.state
	moveq	#15,d0
	bsr	CdMusic1
	bne	.sound
	bset	#4,d0
.sound:	move.l	C_PLAY(a3),d1
	subq.l	#1,d1
	bne	.quiet
	bset	#5,d0
.quiet:	subq.l	#1,d1
	bne	.state
	bset	#6,d0
.state:	move.w	d0,24(sp)
	moveq	#34,d1
	cmp.l	36(a2),d1
	bls	.whole
	move.l	36(a2),d1
.whole:	move.l	40(a2),a1
	move.l	sp,a0
	move.l	d1,d0
	bra	.next
.byte:	move.b	(a0)+,(a1)+
.next:	dbra	d0,.byte
	lea	34(sp),sp
	bra	CdSaid
.fixed:	dc.w	75,150,75,2048,0,0,0,0,0,0,150,$7FFF,0,0,0,0,0
; NZ if the first track's sound, and nothing else is changed.
CdMusic1: move.l d0,-(sp)
	bsr	CdMusic
	movem.l	(sp)+,d0			; leaves the condition as it was
	rts

; Blocks as minutes, seconds and frames, a byte each, and back. The disc's own time begins two seconds before its first.
CdToMsf: divul.l #75,d1:d0
	move.l	d1,-(sp)			; frames
	divul.l	#60,d1:d0
	lsl.w	#8,d0
	move.b	d1,d0				; minutes and seconds
	lsl.l	#8,d0
	or.l	(sp)+,d0
	rts
CdFromMsf: moveq #0,d1
	move.b	d0,d1				; frames
	lsr.l	#8,d0
	move.l	d1,-(sp)
	moveq	#0,d1
	move.b	d0,d1
	lsr.l	#8,d0
	and.l	#$FF,d0
	mulu.w	#60,d0
	add.l	d1,d0
	mulu.l	#75,d0
	add.l	(sp)+,d0
	rts
; Where track d0 begins: d0, and d1 what it is. For no-one else between: there's one place to ask.
CdBegins: movem.l a0-a1/a6,-(sp)
	move.l	d0,-(sp)
	EX	XForbid
	move.l	(sp)+,CDPORT+C_TRACK
	movem.l	CDPORT+C_TRACK,d0-d1
	movem.l	d0-d1,-(sp)
	EX	XPermit
	movem.l	(sp)+,d0-d1
	movem.l	(sp)+,a0-a1/a6
	rts

; The table of what's on the disc.
CdToc:	tst.l	C_BLOCKS(a3)
	beq	CdGone
	move.l	44(a2),d2
	move.l	36(a2),d3
	move.l	40(a2),a4
	moveq	#0,d4
.entry:	tst.l	d3
	beq	.done
	move.l	C_TRACKS(a3),d0
	tst.l	d2
	bne	.one
	move.b	C_TRACKS+1(a3),(a4)+
	move.b	d0,(a4)+
	move.l	#$AA,d0
	bsr	CdBegins
	bra	.place
.one:	and.l	#$FFFF,d0
	cmp.l	d0,d2
	bhi	.done
	move.l	d2,d0
	bsr	CdBegins
	subq.l	#1,d1
	beq	.data
	move.b	#$01,(a4)+
	bra	.which
.data:	move.b	#$41,(a4)+
.which:	move.b	d2,(a4)+
.place:	cmp.w	#34,28(a2)
	bne	.put
	add.l	#150,d0
	bsr	CdToMsf
.put:	move.l	d0,(a4)+
	addq.l	#1,d2
	addq.l	#1,d4
	subq.l	#1,d3
	bra	.entry
.done:	move.l	d4,d1
	bra	CdSaid

; Playing: from d2 to d3, answered when it's over.
CdTrack: move.l	44(a2),d0
	add.l	36(a2),d0
	move.l	d0,d3
	move.l	C_TRACKS(a3),d1
	and.l	#$FFFF,d1
	tst.l	36(a2)
	beq	.no
	cmp.l	d1,d3
	bls	.within
	addq.l	#1,d1
	cmp.l	d1,d3
	bhi	.no
	move.l	#$AA,d3
.within: move.l	d3,d0
	bsr	CdBegins
	move.l	d0,d3
	move.l	44(a2),d0
	bsr	CdBegins
	move.l	d0,d2
	tst.l	d1
	bne	CdGo
.no:	tst.l	C_BLOCKS(a3)
	beq	CdGone
	moveq	#-4,d0
	bra	CdErr
CdMsf:	move.l	44(a2),d0
	bsr	CdFromMsf
	move.l	d0,d2
	sub.l	#150,d2
	move.l	36(a2),d0
	bsr	CdFromMsf
	move.l	d0,d3
	bra	CdLong
CdLsn:	movem.l	36(a2),d3/a1/a4
	move.l	a4,d2
CdLong:	add.l	d2,d3
CdGo:	tst.l	C_BLOCKS(a3)
	beq	CdGone
	move.l	a3,a4
	move.l	a6,a3				; as CdUnplay has it
	move.l	cd_Exec(a3),a6
	jsr	XDisable(a6)
	bsr	CdUnplay
	bclr	#0,30(a2)
	clr.l	32(a2)
	move.l	a2,cd_Play(a3)
	movem.l	d2-d3,C_BEGIN(a4)
	moveq	#1,d0
	move.l	d0,C_PLAY(a4)			; which says at once if it can't, by its interrupt
	jsr	XEnable(a6)
	move.l	a3,a6
	bra	CdOut

CdPause: move.l	C_PLAY(a3),d0
	subq.l	#2,d0
	seq	d1
	neg.b	d1
	moveq	#2,d0
	tst.l	36(a2)
	bne	.put
	moveq	#3,d0
.put:	move.l	d0,C_PLAY(a3)
	bra	CdSaid

; Where it's got to.
CdWhere: move.l	C_PLAY(a3),d0
	beq	.not
	subq.l	#2,d0
	bhi	.not
	move.l	C_AT(a3),d3
	move.l	C_TRACKS(a3),d2
	and.l	#$FFFF,d2
.look:	move.l	d2,d0
	bsr	CdBegins
	cmp.l	d3,d0
	bls	.this
	subq.l	#1,d2
	bne	.look
	moveq	#0,d0
.this:	move.l	40(a2),a4
	move.b	#1,(a4)+
	move.b	d2,(a4)+
	move.w	#$0100,(a4)+
	sub.l	d3,d0
	neg.l	d0
	cmp.w	#42,28(a2)
	bne	.blocks
	bsr	CdToMsf
	move.l	d0,(a4)+
	move.l	d3,d0
	add.l	#150,d0
	bsr	CdToMsf
	move.l	d0,(a4)+
	bra	.done
.blocks: move.l	d0,(a4)+
	move.l	d3,(a4)+
.done:	moveq	#12,d1
	bra	CdSaid
.not:	moveq	#37,d0
	bra	CdErr

CdLoud:	move.l	44(a2),d0
	bmi	.is
	and.l	#$7FFF,d0
	cmp.w	#$7FFF,d0
	bne	.put
	addq.w	#1,d0
.put:	move.l	d0,d1
	swap	d1
	or.l	d1,d0
	move.l	d0,C_LOUD(a3)
.is:	moveq	#0,d1
	move.w	C_LOUD(a3),d1
	bpl	CdSaid
	subq.w	#1,d1
	bra	CdSaid

; Sound read into memory: ours.
CdHear:	move.l	36(a2),d0
	divul.l	#2352,d1:d0
	move.l	d0,d3
	moveq	#-4,d0
	tst.l	d1
	bne	CdErr
	move.l	40(a2),d4
	moveq	#3,d1
	and.l	d4,d1
	beq	.even
	moveq	#-5,d0
	bra	CdErr
.even:	tst.l	d3
	bne	CdQueue
	moveq	#0,d1
	bra	CdSaid

; ==== CD0: ====
; What's on a disc that's been in. It's kept when the disc's taken out for as long as something on it is in use.
	RSRESET
v_Next	RS.L	1
v_Node	RS.L	1			; in the list of the system's volumes
v_Used	RS.L	1			; locks and files
v_Extent RS.L	1			; the root's first block, and its bytes
v_Size	RS.L	1
v_Blocks RS.L	1
v_Date	RS.L	3
v_Paths	RS.L	1			; the table of its directories, and its bytes
v_PathSize RS.L	1
v_Kind	RS.W	1			; 0 plain, 1 Joliet, 2 Rock Ridge
v_Skip	RS.W	1			; before each file's own fields
v_Name	RS.B	34			; its length first
v_SIZE	RS.B	0
; A lock, and a file that's open, which is one with a place in it. What's after the system's part, from l_Extent to l_Rec,
; says which it is, and is what h_Is has of what's being looked for.
	RSRESET
l_Link	RS.L	1
l_Key	RS.L	1
l_Access RS.L	1
l_Task	RS.L	1
l_Volume RS.L	1
l_Vol	RS.L	1
l_Extent RS.L	1
l_Size	RS.L	1
l_Dir	RS.L	1
l_InExtent RS.L	1			; the directory it's in, and where in that it is; -1 for the root
l_InSize RS.L	1
l_Rec	RS.L	1
l_Pos	RS.L	1
l_SIZE	RS.B	0
IS_LONGS EQU	6

CDKEPT	EQU	8			; blocks kept, by their number's low bits
	RSRESET
h_Dos	RS.L	1
h_Port	RS.L	1
h_Task	RS.L	1
h_Mask	RS.L	1
h_Io	RS.L	1			; to the drive, the clock and the input's device, which has 0 if it isn't open
h_Clock	RS.L	1
h_Input	RS.L	1
h_Tell	RS.B	48
h_Int	RS.B	22
h_Event	RS.B	22
h_Num	RS.L	1			; changes of disc that have been seen to
h_State	RS.L	1			; without h_Vol: 0 there's no disc, 1 it's not one that can be read
h_Vol	RS.L	1
h_Vols	RS.L	1
h_Is	RS.L	IS_LONGS
h_InDir	RS.L	2			; the directory that's being read
; An entry of it.
h_Rec	RS.L	1
h_Next	RS.L	1
h_Extent RS.L	1
h_Size	RS.L	1
h_Dir	RS.L	1
h_Dot	RS.L	1			; 1 for itself, and 2 for the one it's in
h_Date	RS.L	3
h_Bits	RS.L	1			; protection
h_Length RS.L	1			; of its name
h_Name	RS.B	256
h_Note	RS.B	80
h_Tags	RS.L	CDKEPT
h_Data	RS.B	CDKEPT*2048
h_SIZE	RS.B	0

	CNOP	0,4
	dc.l	(CdEnd-CdSegment)/4
CdSegment: dc.l	0				; as if it had been loaded
	sub.l	a1,a1
	EX	FindTask
	move.l	d0,a3
	lea	92(a3),a2
	move.l	a2,a0
	EX	XWaitPort
	move.l	a2,a0
	EX	XGetMsg
	move.l	d0,a0
	move.l	10(a0),a4			; the packet that starts it
	move.l	#h_SIZE,d0
	move.l	#$10001,d1
	EX	XAllocVec
	tst.l	d0
	beq	.no
	move.l	d0,a5
	move.l	a2,h_Port(a5)
	move.l	a3,h_Task(a5)
	lea	DosName(pc),a1
	moveq	#37,d0
	EX	OpenLibrary
	move.l	d0,h_Dos(a5)
	beq	.no
	lea	CdName(pc),a0
	moveq	#0,d0
	bsr	CdAsker
	move.l	d0,h_Io(a5)
	beq	.no
	lea	CdTimer(pc),a0
	moveq	#1,d0				; by the frame
	bsr	CdAsker
	move.l	d0,h_Clock(a5)
	beq	.no
	lea	CdInput(pc),a0
	moveq	#0,d0
	bsr	CdAsker
	move.l	d0,h_Input(a5)
	moveq	#-1,d0
	EX	XAllocSignal
	moveq	#0,d1
	bset	d0,d1
	move.l	d1,h_Mask(a5)
	; To be told of a change.
	lea	h_Int(a5),a0
	move.b	#2,8(a0)
	move.l	a5,14(a0)
	lea	.changed(pc),a1
	move.l	a1,18(a0)
	move.l	h_Io(a5),a0
	lea	h_Tell(a5),a1
	moveq	#12-1,d0
.copy:	move.l	(a0)+,(a1)+
	dbra	d0,.copy
	lea	h_Tell(a5),a1
	move.w	#20,28(a1)
	moveq	#22,d0
	move.l	d0,36(a1)
	lea	h_Int(a5),a0
	move.l	a0,40(a1)
	EX	XSendIO
	move.l	28(a4),d0			; its node, so that the next packets come here
	lsl.l	#2,d0
	move.l	d0,a0
	move.l	h_Port(a5),8(a0)
	moveq	#-1,d0
	moveq	#0,d1
	bsr	CdReply
	moveq	#-1,d0
	move.l	d0,h_Num(a5)
.loop:	bsr	CdChange
.packets: move.l h_Port(a5),a0
	EX	XGetMsg
	tst.l	d0
	beq	.wait
	move.l	d0,a0
	move.l	10(a0),a4
	bsr	CdPacket
	bsr	CdReply
	bra	.loop
.wait:	move.l	h_Port(a5),a0
	move.b	15(a0),d1
	moveq	#0,d0
	bset	d1,d0
	or.l	h_Mask(a5),d0
	EX	XWait
	bra	.loop
.no:	moveq	#0,d0
	moveq	#103,d1				; not enough memory
	sub.l	a5,a5
	move.l	a2,d2
	bra	CdAnswer
.changed: move.l h_Mask(a1),d0
	move.l	h_Task(a1),a1
	EX	XSignal
	moveq	#0,d0
	rts

; A request to the device named at a0, whose unit is d0: d0, or 0 if it can't be had.
CdAsker: movem.l d2/a2-a3,-(sp)
	move.l	a0,a2
	move.l	d0,d2
	EX	XCreateMsgPort
	tst.l	d0
	beq	.end
	move.l	d0,a0
	moveq	#48,d0
	EX	XCreateIORequest
	tst.l	d0
	beq	.end
	move.l	d0,a3
	move.l	a2,a0
	move.l	d2,d0
	move.l	a3,a1
	moveq	#0,d1
	EX	XOpenDevice
	tst.l	d0
	bne	.not
	move.l	a3,d0
	bra	.end
.not:	moveq	#0,d0
.end:	movem.l	(sp)+,d2/a2-a3
	rts

; The packet at a4 is answered with d0 and d1.
CdReply: move.l	h_Port(a5),d2
CdAnswer: movem.l d0-d1,12(a4)
	move.l	4(a4),a0
	move.l	d2,4(a4)
	move.l	(a4),a1
	move.l	a4,10(a1)
	EX	XPutMsg
	rts

; ---- A disc that's gone in or out.
CdChange: movem.l d2-d3/a2,-(sp)
.again:	moveq	#13,d0
	bsr	.ask
	cmp.l	h_Num(a5),d0
	beq	.same
	move.l	d0,h_Num(a5)
	lea	h_Tags(a5),a0
	moveq	#CDKEPT-1,d0
.none:	move.l	#-1,(a0)+
	dbra	d0,.none
	move.l	h_Vol(a5),d2
	beq	.out
	move.l	d2,a2
	clr.l	h_Vol(a5)
	move.l	v_Node(a2),a0
	clr.l	8(a0)				; nobody's there to ask of it
	bsr	CdForget
	moveq	#16,d0				; a disc's gone
	bsr	CdSay
.out:	clr.l	h_State(a5)
	moveq	#14,d0
	bsr	.ask
	tst.l	d0
	bne	.again				; until nothing more has changed
	bsr	CdMusic
	beq	.files
	bsr	CdShowIt
	bra	.again				; as if there were none
.files:	moveq	#1,d0
	move.l	d0,h_State(a5)
	bsr	CdMount
	tst.l	d0
	beq	.again
	moveq	#15,d0				; and here's another
	bsr	CdSay
	bra	.again
.same:	movem.l	(sp)+,d2-d3/a2
	rts
.ask:	move.l	h_Io(a5),a1
	move.w	d0,28(a1)
	EX	XDoIO
	move.l	h_Io(a5),a1
	move.l	32(a1),d0
	rts

; Tells the system, and so the Workbench, by an event of the class d0.
CdSay:	move.l	h_Input(a5),d1
	beq	.end
	lea	h_Event(a5),a0
	clr.l	(a0)
	move.b	d0,4(a0)
	move.l	d1,a1
	move.w	#11,28(a1)
	clr.b	30(a1)
	moveq	#22,d0
	move.l	d0,36(a1)
	move.l	a0,40(a1)
	EX	XDoIO
.end:	rts

; The volume at a2 goes, if nothing on it's in use and it isn't the one that's in.
CdForget: cmp.l	h_Vol(a5),a2
	beq	.end
	tst.l	v_Used(a2)
	bne	.end
	bsr	CdList
	move.l	v_Node(a2),d1
	DO	DRemDosEntry
	bsr	CdUnlist
	move.l	v_Node(a2),d1
	DO	DFreeDosEntry
	lea	h_Vols(a5),a0
.look:	move.l	(a0),d0
	beq	.free
	cmp.l	d0,a2
	beq	.this
	move.l	d0,a0
	bra	.look
.this:	move.l	(a2),(a0)
.free:	move.l	a2,a1
	EX	XFreeVec
.end:	rts
; The system's list of volumes, to change it. Whoever has it may be waiting for an answer from here, so it isn't waited
; for: packets are answered meanwhile. A lock that's let go then can forget a volume too, so nothing's held over it.
CdList:	movem.l	d2/a2/a4,-(sp)
.try:	moveq	#$A,d1				; volumes, to write
	DO	DAttemptLockDosList
	moveq	#1,d1
	cmp.l	d1,d0				; 0 and, of some versions, 1 are no
	bhi	.have
	move.l	h_Port(a5),a0
	EX	XGetMsg
	tst.l	d0
	beq	.pause
	move.l	d0,a0
	move.l	10(a0),a4
	bsr	CdPacketBusy
	bsr	CdReply
	bra	.try
.pause:	move.l	h_Clock(a5),a1
	move.w	#9,28(a1)
	clr.l	32(a1)
	move.l	#20000,36(a1)
	EX	XDoIO
	bra	.try
.have:	movem.l	(sp)+,d2/a2/a4
	rts
CdUnlist: moveq	#$A,d1
	DO	DUnLockDosList
	rts

; What's on the disc: d0 is a volume that isn't listed yet, or 0 if it's nothing this can read.
CdScan:	movem.l d2-d7/a2-a4,-(sp)
	move.l	#v_SIZE,d0
	move.l	#$10001,d1
	EX	XAllocVec
	tst.l	d0
	beq	.end
	move.l	d0,a2
	moveq	#16,d2
	sub.l	a3,a3				; Joliet's, if there's one: its block, when it's found
.next:	move.l	d2,d0
	bsr	CdBlock
	beq	.found
	cmp.l	#"CD00",1(a0)
	bne	.found
	cmp.b	#"1",5(a0)
	bne	.found
	move.b	(a0),d0
	cmp.b	#1,d0
	beq	.first
	cmp.b	#2,d0
	bne	.other
	cmp.w	#"%/",88(a0)
	bne	.other
	move.b	90(a0),d0
	cmp.b	#"@",d0
	beq	.wide
	cmp.b	#"C",d0
	beq	.wide
	cmp.b	#"E",d0
	bne	.other
.wide:	move.l	d2,a3
	bra	.other
.first:	tst.l	v_Extent(a2)
	bne	.other
	move.l	84(a0),v_Blocks(a2)
	bsr	.root
	lea	40(a0),a1			; its name, less the spaces after it
	lea	v_Name(a2),a0
	moveq	#32,d0
.space:	cmp.b	#" ",-1(a1,d0.w)
	bhi	.name
	subq.w	#1,d0
	bne	.space
.name:	bsr	.put
.other:	cmp.b	#255,(a0)
	addq.l	#1,d2
	cmp.w	#48,d2
	bne	.next
.found:	tst.l	v_Extent(a2)
	beq	.not
	; Rock Ridge says so in the root's first entry.
	move.l	v_Extent(a2),d0
	bsr	CdBlock
	beq	.not
	cmp.b	#41,(a0)
	blo	.joliet
	cmp.l	#("S"<<24)|("P"<<16)|$0701,34(a0)
	bne	.joliet
	cmp.w	#$BEEF,38(a0)
	bne	.joliet
	move.w	#2,v_Kind(a2)
	moveq	#0,d0
	move.b	40(a0),d0
	move.w	d0,v_Skip(a2)
	bra	.known
.joliet: move.l	a3,d0
	beq	.known
	bsr	CdBlock
	beq	.known
	move.w	#1,v_Kind(a2)
	bsr	.root
	lea	40(a0),a1
	lea	v_Name(a2),a0
	moveq	#0,d0
.letter: cmp.w	#" ",(a1,d0.w*2)		; its name's in letters of 16 bits
	bls	.maybe
	move.w	(a1,d0.w*2),d1
.one:	cmp.w	#255,d1
	bls	.narrow
	moveq	#"_",d1
.narrow: move.b	d1,1(a0,d0.w)
	addq.w	#1,d0
	cmp.w	#16,d0
	bne	.letter
	bra	.counted
.maybe:	; A space in it, if there's more.
	moveq	#15,d1
.more:	cmp.w	d0,d1
	ble	.counted
	cmp.w	#" ",(a1,d1.w*2)
	bhi	.inside
	subq.w	#1,d1
	bra	.more
.inside: moveq	#" ",d1
	bra	.one
.counted: tst.w	d0
	beq	.known				; none: the other's
	move.b	d0,(a0)+
	bsr	.clean
.known:	move.l	a2,d0
	bra	.end
.not:	move.l	a2,a1
	EX	XFreeVec
	moveq	#0,d0
.end:	movem.l	(sp)+,d2-d7/a2-a4
	rts
; The root by its entry in the descriptor at a0.
.root:	move.l	148(a0),v_Paths(a2)
	move.l	136(a0),v_PathSize(a2)
	move.l	156+6(a0),v_Extent(a2)
	move.l	156+14(a0),v_Size(a2)
	movem.l	a0/a2,-(sp)
	lea	156+18(a0),a0
	lea	v_Date(a2),a1
	bsr	CdDate
	movem.l	(sp)+,a0/a2
	rts
; d0 letters at a1 are the name at a0, or it has none.
.put:	move.l	a0,-(sp)
	tst.w	d0
	bne	.some
	lea	CdUntitled(pc),a1
	moveq	#6,d0
.some:	move.b	d0,(a0)+
	move.w	d0,d1
	move.l	a0,-(sp)
.each:	move.b	(a1)+,(a0)+
	subq.w	#1,d1
	bne	.each
	move.l	(sp)+,a0
	bsr	.clean
	move.l	(sp)+,a0
	move.l	d2,d0
	bsr	CdBlock				; where it was
	rts
; d0 letters at a0, with none that a path has for itself, and nothing after.
.clean:	move.b	(a0),d1
	cmp.b	#":",d1
	beq	.bad
	cmp.b	#"/",d1
	bne	.good
.bad:	move.b	#"_",(a0)
.good:	addq.l	#1,a0
	subq.w	#1,d0
	bne	.clean
	clr.b	(a0)
	rts
; A disc that's gone in: d0 is 0 if it's nothing this can read.
CdMount: movem.l d2-d7/a2-a4,-(sp)
	bsr	CdScan
	tst.l	d0
	beq	.end
	move.l	d0,a2
	; One that was in before, and has something in use still?
	move.l	h_Vols(a5),d0
.look:	tst.l	d0
	beq	.new
	move.l	d0,a3
	lea	v_Extent(a3),a0
	lea	v_Extent(a2),a1
	moveq	#6-1,d1
.same:	cmpm.l	(a0)+,(a1)+
	dbne	d1,.same
	beq	.back
	move.l	(a3),d0
	bra	.look
.back:	move.l	a2,a1
	EX	XFreeVec
	move.l	a3,a2
	move.l	v_Node(a2),a0
	move.l	h_Port(a5),8(a0)
	bra	.is
.new:	lea	v_Name+1(a2),a0			; it ends in nothing, too
	move.l	a0,d1
	moveq	#2,d2
	DO	DMakeDosEntry
	move.l	d0,v_Node(a2)
	beq	.not
	move.l	d0,a0
	move.l	h_Port(a5),8(a0)
	movem.l	v_Date(a2),d0-d2
	movem.l	d0-d2,16(a0)
	move.l	#"DOS"<<8,32(a0)
	bsr	CdList
	move.l	v_Node(a2),d1
	DO	DAddDosEntry
	move.l	d0,d2
	bsr	CdUnlist
	tst.l	d2
	bne	.listed
	move.l	v_Node(a2),d1
	DO	DFreeDosEntry
	bra	.not
.listed: move.l	h_Vols(a5),(a2)
	move.l	a2,h_Vols(a5)
.is:	move.l	a2,h_Vol(a5)
	moveq	#1,d0
	bra	.end
.not:	move.l	a2,a1
	EX	XFreeVec
	moveq	#0,d0
.end:	movem.l	(sp)+,d2-d7/a2-a4
	rts
CdUntitled: dc.b "CD-ROM"
CdTimer: dc.b	"timer.device",0
CdInput: dc.b	"input.device",0
	EVEN

; ---- What's on it.
; The block d0: a0 is where it is, and d0 (and Z) 0 if it can't be read.
CdBlock: movem.l d2-d3,-(sp)
	move.l	d0,d2
	moveq	#CDKEPT-1,d3
	and.l	d0,d3
	cmp.l	h_Tags(a5,d3.l*4),d2
	beq	.have
	moveq	#-1,d0
	move.l	d0,h_Tags(a5,d3.l*4)
	bsr	.where
	move.l	d2,d0
	moveq	#1,d1
	bsr	CdRead
	bne	.not
	move.l	d2,h_Tags(a5,d3.l*4)
.have:	bsr	.where
	moveq	#1,d0
	movem.l	(sp)+,d2-d3
	rts
.not:	movem.l	(sp)+,d2-d3
	moveq	#0,d0
	rts
.where:	move.l	d3,d0
	moveq	#11,d1
	lsl.l	d1,d0
	lea	h_Data(a5),a0
	add.l	d0,a0
	rts
; d1 blocks from d0 to a0: d0 (and Z) is 0 if it went well.
CdRead:	move.l	h_Io(a5),a1
	move.w	#2,28(a1)
	move.l	a0,40(a1)
	move.l	d2,-(sp)
	moveq	#11,d2
	lsl.l	d2,d0
	lsl.l	d2,d1
	move.l	(sp)+,d2
	move.l	d0,44(a1)
	move.l	d1,36(a1)
	EX	XDoIO
	ext.w	d0
	ext.l	d0
	rts

; The date at a0, of seven bytes, as the system has it, at a1: days from 1978, minutes, and fiftieths of a second.
CdDate:	movem.l	d2-d4,-(sp)
	moveq	#0,d0
	move.b	(a0)+,d0
	moveq	#0,d1
	move.b	(a0)+,d1
	moveq	#0,d2
	move.b	(a0)+,d2
	; Days of years that begin in March, so that the odd one's the last.
	subq.w	#3,d1
	bpl	.year
	add.w	#12,d1
	subq.w	#1,d0
	bpl	.year
	moveq	#0,d0
.year:	mulu.w	#153,d1
	addq.l	#2,d1
	divu.w	#5,d1
	and.l	#$FFFF,d1
	move.l	d0,d3
	mulu.w	#365,d3
	lsr.w	#2,d0				; and one in four, of all of them since 1900's March
	add.l	d0,d3
	add.l	d1,d3
	add.l	d2,d3
	sub.l	#28431,d3			; to the last day of 1977
	bpl	.day
	moveq	#0,d3
.day:	move.l	d3,(a1)+
	moveq	#0,d0
	move.b	(a0)+,d0
	mulu.w	#60,d0
	moveq	#0,d1
	move.b	(a0)+,d1
	add.l	d1,d0
	move.l	d0,(a1)+
	moveq	#0,d0
	move.b	(a0)+,d0
	mulu.w	#50,d0
	move.l	d0,(a1)+
	movem.l	(sp)+,d2-d4
	rts

; The first entry from d0 on of the directory in h_InDir, into h_Rec and what follows it. d0 (and Z) is 0 at the end.
CdEntry: movem.l d2-d7/a2-a4,-(sp)
	move.l	d0,d2
.look:	cmp.l	h_InDir+4(a5),d2
	bhs	.end
	move.l	d2,d0
	moveq	#11,d1
	lsr.l	d1,d0
	add.l	h_InDir(a5),d0
	bsr	CdBlock
	beq	.end
	move.l	d2,d4
	and.w	#2047,d4
	and.l	#$FFFF,d4
	lea	(a0,d4.l),a2
	moveq	#0,d5
	move.b	(a2),d5
	bne	.there
	or.w	#2047,d2			; none goes over from one block to the next
	addq.l	#1,d2
	bra	.look
.there:	cmp.w	#34,d5
	blo	.end
	add.w	d5,d4
	cmp.w	#2048,d4
	bhi	.end
	moveq	#0,d6
	move.b	32(a2),d6
	moveq	#33,d0
	add.w	d6,d0
	cmp.w	d5,d0
	bhi	.end
	move.l	d2,h_Rec(a5)
	add.l	d5,d2
	move.l	d2,h_Next(a5)
	btst	#2,25(a2)			; it goes with another file
	bne	.look
	moveq	#0,d0
	move.b	1(a2),d0
	add.l	6(a2),d0
	move.l	d0,h_Extent(a5)
	move.l	14(a2),h_Size(a5)
	moveq	#2,d0
	and.b	25(a2),d0
	move.l	d0,h_Dir(a5)
	lea	18(a2),a0
	lea	h_Date(a5),a1
	bsr	CdDate
	clr.l	h_Bits(a5)
	clr.l	h_Length(a5)
	clr.b	h_Note(a5)
	clr.l	h_Dot(a5)
	lea	33(a2),a0
	subq.w	#1,d6
	bne	.named
	moveq	#0,d0
	move.b	(a0),d0
	cmp.b	#1,d0
	bhi	.named
	addq.l	#1,d0
	move.l	d0,h_Dot(a5)
	bra	.is
.named:	addq.w	#1,d6
	move.l	h_Vol(a5),a3
	cmp.w	#1,v_Kind(a3)
	blo	.plain
	beq	.wide
	bsr	.fields
	tst.l	h_Length(a5)
	bne	.is
	; It may be that the block isn't there any more.
	move.l	h_Rec(a5),d0
	move.l	d0,d3
	moveq	#11,d1
	lsr.l	d1,d0
	add.l	h_InDir(a5),d0
	bsr	CdBlock
	beq	.end
	and.w	#2047,d3
	lea	33(a0,d3.w),a0
.plain:	; As far as the version's number, and not a dot that's last.
	move.b	(a0)+,d0
	cmp.b	#";",d0
	beq	.dots
	bsr	.letter
	subq.w	#1,d6
	bne	.plain
.dots:	move.l	h_Length(a5),d0
	beq	.is
	lea	h_Name(a5),a0
	cmp.b	#".",-1(a0,d0.l)
	bne	.is
	subq.l	#1,h_Length(a5)
	bra	.is
.wide:	lsr.w	#1,d6
	beq	.is
.each:	move.w	(a0)+,d0
	cmp.w	#";",d0
	beq	.is
	cmp.w	#255,d0
	bls	.narrow
	moveq	#"_",d0
.narrow: bsr	.letter
	subq.w	#1,d6
	bne	.each
.is:	lea	h_Name(a5),a0
	move.l	h_Length(a5),d0
	clr.b	(a0,d0.l)
	moveq	#1,d0
	bra	.out
.end:	moveq	#0,d0
.out:	movem.l	(sp)+,d2-d7/a2-a4
	rts
; Another letter to its name: 107 are as many as the system has room for.
.letter: move.l	h_Length(a5),d1
	cmp.w	#107,d1
	bhs	.full
	cmp.b	#":",d0
	beq	.not
	cmp.b	#"/",d0
	bne	.put
.not:	moveq	#"_",d0
.put:	lea	h_Name(a5),a1
	move.b	d0,(a1,d1.l)
	addq.l	#1,h_Length(a5)
.full:	rts
; The fields after the name of the entry at a2, whose name has d6 letters and which has d5 bytes: names (NM), the
; Amiga's own (AS), and where there's more (CE).
.fields: movem.l d2-d7/a2-a4,-(sp)
	moveq	#8,d7				; so many times on, at most
	moveq	#34,d0
	add.w	d6,d0
	bclr	#0,d0				; they begin at an even place
	move.l	h_Vol(a5),a0
	add.w	v_Skip(a0),d0
	lea	(a2,d5.w),a3			; their end
	add.w	d0,a2
.area:	moveq	#0,d6				; where there's more
.field:	move.l	a3,d0
	sub.l	a2,d0
	subq.l	#4,d0
	blt	.over
	moveq	#0,d5
	move.b	2(a2),d5
	cmp.w	#4,d5
	blo	.over
	subq.w	#4,d5
	cmp.l	d0,d5
	bhi	.over
	move.w	(a2),d0
	cmp.w	#"ST",d0
	beq	.over
	cmp.w	#"NM",d0
	beq	.name
	cmp.w	#"CE",d0
	beq	.more
	cmp.w	#"AS",d0
	bne	.on
	lea	5(a2),a1
	move.b	4(a2),d1
	subq.w	#1,d5
	ble	.on
	btst	#0,d1
	beq	.nobits
	subq.w	#4,d5
	blt	.on
	addq.l	#3,a1
	moveq	#0,d0
	move.b	(a1)+,d0
	move.l	d0,h_Bits(a5)
.nobits: btst	#1,d1
	beq	.on
	moveq	#0,d0
	move.b	(a1)+,d0			; and its length, with this
	cmp.w	d5,d0
	bhi	.on
	lea	h_Note(a5),a0
	subq.w	#1,d0
	ble	.on
	cmp.w	#79,d0
	bls	.note
	moveq	#79,d0
.note:	move.b	(a1)+,(a0)+
	subq.w	#1,d0
	bne	.note
	clr.b	(a0)
	bra	.on
.name:	lea	5(a2),a4
	moveq	#6,d0
	and.b	4(a2),d0
	bne	.on				; it's the one for itself, or the one above
	subq.w	#1,d5
	ble	.on
.nm:	move.b	(a4)+,d0
	bsr	.letter
	subq.w	#1,d5
	bne	.nm
	bra	.on
.more:	cmp.w	#24,d5
	blo	.on
	move.l	8(a2),d6
	move.l	16(a2),d3
	move.l	24(a2),d4
.on:	moveq	#0,d0
	move.b	2(a2),d0
	add.w	d0,a2
	bra	.field
.over:	tst.l	d6
	beq	.done
	subq.w	#1,d7
	beq	.done
	move.l	d3,d0
	add.l	d4,d0
	cmp.l	#2048,d0
	bhi	.done
	cmp.l	d0,d4
	bhi	.done
	move.l	d6,d0
	bsr	CdBlock
	beq	.done
	lea	(a0,d3.l),a2
	lea	(a2,d4.l),a3
	bra	.area
.done:	movem.l	(sp)+,d2-d7/a2-a4
	rts

; h_Is from the lock d0 as a packet has it, 0 for the disc's root. d0 (and Z) is 0, or why not.
CdStart: move.l	d0,d1
	beq	.root
	lsl.l	#2,d1
	move.l	d1,a0
	move.l	h_Vol(a5),d0
	beq	.gone
	cmp.l	l_Vol(a0),d0
	bne	.gone
	lea	l_Extent(a0),a0
	lea	h_Is(a5),a1
	moveq	#IS_LONGS-1,d0
.copy:	move.l	(a0)+,(a1)+
	dbra	d0,.copy
	moveq	#0,d0
	rts
.gone:	move.l	#218,d0				; that volume isn't in
	rts
.root:	move.l	h_Vol(a5),d0
	bne	CdRoot
	move.l	#226,d0				; there's no disc
	tst.l	h_State(a5)
	beq	.none
	move.l	#225,d0				; it isn't a disc for this
.none:	tst.l	d0
	rts
CdRoot:	move.l	h_Vol(a5),a0
	lea	h_Is(a5),a1
	move.l	v_Extent(a0),(a1)+
	move.l	v_Size(a0),(a1)+
	moveq	#2,d0
	move.l	d0,(a1)+
	clr.l	(a1)+
	clr.l	(a1)+
	moveq	#-1,d0
	move.l	d0,(a1)+
	moveq	#0,d0
	rts
; From h_Is to the directory it's in. Not for the root.
CdUp:	movem.l	d2-d7,-(sp)
	move.l	h_Is+12(a5),d2
	move.l	h_Vol(a5),a0
	cmp.l	v_Extent(a0),d2
	bne	.deeper
	bsr	CdRoot
	bra	.end
.deeper: move.l	d2,h_InDir(a5)
	move.l	h_Is+16(a5),h_InDir+4(a5)
	moveq	#0,d0
	bsr	CdEntry				; itself, and then the one it's in
	beq	.table
	move.l	h_Next(a5),d0
	bsr	CdEntry
	beq	.table
	moveq	#2,d0
	cmp.l	h_Dot(a5),d0
	bne	.table
	move.l	h_Extent(a5),h_InDir(a5)
	move.l	h_Size(a5),h_InDir+4(a5)
	bsr	.search
	beq	.end
	; Some programs write discs of Joliet's where that's wrong. The table of directories says it too: the one at d2 is
	; first looked for in it, and then the one it says that's in, by its number.
.table:	moveq	#0,d6
.pass:	moveq	#0,d4				; how far in the table
	moveq	#0,d5				; and the number of the one that's there
.each:	move.l	h_Vol(a5),a0
	cmp.l	v_PathSize(a0),d4
	bhs	.lost
	addq.l	#1,d5
	moveq	#2,d1				; its name's length, and blocks before it
	bsr	.number
	move.l	d3,d7
	moveq	#4,d1
	bsr	.number
	moveq	#0,d0
	move.b	d7,d0
	lsr.w	#8,d7
	beq	.lost
	add.l	d3,d0				; where it is
	tst.l	d6
	bne	.second
	cmp.l	d0,d2
	bne	.on
	moveq	#2,d1
	bsr	.number
	move.l	d3,d6
	beq	.lost
	bra	.pass
.second: cmp.l	d5,d6
	beq	.this
.on:	addq.l	#2,d4
	addq.w	#1,d7
	bclr	#0,d7
	add.l	d7,d4
	bra	.each
.this:	move.l	d0,h_InDir(a5)
	move.l	#2048,h_InDir+4(a5)
	moveq	#0,d0
	bsr	CdEntry
	beq	.lost
	move.l	h_Size(a5),h_InDir+4(a5)
	bsr	.search
	beq	.end
.lost:	move.l	#205,d0
.end:	movem.l	(sp)+,d2-d7
	tst.l	d0
	rts
; The next d1 bytes of the table, as a number: d3.
.number: moveq	#0,d3
	move.w	d1,-(sp)
.byte:	move.l	h_Vol(a5),a0
	move.l	d4,d0
	moveq	#11,d1
	lsr.l	d1,d0
	add.l	v_Paths(a0),d0
	bsr	CdBlock
	beq	.none
	move.l	d4,d0
	and.w	#2047,d0
	lsl.l	#8,d3
	move.b	(a0,d0.w),d3
.none:	addq.l	#1,d4
	subq.w	#1,(sp)
	bne	.byte
	addq.l	#2,sp
	rts
; The directory at d2, in the one that's in h_InDir now: d0 (and Z) is 0 if it's there, and h_Is is it.
.search: moveq	#0,d0
.look:	bsr	CdEntry
	beq	.not
	move.l	h_Next(a5),d0
	tst.l	h_Dir(a5)
	beq	.look
	tst.l	h_Dot(a5)
	bne	.look
	cmp.l	h_Extent(a5),d2
	bne	.look
	bsr	CdTake
	moveq	#0,d0
	rts
.not:	moveq	#1,d0
	rts
; h_Is is the entry that's been read.
CdTake:	lea	h_Is(a5),a0
	move.l	h_Extent(a5),(a0)+
	move.l	h_Size(a5),(a0)+
	move.l	h_Dir(a5),(a0)+
	move.l	h_InDir(a5),(a0)+
	move.l	h_InDir+4(a5),(a0)+
	move.l	h_Rec(a5),(a0)+
	rts

; h_Is to what the name d1 (as a packet has it) says, from the lock d0. d0 (and Z) is 0, or why not.
CdFind:	movem.l	d2-d4/a2-a3,-(sp)
	lsl.l	#2,d1
	move.l	d1,a2
	moveq	#0,d2
	move.b	(a2)+,d2			; letters to come
	lea	(a2,d2.w),a0
.colon:	cmp.l	a2,a0
	beq	.none
	cmp.b	#":",-(a0)
	bne	.colon
	cmp.l	a2,a0				; what's after a name is from the lock, which for a directory's own name (as C:)
	bne	.after				; is that one's, and what's after a colon alone is from the root
	moveq	#0,d0
.after:	addq.l	#1,a0
	add.l	a2,d2
	sub.l	a0,d2
	move.l	a0,a2
.none:	bsr	CdStart
	bne	.end
.part:	tst.w	d2
	beq	.found
	cmp.b	#"/",(a2)
	bne	.name
	addq.l	#1,a2
	subq.w	#1,d2
	tst.l	h_Is+20(a5)
	bmi	.lost				; nothing's above the root
	bsr	CdUp
	bne	.end
	bra	.part
.name:	move.l	a2,a3
	moveq	#0,d3
.count:	cmp.b	#"/",(a2)
	beq	.whole
	addq.l	#1,a2
	addq.w	#1,d3
	subq.w	#1,d2
	bne	.count
.whole:	tst.l	h_Is+8(a5)
	beq	.kind				; a file has nothing in it
	move.l	h_Is(a5),h_InDir(a5)
	move.l	h_Is+4(a5),h_InDir+4(a5)
	moveq	#0,d0
.look:	bsr	CdEntry
	beq	.lost
	move.l	h_Next(a5),d0
	tst.l	h_Dot(a5)
	bne	.look
	cmp.l	h_Length(a5),d3
	bne	.look
	lea	h_Name(a5),a0
	move.l	a3,a1
	move.w	d3,d4
.letter: move.b	(a0)+,d0
	bsr	CdCapital
	move.b	d0,d1
	move.b	(a1)+,d0
	bsr	CdCapital
	cmp.b	d0,d1
	bne	.differs
	subq.w	#1,d4
	bne	.letter
	bsr	CdTake
	tst.w	d2
	beq	.found
	addq.l	#1,a2				; the stroke after it
	subq.w	#1,d2
	bra	.part
.differs: move.l h_Next(a5),d0
	bra	.look
.found:	moveq	#0,d0
.end:	movem.l	(sp)+,d2-d4/a2-a3
	tst.l	d0
	rts
.lost:	move.l	#205,d0
	bra	.end
.kind:	move.l	#212,d0
	bra	.end
; The letter d0 as a capital, with ISO 8859-1's.
CdCapital: cmp.b #"a",d0
	blo	.is
	cmp.b	#"z",d0
	bls	.small
	cmp.b	#$E0,d0
	blo	.is
	cmp.b	#$F7,d0
	beq	.is
	cmp.b	#$FF,d0
	beq	.is
.small:	and.b	#$DF,d0
.is:	rts

; A lock on h_Is, whose access is d0: d0 is it, or 0 if there's no memory.
CdLock:	move.l	d2,-(sp)
	move.l	d0,d2
	moveq	#l_SIZE,d0
	move.l	#$10001,d1
	EX	XAllocVec
	tst.l	d0
	beq	.end
	move.l	d0,a1
	move.l	h_Is(a5),l_Key(a1)
	move.l	d2,l_Access(a1)
	move.l	h_Port(a5),l_Task(a1)
	move.l	h_Vol(a5),a0
	addq.l	#1,v_Used(a0)
	move.l	a0,l_Vol(a1)
	move.l	v_Node(a0),d1
	lsr.l	#2,d1
	move.l	d1,l_Volume(a1)
	lea	h_Is(a5),a0
	lea	l_Extent(a1),a1
	moveq	#IS_LONGS-1,d1
.copy:	move.l	(a0)+,(a1)+
	dbra	d1,.copy
.end:	move.l	(sp)+,d2
	tst.l	d0
	rts
; The lock or file at d0 is let go.
CdFree:	move.l	a2,-(sp)
	move.l	d0,a1
	move.l	l_Vol(a1),a2
	EX	XFreeVec
	subq.l	#1,v_Used(a2)
	bsr	CdForget
	move.l	(sp)+,a2
	rts

; What there is to say of h_Is, to the FileInfoBlock d0 as a packet has it. d0 (and Z) is 0 if it can't be read.
CdInfo:	move.l	a2,-(sp)
	lsl.l	#2,d0
	move.l	d0,a2
	tst.l	h_Is+20(a5)
	bmi	.root
	move.l	h_Is+12(a5),h_InDir(a5)
	move.l	h_Is+16(a5),h_InDir+4(a5)
	move.l	h_Is+20(a5),d0
	bsr	CdEntry
	beq	.end
	bsr	CdFill
	bra	.is
.root:	move.l	h_Vol(a5),a0
	moveq	#1,d0
	move.l	d0,4(a2)
	move.l	d0,120(a2)
	clr.l	116(a2)
	clr.l	124(a2)
	clr.l	128(a2)
	movem.l	v_Date(a0),d0-d1/a1
	movem.l	d0-d1/a1,132(a2)
	clr.w	144(a2)
	clr.l	224(a2)
	lea	v_Name(a0),a0
	lea	8(a2),a1
	moveq	#34/2-1,d0
.name:	move.w	(a0)+,(a1)+
	dbra	d0,.name
.is:	clr.l	(a2)				; where its own entries begin
	moveq	#1,d0
.end:	move.l	(sp)+,a2
	rts
; The entry that's been read, to the FileInfoBlock at a2.
CdFill:	moveq	#-3,d0
	tst.l	h_Dir(a5)
	beq	.kind
	moveq	#2,d0
.kind:	move.l	d0,4(a2)
	move.l	d0,120(a2)
	move.l	h_Bits(a5),116(a2)
	move.l	h_Size(a5),d0
	tst.l	h_Dir(a5)
	beq	.size
	moveq	#0,d0
.size:	move.l	d0,124(a2)
	add.l	#2047,d0
	moveq	#11,d1
	lsr.l	d1,d0
	move.l	d0,128(a2)
	movem.l	h_Date(a5),d0-d1/a1
	movem.l	d0-d1/a1,132(a2)
	clr.l	224(a2)
	lea	h_Name(a5),a0
	lea	8(a2),a1
	bsr	.words
	lea	h_Note(a5),a0
	lea	144(a2),a1
.words:	move.l	a1,-(sp)
	clr.b	(a1)+
	moveq	#-1,d0
.each:	addq.w	#1,d0
	move.b	(a0)+,(a1)+
	bne	.each
	move.l	(sp)+,a1
	move.b	d0,(a1)
	rts

; ---- The packets: the one at a4 is done, and d0 and d1 are the answers.
; While the list of volumes is waited for, one that needs it, or a change of disc to be over, hasn't its turn; there
; are none, as a volume that can't be forgotten yet is, after the next.
CdPacketBusy:
CdPacket: move.l 8(a4),d0
	lea	CdWhat(pc),a0
.look:	movem.w	(a0)+,d1/a1			; signed
	tst.l	d1
	bmi	.none
	cmp.l	d0,d1
	bne	.look
	lea	CdWhat(pc),a0
	add.l	a1,a0
	movem.l	d2-d5/a2-a3,-(sp)
	movem.l	20(a4),d0-d2
	jsr	(a0)
	movem.l	(sp)+,d2-d5/a2-a3
	rts
.none:	moveq	#0,d0
	move.l	#209,d1
	rts
P	MACRO
	dc.w	\1,\2-CdWhat
	ENDM
CdWhat:	P	8,CdLocate
	P	15,CdLetGo
	P	19,CdCopy
	P	23,CdExamine
	P	24,CdExNext
	P	29,CdParent
	P	82,CdReadFile
	P	1005,CdOpenFile
	P	1007,CdCloseFile
	P	1008,CdSeek
	P	25,CdDiskInfo
	P	26,CdInfoOf
	P	1034,CdExamineFile
	P	1031,CdParentFile
	P	1030,CdCopyFile
	P	1026,CdFromLock
	P	40,CdSame
	P	1027,CdYes
	P	1028,CdYes
	P	27,CdYes
	P	18,CdYes
	P	31,CdYes
	P	7,CdCurrent
	P	1004,CdProtected
	P	1006,CdProtected
	P	87,CdNoWrite
	P	1022,CdNoWrite
	P	9,CdProtected
	P	16,CdProtected
	P	17,CdProtected
	P	21,CdProtected
	P	22,CdProtected
	P	28,CdProtected
	P	34,CdProtected
	P	1020,CdProtected
	P	1021,CdProtected
	P	1036,CdProtected
	P	5,CdInUse
	dc.w	-1,0

CdYes:	moveq	#-1,d0
	moveq	#0,d1
	rts
CdNoWrite: moveq #-1,d0
	move.l	#214,d1
	rts
CdProtected: move.l #214,d1
	moveq	#0,d0
	rts
CdInUse: move.l	#202,d1
CdNo:	moveq	#0,d0
	rts
; 0 and why, which is d0.
CdWhy:	move.l	d0,d1
	bra	CdNo
CdNoMemory: moveq #103,d1
	bra	CdNo
; A lock to give back.
CdGive:	bsr	CdLock
	beq	CdNoMemory
	lsr.l	#2,d0
	moveq	#0,d1
	rts

CdLocate: bsr	CdFind
	bne	CdWhy
	move.l	28(a4),d0
	bra	CdGive
CdLetGo: lsl.l	#2,d0
	beq	CdYes
	bsr	CdFree
	bra	CdYes
CdCopy:	bsr	CdStart
	bne	CdWhy
	moveq	#-2,d0
	bra	CdGive
CdCopyFile: lsr.l #2,d0
	bra	CdCopy
CdParentFile: lsr.l #2,d0
CdParent: bsr	CdStart
	bne	CdWhy
	moveq	#0,d1
	tst.l	h_Is+20(a5)
	bmi	CdNo				; the root's in nothing, and that's no fault
	bsr	CdUp
	tst.l	d0
	bne	CdWhy
	moveq	#-2,d0
	bra	CdGive
CdExamineFile: lsr.l #2,d0
CdExamine: bsr	CdStart
	bne	CdWhy
	move.l	24(a4),d0
	bsr	CdInfo
	bne	CdYes
	move.l	#205,d1
	bra	CdNo
CdExNext: bsr	CdStart
	bne	CdWhy
	move.l	#212,d1
	tst.l	h_Is+8(a5)
	beq	CdNo
	move.l	h_Is(a5),h_InDir(a5)
	move.l	h_Is+4(a5),h_InDir+4(a5)
	move.l	24(a4),d0
	lsl.l	#2,d0
	move.l	d0,a2
	move.l	(a2),d0
.next:	bsr	CdEntry
	beq	.all
	move.l	h_Next(a5),d0
	tst.l	h_Dot(a5)
	bne	.next
	move.l	d0,(a2)
	bsr	CdFill
	bra	CdYes
.all:	move.l	#232,d1
	bra	CdNo

CdOpenFile: move.l d1,d0
	move.l	d2,d1
	bsr	CdFind
	bne	CdWhy
	move.l	#212,d1
	tst.l	h_Is+8(a5)
	bne	CdNo
	moveq	#-2,d0
	bsr	CdLock
	beq	CdNoMemory
CdHave:	move.l	20(a4),d1
	lsl.l	#2,d1
	move.l	d1,a0
	move.l	d0,36(a0)
	bra	CdYes
CdFromLock: move.l d1,d0			; the lock's now the file's
	lsl.l	#2,d0
	move.l	d0,a0
	move.l	#212,d1
	tst.l	l_Dir(a0)
	bne	CdNo
	bra	CdHave
CdCloseFile: tst.l d0
	beq	CdYes
	bsr	CdFree
	bra	CdYes
CdSeek:	move.l	d0,a0
	move.l	l_Pos(a0),d3
	tst.l	d2
	bmi	.from
	beq	.here
	add.l	l_Size(a0),d1
	bra	.from
.here:	add.l	d3,d1
.from:	cmp.l	l_Size(a0),d1
	bhi	.no				; before its beginning, too
	move.l	d1,l_Pos(a0)
	move.l	d3,d0
	moveq	#0,d1
	rts
.no:	moveq	#-1,d0
	move.l	#219,d1
	rts
CdReadFile: move.l d0,a2
	move.l	d1,a3
	move.l	h_Vol(a5),d0
	beq	.gone
	cmp.l	l_Vol(a2),d0
	bne	.gone
	move.l	l_Size(a2),d0
	sub.l	l_Pos(a2),d0
	cmp.l	d0,d2
	bls	.fits
	move.l	d0,d2
.fits:	move.l	d2,d3				; bytes to come
.some:	tst.l	d3
	beq	.all
	move.l	l_Pos(a2),d0
	move.l	d0,d4
	moveq	#11,d1
	lsr.l	d1,d0
	add.l	l_Extent(a2),d0
	and.l	#2047,d4
	bne	.part
	cmp.l	#2048,d3
	blo	.part
	moveq	#3,d5
	move.l	a3,d1
	and.l	d1,d5
	bne	.part
	; Whole blocks, straight to where they're wanted.
	move.l	d3,d1
	moveq	#11,d5
	lsr.l	d5,d1
	move.l	d1,d4
	lsl.l	d5,d4
	move.l	a3,a0
	bsr	CdRead
	bne	.failed
	bra	.on
.part:	bsr	CdBlock
	beq	.failed
	add.l	d4,a0
	move.l	#2048,d0
	sub.l	d4,d0
	cmp.l	d3,d0
	bls	.much
	move.l	d3,d0
.much:	move.l	d0,d4
	move.l	a3,a1
	EX	CopyMem
.on:	add.l	d4,a3
	add.l	d4,l_Pos(a2)
	sub.l	d4,d3
	bra	.some
.all:	move.l	d2,d0
	moveq	#0,d1
	rts
.gone:	move.l	#218,d1
	moveq	#-1,d0
	rts
.failed: move.l	#225,d1
	moveq	#-1,d0
	rts

CdSame:	cmp.l	d0,d1
	beq	CdYes
	tst.l	d0
	beq	.no
	tst.l	d1
	beq	.no
	lsl.l	#2,d0
	lsl.l	#2,d1
	move.l	d0,a0
	move.l	d1,a1
	lea	l_Vol(a0),a0
	lea	l_Vol(a1),a1
	moveq	#7-1,d0
.each:	cmpm.l	(a0)+,(a1)+
	dbne	d0,.each
	beq	CdYes
.no:	moveq	#0,d1
	bra	CdNo
CdCurrent: moveq #0,d1
	move.l	h_Vol(a5),d0
	beq	CdNo
	move.l	d0,a0
	move.l	v_Node(a0),d0
	lsr.l	#2,d0
	rts
CdInfoOf: move.l d1,d0
CdDiskInfo: lsl.l #2,d0
	move.l	d0,a0
	clr.l	(a0)+
	clr.l	(a0)+
	moveq	#80,d0				; it can't be written to
	move.l	d0,(a0)+
	move.l	h_Vol(a5),d0
	beq	.none
	move.l	d0,a1
	move.l	v_Blocks(a1),(a0)+
	move.l	v_Blocks(a1),(a0)+
	move.l	#2048,(a0)+
	move.l	#"DOS"<<8,(a0)+
	move.l	v_Node(a1),d0
	lsr.l	#2,d0
	move.l	d0,(a0)+
	move.l	v_Used(a1),(a0)
	bra	CdYes
.none:	clr.l	(a0)+
	clr.l	(a0)+
	move.l	#2048,(a0)+
	moveq	#-1,d0
	tst.l	h_State(a5)
	beq	.kind
	move.l	#"NDOS",d0
.kind:	move.l	d0,(a0)+
	clr.l	(a0)+
	clr.l	(a0)
	bra	CdYes
	CNOP	0,4
CdEnd:
