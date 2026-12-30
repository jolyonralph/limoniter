; start.i - takes an AAA Amiga for a program that goes to the chips, and gives it back afterwards.
;
; The AAA Programming Manual, chapter 6. CC0: use it for anything.
;
; Include aaa.i and then this at the start of a program, and write two things of your own:
;
;   Init     called once, with the blitter on and the picture off: draw, build a copper list, put it in COP1LCX
;   Frame    called at the start of every frame after that
;
; Each has CUSTOM in a5, and may change any register but a7. A click ends the program. One that has more to put away
; than the chips' own things has LEAVE equ 1 before the include, and a Leave to be called at the end.
;
; There are two ways in. From AmigaDOS it opens a screen of 640x480, which sets the monitor up, stops the system, and
; at the end starts it again and closes the screen: the system's display comes back by itself. Four bytes further on is
; the way in for a machine with no system, from a boot block or a ROM: it sets the monitor up by itself, and never ends.
;
; Both have the display at 640x480, 31 kHz and 60 frames a second, its first pixel at line 40 and pixel 258. With
; TELEVISION equ 1 before the include it's a PAL television's instead, for programs that were written for one: 50 frames
; a second, 312 lines, and a picture that by custom starts at line $2C and the same pixel. Top isn't for that one.

	ifnd	AUTOEXIT
AUTOEXIT	equ	0		; not 0: it ends by itself after so many frames
	endc
	ifnd	TELEVISION
TELEVISION	equ	0
	endc
	ifnd	LEAVE
LEAVE	equ	0
	endc

	MACHINE	68030

	SECTION	start,CODE
START:	bra.w	FromDos
	bra.w	Bare

; ---- From AmigaDOS.
FromDos:
	movem.l	d2-d7/a2-a6,-(sp)
	moveq	#20,d7			; what AmigaDOS is told
	move.l	4.w,a6
	move.w	CUSTOM+VPOSR,d0
	and.w	#$6000,d0
	cmp.w	#$4000,d0		; bits 14 and 13 are 1 and 0 on AAA, and on nothing else
	bne	.end
	lea	GfxName(pc),a1
	moveq	#43,d0			; Kickstart 3.3's
	jsr	-552(a6)		; OpenLibrary
	move.l	d0,d5
	beq	.end
	lea	IntName(pc),a1
	moveq	#39,d0
	jsr	-552(a6)
	move.l	d0,d6
	beq	.nointuition
	move.l	d6,a6
	sub.l	a0,a0
	lea	Tags(pc),a1
	jsr	-612(a6)		; OpenScreenTagList
	move.l	d0,d4
	beq	.noscreen
	move.l	d5,a6
	jsr	-456(a6)		; OwnBlitter
	jsr	-228(a6)		; WaitBlit
	jsr	-270(a6)		; WaitTOF: the new screen's on show after two
	jsr	-270(a6)
	move.l	4.w,a6
	jsr	-120(a6)		; Disable: no interrupts, and so no other tasks

	lea	CUSTOM,a5
	movem.l	d4-d6,-(sp)
	move.l	DMACONRX(a5),-(sp)	; the 32-bit channels, and the priorities
	move.w	2(a5),-(sp)		; DMACONR: the 16-bit ones
	move.w	ADKCONR(a5),-(sp)
	bsr	Run
	; The system's own copper list, which it takes to be there still, and nothing of ours in what it doesn't write.
	move.l	12(sp),a0		; GfxBase, which is the middle one of the three put away first
	move.w	#0,BPLCON3(a5)
	move.l	38(a0),COP1LCX(a5)	; its copinit
	; What was on is on again. The old register first: the new one puts away the old channels it's asked for.
	move.l	#-1,BLTPMSKX(a5)
	move.w	#$7FFF,ADKCON(a5)
	move.w	(sp)+,d0
	or.w	#$8000,d0
	move.w	d0,ADKCON(a5)
	move.w	(sp)+,d0
	and.w	#$07FF,d0
	or.w	#$8000,d0
	move.w	d0,DMACON(a5)
	move.l	(sp)+,d0
	and.l	#$01FF9FFF,d0
	or.l	#SETCLRX,d0
	move.l	d0,DMACONX(a5)
	movem.l	(sp)+,d4-d6

	move.l	4.w,a6
	jsr	-126(a6)		; Enable
	move.l	d5,a6
	jsr	-462(a6)		; DisownBlitter
	move.l	d6,a6
	move.l	d4,a0
	jsr	-66(a6)			; CloseScreen, and the system makes its own display again
	moveq	#0,d7
.noscreen:
	move.l	4.w,a6
	move.l	d6,a1
	jsr	-414(a6)		; CloseLibrary
.nointuition:
	move.l	4.w,a6
	move.l	d5,a1
	jsr	-414(a6)
.end:	move.l	d7,d0
	movem.l	(sp)+,d2-d7/a2-a6
	rts

GfxName: dc.b	"graphics.library",0
IntName: dc.b	"intuition.library",0
	EVEN
	ifeq	TELEVISION
Tags:	dc.l	$80000032,$00AA9000	; SA_DisplayID: 640x480 in 256 colours
	dc.l	$80000025,8		; SA_Depth
	else
Tags:	dc.l	$80000032,$00021000	; PAL's low resolution
	dc.l	$80000025,1
	endc
	dc.l	$80000038,1		; SA_Quiet
	dc.l	0

; ---- With no system.
Bare:	move.w	#$2700,sr
	lea	CUSTOM,a5
	ifeq	TELEVISION
	; The monitor: 910 pixels to a line at 28.6 MHz, and 525 lines. Chapter 7 has the numbers for others.
	move.w	#$0010,BEAMCON0(a5)	; what was set is let go
	move.l	#909,HTOTALX(a5)
	move.l	#$48,HSSTRTX(a5)
	move.l	#$8C,HSSTOPX(a5)
	move.l	#24,HBSTRTX(a5)
	move.l	#258,HBSTOPX(a5)
	move.w	#524,VTOTAL(a5)
	move.w	#0,VBSTRT(a5)
	move.w	#36,VBSTOP(a5)
	move.w	#10,VSSTRT(a5)
	move.w	#12,VSSTOP(a5)
	move.w	#$0410,BEAMCON0(a5)	; the beam on, and those registers locked
	else
	; A PAL television: 908 pixels to a line at 14.2 MHz, and 313 lines.
	move.w	#$0010,BEAMCON0(a5)
	move.l	#907,HTOTALX(a5)
	move.l	#$48,HSSTRTX(a5)
	move.l	#$8C,HSSTOPX(a5)
	move.l	#$20,HBSTRTX(a5)
	move.l	#$AE,HBSTOPX(a5)
	move.w	#312,VTOTAL(a5)
	move.w	#0,VBSTRT(a5)
	move.w	#25,VBSTOP(a5)
	move.w	#$0430,BEAMCON0(a5)
	endc
	bsr	Run
.stay:	bra	.stay

; ---- The program itself, which has the machine from here.
Run:	move.l	#$01FF8BFF,DMACONX(a5)	; all DMA off, of both kinds
	move.w	#$07FF,DMACON(a5)
	move.w	#$7FFF,INTREQ(a5)
	move.l	#-1,BLTPMSKX(a5)	; every plane may be written
	move.l	#SETCLRX|DMAEN|BLTENX|BBRSTENX,DMACONX(a5)
	bsr	Init
	bsr	WaitFrame
	move.l	#SETCLRX|DMAEN|BPLEN|COPENX,DMACONX(a5)
	move.l	#AUTOEXIT,-(sp)
.up:	btst	#6,$BFE001		; the button may still be down from the click that started it
	beq	.up
.loop:	bsr	WaitFrame
	bsr	Frame
	subq.l	#1,(sp)
	beq	.over
	btst	#6,$BFE001
	bne	.loop
.over:	addq.l	#4,sp
	ifne	LEAVE
	bsr	Leave
	endc
	bsr	WaitBlitter
	move.l	#$010F80EF,DMACONX(a5)	; the copper, sprites, overlay and sounds
	move.w	#$00AF,DMACON(a5)
	move.l	#$00F00000,DMACONX(a5)
	move.l	#0,COINTREW(a5)
	rts

; The start of the next frame, and never one that's begun already: a Frame that took too long would otherwise begin again
; at once, and draw on the picture that's still being shown. The bit's put away twice, as a fast processor may look
; before it has gone.
WaitFrame:
	move.w	#$0020,INTREQ(a5)
	move.w	#$0020,INTREQ(a5)
WaitBlank:
	btst	#5,INTREQRX+3(a5)
	beq	WaitBlank
	rts

WaitBlitter:
	btst	#6,DMACONRX+2(a5)
	bne	WaitBlitter
	rts

; The start of a copper list at a0 for a picture of 640x480 with d0 for BPLCON0 and d1 for BPLCON3. The picture's
; address, and whatever else it needs, come after it.
Top:	CLONG	DIWSTRTX,#(40<<16)|258
	CLONG	DIWSTOPX,#(520<<16)|898
	CWORD	DDFSTRT,#$8036		; pixel 218, which is 40 before the picture
	CWORD	DDFSTOP,#$80CE		; and 640 less 32 after that
	CWORD	BPLCON1,#0
	CWORD	BPLCON2,#0
	CWORD	BPLCON4,#$0011
	CWORD	BPL1MOD,#0
	CWORD	BPL2MOD,#0
	CWORD	BPLCON3,d1
	CWORD	BPLCON0,d0
	rts
