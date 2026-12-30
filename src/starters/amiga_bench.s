; OS Bench: how fast an Amiga's own calls draw, on any screen it has.
;
; Choose a screen on the left and press Run. Everything is drawn by graphics.library and Intuition, as a program that
; keeps to the rules would. It's put all over the screen, but it's the same things of the same size on every one, so an
; old screen of bitplanes and one of AAA's chunky ones can be compared. The last two runs are shown, and how many times faster the
; newer is.
;
; It needs Kickstart 3.0, or 3.1 for chunky pixels. From the Shell it can be told what to do:
;     Bench LIST                              the screens there are, by number
;     Bench MODE AA9000 AGAINST 29000         two runs, and their results as text
;     Bench MODE 21000 PLANES 5 TIME 1000     thirty-two colours, and a second for each test
;
; Free to use and change: CC0, by Limoniter.

; ---- exec
AllocVec	EQU	-684
FreeVec		EQU	-690
AllocMem	EQU	-198
FreeMem		EQU	-210
FindTask	EQU	-294
GetMsg		EQU	-372
ReplyMsg	EQU	-378
WaitPort	EQU	-384
CloseLibrary	EQU	-414
OpenDevice	EQU	-444
CloseDevice	EQU	-450
RawDoFmt	EQU	-522
OpenLibrary	EQU	-552
CopyMem		EQU	-624
ReadEClock	EQU	-60
; ---- dos and utility
Open		EQU	-30
Close		EQU	-36
Write		EQU	-48
Output		EQU	-60
ReadArgs	EQU	-798
FreeArgs	EQU	-858
UMult32		EQU	-144
UDivMod32	EQU	-156
; ---- graphics
BltTemplate	EQU	-36
Text		EQU	-60
SetFont		EQU	-66
OpenFont	EQU	-72
CloseFont	EQU	-78
DrawEllipse	EQU	-180
WaitBlit	EQU	-228
Move		EQU	-240
Draw		EQU	-246
AreaMove	EQU	-252
AreaDraw	EQU	-258
AreaEnd		EQU	-264
InitArea	EQU	-282
RectFill	EQU	-306
ReadPixel	EQU	-318
WritePixel	EQU	-324
SetAPen		EQU	-342
SetBPen		EQU	-348
SetDrMd		EQU	-354
ScrollRaster	EQU	-396
InitTmpRas	EQU	-468
AllocRaster	EQU	-492
FreeRaster	EQU	-498
ClipBlit	EQU	-552
NextDisplayInfo	EQU	-732
GetDisplayInfoData EQU	-756
ModeNotAvailable EQU	-798
LoadRGB32	EQU	-882
SetChipRev	EQU	-888
WriteChunkyPixels EQU	-1056
; ---- intuition and gadtools
CloseScreen	EQU	-66
CloseWindow	EQU	-72
LockPubScreen	EQU	-510
UnlockPubScreen	EQU	-516
OpenWindowTags	EQU	-606
OpenScreenTags	EQU	-612
CreateGadget	EQU	-30
FreeGadgets	EQU	-36
SetGadgetAttrs	EQU	-42
GTGetMsg	EQU	-72
GTReplyMsg	EQU	-78
GTRefresh	EQU	-84
BeginRefresh	EQU	-90
EndRefresh	EQU	-96
CreateContext	EQU	-114
GetVisualInfo	EQU	-126
FreeVisualInfo	EQU	-132

; A mode in the list: a list's node, and what's needed of it.
	RSRESET
m_Node	RS.B	14
m_ID	RS.L	1
m_Name	RS.B	34
m_SIZE	RS.B	0
MODES	EQU	80

; A test: its name, what does one, the largest place it's done at, and what to do before.
	RSRESET
t_Name	RS.L	1
t_Do	RS.L	1
t_X	RS.W	1
t_Y	RS.W	1
t_Setup	RS.L	1
t_SIZE	RS.B	0
TESTS	EQU	17

; The results of a run.
	RSRESET
r_Mode	RS.L	1			; the record of its mode, or 0 for none
r_Planes RS.W	1
r_Rates	RS.L	TESTS			; tenths a second, or -1 where it can't be done
r_SIZE	RS.B	0

PLACES	EQU	256			; so many places are thought of before a test, and used over again
WIDTH	EQU	608
HEIGHT	EQU	176
TABLE	EQU	240			; where the results begin

EXEC	MACRO
	move.l	4.w,a6
	jsr	\1(a6)
	ENDM
GFX	MACRO
	move.l	GfxBase,a6
	jsr	\1(a6)
	ENDM
INTUI	MACRO
	move.l	IntBase,a6
	jsr	\1(a6)
	ENDM
GAD	MACRO
	move.l	GadBase,a6
	jsr	\1(a6)
	ENDM
DOS	MACRO
	move.l	DosBase,a6
	jsr	\1(a6)
	ENDM
UTIL	MACRO
	move.l	UtilBase,a6
	jsr	\1(a6)
	ENDM

	SECTION	code,CODE
start:	move.l	sp,Stack
	; From the Workbench there's a message, which it has back at the end.
	sub.l	a1,a1
	EXEC	FindTask
	move.l	d0,a2
	tst.l	172(a2)
	bne	.shell
	lea	92(a2),a0
	EXEC	WaitPort
	lea	92(a2),a0
	EXEC	GetMsg
	move.l	d0,Message
.shell:	lea	Libraries(pc),a2
.lib:	move.l	(a2)+,d2
	beq	.opened
	move.l	d2,a1
	moveq	#39,d0
	EXEC	OpenLibrary
	move.l	(a2)+,a0
	move.l	d0,(a0)
	bne	.lib
	bra	quit
.opened: lea	TimerName,a0
	lea	TimerIO,a1
	moveq	#2,d0				; UNIT_ECLOCK
	moveq	#0,d1
	EXEC	OpenDevice
	tst.l	d0
	bne	quit
	move.l	TimerIO+20,TimerBase
	lea	Topaz,a0
	GFX	OpenFont
	move.l	d0,Font
	beq	quit
	bsr	FindModes
	tst.l	Message
	bne	.window
	move.l	#Template,d1
	move.l	#Args,d2
	moveq	#0,d3
	DOS	ReadArgs
	move.l	d0,ReadBack
	beq	.usage
	lea	Args,a2
	move.l	4(a2),d0			; PLANES
	beq	.time
	move.l	d0,a0
	move.l	(a0),d0
	moveq	#1,d1
	cmp.l	d1,d0
	blt	.time
	moveq	#8,d1
	cmp.l	d1,d0
	bgt	.time
	move.w	d0,Planes
.time:	move.l	8(a2),d0			; TIME
	beq	.what
	move.l	d0,a0
	move.l	(a0),d0
	moveq	#50,d1
	cmp.l	d1,d0
	blt	.what
	cmp.l	#5000,d0
	bgt	.what
	move.l	d0,Time
.what:	tst.l	16(a2)				; LIST
	bne	.list
	move.l	12(a2),d0			; AGAINST: the first of two
	beq	.one
	bsr	RunNumber
.one:	move.l	(a2),d0				; MODE
	beq	.window
	bsr	RunNumber
	DOS	Output
	move.l	d0,d7
	bsr	Report
	bra	quit
.usage:	lea	Usage,a0
	bsr	Say
	bra	quit
.list:	move.l	ModeList,a2
.each:	tst.l	(a2)
	beq	quit
	pea	m_Name(a2)
	move.l	m_ID(a2),-(sp)
	lea	ListFormat,a0
	move.l	sp,a1
	bsr	Format
	addq.l	#8,sp
	lea	Line,a0
	bsr	Say
	move.l	(a2),a2
	bra	.each
.window: bsr	Window

quit:	move.l	Stack,sp
	move.l	ReadBack,d1
	beq	.noargs
	DOS	FreeArgs
.noargs: move.l	Font,d0
	beq	.nofont
	move.l	d0,a1
	GFX	CloseFont
.nofont: tst.l	TimerBase
	beq	.notimer
	lea	TimerIO,a1
	EXEC	CloseDevice
.notimer: lea	Libraries(pc),a2
.lib:	tst.l	(a2)+
	beq	.closed
	move.l	(a2)+,a0
	move.l	(a0),d0
	beq	.lib
	move.l	d0,a1
	EXEC	CloseLibrary
	bra	.lib
.closed: move.l	Message,d0
	beq	.end
	move.l	d0,a1
	EXEC	ReplyMsg
.end:	moveq	#0,d0
	rts

Libraries:
	dc.l	DosName,DosBase,GfxName,GfxBase,IntName,IntBase,GadName,GadBase,UtilName,UtilBase,0

; ---- The screens there are.
FindModes:
	movem.l	d2-d4/a2-a3,-(sp)
	; The AA chips' own ways are off till SetPatch asks for them, and a disk may not have that.
	moveq	#-1,d0
	GFX	SetChipRev
	lea	List,a0
	move.l	a0,a1
	addq.l	#4,a1
	move.l	a1,(a0)
	clr.l	4(a0)
	move.l	a0,8(a0)
	lea	ModeRoom,a2
	moveq	#MODES-1,d4
	moveq	#-1,d3
.next:	move.l	d3,d0
	GFX	NextDisplayInfo
	move.l	d0,d3
	moveq	#-1,d1
	cmp.l	d1,d0
	beq	.end
	move.l	d3,d0
	and.l	#$FFFF1000,d0
	bne	.its
	; One with no monitor of its own may be there again with one
	move.l	d3,d0
	or.l	#$21000,d0
	GFX	ModeNotAvailable
	tst.l	d0
	beq	.next
	move.l	d3,d0
	or.l	#$11000,d0
	GFX	ModeNotAvailable
	tst.l	d0
	beq	.next
.its:
	move.l	d3,d0
	GFX	ModeNotAvailable
	tst.l	d0
	bne	.next
	move.l	#$80000000,d1
	bsr	.ask
	beq	.next
	move.l	Info+18,d0			; no HAM, half-brite or two playfields: those aren't more colours to draw in
	and.l	#$100A,d0
	bne	.next
	move.l	#$80003000,d1
	bsr	.ask
	beq	.size
	lea	Info+16,a0
	tst.b	(a0)
	beq	.size
	lea	m_Name(a2),a1
	moveq	#31,d0
.letter: move.b	(a0)+,(a1)+
	dbeq	d0,.letter
	bra	.named
.size:	move.l	#$80001000,d1			; one without a name is called by its size
	bsr	.ask
	beq	.next
	moveq	#0,d0
	move.w	Info+32,d0
	addq.l	#1,d0
	move.l	d0,-(sp)
	moveq	#0,d0
	move.w	Info+30,d0
	addq.l	#1,d0
	move.l	d0,-(sp)
	lea	SizeFormat,a0
	move.l	sp,a1
	bsr	Format
	addq.l	#8,sp
	lea	Line,a0
	lea	m_Name(a2),a1
	moveq	#31,d0
.letter2: move.b (a0)+,(a1)+
	dbeq	d0,.letter2
.named:	move.l	d3,m_ID(a2)
	lea	m_Name(a2),a0
	move.l	a0,10(a2)
	lea	List,a0				; onto the end
	move.l	8(a0),a1
	move.l	a2,8(a0)
	addq.l	#4,a0
	move.l	a0,(a2)
	move.l	a1,4(a2)
	move.l	a2,(a1)
	lea	m_SIZE(a2),a2
	dbra	d4,.next
.end:	movem.l	(sp)+,d2-d4/a2-a3
	rts
.ask:	movem.l	d2/a2,-(sp)
	sub.l	a0,a0
	lea	Info,a1
	moveq	#96,d0
	move.l	d3,d2
	GFX	GetDisplayInfoData
	movem.l	(sp)+,d2/a2
	tst.l	d0
	rts

; ---- A run, by the number written at d0 in hexadecimal.
RunNumber:
	move.l	d0,a0
	moveq	#0,d1
.digit:	moveq	#0,d0
	move.b	(a0)+,d0
	beq	.read
	cmp.b	#'$',d0
	beq	.digit
	sub.b	#'0',d0
	cmp.b	#10,d0
	blo	.add
	and.b	#$DF,d0
	sub.b	#'A'-'0'-10,d0
	and.b	#15,d0
.add:	lsl.l	#4,d1
	or.b	d0,d1
	bra	.digit
.read:	move.l	ModeList,a0
.look:	tst.l	(a0)
	beq	.plain
	cmp.l	m_ID(a0),d1
	beq	Run
	move.l	(a0),a0
	bra	.look
.plain:	move.l	d1,d0				; PAL's and NTSC's are the plain ones, where they've no drivers
	and.l	#$FFFF1000,d0
	and.l	#$0000EFFF,d1
	cmp.l	#$21000,d0
	beq	.read
	cmp.l	#$11000,d0
	beq	.read
.none:	lea	NoMode,a0
	bra	Say

; A run on the mode whose record is a0: what was the newest is the one before now. d0 is 0 if there's no such screen.
Run:	movem.l	d2-d7/a2-a6,-(sp)
	move.l	a0,a2
	lea	OpenError,a0
	clr.l	(a0)
	move.l	m_ID(a2),ScreenMode
	moveq	#0,d0
	move.w	Planes,d0
	move.l	d0,ScreenPlanes
	sub.l	a0,a0
	lea	ScreenTags,a1
	INTUI	OpenScreenTags
	move.l	d0,Screen
	beq	.failed
	move.l	d0,WindowScreen
	move.l	d0,SmallScreen
	; The newest is now the older.
	lea	Newer,a0
	lea	Older,a1
	moveq	#r_SIZE/2-1,d0
.copy:	move.w	(a0)+,(a1)+
	dbra	d0,.copy
	lea	Newer,a5
	move.l	a2,r_Mode(a5)
	move.w	Planes,r_Planes(a5)
	bsr	Colours
	sub.l	a0,a0
	lea	BackTags,a1
	INTUI	OpenWindowTags
	move.l	d0,Back
	beq	.nowindow
	move.l	d0,a0
	move.l	50(a0),a4			; what's drawn on
	move.l	a4,a1
	move.l	Font,a0
	GFX	SetFont
	; Room to fill shapes in.
	lea	AreaInfo,a0
	lea	AreaRoom,a1
	moveq	#8,d0
	GFX	InitArea
	move.l	#AreaInfo,16(a4)
	move.l	#640,d0
	move.l	#256,d1
	GFX	AllocRaster
	move.l	d0,Raster
	beq	.noraster
	lea	TmpRas,a0
	move.l	d0,a1
	move.l	#640*256/8,d0
	GFX	InitTmpRas
	move.l	#TmpRas,12(a4)
	lea	Tests,a3
	lea	r_Rates(a5),a2
	moveq	#TESTS-1,d7
.test:	movem.l	d7/a2-a5,-(sp)
	bsr	Test
	movem.l	(sp)+,d7/a2-a5
	move.l	d0,(a2)+
	lea	t_SIZE(a3),a3
	dbra	d7,.test
	GFX	WaitBlit
	clr.l	12(a4)
	move.l	Raster,a0
	move.l	#640,d0
	move.l	#256,d1
	GFX	FreeRaster
.noraster:
	clr.l	16(a4)
	move.l	Back,a0
	INTUI	CloseWindow
.nowindow:
	move.l	Screen,a0
	INTUI	CloseScreen
	moveq	#1,d0
	bra	.end
.failed: lea	NoScreen,a0
	tst.l	ReadBack
	beq	.quiet
	tst.l	MainWindow
	bne	.quiet
	bsr	Say
.quiet:	moveq	#0,d0
.end:	movem.l	(sp)+,d2-d7/a2-a6
	rts

; The screen's colours: green to blue across and darker to red down, with black paper and a white pen.
Colours:
	movem.l	d2-d5/a2,-(sp)
	lea	Palette,a0
	move.w	Planes,d4
	moveq	#1,d5
	lsl.w	d4,d5
	move.w	d5,(a0)+
	clr.w	(a0)+
	moveq	#0,d2
.next:	move.w	d2,d0
	and.w	#15,d0
	mulu.w	#17,d0
	move.w	d2,d1
	lsr.w	#4,d1
	mulu.w	#17,d1
	move.b	d1,(a0)
	addq.l	#4,a0
	move.w	#255,d3
	sub.w	d0,d3
	move.b	d3,(a0)
	addq.l	#4,a0
	move.b	d0,(a0)
	addq.l	#4,a0
	addq.w	#1,d2
	cmp.w	d5,d2
	bne	.next
	clr.l	(a0)
	lea	Palette+4,a0
	clr.l	(a0)+
	clr.l	(a0)+
	clr.l	(a0)+
	moveq	#-1,d0
	move.l	d0,(a0)+
	move.l	d0,(a0)+
	move.l	d0,(a0)+
	move.l	Screen,a0
	lea	44(a0),a0
	lea	Palette,a1
	GFX	LoadRGB32
	movem.l	(sp)+,d2-d5/a2
	rts

; One test, whose record is a3, on the RastPort a4: d0 is how many a second, in tenths. All else is lost.
Test:	; Clean paper, and pens as they were.
	move.l	a4,a1
	moveq	#0,d0
	GFX	SetAPen
	move.l	a4,a1
	moveq	#0,d0
	GFX	SetDrMd
	clr.l	8(a4)
	clr.b	29(a4)
	move.l	a4,a1
	moveq	#0,d0
	moveq	#0,d1
	move.l	Screen,a0
	movem.w	12(a0),d2-d3			; its width and height
	move.w	d2,d4
	move.w	d3,d5
	subq.w	#1,d2
	subq.w	#1,d3
	GFX	RectFill
	; How far from the corner a piece of 320 by 200, in which everything's made, can be.
	sub.w	#320-1,d4
	bgt	.wide
	moveq	#1,d4
.wide:	sub.w	#200-1,d5
	bgt	.high
	moveq	#1,d5
.high:	move.w	d4,SpareX
	move.w	d5,SpareY
	move.l	a4,a1
	moveq	#1,d0
	GFX	SetAPen
	; The places it's to be done at. They're the same for every screen, since they begin from the same seed.
	; Each is two points, and a third corner from both, all in the same piece of the screen.
	lea	Places,a0
	move.w	#PLACES-1,d2
	move.l	#$2B7E1516,d3
.place:	move.w	t_X(a3),d1
	bsr	.upto
	move.w	d0,(a0)
	move.w	t_Y(a3),d1
	bsr	.upto
	move.w	d0,2(a0)
	move.w	t_X(a3),d1
	bsr	.upto
	move.w	d0,4(a0)
	move.w	t_Y(a3),d1
	bsr	.upto
	move.w	d0,6(a0)
	neg.w	d0
	add.w	#199,d0
	move.w	d0,10(a0)
	move.w	(a0),d0
	eor.w	#63,d0
	cmp.w	#319,d0
	bls	.in
	move.w	#319,d0
.in:	move.w	d0,8(a0)
	move.w	SpareX,d1
	bsr	.upto
	add.w	d0,(a0)
	add.w	d0,4(a0)
	add.w	d0,8(a0)
	move.w	SpareY,d1
	bsr	.upto
	add.w	d0,2(a0)
	add.w	d0,6(a0)
	add.w	d0,10(a0)
	lea	12(a0),a0
	dbra	d2,.place
	move.w	Planes,d0
	moveq	#1,d1
	lsl.w	d0,d1
	subq.w	#1,d1
	move.w	d1,PenMask
	move.l	a4,a2
	move.l	t_Setup(a3),d0
	beq	.ready
	move.l	d0,a0
	jsr	(a0)
	tst.l	d0
	bne	.ready
	moveq	#-1,d0				; it can't be, here
	rts
.ready:	move.l	t_Do(a3),a4
	GFX	WaitBlit
	lea	Began,a0
	move.l	TimerBase,a6
	jsr	ReadEClock(a6)
	move.l	d0,Rate				; its ticks a second
	move.l	Time,d1
	UTIL	UMult32
	move.l	#1000,d1
	jsr	UDivMod32(a6)
	move.l	d0,Ticks
	lea	Places,a3
	moveq	#0,d7				; how many, and which pen
	move.l	GfxBase,a6
.some:	moveq	#7,d6
.one:	movem.w	(a3)+,d0-d5
	cmp.l	#Places+PLACES*12,a3
	blo	.on
	lea	Places,a3
.on:	addq.l	#1,d7
	jsr	(a4)
	dbra	d6,.one
	move.l	TimerBase,a6
	lea	Now,a0
	jsr	ReadEClock(a6)
	move.l	GfxBase,a6
	move.l	Now+4,d0
	sub.l	Began+4,d0
	cmp.l	Ticks,d0
	blo	.some
	; It isn't done till it's drawn.
	jsr	WaitBlit(a6)
	lea	Now,a0
	move.l	TimerBase,a6
	jsr	ReadEClock(a6)
	move.l	Now+4,d0
	sub.l	Began+4,d0
	move.l	#1000,d1
	UTIL	UMult32
	move.l	Rate,d1
	jsr	UDivMod32(a6)
	move.l	d0,d5				; thousandths of a second
	bne	.long
	moveq	#1,d5
.long:	move.l	d7,d0
	cmp.l	#400000,d7
	bhs	.many
	move.l	#10000,d1
	jsr	UMult32(a6)
	move.l	d5,d1
	jmp	UDivMod32(a6)
.many:	move.l	#1000,d1
	jsr	UMult32(a6)
	move.l	d5,d1
	jsr	UDivMod32(a6)
	moveq	#10,d1
	jmp	UMult32(a6)
; A number below d1, which has little to do with the last.
.upto:	moveq	#12,d0
.shift:	add.l	d3,d3
	bcc	.no
	eor.l	#$1D872B41,d3
.no:	dbra	d0,.shift
	move.w	d3,d0
	swap	d3
	eor.w	d3,d0
	swap	d3
	mulu.w	d1,d0
	swap	d0
	rts

; ---- The tests. Each does one, at d0 and d1 and maybe d2 and d3, on the RastPort a2 with a6 graphics.library, and
; may lose d0 to d5, a0 and a1. d4 and d5 are the third corner of a triangle. d7 counts them.
Tests:	dc.l	N1,DoPixel
	dc.w	320,200
	dc.l	0
	dc.l	N2,DoRead
	dc.w	320,200
	dc.l	0
	dc.l	N3,DoShort
	dc.w	300,190
	dc.l	0
	dc.l	N4,DoLong
	dc.w	320,200
	dc.l	0
	dc.l	N5,DoSmall
	dc.w	304,184
	dc.l	0
	dc.l	N6,DoLarge
	dc.w	120,80
	dc.l	0
	dc.l	N7,DoPattern
	dc.w	256,136
	dc.l	SetPattern
	dc.l	N8,DoEllipse
	dc.w	240,140
	dc.l	0
	dc.l	N9,DoTriangle
	dc.w	320,200
	dc.l	0
	dc.l	N10,DoText
	dc.w	160,190
	dc.l	SetText
	dc.l	N11,DoScroll
	dc.w	120,80
	dc.l	SetPicture
	dc.l	N12,DoCopy
	dc.w	220,100
	dc.l	SetPicture
	dc.l	N13,DoChunky
	dc.w	256,136
	dc.l	SetChunky
	dc.l	N14,DoShape
	dc.w	288,168
	dc.l	0
	dc.l	N15,DoWindow
	dc.w	160,120
	dc.l	0
	dc.l	N16,DoMemory
	dc.w	1,1
	dc.l	0
	dc.l	N17,DoCopyMem
	dc.w	1,1
	dc.l	SetCopyMem

; The next pen, which isn't the paper's.
NextPen: movem.l d0-d1,-(sp)
	move.w	d7,d0
	and.w	PenMask,d0
	bne	.some
	moveq	#1,d0
.some:	ext.l	d0
	move.l	a2,a1
	jsr	SetAPen(a6)
	movem.l	(sp)+,d0-d1
	move.l	a2,a1
	rts

DoPixel: move.l	a2,a1
	jmp	WritePixel(a6)
DoRead:	move.l	a2,a1
	jmp	ReadPixel(a6)
DoShort: movem.w d0-d1,-(sp)
	bsr	NextPen
	jsr	Move(a6)
	movem.w	(sp)+,d0-d1
	add.w	#19,d0
	addq.w	#7,d1
	move.l	a2,a1
	jmp	Draw(a6)
DoLong:	bsr	NextPen
	movem.w	d2-d3,-(sp)
	jsr	Move(a6)
	movem.w	(sp)+,d0-d1
	move.l	a2,a1
	jmp	Draw(a6)
DoSmall: bsr	NextPen
	moveq	#15,d2
	add.w	d0,d2
	moveq	#15,d3
	add.w	d1,d3
	jmp	RectFill(a6)
DoLarge: bsr	NextPen
	move.w	#199,d2
	add.w	d0,d2
	moveq	#119,d3
	add.w	d1,d3
	jmp	RectFill(a6)
SetPattern:
	move.l	#Pattern,8(a2)
	move.b	#2,29(a2)
	move.l	a2,a1
	moveq	#1,d0
	GFX	SetDrMd
	moveq	#1,d0
	rts
DoPattern:
	bsr	NextPen
	moveq	#63,d2
	add.w	d0,d2
	moveq	#63,d3
	add.w	d1,d3
	jmp	RectFill(a6)
DoEllipse:
	bsr	NextPen
	add.w	#40,d0
	add.w	#30,d1
	moveq	#39,d2
	moveq	#29,d3
	jmp	DrawEllipse(a6)
DoTriangle:
	bsr	NextPen
	movem.w	d2-d5,-(sp)
	jsr	AreaMove(a6)
	movem.w	(sp)+,d0-d1
	move.l	a2,a1
	jsr	AreaDraw(a6)
	movem.w	(sp)+,d0-d1
	move.l	a2,a1
	jsr	AreaDraw(a6)
	move.l	a2,a1
	jmp	AreaEnd(a6)
SetText: move.l	a2,a1
	moveq	#1,d0
	GFX	SetDrMd
	moveq	#1,d0
	rts
DoText:	addq.w	#7,d1
	bsr	NextPen
	jsr	Move(a6)
	lea	Letters,a0
	moveq	#20,d0
	move.l	a2,a1
	jmp	Text(a6)
; Something to scroll and to copy.
SetPicture:
	movem.l	d6-d7/a3,-(sp)
	move.w	#PLACES-1,d6
	moveq	#0,d7
	lea	Places,a3
	move.l	GfxBase,a6
.next:	addq.w	#1,d7
	movem.w	(a3),d0-d1
	bsr	DoSmall
	movem.w	(a3),d0-d1
	add.w	#184,d0				; what's scrolled and copied is wider than where it can begin
	add.w	#80,d1
	bsr	DoSmall
	lea	12(a3),a3
	dbra	d6,.next
	movem.l	(sp)+,d6-d7/a3
	moveq	#1,d0
	rts
DoScroll: move.w d0,d2
	move.w	d1,d3
	move.w	#199,d4
	add.w	d2,d4
	moveq	#119,d5
	add.w	d3,d5
	moveq	#0,d0
	moveq	#8,d1
	move.l	a2,a1
	jmp	ScrollRaster(a6)
DoCopy:	move.l	a2,a0
	move.l	a2,a1
	moveq	#100,d4
	moveq	#100,d5
	move.l	d6,-(sp)
	move.l	#$C0,d6
	jsr	ClipBlit(a6)
	move.l	(sp)+,d6
	rts
SetChunky:
	move.l	GfxBase,a0
	cmp.w	#40,20(a0)
	blo	.no
	lea	Pixels,a0
	move.w	#4095,d0
	move.w	PenMask,d2
.next:	move.w	d0,d1
	lsr.w	#5,d1
	eor.w	d0,d1
	and.w	d2,d1
	move.b	d1,(a0)+
	dbra	d0,.next
	moveq	#1,d0
	rts
.no:	moveq	#0,d0
	rts
DoChunky:
	moveq	#63,d2
	add.w	d0,d2
	moveq	#63,d3
	add.w	d1,d3
	moveq	#64,d4
	move.l	a2,a0
	move.l	a2,-(sp)
	lea	Pixels,a2
	jsr	WriteChunkyPixels(a6)
	move.l	(sp)+,a2
	rts
DoShape: bsr	NextPen
	move.w	d0,d2
	move.w	d1,d3
	moveq	#0,d0
	moveq	#4,d1
	moveq	#32,d4
	moveq	#32,d5
	lea	Shape,a0
	jmp	BltTemplate(a6)
DoWindow: move.w d0,SmallLeft+2
	move.w	d1,SmallTop+2
	sub.l	a0,a0
	lea	SmallTags,a1
	INTUI	OpenWindowTags
	tst.l	d0
	beq	.none
	move.l	d0,a0
	jsr	CloseWindow(a6)
.none:	move.l	GfxBase,a6
	rts
DoMemory:
	move.l	#1024,d0
	moveq	#0,d1
	EXEC	AllocMem
	tst.l	d0
	beq	.none
	move.l	d0,a1
	move.l	#1024,d0
	jsr	FreeMem(a6)
.none:	move.l	GfxBase,a6
	rts
; Out of the fastest memory there is, into the screen's.
SetCopyMem:
	moveq	#1,d0
	rts
DoCopyMem:
	lea	Pixels,a0
	lea	ChipRoom,a1
	move.l	#4096,d0
	EXEC	CopyMem
	move.l	GfxBase,a6
	rts

; ---- The window.
Window:	sub.l	a0,a0
	INTUI	LockPubScreen
	move.l	d0,Public
	beq	quit
	move.l	d0,PublicTag
	move.l	d0,a0
	moveq	#0,d0
	move.b	30(a0),d0			; its bar's height
	addq.w	#1,d0
	move.l	d0,MainTop
	sub.l	a1,a1
	GAD	GetVisualInfo
	move.l	d0,Visual
	beq	.unlock
	lea	Gadgets,a0
	jsr	CreateContext(a6)
	tst.l	d0
	beq	.free
	move.l	d0,a3
	; Where the gadgets are is measured from inside the window's border, whatever its font is.
	move.l	Public,a0
	moveq	#0,d5
	move.b	35(a0),d5			; WBorTop, and its font's height
	move.l	40(a0),a1
	add.w	4(a1),d5
	addq.w	#1,d5
	move.w	d5,TopEdge
	moveq	#0,d4
	move.b	36(a0),d4
	move.w	d4,LeftEdge
	lea	Kinds(pc),a4
.make:	move.l	(a4)+,d2			; its kind
	bmi	.made
	lea	New,a1
	move.w	(a4)+,d0
	add.w	LeftEdge,d0
	move.w	d0,(a1)
	move.w	(a4)+,d0
	add.w	TopEdge,d0
	move.w	d0,2(a1)
	move.l	(a4)+,4(a1)			; size
	move.l	(a4)+,8(a1)			; text
	move.l	#Topaz,12(a1)
	move.w	(a4)+,16(a1)			; its number
	move.l	(a4)+,18(a1)			; where the text goes
	move.l	Visual,22(a1)
	move.l	(a4)+,a2			; its tags
	move.l	a3,a0
	move.l	d2,d0
	GAD	CreateGadget
	tst.l	d0
	beq	.free
	move.l	d0,a3
	move.l	(a4)+,a0
	move.l	a3,(a0)
	bra	.make
.made:	move.l	Gadgets,MainGadgets
	sub.l	a0,a0
	lea	MainTags,a1
	INTUI	OpenWindowTags
	move.l	d0,MainWindow
	beq	.free
	move.l	d0,a2
	sub.l	a1,a1
	move.l	a2,a0
	GAD	GTRefresh
	bsr	Results
.wait:	move.l	86(a2),a0
	EXEC	WaitPort
.message:
	move.l	86(a2),a0
	GAD	GTGetMsg
	tst.l	d0
	beq	.wait
	move.l	d0,a1
	move.l	20(a1),d2
	move.w	24(a1),d3
	move.l	28(a1),a3
	jsr	GTReplyMsg(a6)
	cmp.l	#$200,d2
	beq	.close
	cmp.l	#4,d2
	bne	.notrefresh
	move.l	a2,a0
	GAD	BeginRefresh
	bsr	Results
	move.l	a2,a0
	moveq	#1,d0
	GAD	EndRefresh
	bra	.message
.notrefresh:
	cmp.l	#$40,d2
	bne	.message
	move.w	38(a3),d0
	beq	.chosen
	subq.w	#1,d0
	beq	.planes
	subq.w	#1,d0
	beq	.run
	bsr	Save
	bra	.message
.chosen: move.w	d3,Selected
	bra	.message
.planes: addq.w	#1,d3
	move.w	d3,Planes
	bra	.message
.run:	move.l	ModeList,a0
	move.w	Selected,d0
	bra	.count
.step:	move.l	(a0),a0
.count:	tst.l	(a0)
	beq	.message
	dbra	d0,.step
	bsr	Run
	move.l	d0,d2
	bsr	Results
	tst.l	d2
	bne	.message
	lea	NoScreen,a0
	bsr	Tell
	bra	.message
.close:	move.l	a2,a0
	INTUI	CloseWindow
	clr.l	MainWindow
.free:	move.l	Gadgets,a0
	GAD	FreeGadgets
	move.l	Visual,a0
	jsr	FreeVisualInfo(a6)
.unlock: sub.l	a0,a0
	move.l	Public,a1
	INTUI	UnlockPubScreen
	rts

; Kind, left, top, width and height, text, number, where the text goes, tags, and where to keep it.
Kinds:	dc.l	4
	dc.w	4,4,224,116
	dc.l	0
	dc.w	0
	dc.l	0,ListTags,ListGadget
	dc.l	7
	dc.w	76,126,152,14
	dc.l	T_Colours
	dc.w	1
	dc.l	1,CycleTags,CycleGadget
	dc.l	1
	dc.w	4,146,110,16
	dc.l	T_Run
	dc.w	2
	dc.l	16,NoTags,RunGadget
	dc.l	1
	dc.w	118,146,110,16
	dc.l	T_Save
	dc.w	3
	dc.l	16,NoTags,SaveGadget
	dc.l	-1

; The table, in the window.
Results:
	movem.l	d2-d7/a2-a6,-(sp)
	move.l	MainWindow,a0
	move.l	50(a0),a2
	move.l	a2,a1
	move.l	Font,a0
	GFX	SetFont
	move.l	a2,a1
	moveq	#1,d0
	jsr	SetAPen(a6)
	move.l	a2,a1
	moveq	#0,d0
	jsr	SetBPen(a6)
	move.l	a2,a1
	moveq	#1,d0
	jsr	SetDrMd(a6)
	moveq	#0,d6				; the row
	lea	Newer,a5
	tst.l	r_Mode(a5)
	bne	.rows
	lea	Welcome,a0
	bsr	Tell
	bra	.end
.rows:	bsr	Row
	bsr	Tell
	addq.w	#1,d6
	cmp.w	#TESTS+4,d6
	bne	.rows
.end:	movem.l	(sp)+,d2-d7/a2-a6
	rts
; The line at a0 in the row d6, with spaces to the end of it.
Tell:	movem.l	d2/a2-a3,-(sp)
	move.l	a0,a3
	move.l	MainWindow,a0
	move.l	50(a0),a2
	move.w	#TABLE,d0
	add.w	LeftEdge,d0
	move.w	d6,d1
	lsl.w	#3,d1
	add.w	#10,d1
	add.w	TopEdge,d1
	move.l	a2,a1
	GFX	Move
	lea	Padded,a0
	moveq	#44,d0
.copy:	move.b	(a3)+,d1
	beq	.pad
	cmp.b	#10,d1
	beq	.pad
	move.b	d1,(a0)+
	dbra	d0,.copy
	bra	.full
.pad:	move.b	#' ',(a0)+
	dbra	d0,.pad
.full:	lea	Padded,a0
	moveq	#45,d0
	move.l	a2,a1
	jsr	Text(a6)
	movem.l	(sp)+,d2/a2-a3
	rts

; The row d6 of the results as a line of text, at a0.
Row:	movem.l	d2-d5/a2-a3,-(sp)
	lea	Older,a2
	lea	Newer,a3
	move.w	d6,d0
	beq	.before
	subq.w	#1,d0
	beq	.now
	subq.w	#1,d0
	beq	.blank
	subq.w	#1,d0
	beq	.heads
	subq.w	#1,d0
	move.w	d0,d2
	lsl.w	#2,d2
	; A test: its name, both rates and how many times faster.
	move.w	d0,d3
	mulu.w	#t_SIZE,d3
	lea	Tests,a0
	move.l	(a0,d3.l),-(sp)
	lea	NameFormat,a0
	move.l	sp,a1
	bsr	Format
	addq.l	#4,sp
	lea	Line,a0
.find:	tst.b	(a0)+
	bne	.find
	subq.l	#1,a0
	move.l	a0,a4
	moveq	#-1,d4
	tst.l	r_Mode(a2)
	beq	.noolder
	move.l	r_Rates(a2,d2.w),d4
.noolder: move.l d4,d0
	bsr	.rate
	move.l	r_Rates(a3,d2.w),d5
	move.l	d5,d0
	bsr	.rate
	tst.l	d4
	ble	.done
	tst.l	d5
	ble	.done
	; In hundredths.
	move.l	d5,d0
	cmp.l	#40000000,d0
	bhs	.done
	moveq	#100,d1
	UTIL	UMult32
	move.l	d4,d1
	jsr	UDivMod32(a6)
	moveq	#100,d1
	jsr	UDivMod32(a6)
	bsr	.times
	bra	.done
.times:	movem.l	d0-d1,-(sp)
	lea	TimesFormat,a0
	bra	.append
.rate:	tst.l	d0
	bmi	.norate
	moveq	#10,d1
	UTIL	UDivMod32
	movem.l	d0-d1,-(sp)
	lea	RateFormat,a0
	cmp.l	#1000,d0
	blo	.append
	lea	WholeFormat,a0
.append: move.l	sp,a1
	move.l	a4,a5
	bsr	FormatTo
	addq.l	#8,sp
.next:	tst.b	(a4)+
	bne	.next
	subq.l	#1,a4
	rts
.norate: movem.l d0-d1,-(sp)
	lea	NoRate,a0
	bra	.append
.blank:	clr.b	Line
	bra	.done
.heads:	lea	Heads,a0
	bra	.end
.before: move.l	a2,a1
	lea	OlderFormat,a0
	bra	.which
.now:	move.l	a3,a1
	lea	NewerFormat,a0
.which:	move.l	r_Mode(a1),d0
	bne	.is
	clr.b	Line
	bra	.done
.is:	move.w	r_Planes(a1),d1
	moveq	#0,d3
	bset	d1,d3
	move.l	d3,-(sp)
	add.l	#m_Name,d0
	move.l	d0,-(sp)
	move.l	sp,a1
	bsr	Format
	addq.l	#8,sp
.done:	lea	Line,a0
.end:	movem.l	(sp)+,d2-d5/a2-a3
	rts

; The results as text, to the file d7.
Report:	movem.l	d2-d3/d6/a2,-(sp)
	tst.l	Newer+r_Mode
	beq	.end
	moveq	#0,d6
.row:	bsr	Row
	bsr	Put
	lea	NewLine,a0
	bsr	Put
	addq.w	#1,d6
	cmp.w	#TESTS+4,d6
	bne	.row
.end:	movem.l	(sp)+,d2-d3/d6/a2
	rts
; The text at a0 to the file d7.
Put:	move.l	a0,d2
	moveq	#-1,d3
.long:	addq.l	#1,d3
	tst.b	(a0)+
	bne	.long
	move.l	d7,d1
	beq	.none
	DOS	Write
.none:	rts
Say:	movem.l	d2-d3/d7/a0,-(sp)
	DOS	Output
	move.l	d0,d7
	move.l	12(sp),a0
	bsr	Put
	movem.l	(sp)+,d2-d3/d7/a0
	rts
Save:	movem.l	d2/d6-d7,-(sp)
	move.l	#FileName,d1
	move.l	#1006,d2
	DOS	Open
	move.l	d0,d7
	beq	.end
	bsr	Report
	move.l	d7,d1
	DOS	Close
	moveq	#2,d6				; the empty row
	lea	Saved,a0
	bsr	Tell
.end:	movem.l	(sp)+,d2/d6-d7
	rts

; The format a0 with the numbers at a1, to Line, or to a5.
Format:	move.l	a5,-(sp)
	lea	Line,a5
	bsr	FormatTo
	move.l	(sp)+,a5
	rts
FormatTo:
	movem.l	a2-a3/a6,-(sp)
	move.l	a5,a3
	lea	.put(pc),a2
	EXEC	RawDoFmt
	movem.l	(sp)+,a2-a3/a6
	rts
.put:	move.b	d0,(a3)+
	rts

	SECTION	data,DATA
Topaz:	dc.l	TopazName
	dc.w	8
	dc.b	0,1
ModeList: dc.l	0
	; (It's a list's header, whose first longword leads to its first record.)
List	EQU	ModeList
	dc.l	0,0
	dc.w	0
Planes:	dc.w	8
Time:	dc.l	500
Selected: dc.w	0
ScreenTags:
	dc.l	$80000032
ScreenMode: dc.l	0
	dc.l	$80000025
ScreenPlanes: dc.l	0
	dc.l	$80000028,ScreenTitle,$8000003A,ScreenPens,0
ScreenPens: dc.w	-1
	EVEN
BackTags: dc.l	$80000064,0,$80000065,0,$80000070
WindowScreen: dc.l	0
	dc.l	$8000006A,0
	dc.l	$8000006B,$00021900			; borderless, behind, active: no refreshing to be done
	dc.l	0
SmallTags: dc.l	$80000064
SmallLeft: dc.l	0
	dc.l	$80000065
SmallTop: dc.l	0
	dc.l	$80000066,160,$80000067,80,$8000006E,T_Small,$8000006A,0
	dc.l	$8000006B,$0000000F			; every part of a border there is
	dc.l	$80000070
SmallScreen: dc.l	0
	dc.l	0
MainTags: dc.l	$80000064,0,$80000065
MainTop: dc.l	0
	dc.l	$80000076,WIDTH,$80000077,HEIGHT,$8000006E,ProgramName
	dc.l	$8000006C
MainGadgets: dc.l	0
	dc.l	$8000006A,$00400274			; closing, refreshing and all that a list's gadget wants
	dc.l	$8000006B,$0000100E			; dragging, depth, closing, active
	dc.l	$80000079
PublicTag: dc.l	0
	dc.l	0
ListTags: dc.l	$80080006,List,$80080035,0,$80080036,0,0
CycleTags: dc.l	$8008000E,Colour1,$8008000F,7
NoTags:	dc.l	0
Colour1: dc.l	C1,C2,C3,C4,C5,C6,C7,C8,0
Pattern: dc.w	$8888,$4444,$2222,$1111
Args:	dc.l	0,0,0,0,0
DosName:	dc.b	"dos.library",0
GfxName:	dc.b	"graphics.library",0
IntName:	dc.b	"intuition.library",0
GadName:	dc.b	"gadtools.library",0
UtilName:	dc.b	"utility.library",0
TimerName:	dc.b	"timer.device",0
TopazName:	dc.b	"topaz.font",0
Template:	dc.b	"MODE,PLANES/K/N,TIME/K/N,AGAINST/K,LIST/S",0
Usage:	dc.b	"Bench [MODE number] [PLANES 1 to 8] [TIME thousandths] [AGAINST number] [LIST]",10,0
NoMode:	dc.b	"There's no such screen here. Bench LIST has them all.",10,0
NoScreen: dc.b	"That screen couldn't be opened.",10,0
Welcome: dc.b	"Choose a screen and press Run.",0
Saved:	dc.b	"Saved as RAM:Bench.txt",0
FileName: dc.b	"RAM:Bench.txt",0
ProgramName: dc.b "OS Bench",0
ScreenTitle: dc.b "OS Bench",0
T_Small: dc.b	"Window",0
T_Colours: dc.b	"Colours",0
T_Run:	dc.b	"Run",0
T_Save:	dc.b	"Save",0
C1:	dc.b	"2",0
C2:	dc.b	"4",0
C3:	dc.b	"8",0
C4:	dc.b	"16",0
C5:	dc.b	"32",0
C6:	dc.b	"64",0
C7:	dc.b	"128",0
C8:	dc.b	"256",0
Letters: dc.b	"The quick brown fox.",0
ListFormat: dc.b	"%08lx  %s",10,0
SizeFormat: dc.b	"%ld x %ld",0
OlderFormat: dc.b	"Before: %s, %ld",0
NewerFormat: dc.b	"Now:    %s, %ld",0
Heads:	dc.b	"In a second         Before      Now    Times",0
NameFormat: dc.b "%-17s",0
RateFormat: dc.b "%7ld.%ld",0
WholeFormat: dc.b "%9ld",0
NoRate:	dc.b	"        -",0
TimesFormat: dc.b "%6ld.%02ld",0
NewLine: dc.b	10,0
N1:	dc.b	"Pixels",0
N2:	dc.b	"Pixels read",0
N3:	dc.b	"Short lines",0
N4:	dc.b	"Long lines",0
N5:	dc.b	"Fills 16x16",0
N6:	dc.b	"Fills 200x120",0
N7:	dc.b	"Patterns 64x64",0
N8:	dc.b	"Ellipses",0
N9:	dc.b	"Filled triangles",0
N10:	dc.b	"Text, 20 letters",0
N11:	dc.b	"Scrolls 200x120",0
N12:	dc.b	"Copies 100x100",0
N13:	dc.b	"Chunky 64x64",0
N14:	dc.b	"Shapes 32x32",0
N15:	dc.b	"Windows",0
N16:	dc.b	"Memory, 1K",0
N17:	dc.b	"CopyMem, 4K",0
	EVEN

	SECTION	shape,DATA_C
	; A ring, for a shape.
Shape:	dc.l	$000FF000,$007FFE00,$01FFFF80,$03FFFFC0,$07FFFFE0,$0FFFFFF0,$1FF00FF8,$3FC003FC
	dc.l	$3F8001FC,$7F0000FE,$7E00007E,$7E00007E,$FC00003F,$FC00003F,$FC00003F,$FC00003F
	dc.l	$FC00003F,$FC00003F,$FC00003F,$FC00003F,$7E00007E,$7E00007E,$7F0000FE,$3F8001FC
	dc.l	$3FC003FC,$1FF00FF8,$0FFFFFF0,$07FFFFE0,$03FFFFC0,$01FFFF80,$007FFE00,$000FF000

	SECTION	room,BSS
Stack:	ds.l	1
Message: ds.l	1
DosBase: ds.l	1
GfxBase: ds.l	1
IntBase: ds.l	1
GadBase: ds.l	1
UtilBase: ds.l	1
TimerBase: ds.l	1
Font:	ds.l	1
ReadBack: ds.l	1
OpenError: ds.l	1
Screen:	ds.l	1
Back:	ds.l	1
Raster:	ds.l	1
Public:	ds.l	1
Visual:	ds.l	1
Gadgets: ds.l	1
MainWindow: ds.l	1
ListGadget: ds.l	1
CycleGadget: ds.l	1
RunGadget: ds.l	1
SaveGadget: ds.l	1
Began:	ds.l	2
Now:	ds.l	2
Rate:	ds.l	1
Ticks:	ds.l	1
TopEdge: ds.w	1
LeftEdge: ds.w	1
PenMask: ds.w	1
New:	ds.b	32
TimerIO: ds.b	40
AreaInfo: ds.b	24
AreaRoom: ds.b	48
TmpRas:	ds.b	8
Info:	ds.b	96
Line:	ds.b	128
Padded:	ds.b	48
Older:	ds.b	r_SIZE
Newer:	ds.b	r_SIZE
Palette: ds.l	256*3+2
SpareX:	ds.w	1
SpareY:	ds.w	1
Places:	ds.w	PLACES*6
ModeRoom: ds.b	MODES*m_SIZE
	CNOP	0,4
Pixels:	ds.b	4096

	SECTION	chip,BSS_C
ChipRoom: ds.b	4096
	END
