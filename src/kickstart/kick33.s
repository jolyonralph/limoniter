; KICKSTART 3.3
;
; An extension ROM that makes a Kickstart 3.1 know the AAA chips. It sits at $F00000, where 3.1 looks for modules
; as well as in itself, and it takes the newest of two with one name. So what's here goes before what's there, and
; nothing of 3.1's is changed or copied: it has to be the person's own, and what isn't replaced here goes on in it.
;
; What it adds:
;   - the upper two megabytes of video RAM, and the processor's own four
;   - screens of a byte or a word to a pixel ("chunky"), in the display database for any program to open, on
;     monitors of 640 by 480, 800 by 560 and 1024 by 768
;   - graphics.library 43, whose calls draw on them as they do on bitplanes, with the AAA blitter where it helps
;   - calls of its own after the old ones, for pictures of 24 bits and for programs that write pixels themselves
;
; Written for Limoniter, and given away under CC0: do as you like with it.

	MACHINE	68030
	SECTION	kick33,CODE

BASE:	dc.l	$33333333		; not $1111, which would be a cartridge to be started at once

; ---- A high-density floppy at its full speed
; 3.1's trackdisk.device comes here in place of its two writes that start a track (TrackGo, jumped to) and the one that
; ends it (TrackEnd, called): see `over` in kickstart33.rs, which knows where these two are. A3 is its unit, A1 the chips.
; Mary takes the bits as they come, so the drive needn't slow the disk down as it did for Paula. It's only for as long as
; the track takes: programs that read tracks themselves find the speed as they'd expect it.
	bra.w	TrackGo			; $F00004
	bra.w	TrackEnd			; $F00008
UnitSectors EQU	86			; to a track, in the unit: 22 for a high-density disk
TrackGo:	cmp.w	#22,UnitSectors(a3)
	bne.s	.go
	move.l	#$00000100,$28C(a1)	; ADKCONX: FASTA off, then FASTB on, as both at once are a third speed
	move.l	#$80000080,$28C(a1)
.go:	move.w	d0,$24(a1)
	move.w	d0,$24(a1)
	rts
TrackEnd: move.w	#$4000,$24(a1)
	cmp.w	#22,UnitSectors(a3)
	bne.s	.done
	move.l	#$00000080,$28C(a1)
	move.l	#$80000100,$28C(a1)
.done:	rts

; ---- exec.library
Supervisor	EQU	-30
InitResident	EQU	-102
Forbid		EQU	-132
Permit		EQU	-138
AddIntServer	EQU	-168
AllocMem	EQU	-198
FreeMem		EQU	-210
FindTask	EQU	-294
ReplyMsg	EQU	-378
SetFunction	EQU	-420
InitSemaphore	EQU	-558
ObtainSemaphore	EQU	-564
ReleaseSemaphore EQU	-570
AddMemList	EQU	-618
MakeLibrary	EQU	-84
CacheControl	EQU	-648

; ---- graphics.library: how far below its base each call is
BltBitMap	EQU	30
BltTemplate	EQU	36
ClearEOL	EQU	42
ClearScreen	EQU	48
TextLength	EQU	54
Text		EQU	60
DrawEllipse	EQU	180
LoadRGB4	EQU	192
InitRastPort	EQU	198
MrgCop		EQU	210
MakeVPort	EQU	216
LoadView	EQU	222
WaitBlit	EQU	228
SetRast		EQU	234
Draw		EQU	246
AreaEnd		EQU	264
WaitTOF		EQU	270
SetRGB4		EQU	288
RectFill	EQU	306
BltPattern	EQU	312
ReadPixel	EQU	318
WritePixel	EQU	324
Flood		EQU	330
PolyDraw	EQU	336
InitBitMap	EQU	390
ScrollRaster	EQU	396
ChangeSprite	EQU	420
MoveSprite	EQU	426
LockLayerRom	EQU	432
UnlockLayerRom	EQU	438
OwnBlitter	EQU	456
DisownBlitter	EQU	462
ClipBlit	EQU	552
ScrollVPort	EQU	588
CalcIVG		EQU	828
CoerceMode	EQU	936
GetColorMap	EQU	570
AttachPalExtra	EQU	834
BltBitMapRastPort EQU	606
BltMaskBitMapRastPort EQU 636
TextExtent	EQU	690
FindDisplayInfo	EQU	726
NextDisplayInfo	EQU	732
GetDisplayInfoData EQU	756
ReadPixelLine8	EQU	768
WritePixelLine8	EQU	774
ReadPixelArray8	EQU	780
WritePixelArray8 EQU	786
ModeNotAvailable EQU	798
EraseRect	EQU	810
ObtainBestPenA	EQU	840
SetRGB32	EQU	852
LoadRGB32	EQU	882
SetChipRev	EQU	888
GetRGB32	EQU	900
AllocBitMap	EQU	918
FreeBitMap	EQU	924
ChangeVPBitMap	EQU	942
ObtainPen	EQU	954
GetBitMapAttr	EQU	960
ScrollRasterBF	EQU	1002
ChangeExtSpriteA EQU	1026
BestModeIDA	EQU	1050
WriteChunkyPixels EQU	1056
OLDCALLS	EQU	179			; 3.1's
; New ones, from here on.
ReadChunkyPixels EQU	1080
WriteRGBPixels	EQU	1086
ReadRGBPixels	EQU	1092
FillRGB		EQU	1098
LockChunky	EQU	1104
UnlockChunky	EQU	1110
NEWCALLS	EQU	6
TABLE		EQU	(OLDCALLS+NEWCALLS+2)*4

; ---- GfxBase, as 3.1 has it, and what's ours after it.
GB_ActiView	EQU	$22
GB_copinit	EQU	$26
GB_LOFlist	EQU	$32
GB_SHFlist	EQU	$36
GB_DefaultFont	EQU	$9A
GB_Modes	EQU	$9E
GB_DisplayFlags	EQU	$CE
OLDSIZE		EQU	$220
; A viewport that's in the display: which, and where in the copper's list its picture's address and its colours are.
	RSRESET
sh_VP	RS.L	1
sh_Address RS.L	1
sh_Colours RS.L	1
sh_SIZE	RS.B	0
SHOWNS	EQU	8			; as many as there may be
LISTROOM EQU	128+(SHOWNS*(1028+128))
	RSSET	$240
G_OLD	RS.L	OLDCALLS+1	; where 3.1's calls are
G_EXEC	RS.L	1
G_VP	RS.L	1		; the viewport shown on the new kind of screen, or none
G_VIEW	RS.L	1
G_LIST	RS.L	1		; the display's copper list, and room for the next one
G_NEXT	RS.L	1
G_SHOWN	RS.B	SHOWNS*sh_SIZE	; the viewports in it, from the top down
G_COUNTED RS.W	1		; and how many
G_MONITOR RS.L	1		; what the beam's set for
G_LOW	RS.W	1
SPECSIZE EQU	160			; a MonitorSpec
G_SPECS	RS.B	3*SPECSIZE	; one for each of the three monitors
G_NONE	RS.L	1		; a list of nothing, for the vertical blank's server to show
G_SPRITE RS.L	1		; the pointer, in the new sprites' form, and a blank one
G_POINTER RS.L	1		; whose picture it is
G_WHERE	RS.W	2		; and where in the display, across and down
G_DB	RS.L	1		; a change of bitmaps to be answered when it has shown
G_ASKER	RS.L	1		; the last task to ask about a mode, and which, if it was one of ours
G_ASKED	RS.L	1
G_SERVER RS.B	22
G_AA	RS.W	1		; 3.1 makes AA's lists now
G_NATIVE RS.L	1		; the view shown, if it's one of 3.1's
G_LISTS	RS.L	1		; four copies' room: long frames' and short ones', twice
G_LONG	RS.L	1		; the newest two
G_SHORT	RS.L	1
G_SETS	RS.L	1		; sets of 256 colours, down the display
G_COUNT	RS.W	1		; how many, and which comes next
G_TURN	RS.W	1
G_NEWSET RS.W	1
G_MIXED	RS.W	1		; other screens in the display write colours of their own
G_BUFFER RS.W	1
G_DIRTY	RS.W	1
G_FINE	RS.W	1		; the view shown is one of 3.1's in fine pixels
G_BEAM	RS.W	1		; its BEAMCON0, and the rest its monitor's told
G_MON	RS.W	10
G_SHIFT	RS.W	1		; pixels its picture's moved to the left
G_DOUBLE RS.W	1		; its sprites' lines are sent twice
G_THIN	RS.W	1		; and their pixels are as fine as there are
G_WIDE	RS.L	1		; its lists' own room
G_COPPER RS.B	22
G_PAL	RS.L	256*3		; colours on their way to the chips
G_END	RS.B	0

; ---- Others' structures.
bm_BytesPerRow	EQU	0
bm_Rows		EQU	2
bm_Flags	EQU	4
bm_Depth	EQU	5
bm_Pad		EQU	6
bm_Planes	EQU	8
; In front of the pixels of a bitmap of ours is where its pens are, which is a place that every copy of its structure
; leads to: Intuition copies no more of the planes than a program asked for.
BEFORE		EQU	16
; What each of the 256 pens is, in 15 bits, and after them:
pn_Dirty	EQU	512		; they've changed, so what's next is out of date
pn_Found	EQU	516		; 4096 colours looked for already, each with the pen that was nearest
PENSIZE		EQU	516+(4096*4)
rp_Layer	EQU	0
rp_BitMap	EQU	4
rp_AreaPtrn	EQU	8
rp_TmpRas	EQU	12
rp_AreaInfo	EQU	16
rp_Mask		EQU	24
rp_FgPen	EQU	25
rp_BgPen	EQU	26
rp_AOlPen	EQU	27
rp_DrawMode	EQU	28
rp_AreaPtSz	EQU	29
rp_linpatcnt	EQU	30
rp_Flags	EQU	32
rp_LinePtrn	EQU	34
rp_cp_x		EQU	36
rp_cp_y		EQU	38
rp_Font		EQU	52
rp_TxBaseline	EQU	62
rp_SIZEOF	EQU	100
vp_ColorMap	EQU	4
vp_DHeight	EQU	26
vp_DxOffset	EQU	28
vp_DyOffset	EQU	30
vp_Modes	EQU	32
vp_RasInfo	EQU	36
ri_BitMap	EQU	4
ri_RxOffset	EQU	8
lr_ClipRect	EQU	8
lr_MinX		EQU	16
lr_ScrollX	EQU	44
lr_BackFill	EQU	118
cr_lobs		EQU	8
cr_BitMap	EQU	12
cr_MinX		EQU	16
cr_Flags	EQU	36

; A bitmap of ours has this in its spare word, with the bytes to a pixel in the lowest two bits. Its first plane is
; the picture, and so are the others, so that a program drawing on planes does itself no harm.
MAGIC	EQU	$AAA0

; ---- The chips, from $DFF000.
DMACON	EQU	$096
VPOSR	EQU	$004
INTENA	EQU	$09A
BPLCON0	EQU	$100
BPLCON1	EQU	$102
BPLCON2	EQU	$104
BPLCON3	EQU	$106
BPL1MOD	EQU	$108
BPL2MOD	EQU	$10A
BPLCON4	EQU	$10C
DDFSTRT	EQU	$092
DDFSTOP	EQU	$094
DIWSTRT	EQU	$08E
VTOTAL	EQU	$1C8
VSSTOP	EQU	$1CA
VBSTRT	EQU	$1CC
VBSTOP	EQU	$1CE
BEAMCON0 EQU	$1DC
VSSTRT	EQU	$1E0
BLTPMSKX EQU	$244
BLTASRCPTX EQU	$24C
BLTDSRCPTX EQU	$258
BLTASRCWDX EQU	$25C
BLTDSRCWDX EQU	$264
BLTSIZEX EQU	$268
BLTAORGX EQU	$26C
BLTDORGX EQU	$274
BLTFUNCX EQU	$278
COPJMP1	EQU	$88
DIWSTOP	EQU	$90
INTREQ	EQU	$9C
COP1LCX	EQU	$280
DMACONX	EQU	$290
SPRPTX	EQU	$320
HTOTALX	EQU	$3C0
DIWSTRTX EQU	$3C4
DIWSTOPX EQU	$3C8
HBSTOPX	EQU	$3CC
HBSTRTX	EQU	$3D0
HSSTOPX	EQU	$3D8
HSSTRTX	EQU	$3DC
BPL1PTX	EQU	$3E0
BPL7PTX	EQU	$5D8
BLTLCLPAX EQU	$43C
BLTLCLPBX EQU	$440
BLTLCOLORX EQU	$444
BLTLPATRNX EQU	$448
BLTLPMSKX EQU	$450
BLTLMAPPTX EQU	$454
BLTLMAPWDX EQU	$458
BLTLEND1X EQU	$45C
BLTLEND2X EQU	$460
BLTLFUNCX EQU	$464
BLTADATX EQU	$468
COLORNW	EQU	$C00

; On to 3.1's own call, with everything as it was given.
OLD	MACRO
	move.l	G_OLD+(((\1)/6)*4)-4(a6),-(sp)
	rts
	ENDM
; That call made, to come back from.
CALLOLD	MACRO
	pea	.back\@(pc)
	move.l	G_OLD+(((\1)/6)*4)-4(a6),-(sp)
	rts
.back\@:
	ENDM
; Equal if the bitmap whose address is there is one of ours. Nothing else is changed.
PENS	MACRO
	move.l	bm_Planes(\1),\2
	move.l	-BEFORE(\2),\2
	ENDM
OURS	MACRO
	movem.l	d0/a0,-(sp)
	move.l	\1,d0
	beq	.none\@
	move.l	d0,a0
	moveq	#-4,d0
	and.w	bm_Pad(a0),d0
	cmp.w	#MAGIC,d0
	bra	.known\@
.none\@: moveq	#1,d0
.known\@: movem.l	(sp)+,d0/a0
	ENDM

; ==== The memory a 3.1 doesn't look for. ====
MemTag:	dc.w	$4AFC
	dc.l	MemTag,MemEnd
	dc.b	1,43,0,104
	dc.l	MemName,MemId,MemInit
MemName: dc.b	"aaa memory",0
MemId:	dc.b	"aaa memory 43.1 (27.12.2026)",13,10,0
	EVEN
MemInit: bsr	IsAAA
	bne	.end
	movem.l	d2/a2-a3/a6,-(sp)
	; It ends at $08000000, and there are sixteen megabytes of it, eight or four.
	move.l	#$5AA5C33C,d1
	move.l	#$1000000,d0
.size:	lea	$08000000,a1
	sub.l	d0,a1
	lea	$07C00000,a0
	cmp.l	a0,a1
	beq	.found
	move.l	d1,(a1)
	clr.l	(a0)			; so that what's read isn't what was last on the bus
	cmp.l	(a1),d1
	bne	.half
	tst.l	(a0)			; nor the same memory in two places
	beq	.found
.half:	lsr.l	#1,d0
	bra	.size
.found:	move.l	a1,a0
	move.l	#$505,d1		; fast, public, local, for anyone from the start
	moveq	#30,d2
	lea	FastName(pc),a1
	jsr	AddMemList(a6)
	move.l	#$200000,d0
	move.l	#$703,d1
	moveq	#-11,d2
	lea	$00200000,a0
	lea	ChipName(pc),a1
	jsr	AddMemList(a6)
	move.l	#$1111,d0		; both caches, in bursts
	move.l	d0,d1
	jsr	CacheControl(a6)
	move.l	#43<<16+1,20(a6)	; exec's version is the Kickstart's, as everything that shows one has it
	lea	PoolCalls(pc),a2
	move.w	#-696,d2
.pool:	move.w	d2,a0
	move.l	a6,a1
	lea	MemTag(pc),a3
	add.w	(a2)+,a3
	move.l	a3,d0
	jsr	SetFunction(a6)
	subq.w	#6,d2
	cmp.w	#-714,d2
	bge	.pool
	; The system's stack was made in chip memory, before there was any other, and every trap and interrupt is on it.
	move.l	#STACK,d0
	moveq	#5,d1			; fast and public
	jsr	AllocMem(a6)
	tst.l	d0
	beq	.stack
	move.l	d0,a2
	move.l	a5,a3
	lea	MoveStack(pc),a5
	jsr	Supervisor(a6)
	move.l	a3,a5
.stack:	movem.l	(sp)+,d2/a2-a3/a6
.end:	moveq	#0,d0
	rts

; As supervisor: what's on the stack moved to the one at a2, and exec's two notes of where it is, which its base's sum has in.
STACK	EQU	8192
SysStkUpper EQU	$36
SysStkLower EQU	$3A
ChkSum	EQU	$52
MoveStack: or.w	#$700,sr
	move.l	SysStkUpper(a6),a0
	lea	STACK(a2),a1
.copy:	move.w	-(a0),-(a1)
	cmp.l	sp,a0
	bhi	.copy
	move.l	a1,sp
	bsr	.sum
	add.w	d0,ChkSum(a6)
	lea	STACK(a2),a1
	move.l	a1,SysStkUpper(a6)
	move.l	a2,SysStkLower(a6)
	bsr	.sum
	sub.w	d0,ChkSum(a6)
	rte
.sum:	move.w	SysStkUpper(a6),d0
	add.w	SysStkUpper+2(a6),d0
	add.w	SysStkLower(a6),d0
	add.w	SysStkLower+2(a6),d0
	rts
FastName: dc.b	"fast memory",0
ChipName: dc.b	"more chip memory",0
	EVEN
	INCLUDE	"kick33_pools.s"
MemEnd:

; ==== A 68060 card's own ROM, which has another place where this one is. ====
CardTag: dc.w	$4AFC
	dc.l	CardTag,CardEnd
	dc.b	1,43,0,103
	dc.l	CardName,CardName,CardInit
CardName: dc.b	"68060 card",0
	EVEN
CardInit: lea	$E00000,a1
	cmp.l	#$33333360,(a1)+
	bne	.none
	moveq	#0,d1
	jmp	InitResident(a6)
.none:	moveq	#0,d0
	rts
CardEnd:

; Equal if Andrea's there: her number is $40, or $50 in an NTSC machine.
IsAAA:	move.w	$DFF000+VPOSR,d0
	and.w	#$6000,d0
	cmp.w	#$4000,d0
	rts

; ==== graphics.library ====
GfxTag:	dc.w	$4AFC
	dc.l	GfxTag,GfxEnd
	dc.b	1,43,9,65
	dc.l	GfxName,GfxId,GfxInit
GfxName: dc.b	"graphics.library",0
GfxId:	dc.b	"graphics 43.1 (27.12.2026)",13,10,0
	EVEN

; 3.1's own is begun as it would have been, but for this: the table of its calls that it gives MakeLibrary is made
; longer on the way, with ours in it, and so is its base.
; All of it runs from the processor's own memory, which is quicker than the ROM: this goes on in a copy.
GfxInit: movem.l	d2-d7/a2-a6,-(sp)
	bsr	IsAAA
	bne	.here
	move.l	#GfxEnd-IsAAA,d2
	move.l	d2,d0
	moveq	#5,d1			; fast and public
	jsr	AllocMem(a6)
	tst.l	d0
	beq	.here
	move.l	d0,a3
	lea	IsAAA(pc),a0
	move.l	a3,a1
.copy:	move.l	(a0)+,(a1)+
	subq.l	#4,d2
	bgt	.copy
	jsr	-636(a6)		; CacheClearU
	jmp	.here-IsAAA(a3)
.here:	lea	GfxName(pc),a0
	bsr	FindOld
	move.l	d0,d2
	beq	.end
	bsr	IsAAA
	bne	.plain
	move.l	a6,a1
	move.w	#MakeLibrary,a0
	lea	LongerLibrary(pc),a2
	move.l	a2,d0
	jsr	SetFunction(a6)
	move.l	d0,d3
	; Where the old MakeLibrary is has to be known to the new one: it's in a longword on a page of its own.
	bsr	KeepWord
	move.l	d3,(a0)
	move.l	d2,a1
	moveq	#0,d1
	jsr	InitResident(a6)
	move.l	a6,a1
	move.w	#MakeLibrary,a0
	move.l	d3,d0
	jsr	SetFunction(a6)
	bsr	KeepWord
	move.l	4(a0),d0		; the base it made
	beq	.end
	move.l	d0,a6
	bsr	Begin
	bra	.end
.plain:	move.l	d2,a1
	moveq	#0,d1
	jsr	InitResident(a6)
.end:	movem.l	(sp)+,d2-d7/a2-a6
	moveq	#0,d0
	rts

; Four longwords that nothing uses while only modules run: the last of the processor's vectors.
KeepWord: lea	$3F0.w,a0
	rts

; The Kickstart's own module with the name at a0: d0, or 0.
FindOld: movem.l	d1/a0-a3,-(sp)
	lea	$F80000,a1
.look:	cmp.w	#$4AFC,(a1)
	bne	.on
	cmp.l	2(a1),a1
	bne	.on
	move.l	14(a1),a2
	move.l	a0,a3
.same:	move.b	(a3)+,d1
	cmp.b	(a2)+,d1
	bne	.on
	tst.b	d1
	bne	.same
	move.l	a1,d0
	bra	.end
.on:	addq.l	#2,a1
	cmp.l	#$FFFFF0,a1
	blo	.look
	moveq	#0,d0
.end:	movem.l	(sp)+,d1/a0-a3
	rts

; MakeLibrary, for the one call graphics.library makes: a0 its table of addresses, d0 the size of its base.
LongerLibrary:
	movem.l	d2-d3/a2-a5,-(sp)
	lea	-TABLE(sp),sp
	move.l	sp,a2
	move.l	a0,a3
	move.l	#OLDCALLS-1,d2
.old:	move.l	(a3)+,(a2)+
	dbra	d2,.old
	lea	NewCalls(pc),a3
.new:	move.w	(a3)+,d2		; which call, and where ours is
	beq	.ready
	move.w	(a3)+,d3
	ext.l	d3
	lea	NewCalls(pc),a4
	add.l	a4,d3
	mulu.w	#43691,d2		; a sixth
	moveq	#18,d1
	lsr.l	d1,d2
	move.l	d3,-4(sp,d2.w*4)
	bra	.new
.ready:	moveq	#-1,d1
	move.l	d1,TABLE-8(sp)
	bsr	KeepA3
	move.l	a0,12(a3)
	move.l	TABLE+8(sp),8(a3)	; its own beginning, as it was given
	lea	Beginning(pc),a2
	move.l	sp,a0
	move.l	#G_END,d0
	moveq	#0,d1
	move.l	(a3),a3
	jsr	(a3)
	bsr	KeepA3
	move.l	d0,4(a3)
	lea	TABLE(sp),sp
	movem.l	(sp)+,d2-d3/a2-a5
	rts
; Called once it's made, with d0 its base: 3.1's own calls some of ours as it begins, so they have to know where to go
; on to before it does.
Beginning:
	movem.l	a2-a3,-(sp)
	bsr	KeepA3
	move.l	d0,a1
	move.l	a6,G_EXEC(a1)
	lea	G_OLD(a1),a1
	move.l	12(a3),a2
	move.w	#OLDCALLS-1,d1
.copy:	move.l	(a2)+,(a1)+
	dbra	d1,.copy
	move.l	8(a3),d1
	movem.l	(sp)+,a2-a3
	beq	.end
	move.l	d1,-(sp)
.end:	rts
KeepA3:	lea	$3F0.w,a3
	rts

; Once it's made: what ours need.
Begin:	move.l	a6,a5
	move.l	G_EXEC(a5),a6
	move.w	#43,20(a5)
	move.w	#1,22(a5)
	lea	GfxId(pc),a0
	move.l	a0,24(a5)
	move.l	#1024+560+(2*LISTROOM),d0
	move.l	#$10002,d1
	jsr	AllocMem(a6)
	beq	.end
	move.l	d0,a0
	lea	1024+560(a0),a1
	move.l	a1,G_LIST(a5)
	lea	LISTROOM(a1),a1
	move.l	a1,G_NEXT(a5)
	lea	1024(a0),a1
	move.l	a1,G_SPRITE(a5)
	lea	1016(a0),a1
	move.l	#$FFFFFFFE,(a1)
	move.l	a1,G_NONE(a5)
	lea	G_SERVER(a5),a1
	move.b	#2,8(a1)		; an interrupt
	move.b	#20,9(a1)		; after the library's own is late enough
	lea	GfxName(pc),a0
	move.l	a0,10(a1)
	move.l	a5,14(a1)
	lea	Blank(pc),a0
	move.l	a0,18(a1)
	moveq	#5,d0
	jsr	AddIntServer(a6)
.end:	move.l	a5,a6
	rts

; Which calls are ours. The rest of drawing needn't be: 3.1's Text, AreaEnd, PolyDraw, ClipBlit, BltBitMapRastPort,
; EraseRect and ScrollRasterBF, and layers.library, end in these through their public places, a piece at a time.
CALL	MACRO
	dc.w	\1,\2-NewCalls
	ENDM
NewCalls:
	CALL	BltBitMap,NBltBitMap
	CALL	BltTemplate,NBltTemplate
	CALL	DrawEllipse,NDrawEllipse
	CALL	LoadRGB4,NLoadRGB4
	CALL	MrgCop,NMrgCop
	CALL	MakeVPort,NMakeVPort
	CALL	LoadView,NLoadView
	CALL	SetRast,NSetRast
	CALL	Draw,NDraw
	CALL	AreaEnd,NAreaEnd
	CALL	SetRGB4,NSetRGB4
	CALL	RectFill,NRectFill
	CALL	BltPattern,NBltPattern
	CALL	ReadPixel,NReadPixel
	CALL	WritePixel,NWritePixel
	CALL	Flood,NFlood
	CALL	ScrollRaster,NScrollRaster
	CALL	ChangeSprite,NChangeSprite
	CALL	MoveSprite,NMoveSprite
	CALL	ScrollVPort,NScrollVPort
	CALL	CalcIVG,NCalcIVG
	CALL	CoerceMode,NCoerceMode
	CALL	GetColorMap,NGetColorMap
	CALL	AttachPalExtra,NAttachPalExtra
	CALL	BltMaskBitMapRastPort,NBltMaskBitMapRastPort
	CALL	FindDisplayInfo,NFindDisplayInfo
	CALL	NextDisplayInfo,NNextDisplayInfo
	CALL	GetDisplayInfoData,NGetDisplayInfoData
	CALL	ReadPixelLine8,NReadPixelLine8
	CALL	WritePixelLine8,NWritePixelLine8
	CALL	ReadPixelArray8,NReadPixelArray8
	CALL	WritePixelArray8,NWritePixelArray8
	CALL	ModeNotAvailable,NModeNotAvailable
	CALL	ObtainBestPenA,NObtainBestPenA
	CALL	SetRGB32,NSetRGB32
	CALL	LoadRGB32,NLoadRGB32
	CALL	SetChipRev,NSetChipRev
	CALL	AllocBitMap,NAllocBitMap
	CALL	FreeBitMap,NFreeBitMap
	CALL	ChangeVPBitMap,NChangeVPBitMap
	CALL	ObtainPen,NObtainPen
	CALL	GetBitMapAttr,NGetBitMapAttr
	CALL	WriteChunkyPixels,NWriteChunkyPixels
	CALL	ReadChunkyPixels,NReadChunkyPixels
	CALL	WriteRGBPixels,NWriteRGBPixels
	CALL	ReadRGBPixels,NReadRGBPixels
	CALL	FillRGB,NFillRGB
	CALL	LockChunky,NLockChunky
	CALL	UnlockChunky,NUnlockChunky
	dc.w	0

	INCLUDE	"kick33_modes.s"
	INCLUDE	"kick33_view.s"
	INCLUDE	"kick33_aa.s"
	INCLUDE	"kick33_fine.s"
	INCLUDE	"kick33_draw.s"
	INCLUDE	"kick33_blits.s"
GfxEnd:
	INCLUDE	"kick33_disk.s"
	INCLUDE	"kick33_cd.s"
	INCLUDE	"kick33_play.s"
	END
