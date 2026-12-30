; ch05_anyamiga.s - the tunnel again, for any Amiga with 256 colours: pixels of the chips' own on AAA, and planes on the
; A1200, A4000 and 3000+ (AA). One program, that asks what there is and goes by the answers.
;
; The AAA Programming Manual, chapter 5. CC0: use it for anything.

	include	"os.i"

	MACHINE	68020
WIDE	equ	320
HIGH	equ	240
AAAMODE	equ	$00BA1000		; AAA:320x240 256 Colours
AAMODE	equ	$00021000		; PAL's low resolution, and NTSC's is $00011000

	SECTION	code,CODE
Start:	movem.l	d2-d7/a2-a6,-(sp)
	moveq	#20,d7
	move.l	4.w,a6
	lea	GfxName,a1
	moveq	#39,d0			; AA's: version 3.0 of the system is enough
	jsr	_LVOOpenLibrary(a6)
	move.l	d0,GfxBase
	beq	.end
	lea	IntName,a1
	moveq	#39,d0
	jsr	_LVOOpenLibrary(a6)
	move.l	d0,IntBase
	beq	.nointuition
	; Has it the mode? The question can be asked of any version from 36 on, and 0 is yes. Never ask what chips there
	; are, or what the version is, to find out what a screen can be.
	move.l	GfxBase,a6
	move.l	#AAAMODE,d0
	jsr	_LVOModeNotAvailable(a6)
	tst.l	d0
	beq	.mode
	move.l	#AAMODE,ScreenTags+4
	; The AA chips are kept to what the ECS ones do till SetPatch has run, which a disk that boots into a program of
	; its own may not have. This asks for the best there is, and does no harm if it's been done.
	moveq	#-1,d0
	jsr	_LVOSetChipRev(a6)
.mode:	move.l	IntBase,a6
	sub.l	a0,a0
	lea	ScreenTags,a1
	jsr	_LVOOpenScreenTagList(a6)
	move.l	d0,Screen
	beq	.noscreen
	move.l	d0,OnScreen
	bsr	Colours
	bsr	Tables
	sub.l	a0,a0
	lea	WindowTags,a1
	move.l	IntBase,a6
	jsr	_LVOOpenWindowTagList(a6)
	move.l	d0,Window
	beq	.nowindow
	moveq	#0,d7

.frame:	bsr	Work
	move.l	GfxBase,a6
	jsr	_LVOWaitTOF(a6)
	bsr	Show
	addq.l	#1,Now
	move.l	4.w,a6
	move.l	Window,a0
	move.l	wd_UserPort(a0),a0
	jsr	_LVOGetMsg(a6)
	tst.l	d0
	beq	.frame
	move.l	d0,a1
	jsr	_LVOReplyMsg(a6)

	move.l	IntBase,a6
	move.l	Window,a0
	jsr	_LVOCloseWindow(a6)
.nowindow:
	move.l	IntBase,a6
	move.l	Screen,a0
	jsr	_LVOCloseScreen(a6)
.noscreen:
	move.l	4.w,a6
	move.l	IntBase,a1
	jsr	_LVOCloseLibrary(a6)
.nointuition:
	move.l	4.w,a6
	move.l	GfxBase,a1
	jsr	_LVOCloseLibrary(a6)
.end:	move.l	d7,d0
	movem.l	(sp)+,d2-d7/a2-a6
	rts

; The whole picture to the screen. LockChunky is only there from version 43 on: before that there's no such place to jump
; to. And it says 0 for a bitmap of planes, which a screen still may be. WriteChunkyPixels does for both of those, as
; 3.1 has had it since version 40; it makes planes of them if that's what they have to be.
Show:	move.l	GfxBase,a6
	cmp.w	#43,20(a6)		; lib_Version
	blo	.planes
	move.l	Screen,a0
	lea	sc_BitMap(a0),a0
	lea	Info,a1
	jsr	_LVOLockChunky(a6)
	tst.l	d0
	beq	.planes			; not a bitmap of pixels, so there's nothing locked
	; A row at a time, since a row may be longer in memory than it is on the screen.
	move.l	d0,a1
	lea	Picture,a0
	move.l	Info+lc_BytesPerRow,d1
	sub.l	#WIDE,d1
	move.w	#HIGH-1,d3
.row:	moveq	#(WIDE/16)-1,d2
.copy:	move.l	(a0)+,(a1)+
	move.l	(a0)+,(a1)+
	move.l	(a0)+,(a1)+
	move.l	(a0)+,(a1)+
	dbra	d2,.copy
	add.l	d1,a1
	dbra	d3,.row
	move.l	Screen,a0
	lea	sc_BitMap(a0),a0
	jmp	_LVOUnlockChunky(a6)

.planes: cmp.w	#40,20(a6)		; and before 3.1 there's only WritePixelArray8, or a routine of your own
	blo	.end
	move.l	Window,a0
	move.l	wd_RPort(a0),a0
	moveq	#0,d0
	moveq	#0,d1
	move.l	#WIDE-1,d2
	move.l	#HIGH-1,d3
	lea	Picture,a2
	move.l	#WIDE,d4
	jsr	_LVOWriteChunkyPixels(a6)
.end:	rts

; Each pixel is how far it is from the middle, and how far round, both moved by time and put together.
Work:	lea	Far,a0
	lea	Round,a1
	lea	Picture,a2
	move.l	Now,d3
	move.w	d3,d4
	add.w	d3,d3
	move.l	#(WIDE*HIGH)-1,d2
.pixel:	move.b	(a0)+,d0
	add.b	d3,d0
	move.b	(a1)+,d1
	add.b	d4,d1
	eor.b	d1,d0
	move.b	d0,(a2)+
	subq.l	#1,d2
	bpl	.pixel
	rts

; For each pixel: 8192 over how far it is, and an angle that's near enough, 64 to a quarter, by dividing.
Tables:	lea	Far,a0
	lea	Round,a1
	move.w	#-HIGH/2,d1
.row:	move.w	#-WIDE/2,d0
.pixel:	move.w	d0,d2
	bpl	.right
	neg.w	d2
.right:	move.w	d1,d3
	bpl	.below
	neg.w	d3
.below:	; About the longer of the two and three eighths of the shorter.
	move.w	d2,d4
	move.w	d3,d5
	cmp.w	d4,d5
	bls	.longer
	exg	d4,d5
.longer: mulu.w	#3,d5
	lsr.w	#3,d5
	add.w	d5,d4
	addq.w	#1,d4
	move.l	#8192,d5
	divu.w	d4,d5
	move.b	d5,(a0)+
	move.w	d2,d4
	add.w	d3,d4
	bne	.angle
	moveq	#1,d4
.angle:	moveq	#0,d5
	move.w	d3,d5
	lsl.l	#6,d5
	divu.w	d4,d5
	tst.w	d0
	bpl	.across
	neg.w	d5
	add.w	#128,d5
.across: tst.w	d1
	bpl	.down
	neg.w	d5
.down:	move.b	d5,(a1)+
	addq.w	#1,d0
	cmp.w	#WIDE/2,d0
	bne	.pixel
	addq.w	#1,d1
	cmp.w	#HIGH/2,d1
	bne	.row
	rts

; 256 colours by LoadRGB32: how many and the first, then 32 bits each of red, green and blue, then nothing.
Colours: lea	Palette,a0
	move.l	#256<<16,(a0)+
	moveq	#0,d0
.next:	move.w	d0,d1			; up and down again
	btst	#7,d1
	beq	.up
	not.w	d1
.up:	and.w	#127,d1
	add.w	d1,d1
	move.b	d1,(a0)
	lsr.w	#1,d1
	move.b	d1,4(a0)
	move.w	#160,d2
	sub.w	d1,d2
	move.b	d2,8(a0)
	lea	12(a0),a0
	addq.w	#1,d0
	cmp.w	#256,d0
	bne	.next
	clr.l	(a0)
	move.l	Screen,a0
	lea	sc_ViewPort(a0),a0
	lea	Palette,a1
	move.l	GfxBase,a6
	jmp	_LVOLoadRGB32(a6)

	SECTION	data,DATA
ScreenTags:
	dc.l	SA_DisplayID,AAAMODE,SA_Width,WIDE,SA_Height,HIGH,SA_Depth,8,SA_Quiet,1,SA_ShowTitle,0,0
WindowTags:
	dc.l	WA_Left,0,WA_Top,0
	dc.l	WA_CustomScreen
OnScreen: dc.l	0
	dc.l	WA_IDCMP,IDCMP_MOUSEBUTTONS|IDCMP_VANILLAKEY
	dc.l	WA_Flags,WFLG_QUIET,0
GfxName: dc.b	"graphics.library",0
IntName: dc.b	"intuition.library",0
	EVEN

	SECTION	variables,BSS
GfxBase: ds.l	1
IntBase: ds.l	1
Screen:	ds.l	1
Window:	ds.l	1
Now:	ds.l	1
Info:	ds.b	lc_SIZE
Palette: ds.l	2+(256*3)
Far:	ds.b	WIDE*HIGH
Round:	ds.b	WIDE*HIGH
Picture: ds.b	WIDE*HIGH
