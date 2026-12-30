; aaa.i - the AAA chips' registers by name, and macros for the 32-bit copper.
;
; The AAA Programming Manual. CC0: use it for anything.
;
; Offsets from CUSTOM, which the examples keep in a5. Those below $200 are words, as on every Amiga; those from $200
; on are longwords. The manual's index of registers says what each one's bits are.

CUSTOM		equ	$DFF000

; ---- Words: the ones the examples use of those every Amiga has.
VPOSR		equ	$004
JOY0DAT		equ	$00A
ADKCONR		equ	$010
COPCON		equ	$02E
POTGO		equ	$034
COPJMP1		equ	$088
COPJMP2		equ	$08A
DDFSTRT		equ	$092
DDFSTOP		equ	$094
DMACON		equ	$096
INTENA		equ	$09A
INTREQ		equ	$09C
ADKCON		equ	$09E
BPLCON0		equ	$100
BPLCON1		equ	$102
BPLCON2		equ	$104
BPLCON3		equ	$106
BPL1MOD		equ	$108		; planes 1, 3, 5...
BPL2MOD		equ	$10A		; planes 2, 4, 6...
BPLCON4		equ	$10C
VTOTAL		equ	$1C8
VSSTOP		equ	$1CA
VBSTRT		equ	$1CC
VBSTOP		equ	$1CE
BEAMCON0	equ	$1DC
VSSTRT		equ	$1E0

; ---- Longwords: control and the beam.
VHPOSRX		equ	$204
DMACONRX	equ	$20C
ADKCONRX	equ	$210
INTREQRX	equ	$218
INTENARX	equ	$21C
ADKCONX		equ	$28C
DMACONX		equ	$290
INTENAX		equ	$294
INTREQX		equ	$29C
HTOTALX		equ	$3C0
DIWSTRTX	equ	$3C4
DIWSTOPX	equ	$3C8
HBSTOPX		equ	$3CC
HBSTRTX		equ	$3D0
HSSTOPX		equ	$3D8
HSSTRTX		equ	$3DC
GENERALR	equ	$424
GENERALW	equ	$560

; ---- The picture.
BPL1PTX		equ	$3E0		; and BPL2PTX to BPL6PTX after it
BPL7PTX		equ	$5D8		; and BPL8PTX to BPL16PTX
BPLOFFN		equ	$504
COLORNW		equ	$C00		; 256 of them

; ---- Sprites: a longword each for a pointer, and two for position and control.
SPRPTX		equ	$320
SPRPOSX		equ	$380

; ---- The blitter.
BLTPMSKX	equ	$244
BLTASRCPTX	equ	$24C
BLTBSRCPTX	equ	$250
BLTDSRCPTX	equ	$258
BLTASRCWDX	equ	$25C
BLTBSRCWDX	equ	$260
BLTDSRCWDX	equ	$264
BLTSIZEX	equ	$268
BLTAORGX	equ	$26C
BLTBORGX	equ	$270
BLTDORGX	equ	$274
BLTFUNCX	equ	$278
BLTLCLPAX	equ	$43C
BLTLCLPBX	equ	$440
BLTLCOLORX	equ	$444
BLTLPATRNX	equ	$448
BLTLPMSKX	equ	$450
BLTLMAPPTX	equ	$454
BLTLMAPWDX	equ	$458
BLTLEND1X	equ	$45C
BLTLEND2X	equ	$460
BLTLFUNCX	equ	$464
BLTADATX	equ	$468
BLTBDATX	equ	$46C
BLTCDATX	equ	$470

; ---- The copper.
COP1LCX		equ	$280
COP2LCX		equ	$284
COPJMP3		equ	$538
COPJMP4		equ	$53C
COP3LC		equ	$540
COP4LC		equ	$544
COPBLITLC	equ	$548
COPRET		equ	$54C
COINTREW	equ	$550
COPRETC		equ	$554

; ---- Sound: 24 bytes to a channel, 0 to 3 from AUD0LCX and 4 to 7 from AUD4LCX.
AUD0LCX		equ	$2A0
AUD4LCX		equ	$4A0
aud_LC		equ	0
aud_LEN		equ	4
aud_PER		equ	8
aud_VOL		equ	12
aud_CTL		equ	20
aud_SIZE	equ	24

; ---- DMACONX's bits.
SETCLRX		equ	1<<31
COPPRI		equ	1<<24		; the copper may have every bus cycle, until its next WAIT is over
OVRLAYEN	equ	1<<15
PROPRI		equ	1<<12
BBRSTENX	equ	1<<11		; the blitter may use bursts
DMAEN		equ	1<<9
BPLEN		equ	1<<8
COPENX		equ	1<<7
BLTENX		equ	1<<6
SPRENX		equ	1<<5

; ---- BPLCON0 and BPLCON3 for the kinds of pixel. Put PLANES1 with any but hybrid, which has five.
HIRES		equ	$8000
PLANES1		equ	$1000
PLANES5		equ	$5000
DUAL		equ	$0400
ENBPLCN3	equ	$0001
HYBRID		equ	$1000
CHUNKY		equ	$2000
PACKLUT		equ	$3000
HALF4		equ	$4000
HALF8		equ	$5000
HALF2		equ	$6000
PACKHY		equ	$7000
CLOCK28		equ	$0200		; the 640x480 monitor's pixel clock
BRDBLNK		equ	$0020		; black round the picture, not colour 0

; ---- The copper's instructions, of longwords, put at (a0)+.
; A MOVE to a register of 32 bits.
CLONG	MACRO
	move.l	#\1,(a0)+
	move.l	\2,(a0)+
	ENDM
; A MOVE to one of 16 bits. An old register is on one half of the bus or the other by its address, so both have it.
CWORD	MACRO
	move.l	#\1,(a0)+
	move.w	\2,(a0)+
	move.w	\2,(a0)+
	ENDM
; A MOVE that fills \2 registers running, from \1 on. Their data, a longword each, are for you to put after it.
CMANY	MACRO
	move.l	#(((\2)-1)<<16)|(\1),(a0)+
	ENDM
; Waits for line \1 and pixel \2, or anywhere after them.
CWAIT	MACRO
	move.l	#((\1)<<16)|(\2)|1,(a0)+
	move.l	#$07FF87FC,(a0)+
	ENDM
; The end: a wait for a place there isn't.
CEND	MACRO
	move.l	#$07FF07FD,(a0)+
	move.l	#$07FF87FC,(a0)+
	ENDM

; ---- BLTFUNCX and BLTLFUNCX. The size of a pixel is in them twice, as the chip wants it: the number of bits in the
; top five, and which power of two that is in the three after them.
PIXEL1		equ	$08000000
PIXEL2		equ	$11000000
PIXEL4		equ	$22000000
PIXEL8		equ	$43000000
PIXEL16		equ	$84000000
PIXEL32		equ	$05000000
; Which pictures come and go by DMA. C is what's in D already.
USEA		equ	$100
USEB		equ	$200
USEC		equ	$400
USED		equ	$800
; The work. A copy says how many it reads: none or one of A, B and C, or two, or three.
COPY1		equ	$2000
COPY2		equ	$3000
COPY3		equ	$4000
REVERSE1	equ	$5000		; and the same from the last pixel to the first
REVERSE2	equ	$6000
REVERSE3	equ	$7000
LINE		equ	$8000
TALLY		equ	$B000
SORT		equ	$C000
SORT2		equ	$D000		; B goes where A does
ARITHMETIC	equ	$10000		; the low byte's a sum and not logic
PARTS		equ	$100000		; on each gun of a pixel of 16 bits

; ---- The blitter's pictures are at bit addresses. An address can't be multiplied as a program's assembled, for nobody
; knows it till it's loaded, so it's done as it runs. Changes d0.
BITS	MACRO
	move.l	#\1,d0
	lsl.l	#3,d0
	move.l	d0,\2(a5)
	ENDM
