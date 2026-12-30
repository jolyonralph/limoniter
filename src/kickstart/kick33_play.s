; ==== The CD player. ====
; For a disc whose first track is sound: a screen of its own, over which the music streams outwards. Each frame the
; blitter moves the last picture a little out from the middle and round, in bands and then in columns, taking some light
; from every pixel as it goes; then what's heard now is drawn on it, the wave as a ring and how loud each pitch is as
; rays. It plays by cd.device, and gives way to other screens as any program does.
SHOWW	EQU	320				; the picture, and its size with what's round it in memory
SHOWH	EQU	200
EDGE	EQU	8
MAPW	EQU	SHOWW+(EDGE*2)
MAPH	EQU	SHOWH+(EDGE*2)
MIDX	EQU	EDGE+(SHOWW/2)
MIDY	EQU	EDGE+(SHOWH/2)
SHADES	EQU	96
BANDS	EQU	16
BLTBDATX EQU	$46C
WHITE	EQU	$7FFF7FFF
BLTBSRCPTX EQU	$250
BLTBSRCWDX EQU	$260
BLTBORGX EQU	$270

	RSRESET
p_Base	RS.L	1				; cd.device
p_Int	RS.L	1
p_Gfx	RS.L	1
p_Io	RS.L	1
p_PlayIo RS.L	1
p_Screen RS.L	1
p_Window RS.L	1
p_Rp	RS.L	1
p_Map	RS.L	2				; two bitmaps, and their pixels by the blitter's reckoning, and the screen's
p_Bits	RS.L	3
p_Across RS.L	3				; and pixels from row to row, in the upper half
p_Changes RS.L	1
p_Tracks RS.L	1				; how many
p_Track	RS.L	1				; which
p_Second RS.L	1				; what's been shown of the time
p_Told	RS.L	1				; and of the rest
p_On	RS.B	1				; playing, or paused
p_Held	RS.B	1				; paused
p_Over	RS.B	1				; it's to close
	RS.B	1
p_Volume RS.L	1				; to 32
p_Frame	RS.L	1
p_Drawn	RS.L	1				; the block that was playing when it was last drawn
p_Turn	RS.W	1
p_Out	RS.W	1
p_Beat	RS.W	1				; how loud the lowest are, dying away
	RS.W	1
p_Levels RS.W	BANDS
p_Text	RS.B	32
p_Toc	RS.B	101*6
	RS.B	2
p_Sine	RS.W	256
p_Shade	RS.L	SHADES
p_Wave	RS.L	588
p_Fft	RS.L	128
p_ALL	RS.B	0

INT	MACRO
	move.l	p_Int(a5),a6
	jsr	\1(a6)
	ENDM
GFX	MACRO
	move.l	p_Gfx(a5),a6
	jsr	-\1(a6)
	ENDM
; A rectangle of the window in the colour $RRGGBB.
BOX	MACRO
	move.w	#\1,d0
	move.w	#\2,d1
	move.w	#\3,d2
	move.w	#\4,d3
	move.l	#\5,d4
	bsr	Box
	ENDM

; ---- The handler of CD0: has seen a disc of sound go in. The player's a task of its own, which waits for the Workbench.
CdShowIt: movem.l d2/a2-a4/a6,-(sp)
	move.l	h_Io(a5),a0
	move.l	20(a0),a4
	tst.l	cd_Show(a4)
	bne	.end				; it's there, and will see for itself
	move.l	CDPORT+C_CHANGES,d0
	cmp.l	cd_Shown(a4),d0
	beq	.end				; and has been, and was closed
	move.l	cd_Task(a4),d0
	bne	.have
	move.l	#92+8192,d0
	move.l	#$10001,d1
	EX	XAllocVec
	move.l	d0,cd_Task(a4)
	beq	.end
.have:	move.l	d0,a2
	move.l	a2,a0
	moveq	#92/4-1,d0
.clear:	clr.l	(a0)+
	dbra	d0,.clear
	move.b	#1,8(a2)
	lea	ShowName(pc),a0
	move.l	a0,10(a2)
	lea	92(a2),a0
	move.l	a0,58(a2)
	lea	8192(a0),a0
	move.l	a0,62(a2)
	move.l	a0,54(a2)
	lea	74(a2),a0			; what it's to be rid of: nothing
	lea	4(a0),a1
	move.l	a1,(a0)
	move.l	a0,8(a0)
	move.l	a4,88(a2)
	moveq	#1,d0
	move.l	d0,cd_Show(a4)
	move.l	a2,a1
	lea	.task(pc),a2
	sub.l	a3,a3
	EX	XAddTask
.end:	movem.l	(sp)+,d2/a2-a4/a6
	rts
.task:	sub.l	a1,a1
	EX	XFindTask
	move.l	d0,a0
	move.l	88(a0),a4
	move.l	CDPORT+C_CHANGES,d3
	lea	GfxLib(pc),a1
	moveq	#39,d0
	EX	OpenLibrary
	move.l	d0,d5
	beq	.over
.wait:	cmp.l	CDPORT+C_CHANGES,d3
	bne	.away
	lea	Bench(pc),a1
	EX	XFindTask
	tst.l	d0
	bne	.there
	moveq	#50,d4
.pause:	move.l	d5,a6
	jsr	-WaitTOF(a6)
	subq.l	#1,d4
	bne	.pause
	bra	.wait
.there:	bsr	CdShowNow
.away:	move.l	d5,a1
	EX	CloseLibrary
.over:	EX	XForbid
	clr.l	cd_Show(a4)
	sub.l	a1,a1
	jsr	XRemTask(a6)
	; It doesn't come back.

ShowName: dc.b	"CD player",0
Bench:	dc.b	"Workbench",0
GfxLib:	dc.b	"graphics.library",0
IntLib:	dc.b	"intuition.library",0
	EVEN

; ---- All of it, till it's closed or the disc comes out. a4 is cd.device.
CdShowNow: movem.l d2-d7/a2-a6,-(sp)
	move.l	#p_ALL,d0
	move.l	#$10001,d1
	EX	XAllocVec
	tst.l	d0
	beq	.end
	move.l	d0,a5
	move.l	a4,p_Base(a5)
	move.l	CDPORT+C_CHANGES,p_Changes(a5)
	moveq	#28,d0
	move.l	d0,p_Volume(a5)
	bsr	ShowOpen
	beq	.close
	moveq	#1,d0
	bsr	ShowPlay
.loop:	move.l	CDPORT+C_CHANGES,d0
	cmp.l	p_Changes(a5),d0
	bne	.close
	bsr	ShowKeys
	tst.b	p_Over(a5)
	bne	.close
	bsr	ShowWhere
	bsr	ShowPanel
	; With another screen in front it only keeps time.
	move.l	p_Int(a5),a0
	move.l	60(a0),d0
	cmp.l	p_Screen(a5),d0
	beq	.seen
	moveq	#5,d7
.rest:	GFX	WaitTOF
	dbra	d7,.rest
	bra	.loop
.seen:	; As often as it can, but no more than once for each of the music's blocks, or for each frame when it's held.
	move.l	CDPORT+C_AT,d0
	cmp.l	p_Drawn(a5),d0
	bne	.new
	GFX	WaitTOF
.new:	move.l	CDPORT+C_AT,p_Drawn(a5)
	bsr	ShowHear
	bsr	ShowDraw
	addq.l	#1,p_Frame(a5)
	bra	.loop
.close:	bsr	ShowClose
	move.l	p_Base(a5),a0
	move.l	p_Changes(a5),cd_Shown(a0)
	move.l	a5,a1
	EX	XFreeVec
.end:	movem.l	(sp)+,d2-d7/a2-a6
	rts

; What it needs: d0 (and Z) is 0 if it can't be had.
ShowOpen: lea	IntLib(pc),a1
	moveq	#39,d0
	EX	OpenLibrary
	move.l	d0,p_Int(a5)
	beq	.no
	lea	GfxLib(pc),a1
	moveq	#39,d0
	EX	OpenLibrary
	move.l	d0,p_Gfx(a5)
	beq	.no
	lea	CdName(pc),a0
	moveq	#0,d0
	bsr	CdAsker
	move.l	d0,p_Io(a5)
	beq	.no
	lea	CdName(pc),a0
	moveq	#0,d0
	bsr	CdAsker
	move.l	d0,p_PlayIo(a5)
	beq	.no
	; What's on the disc.
	move.l	p_Io(a5),a1
	move.w	#35,28(a1)
	moveq	#101,d0
	move.l	d0,36(a1)
	lea	p_Toc(a5),a0
	move.l	a0,40(a1)
	clr.l	44(a1)
	EX	XDoIO
	tst.b	d0
	bne	.no
	moveq	#0,d0
	move.b	p_Toc+1(a5),d0
	move.l	d0,p_Tracks(a5)
	; Its screen, and a window that's all of it.
	sub.l	a0,a0
	lea	.screen(pc),a1
	INT	-612
	move.l	d0,p_Screen(a5)
	beq	.no
	lea	-24(sp),sp
	move.l	sp,a1
	move.l	#$80000070,(a1)+
	move.l	d0,(a1)+
	moveq	#2,d1
	move.l	d1,(a1)+			; TAG_MORE
	lea	.window(pc),a0
	move.l	a0,(a1)
	sub.l	a0,a0
	move.l	sp,a1
	INT	-606
	lea	24(sp),sp
	move.l	d0,p_Window(a5)
	beq	.no
	move.l	d0,a0
	move.l	50(a0),p_Rp(a5)
	; Two pictures to go from one to the other.
	moveq	#1,d7
	lea	p_Map(a5),a2
.map:	move.l	p_Rp(a5),a0
	move.l	4(a0),a0
	move.l	#MAPW,d0
	move.l	#MAPH,d1
	moveq	#15,d2
	moveq	#1,d3				; clear
	GFX	918
	move.l	d0,(a2)+
	beq	.no
	dbra	d7,.map
	lea	p_Map(a5),a2
	lea	p_Bits(a5),a3
	moveq	#2,d7
.lock:	move.l	(a2)+,a0
	tst.w	d7
	bne	.ours
	move.l	p_Rp(a5),a0
	move.l	4(a0),a0
.ours:	move.l	a0,d6
	lea	-20(sp),sp
	move.l	sp,a1
	GFX	LockChunky
	movem.l	(sp),d0-d1
	lea	20(sp),sp
	lsl.l	#3,d0
	move.l	d0,(a3)
	lsr.l	#1,d1
	swap	d1
	clr.w	d1
	move.l	d1,p_Across-p_Bits(a3)
	addq.l	#4,a3
	move.l	d6,a0
	GFX	UnlockChunky
	dbra	d7,.lock
	; A turn of the sine from a quarter of it, and the colours of the rainbow.
	lea	Quarter(pc),a0
	lea	p_Sine(a5),a1
	moveq	#0,d0
.sine:	move.w	d0,d1
	btst	#6,d0
	beq	.up
	neg.w	d1
.up:	and.w	#63,d1
	bne	.in
	btst	#6,d0
	beq	.in
	moveq	#64,d1
.in:	move.w	(a0,d1.w*2),d1
	tst.b	d0
	bpl	.above
	neg.w	d1
.above:	move.w	d1,(a1)+
	addq.w	#1,d0
	cmp.w	#256,d0
	bne	.sine
	lea	p_Shade(a5),a1
	moveq	#0,d6
.shade:	moveq	#0,d5
	moveq	#2,d4				; red, green and blue, a third of the way round apart
	move.w	d6,d3
.gun:	move.w	d3,d2
	cmp.w	#48,d2
	bls	.near
	neg.w	d2
	add.w	#96,d2
.near:	; All of it as far as 16 off, and none past 32.
	move.w	#32,d1
	sub.w	d2,d1
	add.w	d1,d1
	bpl	.some
	moveq	#0,d1
.some:	cmp.w	#31,d1
	bls	.most
	moveq	#31,d1
.most:	lsl.w	#5,d5
	or.w	d1,d5
	add.w	#64,d3
	cmp.w	#96,d3
	blo	.on
	sub.w	#96,d3
.on:	dbra	d4,.gun
	move.w	d5,d0
	swap	d5
	move.w	d0,d5
	move.l	d5,(a1)+
	addq.w	#1,d6
	cmp.w	#SHADES,d6
	bne	.shade
	bsr	ShowFrame
	bsr	ShowLoud
	moveq	#1,d0
	rts
.no:	moveq	#0,d0
	rts
.screen: dc.l	$80000032,$00BB1000		; 320 by 240 in 32,768 colours
	dc.l	$80000025,15
	dc.l	$80000028,ShowName
	dc.l	$8000002D,15
	dc.l	$80000036,0
	dc.l	$80000038,1
	dc.l	0
.window: dc.l	$80000064,0,$80000065,0,$80000066,320,$80000067,240
	dc.l	$8000006A,$408			; keys, and the mouse's button
	dc.l	$8000006B,$11900+$40		; all of it, with nothing round it
	dc.l	0

ShowClose: move.l p_PlayIo(a5),d0
	beq	.quiet
	bsr	ShowStop
	move.l	p_PlayIo(a5),a0
	bsr	.device
.quiet:	move.l	p_Io(a5),d0
	beq	.maps
	move.l	d0,a0
	bsr	.device
.maps:	lea	p_Map(a5),a2
	moveq	#1,d2
.map:	move.l	(a2)+,d0
	beq	.none
	move.l	d0,a0
	GFX	924
.none:	dbra	d2,.map
	move.l	p_Window(a5),d0
	beq	.screen
	move.l	d0,a0
	INT	-72
.screen: move.l	p_Screen(a5),d0
	beq	.libs
	move.l	d0,a0
	INT	-66
.libs:	move.l	p_Gfx(a5),d0
	beq	.int
	move.l	d0,a1
	EX	CloseLibrary
.int:	move.l	p_Int(a5),d0
	beq	.end
	move.l	d0,a1
	EX	CloseLibrary
.end:	rts
.device: move.l	a0,a2
	move.l	14(a2),a3
	move.l	a2,a1
	EX	XCloseDevice
	move.l	a2,a0
	EX	XDeleteIORequest
	move.l	a3,a0
	EX	XDeleteMsgPort
	rts

; ---- Playing.
; Where track d0 begins, d0, or the disc's end; and d1 what kind it is, 0 for sound.
ShowTrack: cmp.l p_Tracks(a5),d0
	bls	.is
	moveq	#0,d0
.is:	lea	p_Toc(a5),a0
	mulu.w	#6,d0
	move.b	(a0,d0.w),d1
	and.w	#$40,d1
	move.l	2(a0,d0.w),d0
	rts
; From track d0 to the end of the disc's sound.
ShowPlay: move.l d0,p_Track(a5)
	bsr	ShowStop
	move.l	p_Track(a5),d2
	move.l	d2,d0
	bsr	ShowTrack
	move.l	d0,d3
.next:	addq.l	#1,d2
	cmp.l	p_Tracks(a5),d2
	bhi	.end
	move.l	d2,d0
	bsr	ShowTrack
	tst.w	d1
	beq	.next
.end:	move.l	d2,d0
	bsr	ShowTrack
	move.l	p_PlayIo(a5),a1
	move.w	#39,28(a1)
	move.l	d3,44(a1)
	sub.l	d3,d0
	move.l	d0,36(a1)
	EX	XSendIO
	st	p_On(a5)
	sf	p_Held(a5)
	rts
ShowStop: tst.b	p_On(a5)
	beq	.end
	sf	p_On(a5)
	move.l	p_PlayIo(a5),a1
	EX	XCheckIO
	tst.l	d0
	bne	.wait
	move.l	p_PlayIo(a5),a1
	EX	XAbortIO
.wait:	move.l	p_PlayIo(a5),a1
	EX	XWaitIO
.end:	rts
; Plays, or holds, or goes on.
ShowHold: move.l p_Track(a5),d0
	tst.b	p_On(a5)
	beq	ShowPlay
	not.b	p_Held(a5)
	moveq	#1,d1
	and.b	p_Held(a5),d1
	moveq	#40,d0
; Asks the device d0, with d1 for how long and d2 for where.
ShowAsk: move.l	p_Io(a5),a1
	move.w	d0,28(a1)
	move.l	d1,36(a1)
	move.l	d2,44(a1)
	EX	XDoIO
	rts
ShowLoud: move.l p_Volume(a5),d2
	mulu.w	#1024,d2
	cmp.l	#$7FFF,d2
	bls	.is
	move.l	#$7FFF,d2
.is:	moveq	#0,d1
	moveq	#44,d0
	bra	ShowAsk
; The next track of sound, by d3: 1 on or -1 back. Back goes to this one's beginning first, if it's three seconds in.
ShowSkip: move.l p_Track(a5),d2
	tst.l	d3
	bpl	.on
	tst.b	p_On(a5)
	beq	.on
	move.l	d2,d0
	bsr	ShowTrack
	add.l	#225,d0
	cmp.l	CDPORT+C_AT,d0
	bls	.this
.on:	move.l	p_Tracks(a5),d4
.look:	add.l	d3,d2
	bne	.last
	move.l	p_Tracks(a5),d2
.last:	cmp.l	p_Tracks(a5),d2
	bls	.in
	moveq	#1,d2
.in:	move.l	d2,d0
	bsr	ShowTrack
	tst.w	d1
	beq	.this
	subq.l	#1,d4
	bne	.look
	rts
.this:	move.l	d2,d0
	bra	ShowPlay

; Which track it's in now, and whether it's come to the end.
ShowWhere: tst.b p_On(a5)
	beq	.end
	move.l	p_PlayIo(a5),a1
	EX	XCheckIO
	tst.l	d0
	beq	.goes
	bsr	ShowStop
	moveq	#1,d0
	move.l	d0,p_Track(a5)
	rts
.goes:	move.l	p_Tracks(a5),d2
.look:	move.l	d2,d0
	bsr	ShowTrack
	cmp.l	CDPORT+C_AT,d0
	bls	.this
	subq.l	#1,d2
	bne	.look
	moveq	#1,d2
.this:	move.l	d2,p_Track(a5)
.end:	rts

; ---- Keys and buttons.
ShowKeys: move.l p_Window(a5),a0
	move.l	86(a0),a0
	EX	XGetMsg
	tst.l	d0
	beq	.end
	move.l	d0,a1
	move.l	20(a1),d2
	move.w	24(a1),d3
	movem.w	32(a1),d4-d5
	EX	ReplyMsg
	btst	#10,d2
	bne	.key
	cmp.w	#$68,d3
	bne	ShowKeys
	lea	Buttons(pc),a0
.each:	movem.w	(a0)+,d0-d2
	tst.w	d0
	bmi	ShowKeys
	cmp.w	d0,d4
	blt	.each
	cmp.w	d1,d4
	bgt	.each
	cmp.w	#222,d5
	blt	.each
	move.w	d2,d3
	cmp.w	#$FF,d3
	bne	.key
	; Along the bar of how loud it is.
	sub.w	d0,d4
	lsr.w	#1,d4
	ext.l	d4
	move.l	d4,p_Volume(a5)
	bra	.loud
.key:	cmp.w	#$45,d3
	bne	.space
	st	p_Over(a5)
.space:	cmp.w	#$40,d3
	bne	.on
	bsr	ShowHold
	bra	ShowKeys
.on:	cmp.w	#$4E,d3
	bne	.back
	moveq	#1,d3
	bsr	ShowSkip
	bra	ShowKeys
.back:	cmp.w	#$4F,d3
	bne	.up
	moveq	#-1,d3
	bsr	ShowSkip
	bra	ShowKeys
.up:	moveq	#2,d0
	cmp.w	#$4C,d3
	beq	.by
	moveq	#-2,d0
	cmp.w	#$4D,d3
	bne	ShowKeys
.by:	add.l	p_Volume(a5),d0
	bpl	.low
	moveq	#0,d0
.low:	cmp.l	#32,d0
	bls	.high
	moveq	#32,d0
.high:	move.l	d0,p_Volume(a5)
.loud:	bsr	ShowLoud
	bra	ShowKeys
.end:	rts
; From where across to where, and the key it's as good as.
Buttons: dc.w	8,37,$4F,42,81,$40,86,115,$4E,184,249,$FF,282,311,$45,-1,0,0

; ---- What's under the picture.
Box:	move.l	p_Rp(a5),a0
	GFX	FillRGB
	rts
INK	EQU	$0A0A14
FACE	EQU	$26263A
LIT	EQU	$E8E8F8
ShowFrame: BOX	0,200,319,239,INK
	BOX	0,200,319,200,$4040A0
	BOX	8,223,37,236,FACE
	BOX	42,223,81,236,FACE
	BOX	86,223,115,236,FACE
	BOX	282,223,311,236,FACE
	; Back, on, and a cross.
	BOX	15,226,16,232,LIT
	moveq	#23,d5
	moveq	#-1,d6
	bsr	Arrow
	moveq	#30,d5
	moveq	#-1,d6
	bsr	Arrow
	moveq	#93,d5
	moveq	#1,d6
	bsr	Arrow
	moveq	#100,d5
	moveq	#1,d6
	bsr	Arrow
	BOX	107,226,108,232,LIT
	moveq	#6,d7
.cross:	move.w	#293,d0
	add.w	d7,d0
	bsr	.dot
	move.w	#299,d0
	sub.w	d7,d0
	bsr	.dot
	dbra	d7,.cross
	; A loudspeaker, by the bar.
	BOX	168,227,170,231,LIT
	BOX	171,226,171,232,LIT
	BOX	172,225,172,233,LIT
	; What the letters are drawn in: the ROM's own font of eight by eight.
	lea	.font(pc),a0
	GFX	72
	tst.l	d0
	beq	.colours
	move.l	d0,a0
	move.l	p_Rp(a5),a1
	GFX	66
.colours:
	move.l	p_Screen(a5),a2
	lea	44(a2),a2
	lea	.pens(pc),a3
	moveq	#2,d7
.pen:	move.l	a2,a0
	movem.l	(a3)+,d0-d3
	GFX	852
	dbra	d7,.pen
	move.l	p_Rp(a5),a1
	moveq	#0,d0
	GFX	348
	move.l	p_Rp(a5),a1
	moveq	#1,d0				; and what's behind them
	GFX	354
	moveq	#-1,d0
	move.l	d0,p_Second(a5)
	move.l	d0,p_Told(a5)
	rts
.dot:	move.w	d0,d2
	addq.w	#1,d2
	move.w	#226,d1
	add.w	d7,d1
	move.w	d1,d3
	move.l	#LIT,d4
	bra	Box
.font:	dc.l	.name
	dc.w	8,1
.name:	dc.b	"topaz.font",0
	EVEN
.pens:	dc.l	0,$0A0A0A0A,$0A0A0A0A,$14141414
	dc.l	1,$E8E8E8E8,$E8E8E8E8,$F8F8F8F8
	dc.l	2,$8080A0A0,$8080A0A0,$C0C0C0C0
; Seven rows of a triangle whose point is at d5, or which begins there and points on, by d6.
Arrow:	moveq	#3,d7
.each:	move.w	d5,d0
	move.w	d7,d1
	muls.w	d6,d1
	move.w	#229,d2
	move.w	d2,d3
	tst.w	d6
	bmi	.back
	; Its point is to the right.
	add.w	d1,d0
	moveq	#3,d4
	sub.w	d7,d4
	bra	.tall
.back:	add.w	d1,d0
	moveq	#3,d4
	sub.w	d7,d4
.tall:	sub.w	d4,d2
	add.w	d4,d3
	move.w	d2,d1
	move.w	d0,d2
	move.l	#LIT,d4
	bsr	Box
	dbra	d7,.each
	rts

ShowPanel: ; The track, and how loud: when they change.
	move.l	p_Track(a5),d0
	lsl.l	#8,d0
	or.l	p_Volume(a5),d0
	lsl.l	#2,d0
	tst.b	p_On(a5)
	beq	.off
	addq.l	#1,d0
.off:	tst.b	p_Held(a5)
	beq	.told
	addq.l	#2,d0
.told:	cmp.l	p_Told(a5),d0
	beq	.time
	move.l	d0,p_Told(a5)
	moveq	#-1,d0
	move.l	d0,p_Second(a5)
	lea	p_Text(a5),a2
	lea	.track(pc),a0
	bsr	.words
	move.l	p_Track(a5),d0
	bsr	.two
	lea	.of(pc),a0
	bsr	.words
	move.l	p_Tracks(a5),d0
	bsr	.two
	moveq	#8,d0
	moveq	#1,d2
	bsr	.say
	; The middle button is what it would do.
	BOX	42,223,81,236,FACE
	tst.b	p_On(a5)
	beq	.plays
	tst.b	p_Held(a5)
	bne	.plays
	BOX	57,226,59,232,LIT
	BOX	63,226,65,232,LIT
	bra	.bar
.plays:	moveq	#58,d5
	moveq	#1,d6
	bsr	Arrow
	moveq	#59,d5
	bsr	Arrow
.bar:	BOX	184,227,249,231,FACE
	move.l	p_Volume(a5),d2
	beq	.time
	add.w	d2,d2
	add.w	#184,d2
	move.w	#184,d0
	move.w	#227,d1
	move.w	#231,d3
	move.l	#$60C0FF,d4
	bsr	Box
.time:	; How long it's been playing, and the track's length.
	move.l	p_Track(a5),d0
	bsr	ShowTrack
	move.l	d0,d3
	move.l	p_Track(a5),d0
	addq.l	#1,d0
	bsr	ShowTrack
	sub.l	d3,d0
	move.l	d0,d4				; its length
	moveq	#0,d5
	tst.b	p_On(a5)
	beq	.at
	move.l	CDPORT+C_AT,d5
	sub.l	d3,d5
	bpl	.at
	moveq	#0,d5
.at:	move.l	d5,d0
	divu.l	#75,d0
	cmp.l	p_Second(a5),d0
	beq	.same
	move.l	d0,p_Second(a5)
	lea	p_Text(a5),a2
	bsr	.clock
	move.b	#" ",(a2)+
	move.b	#"/",(a2)+
	move.b	#" ",(a2)+
	move.l	d4,d0
	divu.l	#75,d0
	bsr	.clock
	move.w	#312,d0
	lea	p_Text(a5),a0
	move.l	a2,d1
	sub.l	a0,d1
	lsl.l	#3,d1
	sub.w	d1,d0
	moveq	#2,d2
	bsr	.say
	; And as a line.
	move.l	d5,d0
	move.w	#303,d1
	mulu.l	d1,d0
	tst.l	d4
	beq	.same
	divu.l	d4,d0
	addq.w	#8,d0
	cmp.w	#311,d0
	bls	.short
	move.w	#311,d0
.short:	move.w	d0,-(sp)
	move.w	d0,d2
	moveq	#8,d0
	move.w	#217,d1
	move.w	#218,d3
	move.l	#$FF60C0,d4
	bsr	Box
	move.w	(sp)+,d0
	addq.w	#1,d0
	move.w	#311,d2
	cmp.w	d2,d0
	bhi	.same
	move.w	#217,d1
	move.w	#218,d3
	move.l	#FACE,d4
	bsr	Box
.same:	rts
.words:	move.b	(a0)+,(a2)+
	bne	.words
	subq.l	#1,a2
	rts
.two:	divu.w	#10,d0
	bsr	.digit
.digit:	add.w	#"0",d0
	move.b	d0,(a2)+
	swap	d0
	rts
.clock:	divu.w	#60,d0
	move.w	d0,d1
	swap	d0
	move.w	d0,-(sp)
	moveq	#0,d0
	move.w	d1,d0
	bsr	.two
	move.b	#":",(a2)+
	moveq	#0,d0
	move.w	(sp)+,d0
	bra	.two
; The text as far as a2, at d0, in the pen d2.
.say:	movem.l	d3/a2-a3,-(sp)
	move.l	d0,d3
	move.l	p_Rp(a5),a3
	move.l	a3,a1
	move.l	d2,d0
	GFX	342
	move.l	a3,a1
	move.l	d3,d0
	move.l	#211,d1
	GFX	240
	move.l	a3,a1
	lea	p_Text(a5),a0
	move.l	a2,d0
	sub.l	a0,d0
	GFX	60
	movem.l	(sp)+,d3/a2-a3
	rts
.track:	dc.b	"TRACK ",0
.of:	dc.b	" OF ",0
	EVEN

; ---- What's heard: a block of it, and from that how loud each pitch is.
ShowHear: tst.b	p_On(a5)
	beq	.none
	tst.b	p_Held(a5)
	bne	.none
	move.l	p_Io(a5),a1
	move.w	#64,28(a1)
	move.l	#2352,36(a1)
	lea	p_Wave(a5),a0
	move.l	a0,40(a1)
	move.l	CDPORT+C_AT,44(a1)
	EX	XDoIO
	tst.b	d0
	beq	.have
.none:	lea	p_Wave(a5),a0
	move.w	#588-1,d0
.quiet:	clr.l	(a0)+
	dbra	d0,.quiet
.have:	; 128 of them, each four pairs together, in the order this wants them: by their number's bits the other way round.
	lea	p_Wave(a5),a0
	lea	p_Fft(a5),a1
	moveq	#0,d7
.each:	moveq	#0,d0
	moveq	#3,d2
.four:	move.w	(a0)+,d1
	ext.l	d1
	add.l	d1,d0
	move.w	(a0)+,d1
	ext.l	d1
	add.l	d1,d0
	dbra	d2,.four
	asr.l	#3,d0
	move.w	d7,d1
	moveq	#0,d2
	moveq	#6,d3
.turn:	lsr.w	#1,d1
	addx.w	d2,d2
	dbra	d3,.turn
	swap	d0
	clr.w	d0
	move.l	d0,(a1,d2.w*4)
	addq.w	#1,d7
	cmp.w	#128,d7
	bne	.each
	; A Fourier transform, each step halved so that nothing's too large.
	lea	p_Fft(a5),a0
	lea	p_Sine(a5),a4
	moveq	#1,d7
.stage:	moveq	#0,d6
.angle:	move.l	d6,d0
	lsl.l	#7,d0
	divu.w	d7,d0
	and.w	#255,d0
	move.w	(a4,d0.w*2),d5
	add.w	#64,d0
	and.w	#255,d0
	move.w	(a4,d0.w*2),d4
	move.l	d6,d3
.fly:	lea	(a0,d3.l*4),a1
	lea	(a1,d7.l*4),a2
	move.w	(a2),d0
	move.w	2(a2),d1
	move.w	d0,d2
	muls.w	d4,d2
	muls.w	d5,d0
	move.l	d2,a3
	move.w	d1,d2
	muls.w	d5,d2
	add.l	a3,d2
	muls.w	d4,d1
	sub.l	d0,d1
	swap	d2
	swap	d1
	move.w	(a1),d0
	asr.w	#1,d0
	move.w	d0,(a2)
	sub.w	d2,(a2)+
	add.w	d2,d0
	move.w	d0,(a1)+
	move.w	(a1),d0
	asr.w	#1,d0
	move.w	d0,(a2)
	sub.w	d1,(a2)
	add.w	d1,d0
	move.w	d0,(a1)
	add.l	d7,d3
	add.l	d7,d3
	cmp.w	#128,d3
	blo	.fly
	addq.l	#1,d6
	cmp.l	d7,d6
	blo	.angle
	add.l	d7,d7
	cmp.w	#128,d7
	bne	.stage
	; The loudest in each band, the high ones made more of, as there's less in them. They rise at once and sink slowly.
	lea	Edges(pc),a1
	lea	p_Levels(a5),a2
	moveq	#0,d7
.band:	moveq	#0,d6
	move.b	(a1)+,d5
	move.b	(a1),d4
	and.w	#255,d5
	and.w	#255,d4
.bin:	movem.w	(a0,d5.w*4),d0-d1
	tst.w	d0
	bpl	.real
	neg.w	d0
.real:	tst.w	d1
	bpl	.other
	neg.w	d1
.other:	add.w	d1,d0
	cmp.w	d0,d6
	bhs	.less
	move.w	d0,d6
.less:	addq.w	#1,d5
	cmp.w	d4,d5
	blo	.bin
	move.w	d7,d0
	addq.w	#4,d0
	mulu.w	d0,d6
	moveq	#9,d0
	lsr.l	d0,d6
	cmp.l	#64,d6
	bls	.fits
	moveq	#64,d6
.fits:	move.w	(a2),d0
	move.w	d0,d1
	lsr.w	#3,d1
	sub.w	d1,d0
	beq	.sunk
	subq.w	#1,d0
.sunk:	cmp.w	d6,d0
	bhs	.kept
	move.w	d6,d0
.kept:	move.w	d0,(a2)+
	addq.w	#1,d7
	cmp.w	#BANDS,d7
	bne	.band
	rts
Edges:	dc.b	1,2,3,4,5,6,7,8,10,12,15,19,24,30,38,48,60
	EVEN

; ---- The picture.
; Waits for the blitter: a4 is the chips.
DONE	MACRO
.w\@:	btst	#6,$002(a4)
	bne	.w\@
	ENDM
ShowDraw: move.l p_Gfx(a5),a6
	jsr	-OwnBlitter(a6)
	jsr	-WaitBlit(a6)
	lea	$DFF000,a4
	move.w	#$8400,$096(a4)			; or waiting for it would take half the bus from it
	; How far out it goes and how far round, in 256ths, by the beat and by a slow swing.
	move.w	p_Levels(a5),d0
	add.w	p_Levels+2(a5),d0
	lsr.w	#4,d0				; 0 to 8
	addq.w	#4,d0
	move.w	d0,p_Out(a5)
	move.l	p_Frame(a5),d0
	lsr.l	#1,d0
	and.w	#255,d0
	move.w	p_Sine(a5,d0.w*2),d0
	muls.w	#7,d0
	swap	d0
	add.w	d0,d0
	move.w	d0,p_Turn(a5)
	; Halves are rounded by turns, so that even the middle drifts.
	move.l	p_Frame(a5),d7
	and.w	#3,d7
	move.b	.round(pc,d7.w),d7
	and.w	#255,d7
	bra	.bands
.round:	dc.b	32,160,96,224
	; Bands, sixteen rows each, from the first picture to the second.
.bands:	moveq	#-1,d0
	move.l	d0,BLTPMSKX(a4)
	move.l	#$04210421,BLTBDATX(a4)
	movem.l	p_Bits(a5),d0-d1
	move.l	d0,BLTASRCPTX(a4)
	move.l	d0,BLTBSRCPTX(a4)
	move.l	d1,BLTDSRCPTX(a4)
	movem.l	p_Across(a5),d0-d1
	move.l	d0,BLTASRCWDX(a4)
	move.l	d0,BLTBSRCWDX(a4)
	move.l	d1,BLTDSRCWDX(a4)
	moveq	#EDGE,d6
.band:	move.w	d6,d5
	sub.w	#MIDY-8,d5
	move.w	d5,d0
	muls.w	p_Turn(a5),d0
	add.w	d7,d0
	asr.w	#8,d0
	add.w	#EDGE,d0
	swap	d0
	muls.w	p_Out(a5),d5
	add.w	d7,d5
	asr.w	#8,d5
	move.w	d6,d0
	sub.w	d5,d0
	move.w	#EDGE+SHOWH,d1
	sub.w	d6,d1
	cmp.w	#16,d1
	bls	.rows
	moveq	#16,d1
.rows:	swap	d1
	move.w	#SHOWW,d1
	DONE
	move.l	d0,BLTAORGX(a4)
	; The mean of each pixel and one beside it, or above it by turns, which is what smooths them.
	btst	#0,p_Frame+3(a5)
	beq	.beside
	subq.w	#1,d0
	bra	.near
.beside: sub.l	#$10000,d0
.near:	move.l	d0,BLTBORGX(a4)
	move.l	#EDGE<<16,d0
	move.w	d6,d0
	move.l	d0,BLTDORGX(a4)
	move.l	d1,BLTSIZEX(a4)
	move.l	#$84114B07,BLTFUNCX(a4)
	add.w	#16,d6
	cmp.w	#EDGE+SHOWH,d6
	blo	.band
	; And columns, back again, darker by one step in 31.
	DONE
	movem.l	p_Bits(a5),d0-d1
	move.l	d1,BLTASRCPTX(a4)
	move.l	d0,BLTDSRCPTX(a4)
	movem.l	p_Across(a5),d0-d1
	move.l	d1,BLTASRCWDX(a4)
	move.l	d0,BLTDSRCWDX(a4)
	moveq	#EDGE,d6
.column: move.w	d6,d5
	sub.w	#MIDX-16,d5
	move.w	d5,d0
	muls.w	p_Out(a5),d0
	add.w	d7,d0
	asr.w	#8,d0
	neg.w	d0
	add.w	d6,d0
	swap	d0
	muls.w	p_Turn(a5),d5
	add.w	d7,d5
	asr.w	#8,d5
	move.w	#EDGE,d0
	sub.w	d5,d0
	DONE
	move.l	d0,BLTAORGX(a4)
	move.w	d6,d0
	swap	d0
	move.w	#EDGE,d0
	move.l	d0,BLTDORGX(a4)
	move.l	#(SHOWH<<16)+32,BLTSIZEX(a4)
	move.l	#$84114906,BLTFUNCX(a4)
	add.w	#32,d6
	cmp.w	#EDGE+SHOWW,d6
	blo	.column
	DONE
	; Lines, inside its edges.
	move.l	p_Bits(a5),BLTLMAPPTX(a4)
	move.l	p_Across(a5),BLTLMAPWDX(a4)
	moveq	#-1,d0
	move.l	d0,BLTLPMSKX(a4)
	move.l	d0,BLTLPATRNX(a4)
	move.l	#(EDGE<<16)+EDGE,BLTLCLPAX(a4)
	move.l	#((EDGE+SHOWW-1)<<16)+EDGE+SHOWH-1,BLTLCLPBX(a4)
	; Rays: the lowest pitch at the foot, and the same up both sides.
	lea	p_Sine(a5),a3
	lea	p_Levels(a5),a2
	moveq	#0,d7
.ray:	move.w	(a2)+,d6
	beq	.none
	move.l	p_Frame(a5),d0
	divu.w	#SHADES,d0
	swap	d0
	move.w	d7,d1
	mulu.w	#6,d1
	add.w	d1,d0
	cmp.w	#SHADES,d0
	blo	.hue
	sub.w	#SHADES,d0
.hue:	move.l	p_Shade(a5,d0.w*4),BLTLCOLORX(a4)
	move.w	d7,d5
	lsl.w	#3,d5
	moveq	#62,d4
	sub.w	d5,d4
	bsr	.one				; two together on each side
	addq.w	#3,d4
	bsr	.one
	moveq	#66,d4
	add.w	d5,d4
	bsr	.one
	subq.w	#3,d4
	bsr	.one
.none:	addq.w	#1,d7
	cmp.w	#BANDS,d7
	bne	.ray
	; The wave, as a ring that's the same on both sides.
	move.l	#WHITE,BLTLCOLORX(a4)
	lea	p_Wave(a5),a2
	moveq	#0,d7
	moveq	#0,d5
.point:	move.w	d7,d0
	cmp.w	#32,d0
	bls	.half
	neg.w	d0
	add.w	#64,d0
.half:	mulu.w	#17,d0
	move.l	(a2,d0.w*4),d3
	move.w	d3,d0
	swap	d3
	ext.l	d0
	ext.l	d3
	add.l	d0,d3
	asr.l	#8,d3
	asr.l	#4,d3				; 16 either way
	add.w	#30,d3
	move.w	d7,d4
	lsl.w	#2,d4
	add.w	#64,d4
	bsr	Polar
	tst.w	d7
	beq	.first
	DONE
	move.l	d5,BLTLEND1X(a4)
	move.l	d0,BLTLEND2X(a4)
	move.l	#$848080CA,BLTLFUNCX(a4)
.first:	move.l	d0,d5
	addq.w	#1,d7
	cmp.w	#65,d7
	bne	.point
	; There.
	DONE
	move.l	p_Bits(a5),BLTASRCPTX(a4)
	move.l	p_Bits+8(a5),BLTDSRCPTX(a4)
	move.l	p_Across(a5),BLTASRCWDX(a4)
	move.l	p_Across+8(a5),BLTDSRCWDX(a4)
	move.l	#(EDGE<<16)+EDGE,BLTAORGX(a4)
	clr.l	BLTDORGX(a4)
	move.l	#(SHOWH<<16)+SHOWW,BLTSIZEX(a4)
	move.l	#$840049F0,BLTFUNCX(a4)
	move.w	#$0400,$096(a4)
	jsr	-DisownBlitter(a6)
	rts
; A ray d6 long at the angle d4.
.one:	moveq	#50,d3
	bsr	Polar
	move.l	d0,d2
	move.w	d6,d3
	add.w	#50,d3
	bsr	Polar
	DONE
	move.l	d2,BLTLEND1X(a4)
	move.l	d0,BLTLEND2X(a4)
	move.l	#$848080CA,BLTLFUNCX(a4)
	rts
; Where d3 out from the middle at the angle d4 is, of 256 to a turn: d0. d1 is lost.
Polar:	move.w	d4,d0
	add.w	#64,d0
	and.w	#255,d0
	move.w	(a3,d0.w*2),d0
	muls.w	d3,d0
	add.l	d0,d0
	add.l	#(MIDX<<16)+$8000,d0
	move.w	d4,d1
	and.w	#255,d1
	move.w	(a3,d1.w*2),d1
	muls.w	d3,d1
	add.l	d1,d1
	add.l	#(MIDY<<16)+$8000,d1
	swap	d1
	move.w	d1,d0
	rts
Quarter:
	dc.w	0,804,1608,2410,3212,4011,4808,5602,6393,7179,7962,8739,9512,10278,11039,11793
	dc.w	12539,13279,14010,14732,15446,16151,16846,17530,18204,18868,19519,20159,20787,21403,22005,22594
	dc.w	23170,23731,24279,24811,25329,25832,26319,26790,27245,27683,28105,28510,28898,29268,29621,29956
	dc.w	30273,30571,30852,31113,31356,31580,31785,31971,32137,32285,32412,32521,32609,32678,32728,32757
	dc.w	32767
