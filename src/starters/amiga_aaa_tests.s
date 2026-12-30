; AAA Tests: the menu of a disk that shows what the AAA Amiga and Kickstart 3.3 do.
;
; Choose a test and press Start. A click or a key ends each of them, but for the bouncing ball, which has the machine to
; itself: a click ends that, and the Amiga starts again.
; Mandelbrot's set asks what to draw it on and with, and a box dragged on the picture goes into it.
;
; Most of it goes through graphics.library and Intuition, so it's also an example of how a program has a chunky screen
; (Open), draws in 24-bit colours (Chart) and gets at the pixels itself (Plasma). What the system has no calls for, 24 bits
; to a pixel, HAM10, wide sprites and the copper's lists, is asked of the chips themselves over a screen of the system's
; (Own).
;
; Free to use and change: CC0, by Limoniter.

	MACHINE	68030

; ---- exec
FindTask	EQU	-294
AllocMem	EQU	-198
FreeMem		EQU	-210
AvailMem	EQU	-216
GetMsg		EQU	-372
ReplyMsg	EQU	-378
WaitPort	EQU	-384
CacheClearU	EQU	-636
CloseLibrary	EQU	-414
RawDoFmt	EQU	-522
OpenLibrary	EQU	-552
; ---- dos
DateStamp	EQU	-192
SystemTagList	EQU	-606
; ---- graphics
Text		EQU	-60
SetFont		EQU	-66
OpenFont	EQU	-72
CloseFont	EQU	-78
Move		EQU	-240
RectFill	EQU	-306
SetAPen		EQU	-342
SetBPen		EQU	-348
SetDrMd		EQU	-354
WaitTOF		EQU	-270
WaitBlit	EQU	-228
OwnBlitter	EQU	-456
DisownBlitter	EQU	-462
ModeNotAvailable EQU	-798
LoadRGB32	EQU	-882
SetChipRev	EQU	-888
WriteChunkyPixels EQU	-1056
WriteRGBPixels	EQU	-1086			; Kickstart 3.3's own, from here
FillRGB		EQU	-1098
LockChunky	EQU	-1104
UnlockChunky	EQU	-1110
; ---- the chips' registers, and AAA's own of 32 bits
BPLCON0	EQU	$100
BPLCON1	EQU	$102
BPLCON2	EQU	$104
BPLCON3	EQU	$106
BPL1MOD	EQU	$108
BPL2MOD	EQU	$10A
BPLCON4	EQU	$10C
DDFSTRT	EQU	$092
DDFSTOP	EQU	$094
COP1LCX	EQU	$280
COP2LCX	EQU	$284
COPJMP2	EQU	$08A
DMACONX	EQU	$290
SPRPTX	EQU	$320
SPRPOSX	EQU	$380
DIWSTRTX EQU	$3C4
DIWSTOPX EQU	$3C8
BPL1PTX	EQU	$3E0
COPJMP3	EQU	$538
COPJMP4	EQU	$53C
COP3LC	EQU	$540
COP4LC	EQU	$544
COPBLITLC EQU	$548
COPRET	EQU	$54C
COINTREW EQU	$550
COPRETC	EQU	$554
BPL7PTX	EQU	$5D8
COLORNW	EQU	$C00
; ---- intuition and gadtools
CloseScreen	EQU	-66
CloseWindow	EQU	-72
LockPubScreen	EQU	-510
UnlockPubScreen	EQU	-516
OpenWindowTags	EQU	-606
OpenScreenTags	EQU	-612
CreateGadget	EQU	-30
FreeGadgets	EQU	-36
GTGetMsg	EQU	-72
GTReplyMsg	EQU	-78
GTRefresh	EQU	-84
BeginRefresh	EQU	-90
EndRefresh	EQU	-96
CreateContext	EQU	-114
GetVisualInfo	EQU	-126
FreeVisualInfo	EQU	-132

; A test in the list: a list's node, what does it, and the screen it's on.
	RSRESET
t_Node	RS.B	14
t_Do	RS.L	1
t_Mode	RS.L	1
t_Wide	RS.W	1
t_High	RS.W	1
t_Deep	RS.W	1
t_SIZE	RS.B	0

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

	SECTION	code,CODE
start:	sub.l	a1,a1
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
.opened: moveq	#-1,d0			; all the chips can do, as SetPatch asks for
	GFX	SetChipRev
	lea	Topaz,a0
	GFX	OpenFont
	move.l	d0,Font
	beq	quit
	bsr	MakeList
	bsr	Menu
quit:	move.l	Font,d0
	beq	.nofont
	move.l	d0,a1
	GFX	CloseFont
.nofont: lea	Libraries(pc),a2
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
	dc.l	DosName,DosBase,GfxName,GfxBase,IntName,IntBase,GadName,GadBase,0

; The tests joined into a list, as Exec has them.
MakeList:
	lea	List,a0
	lea	4(a0),a1
	move.l	a1,(a0)
	clr.l	4(a0)
	move.l	a0,8(a0)
	lea	Tests,a1
.next:	tst.l	10(a1)
	beq	.end
	move.l	8(a0),a2			; the last so far
	lea	4(a0),a3
	move.l	a3,(a1)
	move.l	a2,4(a1)
	move.l	a1,(a2)
	move.l	a1,8(a0)
	lea	t_SIZE(a1),a1
	bra	.next
.end:	rts

; ---- The menu.
Menu:	sub.l	a0,a0
	INTUI	LockPubScreen
	move.l	d0,Public
	beq	.none
	move.l	d0,PublicTag
	move.l	d0,a0
	moveq	#0,d0
	move.b	30(a0),d0
	addq.w	#1,d0
	move.l	d0,MainTop
	moveq	#0,d5
	move.b	35(a0),d5
	move.l	40(a0),a1
	add.w	4(a1),d5
	addq.w	#1,d5
	move.w	d5,TopEdge
	moveq	#0,d4
	move.b	36(a0),d4
	move.w	d4,LeftEdge
	sub.l	a1,a1
	GAD	GetVisualInfo
	move.l	d0,Visual
	beq	.unlock
	lea	Gadgets,a0
	jsr	CreateContext(a6)
	tst.l	d0
	beq	.free
	move.l	d0,a0
	lea	New,a1
	move.w	LeftEdge,d0
	addq.w	#6,d0
	move.w	d0,(a1)
	move.w	TopEdge,d0
	addq.w	#4,d0
	move.w	d0,2(a1)
	move.l	#(330<<16)+148,4(a1)
	clr.l	8(a1)
	move.l	#Topaz,12(a1)
	clr.w	16(a1)
	clr.l	18(a1)
	move.l	Visual,22(a1)
	lea	ListTags,a2
	moveq	#4,d0
	GAD	CreateGadget
	tst.l	d0
	beq	.free
	move.l	d0,a0
	lea	New,a1
	move.w	TopEdge,d0
	add.w	#158,d0
	move.w	d0,2(a1)
	move.l	#(330<<16)+18,4(a1)
	move.l	#T_Start,8(a1)
	move.w	#1,16(a1)
	move.l	#16,18(a1)
	lea	NoTags,a2
	moveq	#1,d0
	GAD	CreateGadget
	tst.l	d0
	beq	.free
	move.l	Gadgets,MainGadgets
	sub.l	a0,a0
	lea	MainTags,a1
	INTUI	OpenWindowTags
	move.l	d0,MainWindow
	beq	.free
	move.l	d0,a2
	move.l	a2,a0
	sub.l	a1,a1
	GAD	GTRefresh
	bsr	About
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
	bsr	About
	move.l	a2,a0
	moveq	#1,d0
	GAD	EndRefresh
	bra	.message
.notrefresh:
	cmp.l	#$40,d2
	bne	.message
	tst.w	38(a3)
	bne	.start
	move.w	d3,Selected
	bra	.message
.start:	move.w	Selected,d0
	mulu.w	#t_SIZE,d0
	lea	Tests,a4
	add.l	d0,a4
	clr.b	Said
	movem.l	d2-d7/a2-a6,-(sp)
	move.l	t_Do(a4),a0
	jsr	(a0)
	movem.l	(sp)+,d2-d7/a2-a6
	bsr	About
	bra	.message
.close:	move.l	a2,a0
	INTUI	CloseWindow
.free:	move.l	Gadgets,a0
	GAD	FreeGadgets
	move.l	Visual,a0
	jsr	FreeVisualInfo(a6)
.unlock: sub.l	a0,a0
	move.l	Public,a1
	INTUI	UnlockPubScreen
.none:	rts

; What the machine is, beside the list.
About:	movem.l	d2-d7/a2-a6,-(sp)
	move.l	MainWindow,a0
	move.l	50(a0),Rast
	move.l	Rast,a1
	move.l	Font,a0
	GFX	SetFont
	move.l	Rast,a1
	moveq	#1,d0
	GFX	SetAPen
	move.l	Rast,a1
	moveq	#0,d0
	GFX	SetBPen
	move.l	Rast,a1
	moveq	#1,d0
	GFX	SetDrMd
	moveq	#0,d7
	lea	T_Is,a3
	move.w	$DFF004,d0			; VPOSR has Andrea's number
	and.w	#$6000,d0
	cmp.w	#$4000,d0
	beq	.aaa
	lea	T_Isnt,a3
.aaa:	bsr	Say
	move.l	GfxBase,a0
	moveq	#0,d0
	move.w	22(a0),d0
	move.l	d0,-(sp)
	move.w	20(a0),d0
	move.l	d0,-(sp)
	lea	T_Gfx,a0
	bsr	Form
	bsr	Say
	move.l	#$20002,d1			; the largest there is of each, and all of it
	EXEC	AvailMem
	move.l	#2,d1
	jsr	AvailMem(a6)
	lsr.l	#8,d0
	lsr.l	#2,d0
	move.l	d0,-(sp)
	move.l	#4,d1
	jsr	AvailMem(a6)
	lsr.l	#8,d0
	lsr.l	#2,d0
	move.l	d0,-(sp)
	lea	T_Memory,a0
	bsr	Form
	bsr	Say
	addq.w	#1,d7
	lea	Lines,a4
.line:	move.l	(a4)+,d0
	beq	.end
	move.l	d0,a3
	bsr	Say
	bra	.line
.end:	addq.w	#1,d7
	lea	Said,a3
	bsr	Say
	movem.l	(sp)+,d2-d7/a2-a6
	rts
; The two numbers above the return address by the format at a0: a3 is the line. They're taken away.
Form:	lea	4(sp),a1
	lea	Line,a3
	movem.l	a2/a6,-(sp)
	lea	.put(pc),a2
	EXEC	RawDoFmt
	movem.l	(sp)+,a2/a6
	move.l	(sp),8(sp)
	addq.l	#8,sp
	lea	Line,a3
	rts
.put:	move.b	d0,(a3)+
	rts
; The line at a3 in the row d7, and on to the next.
Say:	move.l	Rast,a1
	move.w	LeftEdge,d0
	add.w	#348,d0
	move.w	d7,d1
	mulu.w	#10,d1
	add.w	TopEdge,d1
	add.w	#12,d1
	GFX	Move
	lea	Padded,a0
	moveq	#33,d0
.copy:	move.b	(a3)+,d1
	beq	.pad
	move.b	d1,(a0)+
	dbra	d0,.copy
	bra	.full
.pad:	move.b	#' ',(a0)+
	dbra	d0,.pad
.full:	lea	Padded,a0
	moveq	#34,d0
	move.l	Rast,a1
	jsr	Text(a6)
	addq.w	#1,d7
	rts

; ==== What they share. ====
; The screen the test at a4 wants, with a window over all of it that hears the mouse and the keys. d0 is 0, and why is
; said in the menu, if it can't be had.
Open:	move.l	t_Mode(a4),d0
	move.l	d0,OpenMode
	GFX	ModeNotAvailable
	tst.l	d0
	bne	.no
	moveq	#0,d0
	move.w	t_Wide(a4),d0
	move.l	d0,OpenWide
	move.w	t_High(a4),d0
	move.l	d0,OpenHigh
	move.w	t_Deep(a4),d0
	move.l	d0,OpenDeep
	sub.l	a0,a0
	lea	ScreenTags,a1
	INTUI	OpenScreenTags
	move.l	d0,Screen
	beq	.no
	move.l	d0,OverScreen
	bsr	Colours
	sub.l	a0,a0
	lea	OverTags,a1
	INTUI	OpenWindowTags
	move.l	d0,Over
	beq	.close
	move.l	d0,a0
	move.l	50(a0),Rast
	move.l	Rast,a1
	move.l	Font,a0
	GFX	SetFont
	moveq	#1,d0
	rts
.close:	move.l	Screen,a0
	INTUI	CloseScreen
.no:	bra	NoScreen
NoScreen:
	lea	T_No,a0
	lea	Said,a1
.copy:	move.b	(a0)+,(a1)+
	bne	.copy
	moveq	#0,d0
	rts
; Waits for a click or a key.
Hold:	bsr	Asked
	tst.l	d0
	bne	.end
	move.l	Over,a0
	move.l	86(a0),a0
	EXEC	WaitPort
	bra	Hold
.end:	rts
; Whether there's been one: d0.
Asked:	move.l	d2,-(sp)
	moveq	#0,d2
.next:	move.l	Over,a0
	move.l	86(a0),a0
	EXEC	GetMsg
	tst.l	d0
	beq	.end
	move.l	d0,a1
	cmp.l	#8,20(a1)			; a button let go was pressed for something else
	bne	.is
	tst.b	25(a1)
	bmi	.not
.is:	moveq	#1,d2
.not:	EXEC	ReplyMsg
	bra	.next
.end:	move.l	d2,d0
	move.l	(sp)+,d2
	rts
Shut:	move.l	Over,a0
	INTUI	CloseWindow
	move.l	Screen,a0
	INTUI	CloseScreen
	rts

; The colours: black paper, a white pen, then green to blue across and red down, sixteen by sixteen.
Colours: lea	Palette,a0
	moveq	#1,d1
	move.w	t_Deep(a4),d0
	lsl.w	d0,d1
	move.w	d1,d5
	move.w	d1,(a0)+
	clr.w	(a0)+
	move.l	a0,a2
	moveq	#0,d7
.next:	move.w	d7,d0
	and.w	#15,d0
	mulu.w	#17,d0
	move.w	d7,d1
	lsr.w	#4,d1
	mulu.w	#17,d1
	move.w	#255,d2
	sub.w	d0,d2
	move.b	d1,(a0)
	addq.l	#4,a0
	move.b	d2,(a0)
	addq.l	#4,a0
	move.b	d0,(a0)
	addq.l	#4,a0
	addq.w	#1,d7
	cmp.w	d5,d7
	bne	.next
	clr.l	(a0)
	clr.l	(a2)+
	clr.l	(a2)+
	clr.l	(a2)+
	moveq	#-1,d0
	move.l	d0,(a2)+
	move.l	d0,(a2)+
	move.l	d0,(a2)+
	move.l	Screen,a0
	lea	44(a0),a0
	lea	Palette,a1
	GFX	LoadRGB32
	rts
; The words at a0 in the pen 1 from d0 and d1, with nothing behind them.
Words1:	movem.l	d2/a2,-(sp)
	move.l	a0,a2
	move.l	Rast,a1
	GFX	Move
	move.l	Rast,a1
	moveq	#0,d0
	GFX	SetDrMd
	move.l	Rast,a1
	moveq	#1,d0
	GFX	SetAPen
	move.l	a2,a0
.long:	tst.b	(a0)+
	bne	.long
	move.l	a0,d0
	sub.l	a2,d0
	subq.l	#1,d0
	move.l	a2,a0
	move.l	Rast,a1
	jsr	Text(a6)
	movem.l	(sp)+,d2/a2
	rts

; ==== The tests. ====
; The two that are programs of their own.
Ball:	move.w	$DFF004,d0			; it would have the wrong chips to itself for good
	and.w	#$6000,d0
	cmp.w	#$4000,d0
	bne	NoScreen
	move.l	#T_Ball,d1
	bra	Program
Bench:	move.l	#T_Bench,d1
Program: move.l	#NoTags,d2
	DOS	SystemTagList
	rts

; How many bytes filling needs to work in: a bit for each pixel of the screen. d0, and nothing else is changed.
RasterSize:
	moveq	#0,d0
	move.w	t_Wide(a4),d0
	lsr.w	#3,d0
	mulu.w	t_High(a4),d0
	rts

; Every kind of drawing there is, over the whole of whatever screen.
Drawing: bsr	Open
	tst.l	d0
	beq	.out
	; the squares of colour
	moveq	#0,d7
.sq:	move.l	Rast,a1
	move.w	d7,d0
	GFX	-342			; SetAPen
	move.w	d7,d0
	and.w	#15,d0
	mulu	#8,d0
	add.w	#10,d0
	move.w	d7,d1
	lsr.w	#4,d1
	mulu	#6,d1
	add.w	#16,d1
	move.w	d0,d2
	addq.w	#7,d2
	move.w	d1,d3
	addq.w	#5,d3
	move.l	Rast,a1
	bsr	Box
	GFX	-306
	addq.w	#1,d7
	cmp.w	#256,d7
	bne	.sq
	; text, each way
	moveq	#0,d6
.txt:	move.l	Rast,a1
	move.w	d6,d0
	GFX	-354			; SetDrMd
	move.l	Rast,a1
	moveq	#1,d0
	GFX	-342
	move.l	Rast,a1
	move.w	#200,d0
	GFX	-348			; SetBPen
	move.l	Rast,a1
	move.w	#150,d0
	move.w	d6,d1
	mulu	#9,d1
	add.w	#24,d1
	bsr	At
	GFX	-240
	move.l	Rast,a1
	lea	Words,a0
	move.w	#130,d0				; as many as there's room for
	bsr	At
	lsr.w	#3,d0
	GFX	-60
	addq.w	#1,d6
	cmp.w	#6,d6
	bne	.txt
	move.l	Rast,a1
	moveq	#0,d0
	GFX	-354
	; a fan of lines
	moveq	#0,d6
.fan:	move.l	Rast,a1
	move.w	d6,d0
	add.w	#16,d0
	GFX	-342
	move.l	Rast,a1
	moveq	#12,d0
	move.w	#180,d1
	bsr	At
	GFX	-240
	move.l	Rast,a1
	moveq	#12,d0
	add.w	d6,d0
	add.w	d6,d0
	move.w	#118,d1
	bsr	At
	GFX	-246
	addq.w	#4,d6
	cmp.w	#64,d6
	bls	.fan
	; a dotted one, both kinds
	move.l	Rast,a1
	move.w	#$F0F0,34(a1)
	bset	#0,33(a1)
	move.b	#15,30(a1)
	moveq	#1,d0
	GFX	-342
	move.l	Rast,a1
	moveq	#12,d0
	move.w	#184,d1
	bsr	At
	GFX	-240
	move.l	Rast,a1
	move.w	#140,d0
	move.w	#190,d1
	bsr	At
	GFX	-246
	move.l	Rast,a1
	moveq	#1,d0
	GFX	-354
	move.l	Rast,a1
	moveq	#12,d0
	move.w	#188,d1
	bsr	At
	GFX	-240
	move.l	Rast,a1
	move.w	#140,d0
	move.w	#194,d1
	bsr	At
	GFX	-246
	move.l	Rast,a1
	move.w	#-1,34(a1)
	; curves
	moveq	#4,d6
.cur:	move.l	Rast,a1
	move.w	d6,d0
	mulu	#6,d0
	add.w	#60,d0
	GFX	-342
	move.l	Rast,a1
	move.w	#190,d0
	move.w	#110,d1
	move.w	d6,d2
	move.w	d6,d3
	lsr.w	#1,d3
	bsr	At
	bsr	Swap
	bsr	At
	bsr	Swap
	GFX	-180
	add.w	#4,d6
	cmp.w	#40,d6
	bls	.cur
	; an area with an outline and a pattern
	lea	AreaInfo,a0
	lea	AreaRoom,a1
	moveq	#8,d0
	GFX	-282				; InitArea
	bsr	RasterSize
	moveq	#2,d1
	EXEC	AllocMem
	move.l	d0,Raster
	beq	.end
	move.l	d0,a1
	lea	TmpRas,a0
	bsr	RasterSize
	GFX	-468				; InitTmpRas
	move.l	Rast,a1
	move.l	#AreaInfo,16(a1)
	move.l	#TmpRas,12(a1)
	move.l	#Hatch,8(a1)
	move.b	#2,29(a1)
	bset	#3,33(a1)
	move.b	#1,27(a1)
	move.w	#90,d0
	GFX	-342
	move.l	Rast,a1
	move.w	#250,d0
	GFX	-348
	move.l	Rast,a1
	move.w	#150,d0
	move.w	#180,d1
	bsr	At
	GFX	-252
	move.l	Rast,a1
	move.w	#190,d0
	move.w	#140,d1
	bsr	At
	GFX	-258
	move.l	Rast,a1
	move.w	#230,d0
	move.w	#190,d1
	bsr	At
	GFX	-258
	move.l	Rast,a1
	move.w	#190,d0
	move.w	#165,d1
	bsr	At
	GFX	-258
	move.l	Rast,a1
	GFX	-264
	; a patterned box with an edge
	move.l	Rast,a1
	move.w	#240,d0
	move.w	#90,d1
	move.w	#270,d2
	move.w	#120,d3
	bsr	Box
	GFX	-306
	; and one of it turned over
	move.l	Rast,a1
	moveq	#2,d0
	GFX	-354
	move.l	Rast,a1
	clr.l	8(a1)
	bclr	#3,33(a1)
	move.w	#250,d0
	move.w	#80,d1
	move.w	#280,d2
	move.w	#105,d3
	bsr	Box
	GFX	-306
	move.l	Rast,a1
	moveq	#1,d0
	GFX	-354
	; a flooded ring
	move.l	Rast,a1
	moveq	#1,d0
	GFX	-342
	move.l	Rast,a1
	move.w	#262,d0
	move.w	#155,d1
	moveq	#16,d2
	moveq	#12,d3
	bsr	At
	bsr	Swap
	bsr	At
	bsr	Swap
	GFX	-180
	cmp.w	#1024,t_Wide(a4)			; 3.1's own Flood goes astray on planes wider than this
	bhi	.flooded
	move.l	Rast,a1
	move.w	#77,d0
	GFX	-342
	move.l	Rast,a1
	move.w	#262,d0
	move.w	#155,d1
	moveq	#1,d2
	bsr	At
	GFX	-330
.flooded:
	; pixels from an array
	moveq	#32,d0
	moveq	#24,d1
	bsr	At
	move.w	d0,d6
	move.w	d1,d7
	lea	Pixels,a2
	move.l	a2,a0
	moveq	#0,d1
.py:	moveq	#0,d0
.px:	move.w	d0,d2
	eor.w	d1,d2
	lsl.w	#3,d2
	move.b	d2,(a0)+
	addq.w	#1,d0
	cmp.w	d6,d0
	bne	.px
	addq.w	#1,d1
	cmp.w	d7,d1
	bne	.py
	move.l	Rast,a0
	move.w	#241,d0
	move.w	#176,d1
	bsr	At
	move.w	d0,d2
	add.w	d6,d2
	subq.w	#1,d2
	move.w	d1,d3
	add.w	d7,d3
	subq.w	#1,d3
	moveq	#0,d4
	move.w	d6,d4
	GFX	-1056
	; a copy, and a scroll in the squares
	move.l	Rast,a0
	move.l	Rast,a1
	moveq	#10,d0
	moveq	#16,d1
	move.w	#236,d2
	move.w	#40,d3
	moveq	#50,d4
	moveq	#30,d5
	move.l	#$C0,d6
	bsr	At
	bsr	Swap
	bsr	At
	bsr	Swap
	bsr	Swap2
	bsr	At
	bsr	Swap2
	GFX	-552
	move.l	Rast,a1
	moveq	#5,d0
	moveq	#3,d1
	moveq	#74,d2
	moveq	#64,d3
	move.w	#137,d4
	move.w	#111,d5
	bsr	At
	bsr	Swap
	bsr	At
	bsr	Swap
	bsr	Swap2
	addq.w	#1,d0
	addq.w	#1,d1
	bsr	At
	subq.w	#1,d0
	subq.w	#1,d1
	bsr	Swap2
	GFX	-396
	; 24 bits, if it's there
	move.l	GfxBase,a6
	cmp.w	#43,20(a6)
	blo	.no24
	moveq	#64,d0
	moveq	#16,d1
	bsr	At
	move.w	d0,d6
	move.w	d1,d7
	moveq	#0,d5				; a line at a time
.qy:	lea	Pixels,a0
	moveq	#0,d4
.qx:	move.l	d4,d0
	lsl.l	#8,d0
	divu.w	d6,d0
	move.b	d0,(a0)+
	move.l	d5,d1
	lsl.l	#8,d1
	divu.w	d7,d1
	move.b	d1,(a0)+
	not.b	d1
	move.b	d1,(a0)+
	addq.w	#1,d4
	cmp.w	d6,d4
	bne	.qx
	moveq	#12,d0
	move.w	#198,d1
	bsr	At
	add.w	d5,d1
	move.w	d1,d3
	move.w	d0,d2
	add.w	d6,d2
	subq.w	#1,d2
	move.l	#3072,d4
	move.l	d5,-(sp)
	moveq	#0,d5
	move.l	Rast,a0
	lea	Pixels,a2
	jsr	-1086(a6)
	move.l	(sp)+,d5
	addq.w	#1,d5
	cmp.w	d7,d5
	bne	.qy
.no24:	; what's read back goes to the corner
	move.l	Rast,a1
	move.w	#20,d0
	moveq	#20,d1
	bsr	At
	GFX	-318
	move.l	d0,d7
	move.l	Rast,a1
	GFX	-342
	move.l	Rast,a1
	move.w	#90,d0
	move.w	#200,d1
	move.w	#110,d2
	move.w	#210,d3
	bsr	Box
	GFX	-306
.end:	move.l	Rast,a1
	clr.l	12(a1)
	clr.l	16(a1)
	bsr	Hold
	GFX	-228				; WaitBlit
	move.l	Raster,d0
	beq	.freed
	move.l	d0,a1
	bsr	RasterSize
	EXEC	FreeMem
	clr.l	Raster
.freed:	bsr	Shut
.out:	rts

; The drawing's made for 290 by 216, and this puts a place, d0 and d1, where it is on a screen of the test's size.
At:	mulu.w	t_Wide(a4),d0
	divu.w	#290,d0
	and.l	#$FFFF,d0
	mulu.w	t_High(a4),d1
	divu.w	#216,d1
	and.l	#$FFFF,d1
	rts
; A box's two corners, so that one beside it leaves no gap.
Box:	bsr	At
	bsr	Swap
	addq.w	#1,d0
	addq.w	#1,d1
	bsr	At
	subq.w	#1,d0
	subq.w	#1,d1
Swap:	exg	d0,d2
	exg	d1,d3
	rts
Swap2:	exg	d0,d4
	exg	d1,d5
	rts

; 24-bit colours: red across and green down, with blue changing from square to square.
Chart:	bsr	Open
	tst.l	d0
	beq	.out
	moveq	#0,d6				; the line
.line:	lea	Pixels,a2
	move.l	a2,a3
	moveq	#0,d5
.pixel:	move.l	d5,d0
	lsl.l	#8,d0
	divu.w	t_Wide(a4),d0
	lsl.w	#2,d0				; four squares across, each with all of red
	move.b	d0,(a3)+
	move.l	d6,d1
	lsl.l	#8,d1
	divu.w	t_High(a4),d1
	move.w	d1,d2
	mulu.w	#3,d2				; and three down
	move.b	d2,(a3)+
	lsr.w	#8,d2
	lsr.w	#8,d0
	lsl.w	#2,d2
	add.w	d2,d0
	mulu.w	#23,d0
	move.b	d0,(a3)+
	addq.w	#1,d5
	cmp.w	t_Wide(a4),d5
	bne	.pixel
	move.l	Rast,a0
	moveq	#0,d0
	move.w	d6,d1
	move.w	t_Wide(a4),d2
	subq.w	#1,d2
	move.w	d6,d3
	move.l	#3072,d4
	moveq	#0,d5				; three bytes to a pixel
	GFX	WriteRGBPixels
	addq.w	#1,d6
	cmp.w	t_High(a4),d6
	bne	.line
	bsr	Hold
	bsr	Shut
.out:	rts

; ---- Mandelbrot's set, with a window of choices first: which screen, how many times round, and what works it out. On the
; picture, dragging with the left button marks a part in the screen's own shape, and that's drawn instead.
;
; The numbers: a 68030 has 28 bits after the point; a 68040's or 68060's FPU, 63 in all; a 68060 without one, 24, as it has
; no multiplication to 64 bits; and the DSP3210 floats of 24 bits. The place that's looked at is kept to 60.
WHOLE	EQU	$26666666			; 2.4 from top to bottom
KEPT	EQU	22				; the picture's rows that the words at the bottom cover
j_Columns EQU	0
j_Rows	EQU	4
j_Ring	EQU	8
j_Wide	EQU	12
j_High	EQU	16
j_Most	EQU	20
j_Done	EQU	24
j_Taken	EQU	28
j_SIZE	EQU	64+4096+4096+16384

Set:	move.l	4.w,a0
	move.w	296(a0),d0			; AttnFlags
	lea	T_020,a1
	moveq	#0,d1
	btst	#2,d0
	beq	.not030
	lea	T_030,a1
.not030: btst	#3,d0
	beq	.not040
	lea	T_040,a1
.not040: btst	#7,d0
	beq	.not060
	lea	T_060,a1
	moveq	#2,d1
.not060: btst	#6,d0
	beq	.nofpu
	moveq	#1,d1
.nofpu:	move.w	d1,Engine
	move.l	a1,ByNames
	move.l	a1,ByOne
	bsr	FindDsp
	move.w	d0,HaveDsp
	tst.w	Asking				; the DSP's the first choice where there's one
	bne	.ask
	move.w	#1,Asking
	move.w	d0,SetBy
	bsr	Everything
.ask:	bsr	Options
	tst.l	d0
	beq	.out
	clr.b	Said
	bsr	Show
	tst.l	d0
	bne	.ask
.out:	rts

; Whether there's a DSP3210 where the A5000 has it: d0.
FindDsp: move.w	$DFF004,d0
	and.w	#$6000,d0
	cmp.w	#$4000,d0
	bne	.none
	move.l	$DD005C,d0
	addq.l	#1,d0
	beq	.none
	clr.b	$DD0080
	move.l	$DD005C,d0
	and.w	#$F0,d0
	bne	.none
	moveq	#1,d0
	rts
.none:	moveq	#0,d0
	rts

; All of it: the middle, and how high it is.
Everything:
	move.l	#$F6666666,MiddleX		; -0.6
	move.l	#$66666666,MiddleX+4
	clr.l	MiddleY
	clr.l	MiddleY+4
	move.l	#WHOLE,Height
	move.l	#$66666666,Height+4
	clr.w	Backs
	rts

; The choices. d0 is 1 to draw it, and 0 if the window's closed.
Options: movem.l	d2-d7/a2-a4,-(sp)
	moveq	#0,d7
	clr.l	OptionGadgets
	moveq	#0,d0
	move.w	SetMode,d0
	move.l	d0,ModeActive
	move.w	SetMost,d0
	move.l	d0,MostActive
	move.w	SetBy,d0
	move.l	d0,ByActive
	move.w	Tracing,d0
	move.l	d0,OrderActive
	move.l	#ByNames,ByLabels
	clr.l	ByOff
	tst.w	HaveDsp
	bne	.dsp
	move.l	#ByOne,ByLabels
	moveq	#1,d0
	move.l	d0,ByOff
.dsp:	lea	OptionGadgets,a0
	GAD	CreateContext
	tst.l	d0
	beq	.free
	move.l	d0,a3
	lea	Choices,a4
.make:	lea	New,a1
	movem.w	(a4)+,d0-d5			; kind, left, top, width, height, number
	tst.w	d0
	bmi	.made
	add.w	LeftEdge,d1
	add.w	TopEdge,d2
	movem.w	d1-d4,(a1)
	move.l	(a4)+,8(a1)
	move.l	#Topaz,12(a1)
	move.w	d5,16(a1)
	move.l	(a4)+,18(a1)
	move.l	Visual,22(a1)
	move.l	(a4)+,a2
	ext.l	d0
	move.l	a3,a0
	GAD	CreateGadget
	tst.l	d0
	beq	.free
	move.l	d0,a3
	bra	.make
.made:	move.l	OptionGadgets,OptionFirst
	move.l	MainTop,OptionTop
	move.l	Public,OptionScreen
	sub.l	a0,a0
	lea	OptionTags,a1
	INTUI	OpenWindowTags
	move.l	d0,a3
	tst.l	d0
	beq	.free
	move.l	a3,a0
	sub.l	a1,a1
	GAD	GTRefresh
.wait:	move.l	86(a3),a0
	EXEC	WaitPort
.message: move.l 86(a3),a0
	GAD	GTGetMsg
	tst.l	d0
	beq	.wait
	move.l	d0,a1
	move.l	20(a1),d2
	move.w	24(a1),d3
	move.l	28(a1),a2
	jsr	GTReplyMsg(a6)
	cmp.l	#$200,d2
	beq	.close
	cmp.l	#4,d2
	bne	.notrefresh
	move.l	a3,a0
	GAD	BeginRefresh
	move.l	a3,a0
	moveq	#1,d0
	GAD	EndRefresh
	bra	.message
.notrefresh:
	cmp.l	#$200000,d2
	bne	.notkey
	cmp.b	#27,d3
	beq	.close
	cmp.b	#13,d3
	beq	.draw
	bra	.message
.notkey: cmp.l	#$40,d2
	bne	.message
	move.w	38(a2),d0
	beq	.mode
	subq.w	#1,d0
	beq	.most
	subq.w	#1,d0
	beq	.by
	subq.w	#1,d0
	beq	.draw
	subq.w	#2,d0
	beq	.order
	bsr	Everything
.draw:	moveq	#1,d7
	bra	.close
.mode:	move.w	d3,SetMode
	bra	.message
.most:	move.w	d3,SetMost
	bra	.message
.by:	move.w	d3,SetBy
	bra	.message
.order:	move.w	d3,Tracing
	bra	.message
.close:	move.l	a3,a0
	INTUI	CloseWindow
.free:	move.l	OptionGadgets,a0
	GAD	FreeGadgets
	move.l	d7,d0
	movem.l	(sp)+,d2-d7/a2-a4
	rts

; The picture, and others of parts of it, till it's left. d0 is 0 if the screen can't be had.
Show:	move.w	SetMode,d0
	mulu.w	#10,d0
	lea	Modes,a0
	add.l	d0,a0
	lea	Chosen,a4
	move.l	(a0)+,t_Mode(a4)
	move.l	(a0)+,t_Wide(a4)		; and how high
	move.w	#8,t_Deep(a4)
	move.w	(a0),TwoBytes
	move.l	#$00200018,OverHears		; the mouse as it moves as well
	move.l	#$00031B00,OverIs
	bsr	Open
	move.l	#$00200008,OverHears
	move.l	#$00031900,OverIs
	tst.l	d0
	beq	.out
	bsr	SetPens
	clr.w	InfoOn
	move.w	t_Wide(a4),d0
	mulu.w	t_High(a4),d0
	add.l	d0,d0
	move.l	d0,MapSize
	moveq	#0,d1
	EXEC	AllocMem
	move.l	d0,Map
	clr.l	Job
	tst.w	HaveDsp
	beq	.again
	move.l	#j_SIZE,d0
	move.l	#$10002,d1
	EXEC	AllocMem
	move.l	d0,Job
	bne	.again
	clr.w	SetBy
.again:	bsr	Plan
	clr.w	RowAt
	clr.w	ColAt
	clr.w	Finished
	bsr	InfoHide			; how long the last one took
	bsr	Now
	move.l	d0,Start
	tst.l	Map				; without the memory for it, row by row
	bne	.canmap
	clr.w	Tracing
.canmap: tst.w	Tracing
	beq	.untraced
	bsr	TraceBegin
.untraced:
	tst.w	SetBy
	beq	.work
	bsr	StartDsp
.work:	move.w	RowAt,d0
	cmp.w	t_High(a4),d0
	beq	.done
	lea	ByProcessor(pc),a0
	tst.w	SetBy
	beq	.part
	lea	ByDsp(pc),a0
.part:	tst.w	Tracing
	beq	.inrows
	lea	ByEdges(pc),a0
.inrows:	jsr	(a0)
	bsr	Ears
	tst.l	d0
	beq	.work
	bra	.asked
.done:	move.w	#1,Finished
	bsr	Now
	bsr	Result
	bsr	InfoShow
.rest:	bsr	Ears
	tst.l	d0
	bne	.asked
	move.l	Over,a0
	move.l	86(a0),a0
	EXEC	WaitPort
	bra	.rest
.asked:	bsr	StopDsp
	subq.l	#1,d0
	beq	.again
	move.l	Job,d0
	beq	.nojob
	move.l	d0,a1
	move.l	#j_SIZE,d0
	EXEC	FreeMem
.nojob:	move.l	Map,d0
	beq	.nomap
	move.l	d0,a1
	move.l	MapSize,d0
	EXEC	FreeMem
.nomap:	bsr	Shut
	moveq	#1,d0
.out:	rts

; For 256 colours, the same ones as the others have, in the pens from 2.
SetPens: tst.w	TwoBytes
	bne	.end
	lea	Palette+4+24,a0
	lea	Rainbow,a1
	moveq	#63,d2
.next:	move.w	(a1)+,d0
	moveq	#10,d3
.gun:	move.w	d0,d1
	lsr.w	d3,d1
	and.w	#31,d1
	move.w	d1,d4
	lsl.w	#3,d1
	lsr.w	#2,d4
	or.w	d4,d1
	move.b	d1,(a0)
	addq.l	#4,a0
	subq.w	#5,d3
	bpl	.gun
	dbra	d2,.next
	move.l	Screen,a0
	lea	44(a0),a0
	lea	Palette,a1
	GFX	LoadRGB32
.end:	rts

; The time, in fiftieths of a second: d0.
Now:	move.l	#Stamp,d1
	DOS	DateStamp
	move.l	Stamp+4,d0
	mulu.l	#3000,d0
	add.l	Stamp+8,d0
	rts

; d0 and d1, a number of 64 bits, times d2, and divided by it. d3 is lost.
Times:	mulu.l	d2,d3:d1
	mulu.l	d2,d0
	add.l	d3,d0
	rts
Over64:	divul.l	d2,d3:d0
	divu.l	d2,d3:d1
	rts

; The numbers across and down, for the place that's looked at.
Plan:	move.l	Height,d0
	move.l	Height+4,d1
	moveq	#0,d2
	move.w	t_High(a4),d2
	bsr	Over64
	move.l	d0,Step
	move.l	d1,Step+4
	lea	MiddleX,a0
	lea	Columns,a1
	move.w	t_Wide(a4),d2
	bsr	.line
	lea	MiddleY,a0
	lea	Downs,a1
	move.w	t_High(a4),d2
	bsr	.line
	moveq	#64,d0
	move.w	SetMost,d1
	lsl.l	d1,d0
	move.l	d0,Most
	rts
.line:	move.w	d2,d7
	subq.w	#1,d7
	lsr.w	#1,d2
	move.l	Step,d0
	move.l	Step+4,d1
	bsr	Times
	move.l	(a0),d4
	move.l	4(a0),d5
	sub.l	d1,d5
	subx.l	d0,d4
	move.l	Step,d0
	move.l	Step+4,d1
.next:	move.l	d4,(a1)+
	move.l	d5,(a1)+
	add.l	d1,d5
	addx.l	d0,d4
	dbra	d7,.next
	rts

; ---- The DSP's part. The job's in video RAM, which no processor has a cache of.
StartDsp: move.l Job,a0
	lea	64(a0),a1
	move.l	a1,j_Columns(a0)
	lea	Columns,a2
	move.w	t_Wide(a4),d0
	bsr	.numbers
	move.l	Job,a0
	lea	64+4096(a0),a1
	move.l	a1,j_Rows(a0)
	lea	Downs,a2
	move.w	t_High(a4),d0
	bsr	.numbers
	move.l	Job,a0
	lea	64+8192(a0),a1
	move.l	a1,j_Ring(a0)
	moveq	#0,d0
	move.w	t_Wide(a4),d0
	move.l	d0,j_Wide(a0)
	move.w	t_High(a4),d0
	move.l	d0,j_High(a0)
	move.l	Most,j_Most(a0)
	clr.l	j_Done(a0)
	clr.l	j_Taken(a0)
	tst.w	Tracing
	beq	.whole
	moveq	#1,d0				; a pixel at a time, as they're asked for
	move.l	d0,j_Wide(a0)
	move.l	#$7FFFFFFF,j_High(a0)
	moveq	#-8,d0
	move.l	d0,j_Taken(a0)
	clr.l	Asks
.whole:	clr.b	$DD0080
	move.l	a0,DspJob
	move.l	#DspProgram,0.w			; it begins at the address that's in 0, and clears it
	EXEC	CacheClearU
	move.b	#$81,$DD0080
	rts
.numbers:
	subq.w	#1,d0
.next:	move.l	(a2)+,d1			; to the nearest
	move.l	(a2)+,d2
	add.l	d2,d2
	moveq	#0,d2
	addx.l	d2,d1
	move.l	d1,(a1)+
	dbra	d0,.next
	rts
StopDsp: tst.w	HaveDsp
	beq	.end
	clr.b	$DD0080
.end:	rts
; Another row, if it has one ready.
ByDsp:	move.l	Job,a2
	move.w	RowAt,d1
	cmp.w	j_Done+2(a2),d1
	beq	.end
	move.w	d1,d0
	and.w	#7,d0
	moveq	#11,d2
	lsl.w	d2,d0
	move.l	j_Ring(a2),a0
	add.w	d0,a0
	moveq	#0,d0
	move.w	t_Wide(a4),d2
	bsr	Put
	addq.w	#1,RowAt
	move.l	Job,a2
	moveq	#0,d0
	move.w	RowAt,d0
	move.l	d0,j_Taken(a2)
.end:	rts

; ---- The processor's: some pixels more of the row, so that the mouse needn't wait for long.
ByProcessor:
	moveq	#32,d2
	cmp.l	#512,Most
	bls	.few
	moveq	#8,d2
.few:	move.w	t_Wide(a4),d0
	sub.w	ColAt,d0
	cmp.w	d2,d0
	bhs	.enough
	move.w	d0,d2
.enough: move.w	d2,Doing
	move.w	d2,ToDo
	lea	Counts,a3
	lea	Columns,a2
	move.w	ColAt,d0
	lea	(a2,d0.w*8),a2
	lea	Downs,a1
	move.w	RowAt,d0
	lea	(a1,d0.w*8),a1
	move.w	Engine,d0
	beq	.whole
	subq.w	#1,d0
	beq	.fpu
	bsr	Halves
	bra	.put
.whole:	bsr	Fixed
	bra	.put
.fpu:	bsr	Floats
.put:	lea	Counts,a0
	move.w	ColAt,d0
	move.w	RowAt,d1
	move.w	Doing,d2
	bsr	Put
	move.w	Doing,d0
	add.w	ColAt,d0
	cmp.w	t_Wide(a4),d0
	bne	.same
	addq.w	#1,RowAt
	moveq	#0,d0
.same:	move.w	d0,ColAt
	rts

; For the 68030: x and y in d0 and d1 with 28 bits after the point, their squares of 64 bits with 56.
Fixed:	move.l	(a1),a1
.pixel:	move.l	(a2),a0
	addq.l	#8,a2
	moveq	#0,d0
	moveq	#0,d1
	move.w	Most+2,d7
	subq.w	#1,d7
.round:	move.l	d0,d2
	muls.l	d2,d3:d2
	move.l	d1,d4
	muls.l	d4,d5:d4
	move.l	d3,d6
	add.l	d5,d6
	cmp.l	#4<<24,d6
	bhi	.away
	muls.l	d0,d6:d1			; twice x times y, and its own
	lsl.l	#5,d6
	rol.l	#5,d1
	and.l	#31,d1
	or.l	d6,d1
	add.l	a1,d1
	sub.l	d4,d2				; the squares' difference, and its own
	subx.l	d5,d3
	lsl.l	#4,d3
	rol.l	#4,d2
	and.l	#15,d2
	or.l	d3,d2
	add.l	a0,d2
	move.l	d2,d0
	dbra	d7,.round
.away:	move.w	Most+2,d0			; how many times it went round: all of them if it never went away
	subq.w	#1,d0
	sub.w	d7,d0
	move.w	d0,(a3)+
	subq.w	#1,ToDo
	bne	.pixel
	rts

; For a 68060 with no FPU: products by halves, from the numbers without their signs.
Halves:	move.l	(a1),a1
.pixel:	move.l	(a2),a0
	addq.l	#8,a2
	moveq	#0,d0
	moveq	#0,d1
	move.w	Most+2,d7
	subq.w	#1,d7
.round:	move.l	d0,d2
	bpl	.xplus
	neg.l	d2
.xplus:	move.l	d1,d3
	bpl	.yplus
	neg.l	d3
.yplus:	move.l	d2,d4
	swap	d4
	move.w	d4,d5
	mulu.w	d2,d5
	mulu.w	d4,d4
	lsr.l	#8,d5
	lsr.l	#7,d5
	add.l	d5,d4				; x squared, with 24 bits after the point
	move.l	d3,d6
	swap	d6
	move.w	d6,d5
	mulu.w	d3,d5
	mulu.w	d6,d6
	lsr.l	#8,d5
	lsr.l	#7,d5
	add.l	d5,d6
	move.l	d4,d5
	add.l	d6,d5
	cmp.l	#4<<24,d5
	bhi	.away
	sub.l	d6,d4
	lsl.l	#4,d4
	add.l	a0,d4				; the new x
	move.l	d2,d5
	swap	d5
	mulu.w	d3,d5
	move.l	d3,d6
	swap	d6
	mulu.w	d2,d6
	add.l	d6,d5
	clr.w	d5
	swap	d5
	swap	d2
	swap	d3
	mulu.w	d3,d2
	add.l	d5,d2
	eor.l	d0,d1
	bpl	.plus
	neg.l	d2
.plus:	lsl.l	#5,d2
	add.l	a1,d2
	move.l	d2,d1
	move.l	d4,d0
	dbra	d7,.round
.away:	move.w	Most+2,d0
	subq.w	#1,d0
	sub.w	d7,d0
	move.w	d0,(a3)+
	subq.w	#1,ToDo
	bne	.pixel
	rts

; For the FPU of a 68040 or 68060.
	MACHINE	68882
Floats:	fmove.l	(a1)+,fp7
	fmul.s	Float28,fp7
	move.l	(a1),d0
	lsr.l	#1,d0
	fmove.l	d0,fp0
	fmul.s	Float59,fp0
	fadd.x	fp0,fp7				; its own y
	fmove.s	Float4,fp5
.pixel:	fmove.l	(a2)+,fp6
	fmul.s	Float28,fp6
	move.l	(a2)+,d0
	lsr.l	#1,d0
	fmove.l	d0,fp0
	fmul.s	Float59,fp0
	fadd.x	fp0,fp6				; and x
	fmove.w	#0,fp0
	fmove.x	fp0,fp1
	move.w	Most+2,d7
	subq.w	#1,d7
.round:	fmove.x	fp0,fp2
	fmul.x	fp2,fp2
	fmove.x	fp1,fp3
	fmul.x	fp3,fp3
	fmove.x	fp2,fp4
	fadd.x	fp3,fp4
	fmul.x	fp0,fp1
	fcmp.x	fp5,fp4
	fbgt	.away
	fadd.x	fp1,fp1
	fsub.x	fp3,fp2
	fadd.x	fp7,fp1
	fadd.x	fp6,fp2
	fmove.x	fp2,fp0
	dbra	d7,.round
.away:	move.w	Most+2,d0
	subq.w	#1,d0
	sub.w	d7,d0
	move.w	d0,(a3)+
	subq.w	#1,ToDo
	bne	.pixel
	rts

	MACHINE	68030
; ---- The same by its edges, as Fractint could: from the first pixel that isn't known, round the edge of all that has its
; count with the outside on the left, working out only what that touches; then round again, filling to the right. Bands of
; colour that go right round the set are no trouble, as they're all cut at its tip, where they're thinner than a pixel.
; A pixel in every 16 by 16 is worked out first, and if one inside an edge is different, there's an island: then all inside
; that edge is worked out. A smaller one can be painted over: under 1 pixel in 100, and a finer grid finds few more.
;
; Map has a word for each pixel: its count, or UNKNOWN, or EARLY and the count for those that were first, till they're met.
UNKNOWN	EQU	$4000
EARLY	EQU	$8000
TraceBegin:
	move.l	Map,a0
	move.l	MapSize,d0
	lsr.l	#2,d0
	move.l	#(UNKNOWN<<16)|UNKNOWN,d1
.clear:	move.l	d1,(a0)+
	subq.l	#1,d0
	bne	.clear
	clr.w	Phase
	move.l	#(8<<16)|8,ScanX
	bsr	Reach				; and the picture before is taken away
	beq	.end
	move.l	Chunky,a0
	move.w	t_High(a4),d1
	subq.w	#1,d1
.row:	move.l	a0,a1
	move.w	t_Wide(a4),d0
	lsr.w	#2,d0
	tst.w	TwoBytes
	beq	.one
	add.w	d0,d0
.one:	subq.w	#1,d0
.four:	clr.l	(a1)+
	dbra	d0,.four
	add.l	Chunky+4,a0
	dbra	d1,.row
	bra	Leave
.end:	rts
; The screen's pixels, till Leave: Z if they can't be had.
Reach:	move.l	Rast,a0
	move.l	4(a0),a0
	lea	Chunky,a1
	GFX	LockChunky
	tst.l	d0
	rts
Leave:	move.l	Rast,a0
	move.l	4(a0),a0
	GFX	UnlockChunky
	rts

; Some more of it, so that the mouse needn't wait for long.
ByEdges: bsr	Reach
	beq	.end
	move.w	#400,TraceLeft
.step:	move.w	Phase,d0
	move.w	.ways(pc,d0.w*2),d0
	jsr	.ways(pc,d0.w)
	move.w	RowAt,d0
	cmp.w	t_High(a4),d0
	beq	.done
	subq.w	#1,TraceLeft
	bgt	.step
	bra	Leave
.ways:	dc.w	Grid-.ways,Look-.ways,Walk-.ways,Walk-.ways,Walk-.ways
.done:	bsr	Leave
	; What the words at the bottom will cover is kept, by putting those rows once more.
	move.w	t_High(a4),d1
	sub.w	#KEPT,d1
.under:	move.w	d1,-(sp)
	moveq	#0,d0
	move.w	d1,d0
	mulu.w	t_Wide(a4),d0
	move.l	Map,a0
	lea	(a0,d0.l*2),a0
	moveq	#0,d0
	move.w	t_Wide(a4),d2
	bsr	Put
	move.w	(sp)+,d1
	addq.w	#1,d1
	cmp.w	t_High(a4),d1
	bne	.under
.end:	rts

; The ones that are first: another.
Grid:	movem.w	ScanX,d0-d1
	bsr	Work
	move.w	d0,d4
	movem.w	ScanX,d0-d1
	bsr	Place
	or.w	#EARLY,d4
	move.w	d4,(a0)
	add.w	#16,d0
	cmp.w	t_Wide(a4),d0
	blo	.on
	moveq	#8,d0
	add.w	#16,d1
	cmp.w	t_High(a4),d1
	blo	.on
	move.w	#1,Phase
	moveq	#0,d0
	moveq	#0,d1
.on:	movem.w	d0-d1,ScanX
	rts
; The next that isn't known, on this row.
Look:	movem.w	ScanX,d0-d1
	bsr	Place
	move.w	t_Wide(a4),d2
	sub.w	d0,d2
	subq.w	#1,d2
.next:	move.w	(a0)+,d3
	and.w	#UNKNOWN|EARLY,d3
	dbne	d2,.next
	bne	.found
	clr.w	ScanX
	addq.w	#1,d1
	move.w	d1,ScanY
	cmp.w	t_High(a4),d1
	bne	.end
	move.w	d1,RowAt			; that's all
.end:	rts
.found:	move.w	t_Wide(a4),d0
	subq.w	#1,d0
	sub.w	d2,d0
	movem.w	d0-d1,ScanX
	movem.w	d0-d1,AtX
	bsr	Value
	move.w	d0,Colour
	clr.w	Island
	clr.l	Steps
	moveq	#2,d0
Begin:	move.w	d0,Phase
	clr.w	Way
	move.w	#-1,FirstWay
	rts

; A step round the edge: 2, to find it; 3, to look for islands inside; 4, to fill it.
Walk:	cmp.w	#2,Phase
	beq	.turn
	bsr	Inside
.turn:	moveq	#3,d7				; left first, then on, right, and back
	move.w	Way,d6
	subq.w	#1,d6
.try:	and.w	#3,d6
	movem.w	AtX,d0-d1
	lea	.moves(pc),a0
	add.w	(a0,d6.w*4),d0
	add.w	2(a0,d6.w*4),d1
	cmp.w	t_Wide(a4),d0			; less than 0 is more than that, too
	bhs	.not
	cmp.w	t_High(a4),d1
	bhs	.not
	movem.w	d0-d1/d6-d7,-(sp)
	bsr	Value
	move.w	d0,d2
	movem.w	(sp)+,d0-d1/d6-d7
	cmp.w	Colour,d2
	beq	.go
.not:	addq.w	#1,d6
	dbra	d7,.try
.look:	move.w	#1,Phase			; it's alone
	rts
.go:	move.l	AtX,d2
	cmp.l	ScanX,d2
	bne	.on
	cmp.w	FirstWay,d6			; it's as it was when it began
	beq	.round
	tst.w	FirstWay
	bpl	.on
	move.w	d6,FirstWay
.on:	movem.w	d0-d1,AtX
	move.w	d6,Way
	addq.l	#1,Steps
	move.l	MapSize,d0			; no edge is as long as this
	lsl.l	#3,d0
	cmp.l	Steps,d0
	blo	.look
	rts
.round:	move.w	Phase,d0
	addq.w	#1,d0
	cmp.w	#5,d0
	beq	.look
	bra	Begin
.moves:	dc.w	1,0,0,1,-1,0,0,-1

; What's to the right of here inside the edge, as far as what's known: looked at, or filled.
Inside:	movem.w	AtX,d0-d1
	addq.w	#1,d0
	bsr	Place
	move.w	t_Wide(a4),d2
	sub.w	d0,d2
	beq	.end
	move.w	Colour,d4
	cmp.w	#4,Phase
	beq	.fill
	move.w	d4,d5
	or.w	#EARLY,d5
.next:	move.w	(a0)+,d3
	cmp.w	#UNKNOWN,d3
	beq	.same
	tst.w	d3
	bpl	.end
	cmp.w	d5,d3
	beq	.same
	move.w	#1,Island
	rts
.same:	subq.w	#1,d2
	bne	.next
.end:	rts
.fill:	tst.w	Island
	bne	.work
	move.w	d2,d5
	move.l	a0,a2
.count:	move.w	(a0),d3
	and.w	#UNKNOWN|EARLY,d3
	beq	.counted
	move.w	d4,(a0)+
	subq.w	#1,d5
	bne	.count
.counted: sub.w	d5,d2				; so many
	beq	.end
	bsr	Pixel
	move.w	d3,d5
	subq.w	#1,d2
	tst.w	TwoBytes
	bne	.words
.byte:	move.b	d5,(a1)+
	dbra	d2,.byte
	rts
.words:	move.w	d5,(a1)+
	dbra	d2,.words
	rts
.work:	move.w	(a0),d3				; there's an island: all of them
	and.w	#UNKNOWN|EARLY,d3
	beq	.end
	movem.w	d0-d2,-(sp)
	bsr	Value
	movem.w	(sp)+,d0-d2
	addq.w	#1,d0
	bsr	Place
	subq.w	#1,d2
	bne	.work
	rts

; Where the pixel d0 across and d1 down is in Map: a0. d3 is lost.
Place:	move.w	d1,d3
	mulu.w	t_Wide(a4),d3
	move.l	Map,a0
	lea	(a0,d3.l*2),a0
	lea	(a0,d0.w*2),a0
	rts
; And on the screen: a1; with the count d4 as what's there for it: d3.
Pixel:	move.w	d1,d3
	mulu.w	Chunky+6,d3
	move.l	Chunky,a1
	add.l	d3,a1
	add.w	d0,a1
	move.w	d4,d3
	tst.w	TwoBytes
	beq	.pen
	add.w	d0,a1
	cmp.w	Most+2,d3
	beq	.black
	and.w	#63,d3
	lea	Rainbow,a3
	move.w	(a3,d3.w*2),d3
	rts
.pen:	cmp.w	Most+2,d3
	beq	.black
	and.w	#63,d3
	addq.w	#2,d3
	rts
.black:	moveq	#0,d3
	rts

; The count of the pixel d0 across and d1 down: d0. If it's not on the screen yet, it is now. The rest are lost.
Value:	bsr	Place
	move.w	(a0),d4
	move.w	d4,d3
	and.w	#UNKNOWN|EARLY,d3
	beq	.known
	bpl	.new
	and.w	#$7FFF,d4
	bra	.show
.new:	movem.w	d0-d1,-(sp)
	bsr	Work
	move.w	d0,d4
	movem.w	(sp)+,d0-d1
	bsr	Place
.show:	move.w	d4,(a0)
	bsr	Pixel
	tst.w	TwoBytes
	beq	.byte
	move.w	d3,(a1)
.known:	move.w	d4,d0
	rts
.byte:	move.b	d3,(a1)
	move.w	d4,d0
	rts

; It worked out: d0.
Work:	move.w	#8,d2
	cmp.l	#512,Most
	bls	.few
	moveq	#32,d2
.few:	sub.w	d2,TraceLeft
	lea	Columns,a2
	lea	(a2,d0.w*8),a2
	lea	Downs,a1
	lea	(a1,d1.w*8),a1
	tst.w	SetBy
	bne	.dsp
	move.w	#1,ToDo
	lea	Counts,a3
	move.w	Engine,d0
	beq	.whole
	subq.w	#1,d0
	beq	.fpu
	bsr	Halves
	bra	.have
.whole:	bsr	Fixed
	bra	.have
.fpu:	bsr	Floats
.have:	move.w	Counts,d0
	rts
.dsp:	move.l	Job,a0
	moveq	#0,d2
	move.l	(a2)+,d0			; to the nearest
	move.l	(a2),d1
	add.l	d1,d1
	addx.l	d2,d0
	move.l	d0,64(a0)
	move.l	(a1)+,d0
	move.l	(a1),d1
	add.l	d1,d1
	addx.l	d2,d0
	move.l	Asks,d3
	move.l	d3,d1
	and.w	#1023,d1
	move.l	d0,64+4096(a0,d1.w*4)
	move.l	d3,d0
	subq.l	#7,d0
	move.l	d0,j_Taken(a0)			; now
	and.w	#7,d1
	moveq	#11,d0
	lsl.w	d0,d1
	addq.l	#1,d3
	move.l	d3,Asks
.wait:	cmp.l	j_Done(a0),d3
	bne	.wait
	move.l	j_Ring(a0),a1
	move.w	(a1,d1.w),d0
	rts

; ---- Onto the screen: d2 counts from a0, as colours, from d0 across and d1 down.
Put:	movem.l	d0-d2,-(sp)
	lea	Pixels,a1
	lea	Rainbow,a2
	move.w	Most+2,d4
	subq.w	#1,d2
	tst.w	TwoBytes
	beq	.pens
.next:	move.w	(a0)+,d3
	cmp.w	d4,d3
	bne	.gone
	clr.w	(a1)+
	dbra	d2,.next
	bra	.ready
.gone:	and.w	#63,d3
	move.w	(a2,d3.w*2),(a1)+
	dbra	d2,.next
	bra	.ready
.pens:	move.w	(a0)+,d3
	cmp.w	d4,d3
	bne	.pen
	clr.b	(a1)+
	dbra	d2,.pens
	bra	.ready
.pen:	and.w	#63,d3
	addq.w	#2,d3
	move.b	d3,(a1)+
	dbra	d2,.pens
.ready:	movem.l	(sp)+,d0-d2
	; What the words will cover is kept.
	move.w	t_High(a4),d3
	sub.w	#KEPT,d3
	move.w	d1,d4
	sub.w	d3,d4
	bmi	.high
	mulu.w	#2048,d4
	lea	Under,a1
	add.l	d4,a1
	moveq	#0,d3
	move.w	d0,d3
	move.w	d2,d4
	tst.w	TwoBytes
	beq	.one
	add.l	d3,d3
	add.w	d4,d4
.one:	add.l	d3,a1
	lea	Pixels,a0
	subq.w	#1,d4
.keep:	move.b	(a0)+,(a1)+
	dbra	d4,.keep
.high:	add.w	d0,d2
	subq.w	#1,d2
	move.w	d1,d3
	lea	Pixels,a2
; What's at a2, 2048 bytes to a row, to the box in d0 to d3.
PutBox:	move.l	Rast,a0
	move.l	#2048,d4
	tst.w	TwoBytes
	beq	.pens
	moveq	#2,d5
	GFX	WriteRGBPixels
	rts
.pens:	GFX	WriteChunkyPixels
	rts

; ---- The words at the bottom.
; How long it took, to the time in d0.
Result:	sub.l	Start,d0
	bpl	.day
	add.l	#4320000,d0			; past midnight
.day:	moveq	#50,d1
	divul.l	d1,d1:d0
	add.w	d1,d1
	move.l	d1,-(sp)
	move.l	d0,-(sp)
	move.l	Most,-(sp)
	move.l	ByNames,a0
	tst.w	SetBy
	beq	.by
	lea	T_Dsp,a0
.by:	move.l	a0,-(sp)
	move.l	sp,a1
	lea	T_Took,a0
	lea	Took,a3
	move.l	a2,-(sp)
	lea	.put(pc),a2
	EXEC	RawDoFmt
	move.l	(sp)+,a2
	lea	16(sp),sp
	rts
.put:	move.b	d0,(a3)+
	rts
InfoShow:
	lea	T_Keys,a0
InfoSay: move.l	a0,-(sp)
	move.w	#1,InfoOn
	move.l	Rast,a1
	moveq	#0,d0
	GFX	SetAPen
	move.l	Rast,a1
	moveq	#1,d0
	GFX	SetDrMd
	move.l	Rast,a1
	moveq	#0,d0
	moveq	#0,d1
	move.w	t_High(a4),d1
	move.w	#319,d2
	move.w	d1,d3
	subq.w	#1,d3
	sub.w	#KEPT,d1
	GFX	RectFill
	lea	Took,a0
	moveq	#4,d0
	move.w	t_High(a4),d1
	sub.w	#13,d1
	bsr	Words1
	move.l	(sp)+,a0
	moveq	#4,d0
	move.w	t_High(a4),d1
	subq.w	#4,d1
	bra	Words1
; Away with them.
InfoHide: tst.w	InfoOn
	beq	.end
	clr.w	InfoOn
	moveq	#0,d0
	move.w	t_High(a4),d1
	move.w	d1,d3
	sub.w	#KEPT,d1
	subq.w	#1,d3
	move.w	t_Wide(a4),d2
	subq.w	#1,d2
	lea	Under,a2
	bra	PutBox
.end:	rts

; ---- The mouse and the keys. d0 is 0 to go on, 1 for a new picture, and 2 to leave.
Ears:	bsr	Heard
	tst.l	d0
	beq	.end
	cmp.l	#$200000,d2
	beq	.key
	cmp.l	#8,d2
	bne	Ears
	cmp.b	#$68,d3
	beq	.drag
	cmp.b	#$69,d3
	bne	Ears
	bsr	Back				; the right button: out again, and in the end away
	tst.l	d0
	bne	.end
.leave:	moveq	#2,d0
.end:	rts
.drag:	bsr	Drag
	tst.l	d0
	beq	Ears
	rts
.key:	cmp.b	#27,d3
	beq	.leave
	cmp.b	#8,d3
	beq	.back
	cmp.b	#'+',d3
	beq	.more
	cmp.b	#'=',d3
	beq	.more
	cmp.b	#'-',d3
	beq	.fewer
	or.b	#$20,d3
	cmp.b	#'q',d3
	beq	.leave
	cmp.b	#'t',d3
	beq	.trace
	cmp.b	#'d',d3
	bne	Ears
	tst.l	Job				; the DSP or the processor
	beq	Ears
	eor.w	#1,SetBy
	bra	.new
.trace:	eor.w	#1,Tracing
	bra	.new
.back:	bsr	Back
	tst.l	d0
	beq	Ears
	rts
.more:	cmp.w	#6,SetMost
	beq	Ears
	addq.w	#1,SetMost
	bra	.new
.fewer:	tst.w	SetMost
	beq	Ears
	subq.w	#1,SetMost
.new:	moveq	#1,d0
	rts

; The next message: d2 is its class, d3 its code, and the mouse's place is kept. d0 is 0 if there's none.
Heard:	move.l	Over,a0
	move.l	86(a0),a0
	EXEC	GetMsg
	tst.l	d0
	beq	.end
	move.l	d0,a1
	move.l	20(a1),d2
	move.w	24(a1),d3
	move.l	32(a1),MouseAt
	EXEC	ReplyMsg
	moveq	#1,d0
.end:	rts

; Back to the picture before: d0 is 0 if there's none.
Back:	moveq	#0,d0
	move.w	Backs,d0
	beq	.end
	subq.w	#1,d0
	move.w	d0,Backs
	bsr	BackAt
	lea	MiddleX,a1
	moveq	#5,d0
.copy:	move.l	(a0)+,(a1)+
	dbra	d0,.copy
	moveq	#1,d0
.end:	rts
BackAt:	mulu.w	#24,d0
	lea	Befores,a0
	add.l	d0,a0
	rts

; The left button's down. A box in the screen's shape follows the mouse from here, till it's let go: d0 is 1 for a new
; place, and 0 if there's none, for the box was too small, or was given up with the right button. No more of a small one
; than a click, that shows the words or takes them away.
Drag:	bsr	Now
	move.l	d0,DragStart
	move.l	MouseAt,DragFrom
	move.w	InfoOn,DragInfo
	bsr	InfoHide
	clr.w	BoxWide
	clr.l	-(sp)
.wait:	move.l	Over,a0
	move.l	86(a0),a0
	EXEC	WaitPort
	moveq	#0,d5				; one box for all that's waiting
.next:	bsr	Heard
	tst.l	d0
	beq	.all
	moveq	#1,d5
	cmp.l	#8,d2
	bne	.next
	cmp.b	#$E8,d3
	beq	.up
	cmp.b	#$69,d3
	bne	.next
	bsr	Box2				; given up
	clr.w	BoxWide
	bra	.over
.all:	tst.w	d5
	beq	.wait
	movem.l	BoxLeft,d0-d1
	movem.l	d0-d1,-(sp)
	bsr	Shape
	movem.l	BoxLeft,d0-d1
	cmp.l	(sp),d0
	bne	.moved
	cmp.l	4(sp),d1
	beq	.same
.moved:	movem.l	d0-d1,BoxNext			; the old one off, and the new one on
	movem.l	(sp),d0-d1
	movem.l	d0-d1,BoxLeft
	bsr	Box2
	movem.l	BoxNext,d0-d1
	movem.l	d0-d1,BoxLeft
	bsr	Box2
.same:	addq.l	#8,sp
	bra	.wait
.up:	bsr	Box2
	cmp.w	#4,BoxWide
	blo	.click
	bsr	Closer
	tst.l	d0
	beq	.near
	move.l	d0,(sp)
	bra	.over
.near:	tst.w	Finished
	beq	.beep
	lea	T_Near,a0
	bsr	InfoSay
	bra	.over
.beep:	move.l	Screen,a0			; which lights the pen 0, and so not with the words
	INTUI	-96				; DisplayBeep
	bra	.over
.click:	tst.w	Finished
	beq	.over
	tst.w	DragInfo
	bne	.over
	bsr	InfoShow
.over:	bsr	Now				; the wait isn't the drawing's
	sub.l	DragStart,d0
	add.l	d0,Start
	move.l	(sp)+,d0
	rts

; The box from where it began to the mouse.
Shape:	move.w	t_Wide(a4),d4
	move.w	t_High(a4),d5
	move.w	DragFrom,d0
	move.w	MouseAt,d2
	moveq	#0,d6
	sub.w	d0,d2
	bpl	.right
	neg.w	d2
	moveq	#1,d6
.right:	move.w	DragFrom+2,d1
	move.w	MouseAt+2,d3
	moveq	#0,d7
	sub.w	d1,d3
	bpl	.down
	neg.w	d3
	moveq	#1,d7
.down:	mulu.w	d4,d3				; as wide as the further of the two needs
	divu.w	d5,d3
	cmp.w	d3,d2
	bhs	.wide
	move.w	d3,d2
.wide:	move.w	d0,d3				; but no more than there's room for
	tst.w	d6
	bne	.left
	move.w	d4,d3
	subq.w	#1,d3
	sub.w	d0,d3
.left:	cmp.w	d3,d2
	bls	.fits
	move.w	d3,d2
.fits:	move.w	d1,d3
	tst.w	d7
	bne	.up
	move.w	d5,d3
	subq.w	#1,d3
	sub.w	d1,d3
.up:	mulu.w	d4,d3
	divu.w	d5,d3
	cmp.w	d3,d2
	bls	.fits2
	move.w	d3,d2
.fits2:	move.w	d2,d3
	mulu.w	d5,d3
	divu.w	d4,d3
	tst.w	d6
	beq	.x
	sub.w	d2,d0
.x:	tst.w	d7
	beq	.y
	sub.w	d3,d1
.y:	movem.w	d0-d3,BoxLeft
	rts

; Its edges, each pixel turned to its opposite: twice, and there's no trace of it.
Box2:	cmp.w	#2,BoxWide
	blo	.end
	cmp.w	#2,BoxHigh
	blo	.end
	move.l	Rast,a1
	moveq	#2,d0
	GFX	SetDrMd
	move.w	BoxLeft,d0
	move.w	BoxTop,d1
	move.w	d0,d2
	add.w	BoxWide,d2
	move.w	d1,d3
	bsr	.fill
	move.w	BoxLeft,d0
	move.w	BoxTop,d1
	add.w	BoxHigh,d1
	move.w	d0,d2
	add.w	BoxWide,d2
	move.w	d1,d3
	bsr	.fill
	move.w	BoxLeft,d0
	bsr	.side
	move.w	BoxLeft,d0
	add.w	BoxWide,d0
.side:	move.w	d0,d2
	move.w	BoxTop,d1
	move.w	d1,d3
	addq.w	#1,d1
	add.w	BoxHigh,d3
	subq.w	#1,d3
.fill:	move.l	Rast,a1
	GFX	RectFill
.end:	rts

; To the place in the box: d0 is 0 if that's nearer than the numbers can go.
Closer:	move.l	Step,d0
	move.l	Step+4,d1
	moveq	#0,d2
	move.w	BoxWide,d2
	bsr	Times
	move.w	t_Wide(a4),d2
	bsr	Over64
	move.l	d0,NextStep
	move.l	d1,NextStep+4
	moveq	#64,d2				; pixels this far apart, or more, in 2^-28
	tst.w	SetBy
	bne	.least
	cmp.w	#1,Engine
	beq	.fpu
	bhi	.least
	moveq	#4,d2
.least:	cmp.l	d2,d0
	blo	.no
	bra	.can
.fpu:	tst.l	d0
	bne	.can
	cmp.l	#1024,d1
	blo	.no
.can:	move.w	Backs,d0
	cmp.w	#64,d0
	beq	.no
	addq.w	#1,Backs
	bsr	BackAt
	lea	MiddleX,a1
	moveq	#5,d0
.copy:	move.l	(a1)+,(a0)+
	dbra	d0,.copy
	move.w	BoxLeft,d2
	move.w	BoxWide,d4
	move.w	t_Wide(a4),d5
	lea	MiddleX,a0
	bsr	.move
	move.w	BoxTop,d2
	move.w	BoxHigh,d4
	move.w	t_High(a4),d5
	lea	MiddleY,a0
	bsr	.move
	move.l	NextStep,d0
	move.l	NextStep+4,d1
	moveq	#0,d2
	move.w	t_High(a4),d2
	bsr	Times
	move.l	d0,Height
	move.l	d1,Height+4
	moveq	#1,d0
	rts
.no:	moveq	#0,d0
	rts
; Its middle's as far from the screen's as half of twice its left and its width, less the screen's.
.move:	ext.l	d2
	ext.l	d4
	ext.l	d5
	add.l	d2,d2
	add.l	d4,d2
	sub.l	d5,d2
	move.l	d2,d6
	bpl	.plus
	neg.l	d2
.plus:	move.l	Step,d0
	move.l	Step+4,d1
	bsr	Times
	lsr.l	#1,d0
	roxr.l	#1,d1
	tst.l	d6
	bpl	.add
	neg.l	d1
	negx.l	d0
.add:	add.l	d1,4(a0)
	move.l	(a0),d1
	addx.l	d0,d1
	move.l	d1,(a0)
	rts

Rainbow:
	dc.w	$0008,$0408,$0C08,$1009,$1809,$1C2A,$242A,$284A
	dc.w	$306B,$348B,$3CAC,$44CC,$48EC,$510D,$552D,$5D6E
	dc.w	$618E,$69CE,$6E0F,$764F,$7E90,$7E8F,$7EAE,$7EAD
	dc.w	$7ECC,$7ECC,$7EEB,$7EEA,$7F09,$7F08,$7F28,$7F47
	dc.w	$7F46,$7F65,$7F64,$7F84,$7F83,$7FA2,$7FA1,$7FC0
	dc.w	$7FE0,$7FE1,$7FE3,$7BE4,$73E6,$6FE7,$67A9,$638A
	dc.w	$5B4C,$572D,$4EEF,$46B1,$4292,$3A54,$3635,$2DF7
	dc.w	$29D8,$219A,$1D7B,$153D,$111F,$111F,$111F,$111F

; Waves added together straight into the screen's pixels, with how many times a second it was done said afterwards.
Plasma:	bsr	Open
	tst.l	d0
	beq	.out
	; The colours go round, so that no edge shows: black and white are kept for the menu's sake no more than this.
	lea	Palette+4,a0
	moveq	#0,d7
.gun:	moveq	#0,d5
.three:	move.w	d5,d0
	mulu.w	#85,d0
	add.w	d7,d0
	and.w	#255,d0
	lea	Sine(pc),a1
	move.b	(a1,d0.w),d0
	add.b	d0,d0				; nought to 254
	move.b	d0,(a0)
	addq.l	#4,a0
	addq.w	#1,d5
	cmp.w	#3,d5
	bne	.three
	addq.w	#1,d7
	cmp.w	#256,d7
	bne	.gun
	clr.l	(a0)
	move.l	Screen,a0
	lea	44(a0),a0
	lea	Palette,a1
	GFX	LoadRGB32
	move.l	#Began,d1
	DOS	DateStamp
	clr.l	Count
.frame:	move.l	Rast,a0
	move.l	4(a0),a0
	lea	Chunky,a1
	GFX	LockChunky
	tst.l	d0
	beq	.stop
	move.l	Chunky,a0
	lea	Sine(pc),a1
	move.l	Count,d4
	move.w	#239,d7
.row:	; What the row adds: two waves down the screen.
	move.w	d7,d0
	add.w	d4,d0
	and.w	#255,d0
	move.b	(a1,d0.w),d5
	move.w	d7,d0
	add.w	d0,d0
	sub.w	d4,d0
	and.w	#255,d0
	add.b	(a1,d0.w),d5
	add.b	d4,d5
	move.w	d4,d0				; and where two along it begin
	add.w	d4,d0
	add.w	d7,d0
	and.w	#255,d0
	lea	(a1,d0.w),a2
	move.w	d7,d0
	lsr.w	#1,d0
	sub.w	d4,d0
	and.w	#255,d0
	lea	(a1,d0.w),a3
	move.l	a0,a5
	moveq	#79,d6
.four:	move.b	(a2)+,d0
	add.b	(a3),d0
	add.b	d5,d0
	lsl.w	#8,d0
	move.b	(a2)+,d0
	add.b	(a3)+,d0
	add.b	d5,d0
	swap	d0
	move.b	(a2)+,d0
	add.b	(a3),d0
	add.b	d5,d0
	lsl.w	#8,d0
	move.b	(a2)+,d0
	add.b	(a3)+,d0
	add.b	d5,d0
	move.l	d0,(a5)+
	dbra	d6,.four
	add.l	Chunky+4,a0
	dbra	d7,.row
	move.l	Rast,a0
	move.l	4(a0),a0
	GFX	UnlockChunky
	addq.l	#1,Count
	bsr	Asked
	tst.l	d0
	beq	.frame
.stop:	move.l	#Ended,d1
	DOS	DateStamp
	bsr	Shut
	; In fiftieths of a second, whatever the screen's own rate.
	move.l	Ended+4,d0
	sub.l	Began+4,d0
	mulu.l	#3000,d0
	add.l	Ended+8,d0
	sub.l	Began+8,d0
	ble	.out
	move.l	Count,d1
	mulu.l	#500,d1
	divu.l	d0,d1
	divul.l	#10,d2:d1
	move.l	d2,-(sp)
	move.l	d1,-(sp)
	lea	T_Rate,a0
	bsr	Form
	lea	Said,a0
.copy:	move.b	(a3)+,(a0)+
	bne	.copy
.out:	rts

; HAM8, AA's 262,144 colours: each pixel changes one gun of the one before.
Ham:	bsr	Open
	tst.l	d0
	beq	.out
	moveq	#0,d6
.line:	lea	Pixels,a2
	move.l	a2,a3
	moveq	#0,d7
	moveq	#0,d5				; which gun
.pixel:	move.l	d7,d0
	divu.w	#5,d0
	and.w	#63,d0
	tst.w	d5
	bne	.notred
	or.b	#$80,d0
	bra	.put
.notred: cmp.w	#1,d5
	bne	.blue
	move.w	d6,d0
	lsr.w	#2,d0
	or.b	#$C0,d0
	bra	.put
.blue:	neg.w	d0
	add.w	#63,d0
	or.b	#$40,d0
.put:	move.b	d0,(a3)+
	addq.w	#1,d5
	cmp.w	#3,d5
	bne	.gun
	moveq	#0,d5
.gun:	addq.w	#1,d7
	cmp.w	#320,d7
	bne	.pixel
	move.l	Rast,a0
	moveq	#0,d0
	move.w	d6,d1
	move.w	#319,d2
	move.w	d6,d3
	move.l	#320,d4
	GFX	WriteChunkyPixels
	bsr	Asked
	tst.l	d0
	bne	.shut
	addq.w	#1,d6
	cmp.w	#256,d6
	bne	.line
	bsr	Hold
.shut:	bsr	Shut
.out:	rts

; For a genlock: bars and words on the background, which is where the video shows.
Card:	bsr	Open
	tst.l	d0
	beq	.out
	moveq	#0,d7
.bar:	move.l	Rast,a1
	move.w	d7,d0
	lsl.w	#5,d0
	add.w	#17,d0
	GFX	SetAPen
	moveq	#0,d0
	move.w	t_Wide(a4),d0
	divu.w	#14,d0
	move.w	d0,d2
	mulu.w	d7,d0
	add.w	d0,d0
	add.w	d0,d2
	subq.w	#1,d2
	move.w	t_High(a4),d3
	move.w	d3,d1
	lsr.w	#2,d1
	lsr.w	#1,d3
	move.l	Rast,a1
	GFX	RectFill
	addq.w	#1,d7
	cmp.w	#7,d7
	bne	.bar
	lea	T_Card1,a0
	moveq	#16,d0
	moveq	#24,d1
	bsr	Words1
	lea	T_Card2,a0
	moveq	#16,d0
	move.w	t_High(a4),d1
	sub.w	#24,d1
	bsr	Words1
	bsr	Hold
	bsr	Shut
.out:	rts

; ==== The four that go past the system, to the chips. ====
; They open a screen as the others do, so that the monitor's set up and the mouse is heard, and then give the copper a
; list of their own. Closing the screen has the system put its own back.

; A move of the copper's: to a register of 32 bits, and to one of 16, which is on one half of the bus or the other.
CLONG	MACRO
	move.l	#\1,(a0)+
	move.l	\2,(a0)+
	ENDM
CWORD	MACRO
	move.l	#\1,(a0)+
	move.w	\2,(a0)+
	move.w	\2,(a0)+
	ENDM
; It waits for a line.
CWAIT	MACRO
	move.l	#((\1)<<16)|1,(a0)+
	move.l	#$07FF8000,(a0)+
	ENDM

; The screen, and d0 bytes of video memory: Room, with 64 of nothing to begin with for the sprites there aren't, and a0
; the list after them. d0 is 0 if there's no having them.
Own:	move.l	d0,RoomSize
	bsr	Open
	tst.l	d0
	beq	.end
	move.l	RoomSize,d0
	move.l	#$10002,d1
	EXEC	AllocMem
	move.l	d0,Room
	beq	.none
	add.l	#15,d0				; the widest sprites come sixteen bytes at a time
	and.b	#$F0,d0
	move.l	d0,Base
	bsr	BuildWaves
	move.l	Base,a0
	lea	64(a0),a0
	move.l	a0,Copper
	moveq	#1,d0
.end:	rts
.none:	bsr	Shut
	bra	NoScreen
; The copper has the list at Copper from the next frame.
Go:	GFX	WaitTOF
	move.l	Copper,$DFF000+COP1LCX
	GFX	WaitTOF
	rts
Give:	bsr	Shut
	GFX	WaitTOF
	move.l	Room,a1
	move.l	RoomSize,d0
	EXEC	FreeMem
	rts

; How a list begins: d0 is for BPLCON0, d1 for BPLCON3, d2 for BPLCON2, d3 what's left of a row, and d4 and d5 where the
; fetch begins and ends. The window is 640 by 480 on the 31 kHz monitor, from line 40 and pixel 258.
Top:	CLONG	DIWSTRTX,#(40<<16)|258
	CLONG	DIWSTOPX,#(520<<16)|898
	CWORD	DDFSTRT,d4
	CWORD	DDFSTOP,d5
	CWORD	BPLCON1,#0
	CWORD	BPLCON2,d2
	CWORD	BPLCON4,#$0012			; the even sprites' colours are from 16, the odd ones' from 32
	CWORD	BPL1MOD,d3
	CWORD	BPL2MOD,d3
	CWORD	BPLCON3,d1
	CWORD	BPLCON0,d0
	move.l	#SPRPTX,d0
	moveq	#7,d1
.sprite: move.l	d0,(a0)+
	move.l	Base,(a0)+
	addq.l	#4,d0
	dbra	d1,.sprite
	rts
Bottom:	move.l	#$07FF07FD,(a0)+
	move.l	#$07FF87FC,(a0)+
	rts

; 1024 sines to a turn, 32767 the most, by turning a point round.
BuildWaves:
	movem.l	d2-d3,-(sp)
	lea	Waves,a0
	move.l	#(1<<20)-256,d1
	moveq	#0,d0
	move.w	#1023,d3
.next:	move.l	d0,d2
	asr.l	#5,d2
	move.w	d2,(a0)+
	move.l	d1,d2
	muls.l	#402,d2				; 65536 times what a 1024th of a turn is
	swap	d2
	ext.l	d2
	add.l	d2,d0
	move.l	d0,d2
	muls.l	#402,d2
	swap	d2
	ext.l	d2
	sub.l	d2,d1
	dbra	d3,.next
	movem.l	(sp)+,d2-d3
	rts
; d0 is d1 times the sine of the 1024ths of a turn in d0, to the nearest. a0 is lost.
Wave:	lea	Waves,a0
	and.w	#1023,d0
	move.w	(a0,d0.w*2),d0
	muls.w	d1,d0
	add.l	d0,d0
	add.l	#$8000,d0
	swap	d0
	ext.l	d0
	rts

; A ball lit from the upper left, a byte to a pixel, in the bytes at a0: its rows are d0 apart, and its radius is d1.
Sphere:	movem.l	d2-d7/a2-a3,-(sp)
	move.l	d1,d7
	sub.l	d1,d0
	sub.l	d1,d0
	move.l	d0,a3
	move.l	d7,d3
	neg.l	d3				; down
.row:	move.l	d3,d5
	muls.l	d5,d5
	neg.l	d5				; the square of how far it stands out
	move.l	d7,d2
	neg.l	d2				; across
	moveq	#0,d4				; and its root
.pixel:	tst.l	d5
	ble	.out
.up:	move.l	d4,d0
	addq.l	#1,d0
	mulu.w	d0,d0
	cmp.l	d5,d0
	bgt	.down
	addq.l	#1,d4
	bra	.up
.down:	move.l	d4,d0
	mulu.w	d0,d0
	cmp.l	d5,d0
	ble	.root
	subq.l	#1,d4
	bra	.down
.root:	; how much it faces the light, of 256
	move.w	d2,d0
	muls.w	#-115,d0
	move.w	d3,d1
	muls.w	#-128,d1
	add.l	d1,d0
	move.w	d4,d1
	muls.w	#189,d1
	add.l	d1,d0
	divs.w	d7,d0
	bpl	.lit
	moveq	#0,d0
.lit:	move.w	d0,d6
	mulu.w	#168,d6
	moveq	#3,d1				; to the sixteenth power it's the shine
.power:	mulu.w	d0,d0
	lsr.l	#8,d0
	dbra	d1,.power
	mulu.w	#63,d0
	add.l	d6,d0
	lsr.l	#8,d0
	add.w	#24,d0
	cmp.w	#16,d4				; its edge is half outside
	bhs	.whole
	mulu.w	d4,d0
	lsr.w	#4,d0
.whole:	move.b	d0,(a0)
.out:	addq.l	#1,a0
	move.l	d2,d0				; the next one along
	add.l	d0,d0
	addq.l	#1,d0
	sub.l	d0,d5
	addq.l	#1,d2
	cmp.l	d7,d2
	blt	.pixel
	add.l	a3,a0
	addq.l	#1,d3
	cmp.l	d7,d3
	blt	.row
	movem.l	(sp)+,d2-d7/a2-a3
	rts

; ---- Three balls of light, one red, one green and one blue, on a screen of 24 bits a pixel. Each gun has bytes of its
; own (the document's hybrid pixels), so moving a ball is only saying where its gun's begin. They're all the same ball
; in memory. Bytes begin at an even place, so there are two of it, one a pixel further along.
BALL	EQU	280				; across
ACROSS	EQU	1024				; a row of the memory it's in: it may go 360 across and 200 down
DOWN	EQU	680
LIGHT	EQU	1024				; where that is in the room
Lights:	move.l	#LIGHT+(2*ACROSS*DOWN)+16,d0
	bsr	Own
	tst.l	d0
	beq	.end
	move.w	#$D201,d0			; five planes, it's told, but there are three
	move.w	#$1220,d1			; hybrid, at 28.6 MHz, in a black border
	moveq	#0,d2
	move.w	#ACROSS-640,d3
	move.w	#$8036,d4
	move.w	#$80CE,d5
	bsr	Top
	CWAIT	36				; after which nothing's changed before the next frame
	move.l	a0,Moving
	CLONG	BPL1PTX+16,Base
	CLONG	BPL1PTX+8,Base
	CLONG	BPL1PTX,Base
	bsr	Bottom
	move.l	Base,a0
	add.l	#LIGHT+(200*ACROSS)+360,a0
	move.l	#ACROSS,d0
	move.l	#BALL/2,d1
	bsr	Sphere
	move.l	Base,a0
	add.l	#LIGHT+(200*ACROSS),a0
	move.l	a0,a1
	add.l	#(ACROSS*DOWN)+1,a1
	move.l	#(BALL*ACROSS/4)-1,d0
.copy:	move.l	(a0)+,(a1)+
	subq.l	#1,d0
	bpl	.copy
	moveq	#0,d7
	bsr	.place
	bsr	Go
.frame:	GFX	WaitTOF
	addq.w	#1,d7
	bsr	.place
	bsr	Asked
	tst.l	d0
	beq	.frame
	bsr	Give
.end:	rts
; Each goes across and down in its own time.
.place:	lea	.ways(pc),a3
	move.l	Moving,a2
	addq.l	#4,a2
	moveq	#2,d6
.ball:	move.w	d7,d0
	muls.w	(a3)+,d0
	add.w	(a3)+,d0
	move.w	#180,d1
	bsr	Wave
	move.l	#180,d4
	sub.l	d0,d4				; how far along the row the screen begins
	move.w	d7,d0
	muls.w	(a3)+,d0
	add.w	(a3)+,d0
	moveq	#100,d1
	bsr	Wave
	moveq	#100,d5
	sub.l	d0,d5
	muls.w	#ACROSS,d5
	btst	#0,d4
	beq	.even
	add.l	#(ACROSS*DOWN)+1,d4
.even:	add.l	d5,d4
	add.l	Base,d4
	add.l	#LIGHT,d4
	move.l	d4,(a2)
	addq.l	#8,a2
	dbra	d6,.ball
	rts
.ways:	dc.w	2,0,3,768			; red's steps and where it begins, across and then down
	dc.w	3,-128,2,128
	dc.w	-3,128,4,160

; ---- HAM10: two planes say which gun a pixel changes, or that it's one of the 256 colours, and the other eight what to.
; Each picture is there twice, the second time with the six bits a gun HAM8 has.
PLANE	EQU	80*480
HamTen:	move.l	#1024+(10*PLANE)+16,d0
	bsr	Own
	tst.l	d0
	beq	.end
	move.w	#$A291,d0			; ten planes, and HAM8's bit
	move.w	#$0220,d1
	moveq	#0,d2
	moveq	#0,d3
	move.w	#$0038,d4			; 34 pixels before the window, for so many planes
	move.w	#$00D0,d5
	bsr	Top
	move.l	Base,d0
	add.l	#1024,d0
	move.l	d0,Planes
	move.l	#BPL1PTX,d1
	moveq	#9,d2
.plane:	move.l	d1,(a0)+
	move.l	d0,(a0)+
	add.l	#PLANE,d0
	addq.l	#4,d1
	cmp.l	#BPL1PTX+24,d1			; the seventh and on are somewhere else
	bne	.same
	move.l	#BPL7PTX,d1
.same:	dbra	d2,.plane
	bsr	Bottom
	bsr	Go
	lea	$DFF000+COLORNW,a0		; the 256 are greys, for the words
	moveq	#0,d0
.grey:	move.l	d0,(a0)+
	add.l	#$010101,d0
	cmp.l	#$1000000,d0
	blo	.grey
	lea	Bands,a5
.band:	move.w	(a5),d0
	bmi	.done
	bsr	HamWords
	move.w	(a5),d7
	add.w	#13,d7
	move.w	2(a5),d6
	move.l	12(a5),HamRed
	move.l	24(a5),HamGreen
	move.l	36(a5),HamBlue
.line:	bsr	HamLine
	movem.l	d6-d7,-(sp)
	bsr	Asked
	movem.l	(sp)+,d6-d7
	tst.l	d0
	bne	.shut
	move.l	20(a5),d0
	add.l	d0,HamRed
	move.l	32(a5),d0
	add.l	d0,HamGreen
	move.l	44(a5),d0
	add.l	d0,HamBlue
	addq.w	#1,d7
	subq.w	#1,d6
	bne	.line
	lea	48(a5),a5
	bra	.band
.done:	bsr	Hold
.shut:	bsr	Give
.end:	rts

; A pixel changes whichever gun is furthest from what's wanted. These are the best there is so far, d1, and one that
; may be better: how far, then what to change it to, then which gun.
GUN	MACRO
	move.l	\1,d0
	swap	d0
	and.w	d3,d0
	move.w	d0,d2
	sub.w	\2,d2
	bpl	.p\@
	neg.w	d2
.p\@:	swap	d2
	move.w	d0,d2
	lsl.w	#2,d2
	or.w	#\3,d2
	cmp.l	d1,d2
	bls	.w\@
	move.l	d2,d1
.w\@:
	ENDM
; The line d7 of the band at a5.
HamLine: movem.l d2-d7/a2-a5,-(sp)
	move.w	d7,-(sp)
	move.l	HamRed,a0
	move.l	HamGreen,a1
	move.l	HamBlue,a3
	move.w	4(a5),d3
	moveq	#0,d4
	moveq	#0,d5
	moveq	#0,d6
	lea	Pixels,a4
	move.w	#639,d7
.pixel:	moveq	#0,d1
	GUN	a1,d5,3
	GUN	a0,d4,2
	GUN	a3,d6,1
	move.w	d1,(a4)+
	move.w	d1,d0
	lsr.w	#2,d0
	and.w	#3,d1
	subq.w	#2,d1
	bmi	.blue
	beq	.red
	move.w	d0,d5
	bra	.next
.red:	move.w	d0,d4
	bra	.next
.blue:	move.w	d0,d6
.next:	add.l	16(a5),a0
	add.l	28(a5),a1
	add.l	40(a5),a3
	dbra	d7,.pixel
	; and from words to planes, 32 pixels and five planes at a time
	move.w	(sp)+,d0
	mulu.w	#80,d0
	add.l	Planes,d0
	move.l	d0,a1
	lea	Pixels,a4
	moveq	#19,d7
.group:	move.l	a1,a2
	moveq	#0,d6
.half:	move.l	a4,a0
	move.l	d7,a3
	moveq	#31,d7
.bits:	move.w	(a0)+,d0
	lsr.w	d6,d0
	lsr.w	#1,d0
	addx.l	d1,d1
	lsr.w	#1,d0
	addx.l	d2,d2
	lsr.w	#1,d0
	addx.l	d3,d3
	lsr.w	#1,d0
	addx.l	d4,d4
	lsr.w	#1,d0
	addx.l	d5,d5
	dbra	d7,.bits
	move.l	a3,d7
	move.l	#PLANE,d0
	move.l	d1,(a2)
	add.l	d0,a2
	move.l	d2,(a2)
	add.l	d0,a2
	move.l	d3,(a2)
	add.l	d0,a2
	move.l	d4,(a2)
	add.l	d0,a2
	move.l	d5,(a2)
	add.l	d0,a2
	addq.w	#5,d6
	cmp.w	#10,d6
	bne	.half
	addq.l	#4,a1
	move.l	a0,a4
	dbra	d7,.group
	movem.l	(sp)+,d2-d7/a2-a5
	rts
; The band's words on the line d0, in the last of the 256 colours: all of the upper eight planes.
HamWords:
	movem.l	d2-d5/a2-a4,-(sp)
	addq.w	#2,d0
	mulu.w	#80,d0
	add.l	Planes,d0
	add.l	#(2*PLANE)+1,d0
	move.l	d0,a1
	move.l	8(a5),a2
	move.l	Font,a3
.next:	moveq	#0,d0
	move.b	(a2)+,d0
	beq	.end
	sub.b	32(a3),d0
	move.l	40(a3),a0
	move.w	(a0,d0.w*4),d0			; where it is along the font's rows, in bits
	lsr.w	#3,d0
	move.l	34(a3),a0
	add.w	d0,a0
	move.l	a1,a4
	moveq	#7,d3
.row:	move.b	(a0),d1
	add.w	38(a3),a0
	move.l	a4,d2
	moveq	#7,d4
.plane:	move.b	d1,(a4)
	add.l	#PLANE,a4
	dbra	d4,.plane
	move.l	d2,a4
	lea	80(a4),a4
	dbra	d3,.row
	addq.l	#1,a1
	bra	.next
.end:	movem.l	(sp)+,d2-d5/a2-a4
	rts

; ---- Sprites. Two balls of fifteen colours, each a pair of sprites 128 wide, go in front of the pillars; and four
; sprites 32 wide and of three colours go behind them, each used again five times down the screen.
SPRITES	EQU	1024				; where the balls' four are in the room, and how long one is
WIDE	EQU	32+(128*32)+32
SMALL	EQU	SPRITES+(4*WIDE)
EACH	EQU	8+(32*8)
CHAIN	EQU	(5*EACH)+8
Sprites: move.l	#SMALL+(4*CHAIN)+16,d0
	bsr	Own
	tst.l	d0
	beq	.end
	bsr	Pillars
	lea	T_Sprites1,a0
	moveq	#8,d0
	moveq	#12,d1
	bsr	Words1
	lea	T_Sprites2,a0
	moveq	#8,d0
	move.w	#472,d1
	bsr	Words1
	move.l	Copper,a0
	bsr	Bytes
	moveq	#$12,d2				; pairs 0 and 1 before the picture, 2 and 3 behind
	bsr	Top
	lea	-64(a0),a0			; and the sprites there are
	move.l	a0,Moving
	move.l	Base,d0
	add.l	#SPRITES,d0
	move.l	#SPRPTX,d1
	moveq	#3,d2
.big:	move.l	d1,(a0)+
	move.l	d0,(a0)+
	addq.l	#4,d1
	add.l	#WIDE,d0
	dbra	d2,.big
	moveq	#3,d2
.little: move.l	d1,(a0)+
	move.l	d0,(a0)+
	addq.l	#4,d1
	add.l	#CHAIN,d0
	dbra	d2,.little
	; How wide each is has to be known before the first of it's fetched.
	move.l	#SPRPOSX,d1
	moveq	#7,d2
.width:	move.l	d1,(a0)+
	moveq	#0,d0
	cmp.w	#4,d2
	blo	.narrow
	move.l	#1<<28,d0
.narrow: move.l	d0,(a0)+
	addq.l	#8,d1
	dbra	d2,.width
	bsr	Picture
	bsr	Bottom
	; Their pictures.
	lea	Pixels,a0
	move.w	#(16384/4)-1,d0
.clear:	clr.l	(a0)+
	dbra	d0,.clear
	lea	Pixels,a0
	move.l	#128,d0
	moveq	#64,d1
	bsr	Sphere
	move.l	Base,a1
	lea	SPRITES+32(a1),a1
	bsr	BigPicture
	move.l	Base,a0				; the second ball is the first again
	lea	SPRITES(a0),a0
	lea	2*WIDE(a0),a1
	move.w	#(2*WIDE/4)-1,d0
.again:	move.l	(a0)+,(a1)+
	dbra	d0,.again
	lea	Pixels,a0
	move.w	#(1024/4)-1,d0
.wipe:	clr.l	(a0)+
	dbra	d0,.wipe
	lea	Pixels,a0
	moveq	#32,d0
	moveq	#16,d1
	bsr	Sphere
	move.l	Base,a1
	add.l	#SMALL,a1
	moveq	#3,d6
.chain:	moveq	#4,d5
.link:	addq.l	#8,a1
	bsr	SmallPicture
	dbra	d5,.link
	addq.l	#8,a1				; two longwords of nothing end it
	dbra	d6,.chain
	moveq	#0,d7
	bsr	Fly
	bsr	Go
	bsr	SpriteColours
.frame:	GFX	WaitTOF
	addq.w	#1,d7
	bsr	Fly
	bsr	Asked
	tst.l	d0
	beq	.frame
	; Narrow again and pointed at nothing, as the system expects them.
	move.l	Moving,a0
	moveq	#7,d0
.away:	move.l	Base,4(a0)
	clr.l	68(a0)
	addq.l	#8,a0
	dbra	d0,.away
	GFX	WaitTOF
	jsr	WaitTOF(a6)
	bsr	Give
.end:	rts
; Where they are in the frame d7: the first and last lines, then the pixel, and what kind.
Fly:	movem.l	d2-d6/a2-a3,-(sp)
	move.l	Base,a2
	lea	SPRITES(a2),a2
	moveq	#0,d6
.big:	move.w	d7,d0
	muls.w	#3,d0
	move.w	d6,d1
	mulu.w	#600,d1
	add.w	d1,d0
	move.w	#256,d1
	bsr	Wave
	move.l	#(1<<16)+258+256,d4		; fine pixels
	add.l	d0,d4
	move.w	d7,d0
	add.w	d0,d0
	move.w	d6,d1
	mulu.w	#300,d1
	add.w	d1,d0
	move.w	#176,d1
	bsr	Wave
	add.w	#40+176,d0
	move.w	d0,d3
	swap	d3
	move.w	d0,d3
	add.w	#128,d3
	or.l	#1<<28,d3			; 128 wide
	move.l	d3,(a2)
	move.l	d4,16(a2)
	bset	#23,d4				; the odd one is joined to the even
	move.l	d3,WIDE(a2)
	move.l	d4,WIDE+16(a2)
	lea	2*WIDE(a2),a2
	addq.w	#1,d6
	cmp.w	#2,d6
	bne	.big
	move.l	Base,a2
	add.l	#SMALL,a2
	moveq	#0,d6
.chain:	moveq	#0,d5
.link:	move.w	d7,d0
	add.w	d0,d0
	btst	#0,d5				; every other row goes the other way
	beq	.right
	neg.w	d0
.right:	move.w	d6,d1
	mulu.w	#110,d1
	add.w	d1,d0
	move.w	d5,d1
	mulu.w	#90,d1
	add.w	d1,d0
	move.w	#304,d1
	bsr	Wave
	add.l	#(1<<16)+258+304,d0
	move.l	d0,4(a2)
	move.w	d5,d0
	mulu.w	#88,d0
	add.w	#40+44,d0
	move.w	d0,d1
	swap	d0
	move.w	d1,d0
	add.w	#32,d0
	move.l	d0,(a2)
	lea	EACH(a2),a2
	addq.w	#1,d5
	cmp.w	#5,d5
	bne	.link
	addq.l	#8,a2
	addq.w	#1,d6
	cmp.w	#4,d6
	bne	.chain
	movem.l	(sp)+,d2-d6/a2-a3
	rts
; The ball in Pixels as fifteen colours, in the pair of sprites at a1 and WIDE after it. A row is 16 bytes of one plane
; and then 16 of the other. Colours between two of the fifteen are dots of both.
BigPicture:
	movem.l	d2-d7/a2-a4,-(sp)
	lea	Pixels,a0
	sub.l	a3,a3				; down
.row:	bsr	DotRow
	moveq	#3,d7
.group:	moveq	#31,d5
.pixel:	moveq	#0,d0
	move.b	(a0)+,d0
	mulu.w	#15,d0
	bsr	Dotted
	lea	Order,a4
	move.b	(a4,d0.w),d0
	lsr.w	#1,d0
	addx.l	d1,d1
	lsr.w	#1,d0
	addx.l	d2,d2
	lsr.w	#1,d0
	addx.l	d3,d3
	lsr.w	#1,d0
	addx.l	d4,d4
	dbra	d5,.pixel
	move.l	d3,WIDE(a1)
	move.l	d4,WIDE+16(a1)
	move.l	d2,16(a1)
	move.l	d1,(a1)+
	dbra	d7,.group
	lea	16(a1),a1
	addq.w	#1,a3
	cmp.w	#128,a3
	bne	.row
	movem.l	(sp)+,d2-d7/a2-a4
	rts
; The small one in three, at a1, which is left after it.
SmallPicture:
	movem.l	d2-d7/a2-a3,-(sp)
	lea	Pixels,a0
	sub.l	a3,a3
.row:	bsr	DotRow
	moveq	#31,d5
.pixel:	moveq	#0,d0
	move.b	(a0)+,d0
	beq	.none
	add.w	d0,d0
	bsr	Dotted
	addq.w	#1,d0
.none:	lsr.w	#1,d0
	addx.l	d1,d1
	lsr.w	#1,d0
	addx.l	d2,d2
	dbra	d5,.pixel
	move.l	d1,(a1)+
	move.l	d2,(a1)+
	addq.w	#1,a3
	cmp.w	#32,a3
	bne	.row
	movem.l	(sp)+,d2-d7/a2-a3
	rts
; The dots for the row a3: a2. Then d0 is made from 256ths into whole ones, up or down by the dot for the pixel d5.
DotRow:	move.w	a3,d0
	and.w	#3,d0
	lea	Dots,a2
	lea	(a2,d0.w*4),a2
	rts
Dotted:	move.w	d5,d6
	and.w	#3,d6
	move.b	(a2,d6.w),d6
	and.w	#$FF,d6
	add.w	d6,d0
	lsr.w	#8,d0
	rts

; Five pillars, each 64 lines of a pen of its own.
Pillars: movem.l d2-d4,-(sp)
	moveq	#63,d4
.pen:	move.l	Rast,a1
	move.w	d4,d0
	add.w	#64,d0
	GFX	SetAPen
	moveq	#4,d0
.pillar: move.l	d0,-(sp)
	lsl.w	#7,d0
	add.w	#32,d0
	add.w	d4,d0
	move.w	d0,d2
	moveq	#20,d1
	move.w	#459,d3
	move.l	Rast,a1
	jsr	RectFill(a6)
	move.l	(sp)+,d0
	dbra	d0,.pillar
	dbra	d4,.pen
	movem.l	(sp)+,d2-d4
	rts
SpriteColours:
	movem.l	d2-d4/a2-a3,-(sp)
	lea	$DFF000+COLORNW,a2
	move.l	#$0C1428,(a2)
	move.l	#$FFFFFF,4(a2)
	lea	.blue(pc),a0
	movem.l	(a0)+,d0-d2
	movem.l	d0-d2,25*4(a2)
	movem.l	(a0)+,d0-d2
	movem.l	d0-d2,29*4(a2)
	lea	33*4(a2),a1
	moveq	#14,d0
.next:	move.l	(a0)+,(a1)+
	dbra	d0,.next
	; The pillars', round as pillars are.
	lea	64*4(a2),a3
	moveq	#0,d4
.pen:	moveq	#0,d3
	lea	.stone(pc),a2
	moveq	#2,d2
.gun:	move.w	d4,d0
	lsl.w	#3,d0
	addq.w	#4,d0
	move.w	(a2)+,d1
	bsr	Wave
	lsl.l	#8,d3
	move.b	d0,d3
	dbra	d2,.gun
	add.l	#$101018,d3
	move.l	d3,(a3)+
	addq.w	#1,d4
	cmp.w	#64,d4
	bne	.pen
	movem.l	(sp)+,d2-d4/a2-a3
	rts
.blue:	dc.l	$103080,$3070E0,$B0E0FF
	dc.l	$105020,$30B040,$C0FFB0
	; Gold, for the balls. Two of the small ones share it: they have 9 to 11 and 13 to 15, so each of those threes has a
	; dark one, a middling one and a light one. Order is where each shade is, from the darkest.
	dc.l	$301000,$784000,$905000,$A86000,$E49818,$F0AC30,$F8C048,$FFD060
	dc.l	$603000,$D48408,$FFF0B8,$FFFFF0,$482000,$C07000,$FFE088
.stone:	dc.w	120,96,160
; What a list over the screen's own picture, of a byte to a pixel, begins with: for Top, and then where the picture is.
Bytes:	move.w	#$9201,d0
	move.w	#$5260,d1			; bytes, and BPLCON4's say over the sprites' colours
	moveq	#0,d2
	move.l	Rast,a1
	move.l	4(a1),a1
	move.w	(a1),d3
	sub.w	#640,d3
	move.w	#$8036,d4
	move.w	#$80CE,d5
	rts
Picture: move.l	Rast,a1
	move.l	4(a1),a1
	CLONG	BPL1PTX,8(a1)
	rts

; ---- The copper. It changes the colour of the background and of the letters on every line, and where each line of the
; letters comes from; and underneath it changes the background as often as it can along each line. The picture itself
; stays as it is.
LINES	EQU	320				; with one change of each
BLOCKS	EQU	120				; with so many of the background's
FIRST	EQU	344				; and the first of them
MANY	EQU	42
LIST	EQU	512+(LINES*32)+(BLOCKS*(16+(MANY*8)))+64
LETTERS	EQU	96				; where the letters are, and how high: eight rows of 14
Coppers: move.l	#64+(2*LIST)+16,d0
	bsr	Own
	tst.l	d0
	beq	.end
	; The letters, a square of the font's at a time.
	move.l	Rast,a1
	moveq	#2,d0
	GFX	SetAPen
	lea	T_Copper,a2
	moveq	#32,d4				; across
.letter: moveq	#0,d0
	move.b	(a2)+,d0
	beq	.written
	move.l	Font,a3
	sub.b	32(a3),d0
	move.l	40(a3),a0
	move.w	(a0,d0.w*4),d0
	lsr.w	#3,d0
	move.w	d0,a5
	add.l	34(a3),a5
	move.w	#LETTERS,d5
.row:	move.b	(a5),d7
	add.w	38(a3),a5
	moveq	#7,d6
.dot:	btst	d6,d7
	beq	.empty
	moveq	#7,d0
	sub.w	d6,d0
	mulu.w	#12,d0
	add.w	d4,d0
	move.w	d5,d1
	move.w	d0,d2
	add.w	#11,d2
	move.w	d5,d3
	add.w	#13,d3
	move.l	Rast,a1
	GFX	RectFill
.empty:	dbra	d6,.dot
	add.w	#14,d5
	cmp.w	#LETTERS+(8*14),d5
	bne	.row
	add.w	#96,d4
	bra	.letter
.written:
	lea	T_Copper1,a0
	moveq	#8,d0
	move.w	#334,d1
	bsr	Words1
	lea	T_Copper2,a0
	moveq	#8,d0
	move.w	#475,d1
	bsr	Words1
	bsr	CopperColours
	; Two lists, of which one's shown while the other's changed.
	move.l	Copper,a0
	bsr	Stripes
	move.l	Copper,a0
	add.l	#LIST,a0
	bsr	Stripes
	moveq	#0,d7
	bsr	Paint
	bsr	Go
.frame:	move.l	Copper,d0
	move.l	Base,d1
	add.l	d1,d1
	add.l	#128+LIST,d1
	sub.l	d0,d1
	move.l	d1,Copper
	addq.w	#1,d7
	bsr	Paint
	move.l	Copper,$DFF000+COP1LCX
	GFX	WaitTOF
	bsr	Asked
	tst.l	d0
	beq	.frame
	bsr	Give
.end:	rts
; A list at a0, with all but the colours in it.
Stripes: movem.l d2-d7/a2,-(sp)
	move.l	a0,a2
	bsr	Bytes
	bsr	Top
	bsr	Picture
	lea	512(a2),a2			; what changes is from here
.pad:	cmp.l	a2,a0
	bhs	.lines
	CLONG	COLORNW,#0
	bra	.pad
.lines:	move.l	#(40<<16)|1,d2
	move.w	#LINES-1,d3
.line:	move.l	d2,(a0)+
	move.l	#$07FF8000,(a0)+
	CLONG	COLORNW,#0
	CLONG	COLORNW+8,#0
	CLONG	BPL1PTX,#0
	add.l	#$10000,d2
	dbra	d3,.line
	move.l	#((40+FIRST)<<16)|149,d2	; so far along that the first is ready as the window begins
	move.w	#BLOCKS-1,d3
.row:	move.l	d2,(a0)+
	move.l	#$07FF87FC,(a0)+
	CLONG	DMACONX,#$81000000		; every turn of the bus that it wants, until it next waits
	moveq	#MANY-1,d4
.block:	CLONG	COLORNW,#0
	dbra	d4,.block
	add.l	#$10000,d2
	dbra	d3,.row
	CWAIT	40+FIRST+BLOCKS
	CLONG	COLORNW,#0
	CLONG	DMACONX,#$01000000
	bsr	Bottom
	movem.l	(sp)+,d2-d7/a2
	rts
; The colours there are: a rainbow that goes round, the sky, and the five bars.
CopperColours:
	movem.l	d2-d6/a2-a3,-(sp)
	lea	Hues,a2
	moveq	#0,d4
.next:	moveq	#0,d3
	moveq	#0,d5
.gun:	move.w	d4,d0
	lsl.w	#2,d0
	add.w	d5,d0
	moveq	#127,d1
	bsr	Wave
	add.w	#128,d0
	lsl.l	#8,d3
	move.b	d0,d3
	add.w	#341,d5
	cmp.w	#1023,d5
	bne	.gun
	move.l	d3,(a2)+
	addq.w	#1,d4
	cmp.w	#256,d4
	bne	.next
	lea	Sky,a2
	moveq	#0,d4
.sky:	move.w	d4,d3				; dark blue, and redder towards the ground
	lsr.w	#1,d3
	swap	d3
	move.w	d4,d3
	lsr.w	#3,d3
	lsl.w	#8,d3
	move.w	d4,d0
	lsr.w	#2,d0
	add.w	#32,d0
	move.b	d0,d3
	move.l	d3,(a2)+
	addq.w	#1,d4
	cmp.w	#LINES,d4
	bne	.sky
	lea	Bars,a2
	lea	.metals(pc),a3
	moveq	#4,d6
.bar:	moveq	#0,d4
.shade:	moveq	#0,d3
	moveq	#0,d5
.part:	move.w	d4,d0
	lsl.w	#4,d0
	addq.w	#8,d0
	moveq	#0,d1
	move.b	(a3,d5.w),d1
	bsr	Wave
	lsl.l	#8,d3
	move.b	d0,d3
	addq.w	#1,d5
	cmp.w	#3,d5
	bne	.part
	move.l	d3,(a2)+
	addq.w	#1,d4
	cmp.w	#32,d4
	bne	.shade
	addq.l	#3,a3
	dbra	d6,.bar
	movem.l	(sp)+,d2-d6/a2-a3
	rts
.metals: dc.b	255,64,64, 255,176,32, 80,224,80, 64,160,255, 208,112,255
	EVEN
; The colours of the frame d7, into the list at Copper.
Paint:	movem.l	d2-d7/a2-a5,-(sp)
	lea	Sky,a0
	lea	Rows,a1
	move.w	#LINES-1,d0
.sky:	move.l	(a0)+,(a1)+
	dbra	d0,.sky
	lea	Bars,a2
	moveq	#0,d6
.bar:	move.w	d7,d0
	muls.w	#5,d0
	move.w	d6,d1
	mulu.w	#72,d1
	add.w	d1,d0
	move.w	#144,d1
	bsr	Wave
	add.w	#144,d0
	lea	Rows,a1
	lea	(a1,d0.w*4),a1
	moveq	#31,d0
.shade:	move.l	(a2)+,(a1)+
	dbra	d0,.shade
	addq.w	#1,d6
	cmp.w	#5,d6
	bne	.bar
	; A colour for the background, one for the letters, and where the line of them is.
	move.l	Copper,a4
	lea	512(a4),a4
	move.l	Rast,a0
	move.l	4(a0),a0
	moveq	#0,d5
	move.w	(a0),d5
	move.l	8(a0),d4
	lea	Rows,a3
	lea	Hues,a2
	moveq	#0,d6
.line:	move.l	(a3)+,12(a4)
	move.w	d6,d0
	add.w	d0,d0
	sub.w	d7,d0
	sub.w	d7,d0
	and.w	#255,d0
	move.l	(a2,d0.w*4),20(a4)
	moveq	#0,d0
	cmp.w	#LETTERS,d6
	blo	.still
	cmp.w	#LETTERS+(8*14),d6
	bhs	.still
	move.w	d6,d0
	mulu.w	#7,d0
	move.w	d7,d1
	mulu.w	#9,d1
	add.w	d1,d0
	moveq	#12,d1
	bsr	Wave
	add.l	d0,d0
.still:	add.l	d4,d0
	move.l	d0,28(a4)
	add.l	d5,d4
	lea	32(a4),a4
	addq.w	#1,d6
	cmp.w	#LINES,d6
	bne	.line
	; And along the lines: two waves across, and one down.
	lea	Waves,a1
	lea	Across,a0
	moveq	#0,d6
.column: move.w	d6,d0
	mulu.w	#29,d0
	move.w	d7,d1
	mulu.w	#7,d1
	add.w	d1,d0
	and.w	#1023,d0
	move.w	(a1,d0.w*2),d2
	asr.w	#1,d2
	move.w	d6,d0
	mulu.w	#47,d0
	sub.w	d7,d0
	sub.w	d7,d0
	and.w	#1023,d0
	move.w	(a1,d0.w*2),d1
	asr.w	#1,d1
	add.w	d1,d2
	asr.w	#8,d2
	move.w	d2,(a0)+
	addq.w	#1,d6
	cmp.w	#MANY,d6
	bne	.column
	moveq	#0,d6
.row:	move.w	d6,d0
	lsl.w	#3,d0
	move.w	d7,d1
	mulu.w	#5,d1
	sub.w	d1,d0
	and.w	#1023,d0
	move.w	(a1,d0.w*2),d2
	asr.w	#8,d2
	add.w	d7,d2
	lea	Across,a0
	lea	20(a4),a4
	moveq	#MANY-1,d3
.block:	move.w	(a0)+,d0
	add.w	d2,d0
	and.w	#255,d0
	move.l	(a2,d0.w*4),(a4)
	addq.l	#8,a4
	dbra	d3,.block
	subq.l	#4,a4
	addq.w	#1,d6
	cmp.w	#BLOCKS,d6
	bne	.row
	movem.l	(sp)+,d2-d7/a2-a5
	rts

; ==== What only AAA's copper does, in three screens. ====

; They call one list from another: with the called one at COP3LC, and COP4LC saying where it's to come back to. A list
; with a WAIT in it comes back by COP2LC instead, for the copper puts COP3LC and COP4LC by as something higher begins,
; which the end of a WAIT is, and has the old ones again at the next WAIT.

; ---- A sunset over water. The picture in memory is only a pattern, 80 columns that shade into each other: every
; colour of the sky is the copper's. One of its instructions fills 80 registers, on every line, for the line below, so
; there are 480 times 80 of them on the screen. Each row of colours is a list of its own, and the frame's list calls the
; one it wants for each line; so the sun goes down and the water moves by changing which.
COLS	EQU	80				; colours to a line
SKYROWS	EQU	400				; rows of sky there are, of which 240 are seen
SHORE	EQU	240				; the line the water begins on
SUNCOL	EQU	50
SUNROW	EQU	250
ROWLIST	EQU	(COLS+3)*4
ENTRY	EQU	44				; what the frame's list has for each line
FRAMELIST EQU	512+(482*ENTRY)+64
EDGE	EQU	32				; the picture's wider than the screen, for the ripples to move it
PITCH	EQU	640+(2*EDGE)
SUNSET	EQU	64+(2*FRAMELIST)+(4*SKYROWS*ROWLIST)+(PITCH*480)+64
Sunset:	move.l	#SUNSET,d0
	bsr	Own
	tst.l	d0
	beq	.end
	bsr	Hills
	lea	T_Sunset1,a0
	moveq	#8,d0
	moveq	#14,d1
	bsr	Words1
	lea	T_Sunset2,a0
	moveq	#8,d0
	moveq	#30,d1
	bsr	Words1
	move.l	Copper,d0
	add.l	#2*FRAMELIST,d0
	move.l	d0,SkyLists
	add.l	#4*SKYROWS*ROWLIST,d0
	move.l	d0,Pattern
	bsr	MakePattern
	bsr	MakeSky
	move.l	Copper,a0
	bsr	SunsetList
	move.l	Copper,a0
	add.l	#FRAMELIST,a0
	bsr	SunsetList
	moveq	#0,d7
	bsr	Water
	bsr	Go
.frame:	bsr	OtherList
	addq.w	#1,d7
	bsr	Water
	move.l	Copper,$DFF000+COP1LCX
	GFX	WaitTOF
	bsr	Asked
	tst.l	d0
	beq	.frame
	bsr	Give
.end:	rts
; Of two frame lists of FRAMELIST bytes, the one that isn't shown.
OtherList: move.l Base,d0
	add.l	d0,d0
	add.l	#128+FRAMELIST,d0
	sub.l	Copper,d0
	move.l	d0,Copper
	rts

; Hills along the shore, in pen 3, and in the water in pen 4.
Hills:	movem.l	d2-d6,-(sp)
	moveq	#0,d4
.column: moveq	#30,d5
	move.w	d4,d0
	add.w	d0,d0
	add.w	#560,d0
	moveq	#20,d1
	bsr	Wave
	add.w	d0,d5
	move.w	d4,d0
	mulu.w	#5,d0
	moveq	#8,d1
	bsr	Wave
	add.w	d0,d5
	move.w	d4,d0
	mulu.w	#17,d0
	moveq	#3,d1
	bsr	Wave
	add.w	d0,d5
	move.w	d4,d0
	mulu.w	#71,d0
	moveq	#2,d1
	bsr	Wave
	add.w	d0,d5
	cmp.w	#2,d5
	bge	.high
	moveq	#2,d5
.high:	move.l	Rast,a1
	moveq	#3,d0
	GFX	SetAPen
	move.w	d4,d0
	move.w	d4,d2
	move.w	#SHORE-1,d3
	move.w	#SHORE,d1
	sub.w	d5,d1
	move.l	Rast,a1
	GFX	RectFill
	move.l	Rast,a1
	moveq	#4,d0
	GFX	SetAPen
	move.w	d4,d0
	move.w	d4,d2
	move.w	#SHORE,d1
	move.w	#SHORE-1,d3
	add.w	d5,d3
	move.l	Rast,a1
	GFX	RectFill
	addq.w	#1,d4
	cmp.w	#640,d4
	bne	.column
	movem.l	(sp)+,d2-d6
	rts

; The pattern: at each place one of the two colours it's between, more often the nearer. Even lines have the 80
; registers from 16, and odd ones the 80 after, so that one's filled while the other's shown. What's been drawn on the
; screen goes over it.
MakePattern:
	movem.l	d2-d7/a2-a5,-(sp)
	lea	Dither,a0
	lea	.places(pc),a1
	moveq	#0,d6
.kind:	moveq	#0,d5
.across: move.w	d5,d0
	sub.w	#EDGE,d0
	bpl	.right
	moveq	#0,d0
.right:	cmp.w	#639,d0
	bls	.inside
	move.w	#639,d0
.inside: mulu.w	#((COLS-1)*4096)/640,d0
	move.w	d5,d1
	and.w	#3,d1
	move.w	d6,d2
	lsl.w	#2,d2
	add.w	d2,d1
	moveq	#0,d2
	move.b	(a1,d1.w),d2
	lsl.w	#8,d2
	add.w	#128,d2
	add.l	d2,d0
	lsr.l	#8,d0
	lsr.l	#4,d0
	add.w	#16,d0
	btst	#0,d6
	beq	.even
	add.w	#COLS,d0
.even:	move.b	d0,(a0)+
	addq.w	#1,d5
	cmp.w	#PITCH,d5
	bne	.across
	addq.w	#1,d6
	cmp.w	#4,d6
	bne	.kind
	move.l	Rast,a0
	move.l	4(a0),a0
	moveq	#0,d5
	move.w	(a0),d5				; the screen's own rows
	move.l	8(a0),a2
	move.l	Pattern,a3
	moveq	#0,d6
.row:	move.w	d6,d0
	and.w	#3,d0
	mulu.w	#PITCH,d0
	lea	Dither,a4
	add.l	d0,a4
	move.b	(a2),d1				; the edges go on as the ends of the row are
	moveq	#EDGE-1,d2
	bsr	.same
	move.l	a2,a5
	move.w	#639,d2
.pixel:	move.b	(a4)+,d0
	move.b	(a5)+,d1
	beq	.clear
	move.b	d1,d0
.clear:	move.b	d0,(a3)+
	dbra	d2,.pixel
	moveq	#EDGE-1,d2
	bsr	.same
	add.l	d5,a2
	addq.w	#1,d6
	cmp.w	#480,d6
	bne	.row
	movem.l	(sp)+,d2-d7/a2-a5
	rts
.same:	move.b	(a4)+,d0
	tst.b	d1
	beq	.none
	move.b	d1,d0
.none:	move.b	d0,(a3)+
	dbra	d2,.same
	rts
.places: dc.b	0,8,2,10, 12,4,14,6, 3,11,1,9, 15,7,13,5

; Every row of the sky's colours, as lists: for even lines and odd, then the same as the water has them.
MakeSky:
	movem.l	d2-d7/a2-a5,-(sp)
	move.l	SkyLists,a2
	moveq	#0,d6
.row:	; what the sky is at this height, between two of the colours below
	lea	.heights(pc),a1
.find:	cmp.w	8(a1),d6
	blo	.found
	addq.l	#8,a1
	bra	.find
.found:	move.w	8(a1),d3
	sub.w	(a1),d3
	move.w	d6,d2
	sub.w	(a1),d2
	lea	SkyGuns,a0
	moveq	#2,d1
.gun:	move.w	10(a1),d0
	sub.w	2(a1),d0
	muls.w	d2,d0
	divs.w	d3,d0
	add.w	2(a1),d0
	move.w	d0,(a0)+
	addq.l	#2,a1
	dbra	d1,.gun
	move.l	a2,a3
	move.l	#((COLS-1)<<16)|(COLORNW+64),d0
	bsr	.head
	move.l	#((COLS-1)<<16)|(COLORNW+64+(4*COLS)),d0
	bsr	.head
	move.l	#((COLS-1)<<16)|(COLORNW+64),d0
	bsr	.head
	move.l	#((COLS-1)<<16)|(COLORNW+64+(4*COLS)),d0
	bsr	.head
	lea	4(a2),a4
	moveq	#0,d5
.column: ; the sun, and its light about it
	move.w	d5,d0
	sub.w	#SUNCOL,d0
	lsl.w	#3,d0
	muls.w	d0,d0
	move.w	d6,d1
	sub.w	#SUNROW,d1
	muls.w	d1,d1
	add.l	d1,d0
	move.l	#765000,d4
	move.l	d0,d1
	add.l	#3600,d1
	divu.l	d1,d4
	move.l	#1936,d1
	sub.l	d0,d1
	ble	.outside
	cmp.l	#640,d1
	bls	.rim
	move.l	#640,d1
.rim:	lsr.l	#2,d1
	add.l	d1,d4
.outside: ; clouds, long and low
	moveq	#-24,d7
	move.w	d5,d0
	mulu.w	#13,d0
	move.w	d6,d1
	mulu.w	#19,d1
	add.w	d1,d0
	moveq	#60,d1
	bsr	Wave
	add.w	d0,d7
	move.w	d6,d0
	mulu.w	#37,d0
	move.w	d5,d1
	mulu.w	#22,d1
	sub.w	d1,d0
	moveq	#50,d1
	bsr	Wave
	add.w	d0,d7
	move.w	d5,d0
	mulu.w	#47,d0
	move.w	d6,d1
	mulu.w	#11,d1
	add.w	d1,d0
	moveq	#34,d1
	bsr	Wave
	add.w	d0,d7
	move.w	d6,d0
	mulu.w	#83,d0
	move.w	d5,d1
	mulu.w	#31,d1
	add.w	d1,d0
	moveq	#24,d1
	bsr	Wave
	add.w	d0,d7
	bpl	.cloud
	moveq	#0,d7
.cloud:	lea	SkyGuns,a0
	move.w	d7,d0				; red
	mulu.w	#3,d0
	lsr.w	#2,d0
	add.w	d4,d0
	add.w	(a0)+,d0
	bsr	.most
	moveq	#0,d2
	move.b	d0,d2
	moveq	#0,d3
	mulu.w	#5,d0
	lsr.w	#3,d0
	move.b	d0,d3
	move.w	d4,d0				; green
	mulu.w	#11,d0
	lsr.w	#4,d0
	move.w	d7,d1
	mulu.w	#3,d1
	lsr.w	#3,d1
	add.w	d1,d0
	add.w	(a0)+,d0
	bsr	.most
	lsl.l	#8,d2
	move.b	d0,d2
	lsr.w	#1,d0
	addq.w	#8,d0
	lsl.l	#8,d3
	move.b	d0,d3
	move.w	d4,d0				; blue
	lsr.w	#2,d0
	move.w	d7,d1
	lsr.w	#1,d1
	add.w	d1,d0
	add.w	(a0)+,d0
	bsr	.most
	lsl.l	#8,d2
	move.b	d0,d2
	mulu.w	#5,d0
	lsr.w	#3,d0
	add.w	#28,d0
	lsl.l	#8,d3
	move.b	d0,d3
	move.l	a4,a0
	move.l	d2,(a0)
	add.l	#SKYROWS*ROWLIST,a0
	move.l	d2,(a0)
	add.l	#SKYROWS*ROWLIST,a0
	move.l	d3,(a0)
	add.l	#SKYROWS*ROWLIST,a0
	move.l	d3,(a0)
	addq.l	#4,a4
	addq.w	#1,d5
	cmp.w	#COLS,d5
	bne	.column
	lea	ROWLIST(a2),a2
	addq.w	#1,d6
	cmp.w	#SKYROWS,d6
	bne	.row
	movem.l	(sp)+,d2-d7/a2-a5
	rts
.head:	move.l	d0,(a3)
	move.l	#COPJMP4,ROWLIST-8(a3)
	clr.l	ROWLIST-4(a3)
	add.l	#SKYROWS*ROWLIST,a3
	rts
.most:	cmp.w	#255,d0
	bls	.fits
	move.w	#255,d0
.fits:	rts
.heights: dc.w	0,6,10,46
	dc.w	150,46,30,96
	dc.w	270,176,64,92
	dc.w	350,236,120,64
	dc.w	400,250,160,72

; A frame's list at a0, without the rows it calls.
SunsetList:
	movem.l	d2-d6/a2,-(sp)
	move.l	a0,a2
	bsr	Bytes
	moveq	#PITCH-640,d3
	bsr	Top
	CLONG	COLORNW+12,#$140A1C		; the hills, and the hills in the water
	CLONG	COLORNW+16,#$1C1430
	lea	512(a2),a2
.pad:	cmp.l	a2,a0
	bhs	.lines
	CLONG	COLORNW,#0
	bra	.pad
.lines:	move.l	#(38<<16)|1,d2
	move.w	#481,d3
	sub.l	a2,a2
.line:	move.l	d2,(a0)+
	move.l	#$07FF8000,(a0)+
	CLONG	DMACONX,#$81000000		; every turn of the bus that it wants, until it next waits
	move.l	#$00010000|COP3LC,(a0)+
	clr.l	(a0)+				; the row
	lea	20(a0),a1
	move.l	a1,(a0)+			; and what's after this line's
	move.l	#BPL1PTX,(a0)+
	clr.l	(a0)+
	move.l	#COPJMP3,(a0)+
	clr.l	(a0)+
	add.l	#$10000,d2
	dbra	d3,.line
	CLONG	DMACONX,#$01000000
	bsr	Bottom
	movem.l	(sp)+,d2-d6/a2
	rts

; Which rows the frame d7 has, into the list at Copper.
Water:	movem.l	d2-d7/a2-a6,-(sp)
	move.w	d7,d0				; the sky goes up and the sun down, and back
	lsr.w	#1,d0
	add.w	#768,d0
	moveq	#74,d1
	bsr	Wave
	moveq	#76,d6
	add.w	d0,d6				; the first row seen
	move.l	Copper,a2
	lea	512(a2),a2
	lea	Waves,a1
	move.l	SkyLists,a3
	move.l	Pattern,a4
	lea	EDGE(a4),a4
	moveq	#-1,d5				; the line whose colours these are; its pattern's the line before's
.line:	move.w	d5,d0
	bpl	.on
	moveq	#0,d0
.on:	moveq	#0,d3				; how far along the pattern goes
	cmp.w	#480,d0
	blo	.real
	move.w	#479,d0
.real:	move.w	d0,d4
	and.w	#1,d4				; which registers
	sub.w	#SHORE,d0
	bpl	.water
	add.w	#SHORE,d0
	add.w	d6,d0
	bra	.have
.water:	addq.w	#2,d4
	move.w	d0,d2				; how near
	move.l	#36000,d1			; the ripples are closer together further off
	add.w	#16,d0
	divu.w	d0,d1
	move.w	d7,d0
	lsl.w	#3,d0
	add.w	d0,d1
	move.w	d1,d3
	and.w	#1023,d1
	move.w	(a1,d1.w*2),d1
	move.w	d2,d0
	lsr.w	#2,d0
	addq.w	#6,d0
	muls.w	d0,d1
	swap	d1				; the row it's from
	add.w	d3,d3
	move.w	d7,d0
	mulu.w	#5,d0
	add.w	d0,d3
	and.w	#1023,d3
	move.w	(a1,d3.w*2),d3
	move.w	d2,d0
	lsr.w	#3,d0
	addq.w	#4,d0
	muls.w	d0,d3
	swap	d3
	and.w	#-2,d3
	move.w	d6,d0
	add.w	#SHORE-1,d0
	sub.w	d2,d0
	add.w	d1,d0
	bpl	.have
	moveq	#0,d0
.have:	mulu.w	#ROWLIST,d0
	add.l	a3,d0
	mulu.w	#SKYROWS,d4
	mulu.l	#ROWLIST,d4
	add.l	d4,d0
	move.l	d0,20(a2)
	ext.l	d3
	move.l	a4,d0
	tst.w	d5
	bmi	.above
	cmp.w	#480,d5
	bhs	.above
	add.l	d3,d0
	move.l	d0,32+ENTRY(a2)			; the next line of the list has this one's
	lea	PITCH(a4),a4
	bra	.next
.above:	bpl	.next
	move.l	d0,32(a2)
	move.l	d0,32+ENTRY(a2)
.next:	lea	ENTRY(a2),a2
	addq.w	#1,d5
	cmp.w	#481,d5
	bne	.line
	movem.l	(sp)+,d2-d7/a2-a6
	rts

; ---- Bars and balls, by themselves. Each frame's list says which is the next one's, so the copper goes round them for
; ever; and it starts another list, below its own, that gives the blitter the balls, one as soon as the last is done,
; while the first waits for each line. Once it's all there the processor has nothing to do.
BALLS	EQU	48
FRAMES	EQU	256				; until it's round again
BARSETS	EQU	64				; and for the bars
HEAD	EQU	13*4				; how a frame's list begins
BARLIST	EQU	(480*16)+16
BLITLIST EQU	(18+(BALLS*20)+4)*4		; the balls are taken away where they were, and drawn where they are
HEADS	EQU	1024+(32*32*6)			; after the balls' pictures and the first list
SCREENS	EQU	2*640*480			; the two, which are asked for by themselves: there may be no room so large in one
BARLISTS EQU	HEADS+(FRAMES*HEAD)
BLITS	EQU	BARLISTS+(BARSETS*BARLIST)
Alone:	move.l	#BLITS+(FRAMES*BLITLIST)+16,d0
	bsr	Own
	tst.l	d0
	beq	.end
	move.l	#SCREENS,d0
	move.l	#$10002,d1
	EXEC	AllocMem
	move.l	d0,Screens
	bne	.room
	bsr	Give
	bra	NoScreen
.room:	lea	T_Alone1,a0
	moveq	#8,d0
	moveq	#14,d1
	bsr	Words1
	lea	T_Alone2,a0
	moveq	#8,d0
	move.w	#475,d1
	bsr	Words1
	bsr	BallPictures
	bsr	BothScreens
	bsr	BallPlaces
	bsr	Heads
	bsr	BarLists
	bsr	BlitLists
	move.l	Copper,a0			; the first list: what stays as it is, and then the first frame's
	bsr	Bytes
	moveq	#0,d3
	bsr	Top
	CLONG	COPBLITLC,#0
	CLONG	COP1LCX,Head0
	move.l	#$07FF07FD,(a0)+
	move.l	#$07FF87FC,(a0)+
	GFX	OwnBlitter			; it isn't the system's until this is over
	GFX	WaitBlit
	bsr	Go
	bsr	CopperBalls			; now that the system's list won't change them back
	bsr	Hold
	move.l	Copper,a0			; no more blits
	bsr	Bottom
	move.l	Copper,$DFF000+COP1LCX
	GFX	WaitTOF
	GFX	WaitTOF
	GFX	WaitBlit
	GFX	DisownBlitter
	bsr	Give
	move.l	Screens,a1
	move.l	#SCREENS,d0
	EXEC	FreeMem
.end:	rts

; The balls' shades: five colours, sixteen of each, from register 16.
CopperBalls:
	movem.l	d2-d5/a2-a3,-(sp)
	lea	$DFF000+COLORNW+64,a2
	lea	.metals(pc),a3
	moveq	#4,d5
.ball:	moveq	#1,d4
.shade:	moveq	#0,d2
	moveq	#0,d3
.gun:	moveq	#0,d0
	move.b	(a3,d3.w),d0
	mulu.w	d4,d0
	divu.w	#13,d0
	move.w	d4,d1				; and the brightest are nearly white
	sub.w	#12,d1
	ble	.plain
	mulu.w	#50,d1
	add.w	d1,d0
.plain:	cmp.w	#255,d0
	bls	.fits
	move.w	#255,d0
.fits:	lsl.l	#8,d2
	move.b	d0,d2
	addq.w	#1,d3
	cmp.w	#3,d3
	bne	.gun
	move.l	d2,(a2)+
	addq.w	#1,d4
	cmp.w	#17,d4
	bne	.shade
	addq.l	#3,a3
	dbra	d5,.ball
	movem.l	(sp)+,d2-d5/a2-a3
	rts
.metals: dc.b	255,64,56, 255,180,40, 72,216,88, 64,150,255, 216,96,255
	EVEN
; At Base+1024 a ball's shape, 32 by 32, and after it five of it in a row in their colours.
BallPictures:
	movem.l	d2-d5/a2-a3,-(sp)
	move.l	Base,a0
	lea	1024(a0),a0
	move.l	a0,a2
	moveq	#32,d0
	moveq	#16,d1
	bsr	Sphere
	lea	1024(a2),a3
	moveq	#0,d3
.row:	moveq	#0,d4
.ball:	moveq	#0,d5
.pixel:	moveq	#0,d0
	move.b	(a2,d5.w),d0
	beq	.none
	lsr.w	#4,d0
	move.w	d4,d1
	addq.w	#1,d1
	lsl.w	#4,d1
	add.w	d1,d0
.none:	move.b	d0,(a3)+
	addq.w	#1,d5
	cmp.w	#32,d5
	bne	.pixel
	addq.w	#1,d4
	cmp.w	#5,d4
	bne	.ball
	lea	32(a2),a2
	addq.w	#1,d3
	cmp.w	#32,d3
	bne	.row
	move.l	Base,a2
	lea	1024(a2),a2
	move.w	#1023,d0
.shape:	tst.b	(a2)+
	sne	-1(a2)
	dbra	d0,.shape
	movem.l	(sp)+,d2-d5/a2-a3
	rts
; The words are on both screens.
BothScreens:
	movem.l	d2-d3/a2-a3,-(sp)
	move.l	Screens,a1
	moveq	#1,d3
.screen: move.l	Rast,a0
	move.l	4(a0),a0
	moveq	#0,d1
	move.w	(a0),d1
	move.l	8(a0),a2
	move.w	#479,d2
.row:	move.l	a2,a3
	move.w	#(640/4)-1,d0
.long:	move.l	(a3)+,(a1)+
	dbra	d0,.long
	add.l	d1,a2
	dbra	d2,.row
	dbra	d3,.screen
	movem.l	(sp)+,d2-d3/a2-a3
	rts
; Where each ball is in each frame: a longword for each, across and then down. Two rings of them, that turn over and
; over; every wave goes round a whole number of times.
BallPlaces:
	movem.l	d2-d7/a2,-(sp)
	lea	Places,a2
	moveq	#0,d7
.frame:	moveq	#0,d6
.ball:	move.w	d7,d5
	lsl.w	#2,d5				; once round
	move.w	d6,d4
	mulu.w	#1024/(BALLS/2),d4		; its place in the ring
	cmp.w	#BALLS/2,d6
	bhs	.second
	move.w	d5,d0
	add.w	d4,d0
	move.w	#190,d1
	bsr	Wave
	move.w	d0,d2
	move.w	d4,d0
	add.w	d4,d0
	sub.w	d5,d0
	move.w	#100,d1
	bsr	Wave
	add.w	d0,d2
	move.w	d4,d0
	add.w	d5,d0
	add.w	d5,d0
	add.w	#256,d0
	move.w	#176,d1
	bsr	Wave
	move.w	d0,d3
	bra	.put
.second: move.w	d4,d0
	sub.w	d5,d0
	move.w	#290,d1
	bsr	Wave
	move.w	d0,d2
	move.w	d4,d0
	add.w	d0,d0
	add.w	d4,d0
	add.w	d5,d0
	moveq	#120,d1
	bsr	Wave
	move.w	d0,d3
	move.w	d4,d0
	sub.w	d5,d0
	add.w	#256,d0
	moveq	#50,d1
	bsr	Wave
	add.w	d0,d3
.put:	add.w	#304,d2
	add.w	#220,d3
	move.w	d2,(a2)+
	move.w	d3,(a2)+
	addq.w	#1,d6
	cmp.w	#BALLS,d6
	bne	.ball
	addq.w	#1,d7
	cmp.w	#FRAMES,d7
	bne	.frame
	movem.l	(sp)+,d2-d7/a2
	rts
; How each frame's list begins: whose is next, the screen to show, the blitter's list, started now, and the bars.
Heads:	movem.l	d2-d5,-(sp)
	move.l	Base,d0
	add.l	#HEADS,d0
	move.l	d0,Head0
	move.l	d0,a0
	moveq	#0,d2
.head:	lea	HEAD(a0),a1
	cmp.w	#FRAMES-1,d2
	bne	.next
	move.l	Head0,a1
.next:	CLONG	COP1LCX,a1
	move.l	Screens,d0
	btst	#0,d2
	beq	.even
	add.l	#640*480,d0
.even:	CLONG	BPL1PTX,d0
	move.w	d2,d0
	mulu.w	#BLITLIST,d0
	add.l	Base,d0
	add.l	#BLITS,d0
	CLONG	COPBLITLC,d0
	CLONG	COINTREW,#$00010001
	move.w	d2,d0
	and.w	#BARSETS-1,d0
	mulu.w	#BARLIST,d0
	add.l	Base,d0
	add.l	#BARLISTS,d0
	CLONG	COP3LC,d0
	CLONG	COPJMP3,#0
	clr.l	(a0)+
	addq.w	#1,d2
	cmp.w	#FRAMES,d2
	bne	.head
	movem.l	(sp)+,d2-d5
	rts
; The bars: a colour for each line of the screen.
BarLists: movem.l d2-d7/a2-a3,-(sp)
	bsr	CopperColours
	move.l	Base,a3
	add.l	#BARLISTS,a3
	moveq	#0,d7
.set:	lea	Rows,a1
	moveq	#0,d6
.sky:	move.w	d6,d0				; dark blue, from the top and the bottom
	sub.w	#240,d0
	bpl	.down
	neg.w	d0
.down:	lsr.w	#2,d0
	move.w	d0,d1
	lsr.w	#2,d1
	lsl.w	#8,d1
	move.b	d0,d1
	move.l	d1,(a1)+
	addq.w	#1,d6
	cmp.w	#480,d6
	bne	.sky
	moveq	#0,d6
.bar:	move.w	d7,d0
	lsl.w	#4,d0				; once round in the 64
	move.w	d6,d1
	mulu.w	#56,d1
	add.w	d1,d0
	move.w	#180,d1
	bsr	Wave
	add.w	#224,d0
	lea	Rows,a1
	lea	(a1,d0.w*4),a1
	move.w	d6,d0
	cmp.w	#5,d0
	blo	.which
	subq.w	#5,d0
.which:	lsl.w	#7,d0
	lea	Bars,a2
	add.w	d0,a2
	moveq	#31,d0
.shade:	move.l	(a2)+,(a1)+
	dbra	d0,.shade
	addq.w	#1,d6
	cmp.w	#9,d6
	bne	.bar
	move.l	a3,a0
	lea	Rows,a1
	move.l	#(40<<16)|1,d2
	move.w	#479,d3
.line:	move.l	d2,(a0)+
	move.l	#$07FF8000,(a0)+
	CLONG	COLORNW,(a1)+
	add.l	#$10000,d2
	dbra	d3,.line
	bsr	Bottom
	lea	BARLIST(a3),a3
	addq.w	#1,d7
	cmp.w	#BARSETS,d7
	bne	.set
	movem.l	(sp)+,d2-d7/a2-a3
	rts
; The blitter's lists. A frame's draws the next one, on the screen that isn't shown.
WIPE	EQU	$43002800			; eight bits a pixel, D alone: nothing
SHAPE	EQU	$43004FCA			; B where A is, and what's there already where it isn't
BlitLists:
	movem.l	d2-d7/a2-a5,-(sp)
	move.l	Base,a0
	add.l	#BLITS,a0
	moveq	#0,d7
.frame:	move.l	a0,a3
	move.l	Screens,d0
	btst	#0,d7
	bne	.screen
	add.l	#640*480,d0
.screen: lsl.l	#3,d0				; the blitter counts in bits
	move.l	Base,d1
	add.l	#1024,d1
	lsl.l	#3,d1
	move.l	#$0001024C,(a0)+		; two registers from BLTASRCPTX
	move.l	d1,(a0)+
	add.l	#1024*8,d1
	move.l	d1,(a0)+
	move.l	#$00030258,(a0)+		; and four from BLTDSRCPTX: where, and how wide each is
	move.l	d0,(a0)+
	move.l	#32<<16,(a0)+
	move.l	#160<<16,(a0)+
	move.l	#640<<16,(a0)+
	move.w	d7,d0
	subq.w	#1,d0
	bsr	.places
	move.l	#WIPE,d4
	bsr	.each
	move.w	d7,d0
	addq.w	#1,d0
	bsr	.places
	move.l	#SHAPE,d4
	bsr	.each
	CLONG	COPRETC,#0
	lea	BLITLIST(a3),a0
	addq.w	#1,d7
	cmp.w	#FRAMES,d7
	bne	.frame
	movem.l	(sp)+,d2-d7/a2-a5
	rts
.places: and.w	#FRAMES-1,d0
	mulu.w	#BALLS*4,d0
	lea	Places,a2
	add.l	d0,a2
	rts
.each:	moveq	#0,d6
	moveq	#0,d5				; its colour
.ball:	lea	40(a0),a1
	CLONG	COPBLITLC,a1			; where to go on when it's done
	move.l	#$00040268,(a0)+		; five registers from the size on
	move.l	#(32<<16)|32,(a0)+
	clr.l	(a0)+
	move.l	d5,(a0)+
	move.l	(a2)+,(a0)+
	move.l	d4,(a0)+
	CLONG	COPRET,#0
	add.l	#32<<16,d5
	cmp.l	#160<<16,d5
	bne	.colour
	moveq	#0,d5
.colour: addq.w	#1,d6
	cmp.w	#BALLS,d6
	bne	.ball
	rts

; ---- One list, many times. A bar is a list that waits for a place along a line, whichever line it is, so it works at
; any height; and the frame's list calls it once for each. When its colours change they all do.
TUBES	EQU	12
TUBE	EQU	32				; how high
CELLS	EQU	41				; colours along each of its lines
TUBELIST EQU	(TUBE*(4+(CELLS*2))*4)+32
CALLS	EQU	1024
Tubes:	move.l	#64+(2*(CALLS+TUBELIST))+16,d0
	bsr	Own
	tst.l	d0
	beq	.end
	lea	T_Tubes1,a0
	moveq	#8,d0
	moveq	#9,d1
	bsr	Words1
	lea	T_Tubes2,a0
	moveq	#8,d0
	move.w	#476,d1
	bsr	Words1
	bsr	TubeColours
	move.l	Base,a0
	lea	64(a0),a0
	bsr	TubeList
	move.l	Base,a0
	add.l	#64+CALLS+TUBELIST,a0
	bsr	TubeList
	moveq	#0,d7
	bsr	TubeFrame
	bsr	Go
.frame:	move.l	Base,d0				; the one that isn't shown
	add.l	d0,d0
	add.l	#128+CALLS+TUBELIST,d0
	sub.l	Copper,d0
	move.l	d0,Copper
	addq.w	#1,d7
	bsr	TubeFrame
	move.l	Copper,$DFF000+COP1LCX
	GFX	WaitTOF
	bsr	Asked
	tst.l	d0
	beq	.frame
	bsr	Give
.end:	rts
; The bar itself, CALLS on from a0, without its colours.
TubeList: movem.l d2-d3,-(sp)
	lea	CALLS(a0),a0
	moveq	#TUBE-1,d2
.line:	move.l	#148|1,(a0)+			; when it's here, and only here, on any line
	move.l	#$800087FC,(a0)+
	CLONG	DMACONX,#$81000000
	moveq	#CELLS-1,d3
.cell:	CLONG	COLORNW,#0
	dbra	d3,.cell			; the last goes on to the end of the line
	dbra	d2,.line
	move.l	#148|1,(a0)+
	move.l	#$800087FC,(a0)+
	CLONG	COLORNW,#0
	CLONG	COPJMP2,#0
	movem.l	(sp)+,d2-d3
	rts
; Its colours: for each of its lines a rainbow of 256, darker towards the edges and with a shine that goes along.
TubeColours:
	movem.l	d2-d7/a2-a3,-(sp)
	bsr	CopperColours
	lea	Shades,a2
	moveq	#0,d6
.line:	move.w	d6,d0				; how much light: the half of a wave
	lsl.w	#4,d0
	addq.w	#8,d0
	move.w	#256,d1
	bsr	Wave
	move.w	d0,d5
	mulu.w	d0,d0
	lsr.l	#8,d0
	mulu.w	d5,d0
	lsr.l	#8,d0
	move.w	d0,d4				; and how much shine
	lea	Hues,a3
	moveq	#0,d7
.hue:	move.w	d7,d3				; which is brightest at the 128th
	sub.w	#128,d3
	bpl	.after
	neg.w	d3
.after:	neg.w	d3
	add.w	#40,d3
	bpl	.shine
	moveq	#0,d3
.shine:	mulu.w	d4,d3
	divu.w	#50,d3
	moveq	#0,d2
	moveq	#2,d1
.gun:	moveq	#0,d0
	move.b	1(a3),d0
	addq.l	#1,a3
	mulu.w	d5,d0
	lsr.l	#8,d0
	add.w	d3,d0
	cmp.w	#255,d0
	bls	.fits
	move.w	#255,d0
.fits:	lsl.l	#8,d2
	move.b	d0,d2
	dbra	d1,.gun
	addq.l	#1,a3
	move.l	d2,(a2)+
	addq.w	#1,d7
	cmp.w	#256,d7
	bne	.hue
	addq.w	#1,d6
	cmp.w	#TUBE,d6
	bne	.line
	movem.l	(sp)+,d2-d7/a2-a3
	rts
; The frame d7: the bar's colours, and the calls.
TubeFrame:
	movem.l	d2-d7/a2-a3,-(sp)
	move.l	Copper,a2
	lea	CALLS+20(a2),a0
	lea	Shades,a3
	moveq	#TUBE-1,d3
	move.w	d7,d1
	add.w	d1,d1
	neg.w	d1
.line:	move.w	d1,d0
	moveq	#CELLS-1,d2
.cell:	and.w	#255,d0
	move.l	(a3,d0.w*4),(a0)
	addq.l	#8,a0
	addq.w	#4,d0
	dbra	d2,.cell
	lea	16(a0),a0			; past the next line's wait
	lea	1024(a3),a3
	dbra	d3,.line
	move.l	a2,a0
	bsr	Bytes
	bsr	Top
	bsr	Picture
	CLONG	COLORNW,#0
	lea	CALLS(a2),a3
	moveq	#0,d6
.call:	move.w	d6,d0				; each a little behind the one above
	mulu.w	#1024/TUBES,d0
	move.w	d7,d1
	mulu.w	#9,d1
	add.w	d1,d0
	moveq	#9,d1
	move.l	a0,-(sp)
	bsr	Wave
	move.l	(sp)+,a0
	move.w	d6,d1
	mulu.w	#37,d1
	add.w	d1,d0
	add.w	#40+20,d0			; from late on the line above, to be there in time
	swap	d0
	move.w	#600|1,d0
	move.l	d0,(a0)+
	move.l	#$07FF87FC,(a0)+
	lea	24(a0),a1
	CLONG	COP2LCX,a1			; where it comes back to
	CLONG	COP3LC,a3
	CLONG	COPJMP3,#0
	addq.w	#1,d6
	cmp.w	#TUBES,d6
	bne	.call
	CLONG	DMACONX,#$01000000
	bsr	Bottom
	movem.l	(sp)+,d2-d7/a2-a3
	rts

Sine:	; nought to 127, 256 to a turn, and on past that for a row to need no wrapping
	dc.b	64,65,67,68,70,71,73,74,76,77,79,80,82,83,85,86
	dc.b	88,89,91,92,93,95,96,97,99,100,101,103,104,105,106,107
	dc.b	108,109,111,112,113,114,115,115,116,117,118,119,120,120,121,122
	dc.b	122,123,123,124,124,125,125,125,126,126,126,127,127,127,127,127
	dc.b	127,127,127,127,127,127,126,126,126,125,125,125,124,124,123,123
	dc.b	122,122,121,120,120,119,118,117,116,115,115,114,113,112,111,109
	dc.b	108,107,106,105,104,103,101,100,99,97,96,95,93,92,91,89
	dc.b	88,86,85,83,82,80,79,77,76,74,73,71,70,68,67,65
	dc.b	64,62,60,59,57,56,54,53,51,50,48,47,45,44,42,41
	dc.b	39,38,36,35,34,32,31,30,28,27,26,24,23,22,21,20
	dc.b	19,18,16,15,14,13,12,12,11,10,9,8,7,7,6,5
	dc.b	5,4,4,3,3,2,2,2,1,1,1,0,0,0,0,0
	dc.b	0,0,0,0,0,0,1,1,1,2,2,2,3,3,4,4
	dc.b	5,5,6,7,7,8,9,10,11,12,12,13,14,15,16,18
	dc.b	19,20,21,22,23,24,26,27,28,30,31,32,34,35,36,38
	dc.b	39,41,42,44,45,47,48,50,51,53,54,56,57,59,60,62
	dc.b	63,65,67,68,70,71,73,74,76,77,79,80,82,83,85,86
	dc.b	88,89,91,92,93,95,96,97,99,100,101,103,104,105,106,107
	dc.b	108,109,111,112,113,114,115,115,116,117,118,119,120,120,121,122
	dc.b	122,123,123,124,124,125,125,125,126,126,126,127,127,127,127,127
	dc.b	127,127,127,127,127,127,126,126,126,125,125,125,124,124,123,123
	dc.b	122,122,121,120,120,119,118,117,116,115,115,114,113,112,111,109
	dc.b	108,107,106,105,104,103,101,100,99,97,96,95,93,92,91,89
	dc.b	88,86,85,83,82,80,79,77,76,74,73,71,70,68,67,65
	dc.b	64,62,60,59,57,56,54,53,51,50,48,47,45,44,42,41
	dc.b	39,38,36,35,34,32,31,30,28,27,26,24,23,22,21,20
	dc.b	19,18,16,15,14,13,12,12,11,10,9,8,7,7,6,5
	dc.b	5,4,4,3,3,2,2,2,1,1,1,0,0,0,0,0
	dc.b	0,0,0,0,0,0,1,1,1,2,2,2,3,3,4,4
	dc.b	5,5,6,7,7,8,9,10,11,12,12,13,14,15,16,18
	dc.b	19,20,21,22,23,24,26,27,28,30,31,32,34,35,36,38
	dc.b	39,41,42,44,45,47,48,50,51,53,54,56,57,59,60,62
	dc.b	63,65,67,68,70,71,73,74,76,77,79,80,82,83,85,86
	dc.b	88,89,91,92,93,95,96,97,99,100,101,103,104,105,106,107
	dc.b	108,109,111,112,113,114,115,115,116,117,118,119,120,120,121,122
	dc.b	122,123,123,124,124,125,125,125,126,126,126,127,127,127,127,127
	dc.b	127,127,127,127,127,127,126,126,126,125,125,125,124,124,123,123
	dc.b	122,122,121,120,120,119,118,117,116,115,115,114,113,112,111,109
	dc.b	108,107,106,105,104,103,101,100,99,97,96,95,93,92,91,89
	dc.b	88,86,85,83,82,80,79,77,76,74,73,71,70,68,67,65
	EVEN

	SECTION	data,DATA
TEST	MACRO
	dc.l	0,0
	dc.b	0,0
	dc.l	\1,\2,\3
	dc.w	\4,\5,\6
	ENDM
Tests:	TEST	S1,Ball,0,0,0,0
	TEST	S2,Bench,0,0,0,0
	TEST	S3,Plasma,$BA1000,320,240,8
	TEST	S4,Set,0,0,0,0
	TEST	S5,Chart,$AB9000,640,480,8
	TEST	S6,Chart,$AD9000,800,560,8
	TEST	S19,Lights,$AA9000,640,480,8
	TEST	S20,HamTen,$AA9000,640,480,8
	TEST	S21,Sprites,$AA9000,640,480,8
	TEST	S22,Coppers,$AA9000,640,480,8
	TEST	S23,Sunset,$AA9000,640,480,8
	TEST	S24,Alone,$AA9000,640,480,8
	TEST	S25,Tubes,$AA9000,640,480,8
	TEST	S7,Drawing,$AA9000,640,480,8
	TEST	S8,Drawing,$AB9000,640,480,8
	TEST	S9,Drawing,$AC9000,800,560,8
	TEST	S10,Drawing,$AD9000,800,560,8
	TEST	S11,Drawing,$AE9000,1024,768,8
	TEST	S13,Drawing,$21000,320,256,8
	TEST	S14,Drawing,$29000,640,256,8
	TEST	S15,Drawing,$29024,1280,512,8
	TEST	S16,Ham,$21800,320,256,8
	TEST	S17,Card,$29000,640,256,8
	TEST	S18,Card,$AA9000,640,480,8
	dcb.b	t_SIZE,0
Topaz:	dc.l	TopazName
	dc.w	8
	dc.b	0,1
ScreenTags: dc.l $80000032
OpenMode: dc.l	0
	dc.l	$80000023
OpenWide: dc.l	0
	dc.l	$80000024
OpenHigh: dc.l	0
	dc.l	$80000025
OpenDeep: dc.l	0
	dc.l	$80000028,ProgramName,$80000036,0,$8000003A,ScreenPens,0
ScreenPens: dc.w -1
	EVEN
OverTags: dc.l	$80000064,0,$80000065,0,$80000070
OverScreen: dc.l 0
	dc.l	$8000006A
OverHears: dc.l	$00200008			; the mouse's buttons, and keys
	dc.l	$8000006B
OverIs:	dc.l	$00031900			; borderless, behind, active, and the menu button's ours
	dc.l	0
MainTags: dc.l	$80000064,0,$80000065
MainTop: dc.l	0
	dc.l	$80000076,626,$80000077,182,$8000006E,ProgramName
	dc.l	$8000006C
MainGadgets: dc.l 0
	dc.l	$8000006A,$00400274
	dc.l	$8000006B,$0000100E
	dc.l	$80000079
PublicTag: dc.l	0
	dc.l	0
ListTags: dc.l	$80080006,List,$80080035,0,$80080036,0,0
NoTags:	dc.l	0
; Its choices: what kind of gadget, where, how wide and high, its number, its words, where they go, and its tags.
Choices:
	dc.w	7,116,6,252,16,0
	dc.l	T_Screen,1,ModeTags
	dc.w	7,116,26,252,16,1
	dc.l	T_Most,1,MostTags
	dc.w	7,116,46,252,16,2
	dc.l	T_By,1,ByTags
	dc.w	7,116,66,252,16,5
	dc.l	T_Order,1,OrderTags
	dc.w	13,6,88,362,12,9
	dc.l	0,0,HelpTags1
	dc.w	13,6,100,362,12,9
	dc.l	0,0,HelpTags2
	dc.w	13,6,114,362,14,9
	dc.l	0,0,TookTags
	dc.w	1,6,134,178,18,3
	dc.l	T_Draw,16,NoTags
	dc.w	1,190,134,178,18,4
	dc.l	T_Whole,16,NoTags
	dc.w	-1,0,0,0,0,0
ModeTags: dc.l	$8008000E,ModeNames,$8008000F
ModeActive: dc.l 0,0
MostTags: dc.l	$8008000E,MostNames,$8008000F
MostActive: dc.l 0,0
ByTags:	dc.l	$8008000E
ByLabels: dc.l	0,$8008000F
ByActive: dc.l	0,$8003000E
ByOff:	dc.l	0,0
OrderTags: dc.l	$8008000E,OrderNames,$8008000F
OrderActive: dc.l 0,0
OrderNames: dc.l T_Rows,T_Edges,0
HelpTags1: dc.l	$8008000B,T_Help1,0
HelpTags2: dc.l	$8008000B,T_Help2,0
TookTags: dc.l	$8008000B,Took,$80080039,1,0
OptionTags: dc.l $80000064,40,$80000065
OptionTop: dc.l	0
	dc.l	$80000076,374,$80000077,158,$8000006E,T_Set
	dc.l	$8000006C
OptionFirst: dc.l 0
	dc.l	$8000006A,$00200244
	dc.l	$8000006B,$0000100E
	dc.l	$80000079
OptionScreen: dc.l 0
	dc.l	0
; The screens: chunky ones only. Mode, width, height, and whether it's 32K colours.
Modes:	dc.l	$BB1000
	dc.w	320,240,1
	dc.l	$BA1000
	dc.w	320,240,0
	dc.l	$AB9000
	dc.w	640,480,1
	dc.l	$AA9000
	dc.w	640,480,0
	dc.l	$AD9000
	dc.w	800,560,1
	dc.l	$AC9000
	dc.w	800,560,0
	dc.l	$AE9000
	dc.w	1024,768,0
ModeNames: dc.l	M_0,M_1,M_2,M_3,M_4,M_5,M_6,0
MostNames: dc.l	I_0,I_1,I_2,I_3,I_4,I_5,I_6,0
ByNames: dc.l	0,T_Dsp,0
ByOne:	dc.l	0,0
Float28: dc.l	$31800000			; 1/2^28, 1/2^59 and 4
Float59: dc.l	$22000000
Float4:	dc.l	$40800000
	CNOP	0,4
; What the DSP runs, from dsp-mandelbrot: the part that takes the rest into its own memory, the job,
; and how long the rest is.
DspProgram:
	dc.l	$9D00040E,$946F0034,$9CE11817,$80000000,$1DE1F1D0,$C002F220,$90425003,$98041020
	dc.l	$9CE51817,$80000000,$8E001005,$9CE11817,$80000000,$9DE11017,$80240000,$80000000
DspJob:	dc.l	0,83
	dc.l	$9D00040E,$1CEEF1D0,$C001F100,$90215003,$94410004,$94610008,$9481000C,$C006F368
	dc.l	$90C65003,$94E60004,$950E0000,$9CEA4000,$950E0008,$9CF94000,$950E0014,$9CF84000
	dc.l	$80000000,$9638FFFF,$96A00000,$950E001C,$9CED4000,$80000000,$988DA82D,$9AED0008
	dc.l	$814FFFE4,$80000000,$950E0004,$9CEB4000,$9805A820,$9BC503FF,$9A250002,$980B5825
	dc.l	$7C002F87,$9805A820,$9BC50007,$9A25000B,$98052839,$700E0020,$98095020,$950E000C
	dc.l	$9CF34000,$80000000,$9A930002,$7C002787,$80000000,$9DE00800,$9DE01000,$98148820
	dc.l	$700E0018,$30000407,$30200407,$30401807,$80000000,$80000000,$80000000,$80000000
	dc.l	$20000C07,$20401807,$20205007,$830F0014,$64240410,$60840808,$0E8FFFE0,$68440807
	dc.l	$802F0008,$9808C020,$98888834,$9A880001,$9D482817,$0E6FFF90,$80000000,$96B50001
	dc.l	$950E0018,$9DF54000,$950E0010,$9CE84000,$80000000,$98E0A828,$816FFF0C,$80000000
	dc.l	$802FFFF8,$80000000,$80000081,$00000064
; For HAM10: the line its words are on, how many lines of picture, and which bits of a gun; then the words; and for red,
; green and blue what it begins with, and how much more it has a pixel along and a line down, in 65536ths.
Bands:	dc.w	0,126,$FF,0
	dc.l	T_Ham10,0,26152,0, 0,0,133693, 255<<16,-26152,0
	dc.w	140,126,$FC,0
	dc.l	T_Ham8,0,26152,0, 0,0,133693, 255<<16,-26152,0
	dc.w	280,86,$FF,0
	dc.l	T_Ham10,24<<16,8192,0, 40<<16,4096,0, 88<<16,6144,0
	dc.w	380,86,$FC,0
	dc.l	T_Ham8,24<<16,8192,0, 40<<16,4096,0, 88<<16,6144,0
	dc.w	-1
Dots:	dc.b	0,128,32,160,192,64,224,96,48,176,16,144,240,112,208,80
Order:	dc.b	0,1,13,9,2,3,4,14,10,5,6,7,8,15,11,12
Lines:	dc.l	L1,L2,L3,L4,L5,L6,0
Hatch:	dc.w	$8888,$4444,$2222,$1111
DosName:	dc.b	"dos.library",0
GfxName:	dc.b	"graphics.library",0
IntName:	dc.b	"intuition.library",0
GadName:	dc.b	"gadtools.library",0
TopazName:	dc.b	"topaz.font",0
ProgramName:	dc.b	"AAA Tests",0
T_Start:	dc.b	"Start",0
T_Ball:	dc.b	"Boing",0
T_Bench: dc.b	"Bench",0
T_Is:	dc.b	"Chips: AAA",0
T_Isnt:	dc.b	"Chips: not AAA",0
T_Gfx:	dc.b	"graphics.library %ld.%ld",0
T_Memory: dc.b	"Free: %ld K fast, %ld K chip",0
T_No:	dc.b	"This Amiga can't show that.",0
T_Rate:	dc.b	"Plasma: %ld.%ld frames a second",0
T_Card1: dc.b	"With a genlock, its video shows wherever this is black.",0
T_Card2: dc.b	"In Limoniter: Genlock, Video, beside the Amiga's screen.",0
L1:	dc.b	"Choose a test and press Start.",0
L2:	dc.b	"A click or a key ends it.",0
L3:	dc.b	" ",0
L4:	dc.b	"The ball has the whole machine.",0
L5:	dc.b	"A click restarts the Amiga.",0
L6:	dc.b	" ",0
Words:	dc.b	"Hello AAA world! Hello AAA world! Hello AAA world! Hello AAA world! Hello AAA world! "
S1:	dc.b	"The boing ball (hardware)",0
S2:	dc.b	"OS Bench: how fast it draws",0
S3:	dc.b	"Plasma, 320x240",0
S4:	dc.b	"Mandelbrot's set, to go into",0
S5:	dc.b	"Colours, 640x480, 32K",0
S6:	dc.b	"Colours, 800x560, 32K",0
S7:	dc.b	"Drawing, 640x480, 256",0
S8:	dc.b	"Drawing, 640x480, 32K",0
S9:	dc.b	"Drawing, 800x560, 256",0
S10:	dc.b	"Drawing, 800x560, 32K",0
S11:	dc.b	"Drawing, 1024x768, 256",0
S13:	dc.b	"Drawing, planes, 320x256",0
S14:	dc.b	"Drawing, planes, 640x256",0
S15:	dc.b	"Drawing, planes, 1280x512",0
S16:	dc.b	"HAM8, 320x256",0
S17:	dc.b	"Genlock card, planes",0
S18:	dc.b	"Genlock card, 640x480",0
S19:	dc.b	"24-bit chunky, 640x480",0
S20:	dc.b	"HAM10, 640x480",0
S21:	dc.b	"Sprites, 640x480",0
S22:	dc.b	"The copper, 640x480",0
S23:	dc.b	"Copper: 38,400 colours",0
S24:	dc.b	"Copper: balls by itself",0
S25:	dc.b	"Copper: one list, 12 bars",0
M_0:	dc.b	"320x240, 32K colours",0
M_1:	dc.b	"320x240, 256 colours",0
M_2:	dc.b	"640x480, 32K colours",0
M_3:	dc.b	"640x480, 256 colours",0
M_4:	dc.b	"800x560, 32K colours",0
M_5:	dc.b	"800x560, 256 colours",0
M_6:	dc.b	"1024x768, 256 colours",0
I_0:	dc.b	"64",0
I_1:	dc.b	"128",0
I_2:	dc.b	"256",0
I_3:	dc.b	"512",0
I_4:	dc.b	"1024",0
I_5:	dc.b	"2048",0
I_6:	dc.b	"4096",0
T_020:	dc.b	"68020",0
T_030:	dc.b	"68030",0
T_040:	dc.b	"68040",0
T_060:	dc.b	"68060",0
T_Dsp:	dc.b	"DSP3210",0
T_Set:	dc.b	"Mandelbrot's set",0
T_Screen: dc.b	"Screen",0
T_Most:	dc.b	"Iterations",0
T_By:	dc.b	"Drawn by",0
T_Order: dc.b	"In what order",0
T_Rows:	dc.b	"Row by row",0
T_Edges: dc.b	"Round the edges, then fill",0
T_Draw:	dc.b	"Draw",0
T_Whole: dc.b	"Draw the whole set",0
T_Help1: dc.b	"Drag a box to go in, right button to go out.",0
T_Help2: dc.b	"+ -: iterations. D: DSP. T: trace. Esc: end.",0
T_Took:	dc.b	"%s, %ld iterations: %ld.%02ld s",0
T_Keys:	dc.b	"Drag: in  Right button: out  Esc: end",0
T_Near:	dc.b	"These numbers can't go in any further.",0
T_Sunset1: dc.b	"80 new 24-bit colours on every line, each line's by one instruction.",0
T_Sunset2: dc.b	"The AA chips' copper has time for about a dozen on a line as short as these.",0
T_Alone1: dc.b	"The copper gives the blitter 96 blits a frame, and itself the next list.",0
T_Alone2: dc.b	"It does so while it draws the bars. The processor has nothing left to do.",0
T_Tubes1: dc.b	"One list draws a bar at any height, and the frame's list calls it 12 times.",0
T_Tubes2: dc.b	"Change its colours and they all change.",0
T_Sprites1: dc.b "In front: two balls of 128 x 128 and 15 colours, a pair of sprites each.",0
T_Sprites2: dc.b "Behind: twenty of 32 x 32 and 3 colours, from the other four sprites.",0
T_Copper: dc.b	"COPPER",0
T_Copper1: dc.b	"Above: three changes a line. Below: as many as the copper can make.",0
T_Copper2: dc.b	"The picture under it all is six letters, and doesn't change.",0
T_Ham10: dc.b	"HAM10: 8 bits a gun, 16.7 million colours",0
T_Ham8:	dc.b	"The same with the 6 bits a gun of HAM8",0
	EVEN

	SECTION	room,BSS
Message: ds.l	1
DosBase: ds.l	1
GfxBase: ds.l	1
IntBase: ds.l	1
GadBase: ds.l	1
Font:	ds.l	1
Public:	ds.l	1
Visual:	ds.l	1
Gadgets: ds.l	1
MainWindow: ds.l 1
Screen:	ds.l	1
Over:	ds.l	1
Rast:	ds.l	1
Raster:	ds.l	1
Count:	ds.l	1
Began:	ds.l	3
Ended:	ds.l	3
Chunky:	ds.l	5
List:	ds.l	3
	ds.w	1
TopEdge: ds.w	1
LeftEdge: ds.w	1
Selected: ds.w	1
New:	ds.b	32
AreaInfo: ds.b	24
AreaRoom: ds.b	120
TmpRas:	ds.b	8
Line:	ds.b	80
Padded:	ds.b	48
Said:	ds.b	80
	EVEN
Palette: ds.l	256*3+2
Pixels:	ds.b	16384
; Mandelbrot's set. The place that's looked at has 60 bits after the point.
MiddleX: ds.l	2
MiddleY: ds.l	2
Height:	ds.l	2
Step:	ds.l	2
Map:	ds.l	1
MapSize: ds.l	1
Asks:	ds.l	1				; pixels the DSP's been asked for
Steps:	ds.l	1
TraceLeft: ds.w	1
Phase:	ds.w	1
ScanX:	ds.w	1
ScanY:	ds.w	1
AtX:	ds.w	1				; the walk
AtY:	ds.w	1
Way:	ds.w	1
FirstWay: ds.w	1
Colour:	ds.w	1
Island:	ds.w	1
NextStep: ds.l	2
Most:	ds.l	1
Start:	ds.l	1
Stamp:	ds.l	3
Job:	ds.l	1
OptionGadgets: ds.l 1
Engine:	ds.w	1
HaveDsp: ds.w	1
Asking:	ds.w	1
SetMode: ds.w	1
SetMost: ds.w	1
SetBy:	ds.w	1
Tracing:	ds.w	1				; 1 to trace the edges
TwoBytes: ds.w	1
RowAt:	ds.w	1
ColAt:	ds.w	1
Doing:	ds.w	1
ToDo:	ds.w	1
Finished: ds.w	1
InfoOn:	ds.w	1
Backs:	ds.w	1
MouseAt: ds.w	2				; across and down
DragFrom: ds.w	2
DragStart: ds.l	1
DragInfo: ds.w	1
BoxLeft: ds.w	1
BoxTop:	ds.w	1
BoxWide: ds.w	1
BoxHigh: ds.w	1
BoxNext: ds.w	4
Chosen:	ds.b	t_SIZE
Took:	ds.b	80
Counts:	ds.w	32
Columns: ds.l	2*1024
Downs:	ds.l	2*768
Befores: ds.l	6*64
Under:	ds.b	KEPT*2048
RoomSize: ds.l	1
Room:	ds.l	1
Base:	ds.l	1
Copper:	ds.l	1
Moving:	ds.l	1
Planes:	ds.l	1
HamRed:	ds.l	1
HamGreen: ds.l	1
HamBlue: ds.l	1
Waves:	ds.w	1024
Hues:	ds.l	256
Sky:	ds.l	320
Rows:	ds.l	480+32
Bars:	ds.l	5*32
Across:	ds.w	64
SkyLists: ds.l	1
Pattern: ds.l	1
Head0:	ds.l	1
Screens: ds.l	1
SkyGuns: ds.w	4
Dither:	ds.b	704*4
Places:	ds.l	256*48
Shades:	ds.l	32*256
	END
