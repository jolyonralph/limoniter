; ch15_timing.s - how long things take: the blitter's work and the processor's, with no picture being fetched, one of
; 256 colours, and one of 32,768. Each of them is a bar, three to a group, and a pixel long for each line of the display
; that it took (31.8 microseconds). The numbers go out of the serial port too, at 9,600 baud.
;
; The AAA Programming Manual, chapter 15. CC0: use it for anything.

	include	"aaa.i"
	include	"start.i"

TESTS	equ	10
FILL	equ	COPY1|USED|$F0
COPY	equ	COPY1|USEA|USED|$F0
THROUGH	equ	COPY3|USEA|USEB|USEC|USED|$CA
ADDED	equ	COPY2|ARITHMETIC|USEA|USEB|USED|1
; The kinds of picture there are, as BPLCON3 has them, but with the timing in it.
Kinds:	dc.w	HALF8|CLOCK28,HALF8|CLOCK28,CHUNKY|CLOCK28

Init:	move.l	#$FF6040,COLORNW+4(a5)
	move.l	#$FFC040,COLORNW+8(a5)
	move.l	#$40A0FF,COLORNW+12(a5)
	move.l	#$101018,COLORNW(a5)
	move.w	#372,SERPER(a5)
	moveq	#0,d6				; the kind of picture
.kind:	lea	List,a0
	move.w	#HIRES|PLANES1|ENBPLCN3,d0
	lea	Kinds(pc),a1
	move.w	(a1,d6.w*2),d1
	bsr	Top
	CLONG	BPL1PTX,#Shown
	CEND
	move.l	#List,COP1LCX(a5)
	move.l	#BPLEN,DMACONX(a5)
	tst.w	d6
	beq	.off
	move.l	#SETCLRX|DMAEN|BPLEN|COPENX,DMACONX(a5)
.off:	bsr	WaitFrame
	bsr	WaitFrame
	moveq	#0,d7				; the test
.test:	bsr	WaitFrame
	move.w	#$0020,INTREQ(a5)		; put away again, so that Took sees if a frame has gone by
	move.w	#$0020,INTREQ(a5)
	lea	Tests(pc),a1
	move.l	(a1,d7.w*4),d0
	lea	Start0(pc),a1
	add.l	d0,a1
	jsr	(a1)
	bsr	Took
	; Where it's to be kept: three to a test.
	move.w	d7,d1
	mulu.w	#3,d1
	add.w	d6,d1
	lea	Results,a0
	move.w	d0,(a0,d1.w*2)
	bsr	Say
	addq.w	#1,d7
	cmp.w	#TESTS,d7
	bne	.test
	addq.w	#1,d6
	cmp.w	#3,d6
	bne	.kind

	; The bars.
	move.l	#BPLEN|COPENX,DMACONX(a5)
	lea	Shown,a0
	move.w	#(640*480/4)-1,d0
.clear:	clr.l	(a0)+
	dbra	d0,.clear
	lea	Results,a2
	moveq	#0,d7
	moveq	#6,d5				; its line
.bar:	move.w	d7,d6
	ext.l	d6
	divu.w	#3,d6
	swap	d6				; the kind, 0 to 2
	move.w	(a2)+,d0
	cmp.w	#640,d0
	bls	.fits
	move.w	#640,d0
.fits:	move.w	d6,d1
	addq.w	#1,d1
	bsr	Bar
	add.w	#13,d5
	cmp.w	#2,d6
	bne	.next
	addq.w	#7,d5
.next:	addq.w	#1,d7
	cmp.w	#TESTS*3,d7
	bne	.bar
	lea	List,a0
	move.w	#HIRES|PLANES1|ENBPLCN3,d0
	move.w	#HALF8|CLOCK28|BRDBLNK,d1
	bsr	Top
	CLONG	BPL1PTX,#Shown
	CEND
	rts

; A bar d0 long on line d5, of pen d1, and eleven lines high.
Bar:	tst.w	d0
	beq	.none
	move.w	d5,d2
	mulu.w	#640,d2
	lea	Shown,a0
	add.l	d2,a0
	moveq	#10,d3
.line:	move.w	d0,d2
	subq.w	#1,d2
	move.l	a0,a1
.pixel:	move.b	d1,(a1)+
	dbra	d2,.pixel
	lea	640(a0),a0
	dbra	d3,.line
.none:	rts

Frame:	rts

; What's timed has been started. Lines till the blitter's done, from line 0: d0. It looks now and then, since looking
; takes the bus from what's being timed.
Took:	moveq	#0,d2
.look:	moveq	#30,d0
.idle:	dbra	d0,.idle
	btst	#5,INTREQRX+3(a5)		; another frame's begun
	beq	.same
	move.w	#$0020,INTREQ(a5)
	move.w	#$0020,INTREQ(a5)
	add.w	#525,d2
.same:	btst	#6,DMACONRX+2(a5)
	bne	.look
	move.l	VHPOSRX(a5),d0
	swap	d0
	and.w	#$07FF,d0
	add.w	d2,d0
	rts

Tests:	dc.l	T_Fill8-Start0,T_Copy8-Start0,T_Mask8-Start0,T_Add8-Start0,T_Copy16-Start0,T_Lines-Start0
	dc.l	T_ReadVideo-Start0,T_WriteVideo-Start0,T_ReadFast-Start0,T_WriteFast-Start0
Start0:
; The blits are all of 256 by 256 pixels, on pictures 256 wide.
T_Fill8: move.l	#PIXEL8|FILL,d1
	bra	Blit
T_Copy8: move.l	#PIXEL8|COPY,d1
	bra	Blit
T_Mask8: move.l	#PIXEL8|THROUGH,d1
	bra	Blit
T_Add8:	move.l	#PIXEL8|ADDED,d1
	bra	Blit
T_Copy16: move.l #PIXEL16|COPY,d1
Blit:	BITS	Room,BLTASRCPTX
	BITS	Room+$20000,BLTBSRCPTX
	BITS	Room+$40000,BLTDSRCPTX
	move.l	#256<<16,d0
	move.l	d0,BLTASRCWDX(a5)
	move.l	d0,BLTBSRCWDX(a5)
	move.l	d0,BLTDSRCWDX(a5)
	moveq	#0,d0
	move.l	d0,BLTAORGX(a5)
	move.l	d0,BLTBORGX(a5)
	move.l	d0,BLTDORGX(a5)
	move.l	#(256<<16)|256,BLTSIZEX(a5)
	move.l	d1,BLTFUNCX(a5)
	rts
; 100 lines of 256 pixels, each at a slope of its own.
T_Lines: BITS	Room+$40000,BLTLMAPPTX
	move.l	#256<<16,BLTLMAPWDX(a5)
	move.l	#-1,BLTLPMSKX(a5)
	move.l	#-1,BLTLPATRNX(a5)
	move.l	#-1,BLTLCOLORX(a5)
	moveq	#0,d3
.line:	bsr	WaitBlitter
	move.l	d3,BLTLEND1X(a5)
	move.l	#(255<<16)|255,d0
	sub.l	d3,d0
	move.l	d0,BLTLEND2X(a5)
	move.l	#PIXEL8|LINE|$CA,BLTLFUNCX(a5)
	addq.l	#2,d3
	cmp.w	#200,d3
	bne	.line
	rts
; And the processor, 65,536 bytes by longwords, sixteen at a time.
T_ReadVideo:
	lea	Room,a0
	bra	Reading
T_ReadFast:
	lea	Fast,a0
Reading: move.w	#(65536/64)-1,d0
.next:
	REPT	16
	move.l	(a0)+,d1
	ENDR
	dbra	d0,.next
	rts
T_WriteVideo:
	lea	Room,a0
	bra	Writing
T_WriteFast:
	lea	Fast,a0
Writing: move.w	#(65536/64)-1,d0
.next:
	REPT	16
	move.l	d1,(a0)+
	ENDR
	dbra	d0,.next
	rts

; d0 in decimal, and a space, or a new line after the last of a kind.
SERPER	equ	$032
SERDAT	equ	$030
SERDATR	equ	$018
Say:	movem.l	d0-d3,-(sp)
	and.l	#$FFFF,d0
	moveq	#0,d2
.digit:	divu.w	#10,d0
	swap	d0
	move.w	d0,-(sp)
	clr.w	d0
	swap	d0
	addq.w	#1,d2
	tst.w	d0
	bne	.digit
.send:	move.w	(sp)+,d1
	add.w	#'0',d1
	bsr	.out
	subq.w	#1,d2
	bne	.send
	moveq	#32,d1
	cmp.w	#TESTS-1,d7
	bne	.last
	moveq	#10,d1
.last:	bsr	.out
	movem.l	(sp)+,d0-d3
	rts
.out:	btst	#5,SERDATR(a5)			; there's room for another
	beq	.out
	or.w	#$0100,d1
	move.w	d1,SERDAT(a5)
	rts

	SECTION	variables,BSS
Results: ds.w	TESTS*3
Fast:	ds.b	65536

	SECTION	pictures,BSS_C
Shown:	ds.b	640*480*2
Room:	ds.b	$60000
List:	ds.l	64
