; ch03_screen.s - a screen of 32,768 colours of the system's own, drawn on by its calls: old ones and Kickstart 3.3's.
;
; The AAA Programming Manual, chapter 3. CC0: use it for anything.
; Press F9 to run it, with the Amiga set to one of the AAA models. A click or a key ends it.

	include	"os.i"

	MACHINE	68030
WIDE	equ	640
HIGH	equ	480
MODE	equ	$00AB9000		; AAA:640x480 32K Colours

	SECTION	code,CODE
Start:	movem.l	d2-d7/a2-a6,-(sp)
	moveq	#20,d7			; what AmigaDOS is told if it can't be done
	; Version 43 of graphics.library has the new calls. An older one, and so a machine without the chips, hasn't.
	move.l	4.w,a6
	lea	GfxName,a1
	moveq	#43,d0
	jsr	_LVOOpenLibrary(a6)
	move.l	d0,GfxBase
	beq	.end
	lea	IntName,a1
	moveq	#39,d0
	jsr	_LVOOpenLibrary(a6)
	move.l	d0,IntBase
	beq	.nointuition
	; Is the mode there? 0 says yes.
	move.l	GfxBase,a6
	move.l	#MODE,d0
	jsr	_LVOModeNotAvailable(a6)
	tst.l	d0
	bne	.nomode
	; A screen, and a window over all of it, which hears the mouse and keys.
	move.l	IntBase,a6
	sub.l	a0,a0
	lea	ScreenTags,a1
	jsr	_LVOOpenScreenTagList(a6)
	move.l	d0,Screen
	beq	.nomode
	move.l	d0,OnScreen
	sub.l	a0,a0
	lea	WindowTags,a1
	jsr	_LVOOpenWindowTagList(a6)
	move.l	d0,Window
	beq	.nowindow
	move.l	d0,a0
	move.l	wd_RPort(a0),a5

	bsr	Draw
	moveq	#0,d7

	; Till there's a click or a key.
	move.l	4.w,a6
	move.l	Window,a0
	move.l	wd_UserPort(a0),a2
.wait:	move.l	a2,a0
	jsr	_LVOWaitPort(a6)
	move.l	a2,a0
	jsr	_LVOGetMsg(a6)
	tst.l	d0
	beq	.wait
	move.l	d0,a1
	jsr	_LVOReplyMsg(a6)

	move.l	IntBase,a6
	move.l	Window,a0
	jsr	_LVOCloseWindow(a6)
.nowindow:
	move.l	IntBase,a6
	move.l	Screen,a0
	jsr	_LVOCloseScreen(a6)
.nomode:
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

; On the RastPort a5.
Draw:	move.l	GfxBase,a6
	; A sky: a row at a time of three bytes to a pixel, red, green and blue, which is format 0.
	moveq	#0,d6
.row:	lea	Row,a0
	move.w	#WIDE-1,d0
	move.w	d6,d1			; redder and lighter downwards
	lsr.w	#1,d1
	move.w	d6,d2
	lsr.w	#2,d2
	add.w	#40,d2
	move.w	#200,d3
	sub.w	d1,d3
	lsr.w	#1,d3
	add.w	#60,d3
.pixel:	move.b	d1,(a0)+
	move.b	d2,(a0)+
	move.b	d3,(a0)+
	dbra	d0,.pixel
	move.l	a5,a0
	moveq	#0,d0			; from here
	move.l	d6,d1
	move.l	#WIDE-1,d2		; to here, itself included
	move.l	d6,d3
	lea	Row,a2
	move.l	#WIDE*3,d4		; bytes from one row of it to the next
	moveq	#0,d5			; the format
	jsr	_LVOWriteRGBPixels(a6)
	addq.w	#1,d6
	cmp.w	#HIGH,d6
	bne	.row
	; Blocks of one colour, which isn't a pen's: $00RRGGBB.
	moveq	#0,d6
.block:	move.l	a5,a0
	move.w	d6,d0
	mulu.w	#72,d0
	add.w	#40,d0
	move.l	#300,d1
	move.l	d0,d2
	add.w	#55,d2
	move.l	#380,d3
	move.l	d6,d4
	mulu.l	#$200C18,d4
	jsr	_LVOFillRGB(a6)
	addq.w	#1,d6
	cmp.w	#8,d6
	bne	.block
	; And what 3.1 has works as it does on any screen: a pen, a place and words.
	move.l	a5,a1
	moveq	#1,d0
	jsr	_LVOSetAPen(a6)
	move.l	a5,a1
	moveq	#0,d0
	jsr	_LVOSetDrMd(a6)
	move.l	a5,a1
	moveq	#40,d0
	moveq	#60,d1
	jsr	_LVOMove(a6)
	move.l	a5,a1
	lea	Words,a0
	moveq	#WordsEnd-Words,d0
	jmp	_LVOText(a6)

	SECTION	data,DATA
ScreenTags:
	dc.l	SA_DisplayID,MODE
	dc.l	SA_Width,WIDE,SA_Height,HIGH
	dc.l	SA_Depth,8		; pens. 15 does too, and there are 256 either way
	dc.l	SA_Title,Name,SA_ShowTitle,0
	dc.l	SA_Pens,Pens,0
WindowTags:
	dc.l	WA_Left,0,WA_Top,0
	dc.l	WA_CustomScreen
OnScreen: dc.l	0
	dc.l	WA_IDCMP,IDCMP_MOUSEBUTTONS|IDCMP_VANILLAKEY
	dc.l	WA_Flags,WFLG_QUIET,0
Pens:	dc.w	-1
GfxName: dc.b	"graphics.library",0
IntName: dc.b	"intuition.library",0
Name:	dc.b	"The AAA Programming Manual",0
Words:	dc.b	"32,768 colours, and the calls of 1985"
WordsEnd:
	EVEN

	SECTION	variables,BSS
GfxBase: ds.l	1
IntBase: ds.l	1
Screen:	ds.l	1
Window:	ds.l	1
Row:	ds.b	WIDE*3
