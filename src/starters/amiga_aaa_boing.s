; BOING, FOR THE AMIGA THAT NEVER WAS
;
; The bouncing ball of 1984 again, for the AAA chips Commodore specified in 1992 and never sold. It drives the
; hardware by itself: a 68EC030 at 25 MHz, 4 MB of video RAM and 4 MB of its own. A 68040 or 68060 does as well, and
; has the last picture ready sooner.
;
; What it uses that no Amiga had:
;   - a screen of 640 by 480 in 32,768 colours, a word to a pixel, 60 times a second ("chunky" pixels)
;   - the blitter given its work in pixels, which also does sums on them: shadows are taken away from what's there
;     and balls added to what's left, so both have soft edges
;   - the copper started by the blitter's finishing, which gives it the next blit with no help from the processor
;   - words over the picture in a plane of their own (the overlay)
;   - eight channels of 16-bit sound, with 12 bits of volume and periods to a 64th of a clock
;   - a picture of 24 bits a pixel ("hybrid"), whose red, green and blue come from different places in memory
;
; The blitter and copper do the moving, so the processor is nearly free. It paints: all the balls are worked out as the
; demo goes along, the sound is added up from sines, and the last picture is ray-traced.
;
; Press F9 to run it on the built-in Amiga, set to the AAA one. The left mouse button ends it whenever you like. It has
; written over nearly all the memory by then, the system's with it, so the Amiga starts again.
; Once the last picture has come, the right mouse button goes from it to the large ball, the small ones and back, and
; each then stays until the next press. Moving the mouse up and down over that picture pulls its colours apart.
;
; Written for Limoniter, and given away under CC0: do as you like with it.

	MACHINE	68030

; ---- Where things are. Video RAM first.
COPOLD	EQU	$010000		; the copper's lists: for 1984's screen, for the chunky one and for the hybrid one
COPNEW	EQU	$010300
COPRAY	EQU	$010600
BLITS	EQU	$040000		; and its list for the blitter
OVER	EQU	$014000		; the plane with the words, 768 by 36
BOOM	EQU	$020000		; sounds
KICK	EQU	$028000
SNARE	EQU	$02A000
HAT	EQU	$02C000
SAW	EQU	$030000
PAD	EQU	$034000
WALL	EQU	$080000		; the wall and floor, with no ball
BUFFER0	EQU	WALL+BYTES	; the two screens, one shown while the other's drawn
BUFFER1	EQU	BUFFER0+BYTES
BALLS	EQU	BUFFER1+BYTES	; sixteen pictures of the ball
TAKEN	EQU	BALLS+(16*SIZE*SIZE*2)	; what's to be taken from the wall for it: all under the ball, some in its shadow
SMALLS	EQU	TAKEN+(TAKENW*TAKENH*2)	; eight pictures of each of five small ones
STAKEN	EQU	SMALLS+(40*SMALL*SMALL*2)

; The hybrid picture, in the same place as the screens: blue, green and red, with black before and after each.
SLIDE	EQU	96		; lines of black
PLANE	EQU	WIDE*(HIGH+SLIDE)
BLUES	EQU	BUFFER0+(WIDE*SLIDE)
GREENS	EQU	BLUES+PLANE
REDS	EQU	GREENS+PLANE

; The processor's own memory.
HERE	EQU	$07C00000	; this program, once it has moved itself
VARS	EQU	$07C10000
VECTORS	EQU	$07C11000
SINE	EQU	$07C12000	; 1024 to a turn, 32767 at most
SMAP	EQU	$07C18000	; what's known of each of a small ball's pixels
SCOVER	EQU	$07C28000	; and how much of each it covers
SHADES	EQU	$07C30000	; five balls' colours, by how the light falls
NEWTAKEN EQU	$07C50000
STACK	EQU	$07C80000
NEWWALL	EQU	$07C80000
LITBALLS EQU	$07D20000	; the sixteen better balls, until they're wanted
PIXELS	EQU	$07E40000	; what's known of each of the large ball's pixels
COVER	EQU	$07E88000
SKYTAB	EQU	$07FE2000	; the sky's colours by how far up, and the sun's by how near it: three tables
RAY	EQU	$07F00000	; the hybrid picture as it's painted: a plane each of blue, green and red

WIDE	EQU	640
HIGH	EQU	480
BYTES	EQU	WIDE*HIGH*2
SIZE	EQU	192		; the ball, across
STEPS	EQU	16		; pictures in an eighth of a turn, after which it looks the same
AWAYX	EQU	36		; the shadow, from the ball
AWAYY	EQU	12
TAKENW	EQU	SIZE+AWAYX+4	; the ball and shadow together
TAKENH	EQU	SIZE+AWAYY+4
BAND	EQU	12		; it's drawn in bands of so many lines
HOLEX	EQU	22		; what's all ball in any picture of it
HOLEY	EQU	24
HOLEW	EQU	SIZE-(2*HOLEX)
HOLEH	EQU	SIZE-(2*HOLEY)
SMALL	EQU	64		; the small balls
SAWAYX	EQU	8
SAWAYY	EQU	6
STAKENW	EQU	SMALL+SAWAYX+2
STAKENH	EQU	SMALL+SAWAYY+2
LAND	EQU	452-SIZE	; the ball's top when it's on the floor
RIGHT	EQU	WIDE-TAKENW	; how far across it goes
GRAVITY	EQU	24273		; 65536ths of a pixel
LEAP	EQU	873813
MOST	EQU	5		; small balls
SLAND	EQU	452-SMALL
SHADESET EQU	256*17*4

; ---- The chips, from $DFF000.
VPOSR	EQU	$004
JOY0DAT	EQU	$00A
POTGO	EQU	$034
POTINP	EQU	$016
INTENA	EQU	$09A
INTREQ	EQU	$09C
DMACON	EQU	$096
BPLCON0	EQU	$100
BPLCON1	EQU	$102
BPLCON2	EQU	$104
BPLCON3	EQU	$106
BPL1MOD	EQU	$108
BPL2MOD	EQU	$10A
DDFSTRT	EQU	$092
DDFSTOP	EQU	$094
VTOTAL	EQU	$1C8
VSSTOP	EQU	$1CA
VBSTRT	EQU	$1CC
VBSTOP	EQU	$1CE
BEAMCON0 EQU	$1DC
VSSTRT	EQU	$1E0
BLTPMSKX EQU	$244
COP1LCX	EQU	$280
DMACONX	EQU	$290
INTREQX	EQU	$29C
AUD0LCX	EQU	$2A0
HTOTALX	EQU	$3C0
DIWSTRTX EQU	$3C4
DIWSTOPX EQU	$3C8
HBSTOPX	EQU	$3CC
HBSTRTX	EQU	$3D0
HSSTOPX	EQU	$3D8
HSSTRTX	EQU	$3DC
BPL1PTX	EQU	$3E0
GENERALR EQU	$424
AUD4LCX	EQU	$4A0
COPBLITLC EQU	$548
COINTREW EQU	$550
GENERALW EQU	$560
COLORNW	EQU	$C00
COLOR9	EQU	COLORNW+(9*4)

; ---- The blitter's functions: sixteen bits a pixel, then what it does and with which pictures.
COPY	EQU	$84002000+$900+$F0	; A to D
TAKE	EQU	$84113000+$B00+6	; A less B, no gun below nothing
ADD	EQU	$84113000+$B00+4	; A and B, no gun above full

; ---- What it remembers, from VARS.
	RSRESET
; The frames' side, which the vertical blank's interrupt works.
NUMBER	RS.L	1		; frames drawn
BACK	RS.L	1		; the screen being drawn, and the one shown
FRONT	RS.L	1
OLDB	RS.L	1		; the list of what was drawn on each: how many, then where and how large
OLDF	RS.L	1
SCENE	RS.W	1
SINCE	RS.W	1		; frames in this scene
SWARMED	RS.W	1		; the swarm's been since the last picture was
BALLX	RS.L	1		; 65536ths of a pixel
BALLY	RS.L	1
SPEEDX	RS.L	1
SPEEDY	RS.L	1
SPIN	RS.L	1
TURN	RS.L	1		; 256ths of a picture
HIT	RS.W	1		; it has just landed
HEARDX	RS.W	1		; and where one of the small ones has
THUD	RS.W	1		; the period of a sound to be started, or none
COUNT	RS.W	1		; how many small balls there are
WIPED	RS.W	1		; lines of the new wall there are, in this scene
FRESH	RS.W	1		; how many of the ball's pictures are the better ones
CAPTION	RS.L	1		; the words to come, and when
CAPTIME	RS.W	1
SAYLINE	RS.L	1		; the line being written, or none, the letters still to come, and where across they go
SAYTEXT	RS.L	1
SAYX	RS.L	1
PLAYING	RS.W	1
TICK	RS.W	1
STEP16	RS.W	1
ARPL	RS.W	1		; how loud the notes are
ARPR	RS.W	1
BASS	RS.W	1
FOUND	RS.W	1		; the last picture has been, so the mouse's right button counts
LEFT	RS.W	1		; the left one's been up since the start, so when it's down it's meant
BUTTON	RS.W	1		; the right one's down
CLICKED	RS.W	1		; it has been pressed, and nothing's been done about it
CHOSEN	RS.W	1		; what's shown is what was asked for, and stays
MOUSEY	RS.W	1		; the mouse's count, and how far it moved in this frame
MOVED	RS.W	1
STILL	RS.W	1		; frames since it moved
PULL	RS.L	1		; where the colours are pulled to, 65536ths of a line
PULLED	RS.L	6		; where each of them is, and how fast it's going
LATELY	RS.L	1		; frames that weren't done in time
LIST0	RS.L	20
LIST1	RS.L	20
SWARM	RS.L	MOST*5		; each small ball's place, speed and how far it has turned
; The painter's side.
READY	RS.W	1		; how much it has done: 1 the old ball, 2 the new one, 3 the small ones, 4 the last picture
PAINTED	RS.W	1		; pictures done of the ones being painted
TRACED	RS.W	1		; lines of the last one
DONE	RS.W	1		; how much of the new ball is, in parts that take about as long as each other
; The bar's, which is the frames' side again.
BAR	RS.W	1		; 1 while it's there for the new ball, and 3 for the last picture; 2 between them, and 4 after
BARRED	RS.W	1		; how much of it is filled, in pixels
FULL	RS.W	1		; frames it has been full
NOISE	RS.L	1
SPAN	RS.L	1		; the size of the ball being worked out, less one: its radius in half pixels
SHADE	RS.L	1		; the colours it has
; The ray-tracer's.
EYE	RS.L	3		; where rays start: here, and on the ball
POINT	RS.L	3
RAYU	RS.L	3		; which way they go, 16384 long: from here, and off the ball
RAYR	RS.L	3
NORMAL	RS.L	3
BEHIND	RS.L	3		; colours, 256ths
MIRROR	RS.L	3
LENGTH	RS.L	1
FACING	RS.L	1
ACROSS	RS.L	1		; H squared
MAPPED	RS.W	4
VARSEND	RS.B	0

	SECTION	boing,CODE

START:	bra	FromDos
	bra	TakeOver

; ---- Started from AmigaDOS: is it the right Amiga?
FromDos:
	move.l	4.w,a6
	move.w	$DFF000+VPOSR,d0
	and.w	#$6000,d0
	cmp.w	#$4000,d0
	beq	.aaa
	lea	DosName(pc),a1
	moveq	#0,d0
	jsr	-552(a6)		; OpenLibrary
	tst.l	d0
	beq	.sorry
	move.l	d0,a6
	jsr	-60(a6)			; Output
	move.l	d0,d1
	lea	Sorry(pc),a0
	move.l	a0,d2
	moveq	#SorryEnd-Sorry,d3
	jsr	-48(a6)			; Write
.sorry:	moveq	#20,d0
	rts
.aaa:	jsr	-132(a6)		; Forbid
	lea	TakeOver(pc),a5
	jmp	-30(a6)			; Supervisor, and never back

DosName: dc.b	"dos.library",0
Sorry:	dc.b	"This needs an Amiga with the AAA chips.",10
SorryEnd:
	EVEN

; ---- The system goes, and the program moves to the processor's own memory, where it runs from the caches.
TakeOver:
	move.w	#$2700,sr
	lea	$DFF000,a5
	move.w	#$7FFF,INTENA(a5)
	move.w	#$7FFF,INTREQ(a5)
	move.w	#$7FFF,DMACON(a5)
	move.l	#$7FFFFFFF,INTREQX(a5)
	move.b	#$7F,$BFED01		; the CIAs' interrupts
	move.b	#$7F,$BFDD00
	movec	vbr,a0
	; Which processor is it? Each has a control register that the ones before it don't, and trying to read one that
	; isn't there is an illegal instruction.
	lea	.older(pc),a1
	move.l	a1,$10(a0)
	move.l	sp,a2
	moveq	#'3',d2
	dc.w	$4E7A,$0004		; movec itt0,d0: a 68040 or later
	moveq	#'4',d2
	dc.w	$4E7A,$0808		; movec pcr,d0: a 68060
	moveq	#'6',d2
	moveq	#1,d0
	dc.w	$4E7B,$0808		; movec d0,pcr: two instructions at once
.older:	move.l	a2,sp
	lea	Cpu1(pc),a1
	move.b	d2,(a1)
	lea	Cpu2(pc),a1
	move.b	d2,(a1)
	lea	Cpu3(pc),a1
	move.b	d2,(a1)
	lea	START(pc),a0
	lea	HERE,a1
	move.w	#(ENDS-START)/4,d0
.move:	move.l	(a0)+,(a1)+
	dbra	d0,.move
	cmp.b	#'3',d2
	beq	.there
	dc.w	$F4F8			; cpusha bc: what was copied may only be in the cache yet
.there:	jmp	HERE+(Moved-START)

Moved:	lea	STACK,sp
	; Which processor this is, is still in d2.
	cmp.b	#'3',d2
	bne	.newer
	move.l	#$0909,d0		; both caches on, and empty
	movec	d0,cacr
	bra	.cached
.newer:
	; The 68040's caches are switched on by other bits, and it's to keep only what's in its own memory: never the
	; chips' registers, nor video RAM, which the blitter writes too.
	move.l	#$0700C000,d0
	dc.w	$4E7B,$0004		; movec d0,itt0
	dc.w	$4E7B,$0006		; dtt0
	move.l	#$0000C040,d0
	dc.w	$4E7B,$0005		; itt1
	dc.w	$4E7B,$0007		; dtt1
	move.l	#$A0808000,d0
	movec	d0,cacr
.cached:
	lea	VARS,a6
	move.l	a6,a0
	move.w	#VARSEND/4,d0
.clear:	clr.l	(a0)+
	dbra	d0,.clear
	move.l	#$12345678,NOISE(a6)
	move.w	#$FF00,POTGO(a5)	; so that the right button can be read
	lea	VECTORS,a0
	movec	a0,vbr
	lea	Blank(pc),a1
	move.l	a1,$6C(a0)

	bsr	Monitor
	bsr	BuildSine
	bsr	BuildBoom
	bsr	OldWall
	bsr	OldBalls
	lea	COVER,a1
	lea	TAKEN,a0
	bsr	BuildTaken
	move.l	#200<<16,BALLX(a6)
	move.l	#20<<16,BALLY(a6)
	move.l	#150000,SPEEDX(a6)
	move.l	#110,SPIN(a6)
	move.l	#BUFFER1,BACK(a6)
	move.l	#BUFFER0,FRONT(a6)
	lea	LIST0(a6),a0
	move.l	a0,OLDB(a6)
	lea	LIST1(a6),a0
	move.l	a0,OLDF(a6)
	lea	OldWords(pc),a0
	move.l	a0,CAPTION(a6)
	clr.w	DONE(a6)		; the old ball doesn't count
	move.w	#1,READY(a6)
	move.w	#$C020,INTENA(a5)	; from here the vertical blank does the showing
	move.w	#$2000,sr

; ---- And this, with what time that leaves, paints what's to come. The better ball first.
	bsr	NewWall
	move.l	#SIZE-1,SPAN(a6)
	lea	PIXELS,a2
	lea	COVER,a3
	bsr	MapBall
	lea	COVER,a1
	lea	NEWTAKEN,a0
	bsr	BuildTaken
	bsr	BuildShades
	add.w	#160,DONE(a6)
	bsr	BuildMusic
	add.w	#200,DONE(a6)
	move.l	#SHADES,SHADE(a6)
	lea	LITBALLS,a4
	moveq	#0,d5
.ball:	lea	PIXELS,a2
	lea	COVER,a3
	move.w	#SIZE,d3
	bsr	PaintBall
	addq.w	#1,PAINTED(a6)
	add.w	#512,d5			; an eighth of a check more
	cmp.w	#STEPS*512,d5
	bne	.ball
	move.w	#2,READY(a6)
	; Then the small ones, in five colours. They're put where they'll be used.
	move.l	#SMALL-1,SPAN(a6)
	lea	SMAP,a2
	lea	SCOVER,a3
	bsr	MapBall
	bsr	BuildSmallTaken
	lea	SMALLS,a4
	moveq	#4,d6
.colour: moveq	#0,d5
.small:	lea	SMAP,a2
	lea	SCOVER,a3
	move.w	#SMALL,d3
	bsr	PaintBall
	add.w	#1024,d5
	cmp.w	#8*1024,d5
	bne	.small
	add.l	#SHADESET,SHADE(a6)
	dbra	d6,.colour
	move.w	#3,READY(a6)
	; And last a picture with all its rays traced.
	bsr	Trace
	move.w	#4,READY(a6)
.done:	stop	#$2000
	bra	.done

; ---- Sixty times a second.
Blank:	movem.l	d0-d7/a0-a6,-(sp)
	lea	$DFF000,a5
	lea	VARS,a6
	move.w	#$20,INTREQ(a5)
	addq.w	#1,SINCE(a6)
	bsr	Mouse
	bsr	Music
	cmp.w	#4,SCENE(a6)
	beq	.hybrid
	; The better ball's pictures take the old ones' places as it lands, and for that moment it's still.
	cmp.w	#1,SCENE(a6)
	bne	.wait
	moveq	#0,d0
	move.w	FRESH(a6),d0
	cmp.w	#STEPS,d0
	bhs	.wait
	bsr	Freshen
	bra	.words
	; The screens can change places until the copper takes the new one's, on line 36. After that the one still shown
	; would be drawn on, so then it's left for the next frame.
.wait:	move.l	VPOSR(a5),d1
	lsr.l	#8,d1
	and.w	#$07FF,d1
	cmp.w	#34,d1
	bhs	.late
	; The blitter's done if the copper has put the last frame's number in the port that only holds a number.
	move.l	GENERALR(a5),d0
	cmp.l	NUMBER(a6),d0
	beq	.drawn
	bra	.wait
.late:	addq.l	#1,LATELY(a6)
	bra	.end
.drawn:	; The screens change places.
	move.l	BACK(a6),d0
	move.l	FRONT(a6),BACK(a6)
	move.l	d0,FRONT(a6)
	move.l	d0,COPOLD+12
	move.l	d0,COPNEW+12
	move.l	OLDB(a6),d0
	move.l	OLDF(a6),OLDB(a6)
	move.l	d0,OLDF(a6)
	bsr	Move
	bsr	Director
	cmp.w	#4,SCENE(a6)
	beq	.hybrid
	bsr	Draw
	bsr	Bounce
	bra	.words
.hybrid: bsr	Hybrid
.words:	bsr	Words
	bsr	Progress
.end:	movem.l	(sp)+,d0-d7/a0-a6
	rte

; ---- The mouse: whether its left button ends it all, whether its right one has just gone down, and how far it has moved.
Mouse:	btst	#6,$BFE001		; it's low when it's down
	beq	.left
	move.w	#1,LEFT(a6)
	bra	.right
.left:	tst.w	LEFT(a6)		; the press that started this doesn't end it
	bne	Quit
.right:	btst	#10-8,POTINP(a5)	; low as well, in the upper byte
	bne	.up
	tst.w	BUTTON(a6)
	bne	.moved
	move.w	#1,BUTTON(a6)
	tst.w	FOUND(a6)
	beq	.moved
	move.w	#1,CLICKED(a6)
	bra	.moved
.up:	clr.w	BUTTON(a6)
.moved:	move.b	JOY0DAT(a5),d0		; the upper byte counts up as it goes down
	move.b	d0,d1
	sub.b	MOUSEY(a6),d0
	move.b	d1,MOUSEY(a6)
	ext.w	d0
	move.w	d0,MOVED(a6)
	rts

; ---- The end. All that's left of the system is its ROM, so that begins again, as it does after a reset.
Quit:	move.w	#$2700,sr
	move.w	#$7FFF,INTENA(a5)
	move.w	#$7FFF,DMACON(a5)
	move.w	#$7FFF,INTREQ(a5)
	moveq	#0,d0
	movec	d0,vbr
	move.l	#$0808,d0		; the caches empty, and off
	movec	d0,cacr
	lea	Cpu1(pc),a0
	cmp.b	#'3',(a0)
	beq	.plain
	moveq	#0,d0
	dc.w	$4E7B,$0003		; movec d0,tc, and the four that say what's kept
	dc.w	$4E7B,$0004
	dc.w	$4E7B,$0005
	dc.w	$4E7B,$0006
	dc.w	$4E7B,$0007
.plain:
	clr.l	4.w			; there's no system there to be taken up again
	bra	Again
	; RESET puts the ROM where the video RAM is, and what's after it is only sure to be there if it has been fetched
	; already: so it and the jump are in one longword.
	CNOP	0,4
Again:	lea	$01000000,a0		; the ROM's end, and near it how long it is
	sub.l	-$14(a0),a0
	move.l	4(a0),a0
	subq.l	#2,a0
	reset
	jmp	(a0)

; ---- What happens next.
Director:
	tst.w	CLICKED(a6)
	beq	.itself
	clr.w	CLICKED(a6)		; from the large ball to the small ones, and from them to the picture
	move.w	#1,CHOSEN(a6)
	cmp.w	#1,SCENE(a6)
	beq	.burst
	bra	.picture
.itself: tst.w	CHOSEN(a6)
	bne	.no
	move.w	SCENE(a6),d0
	bne	.not0
	; 1984, for at least seven seconds and until there's something better, and it lands.
	cmp.w	#420,SINCE(a6)
	blo	.no
	cmp.w	#2,READY(a6)
	blo	.no
	tst.w	HIT(a6)
	beq	.no
	move.w	#1,PLAYING(a6)
	clr.w	WIPED(a6)
	clr.w	FRESH(a6)
	move.l	#COPNEW,COP1LCX(a5)
	lea	NEWTAKEN,a0
	lea	TAKEN,a1
	move.w	#(TAKENW*TAKENH/2)-1,d0
.taken:	move.l	(a0)+,(a1)+
	dbra	d0,.taken
	lea	NewWords(pc),a0
	moveq	#1,d0
	bra	.scene
.not0:	subq.w	#1,d0
	bne	.not1
	; The better ball. When it lands it bursts into the small ones, if they haven't just been. If they have, it's
	; only here until the last picture's ready.
	tst.w	SWARMED(a6)
	beq	.long
	cmp.w	#4,READY(a6)
	beq	.ready
.long:	cmp.w	#1200,SINCE(a6)
	blo	.no
	cmp.w	#3,READY(a6)
	blo	.no
.ready:	tst.w	HIT(a6)
	beq	.no
	cmp.w	#4,READY(a6)
	bne	.burst
	tst.w	SWARMED(a6)
	bne	.picture
.burst:	move.w	#1,SWARMED(a6)
	bsr	Burst
	lea	SwarmWords(pc),a0
	cmp.w	#4,READY(a6)
	bne	.busy
	lea	TracedWords(pc),a0	; a fast processor has nothing left to do
.busy:
	moveq	#2,d0
	bra	.scene
.not1:	; The swarm, and then the last picture if all its rays are traced, or the large ball again.
	cmp.w	#1350,SINCE(a6)
	blo	.no
	cmp.w	#4,READY(a6)
	beq	.picture
	clr.w	COUNT(a6)
	move.l	#20<<16,BALLY(a6)
	clr.l	SPEEDY(a6)
	lea	AgainWords(pc),a0
	moveq	#1,d0
	bra	.scene
.picture: clr.w	SWARMED(a6)
	bsr	ToHybrid
	lea	RayWords(pc),a0
	moveq	#4,d0
.scene:	move.w	d0,SCENE(a6)
	clr.w	SINCE(a6)
	move.l	a0,CAPTION(a6)
	clr.w	CAPTIME(a6)
	clr.l	SAYLINE(a6)
.no:	rts

; ---- The ball falls, bounces and turns.
Move:	clr.w	THUD(a6)
	clr.w	HIT(a6)
	tst.w	COUNT(a6)
	bne	MoveSwarm
	move.l	SPIN(a6),d0
	add.l	d0,TURN(a6)
	move.l	BALLX(a6),d0
	move.l	SPEEDX(a6),d1
	add.l	d1,d0
	tst.l	d1
	bmi	.left
	cmp.l	#RIGHT<<16,d0
	ble	.across
	bra	.side
.left:	tst.l	d0
	bpl	.across
.side:	neg.l	SPEEDX(a6)		; a side: it turns the other way
	neg.l	SPIN(a6)
	sub.l	d1,d0
	move.w	#118,THUD(a6)
.across: move.l	d0,BALLX(a6)
	add.l	#GRAVITY,SPEEDY(a6)
	move.l	BALLY(a6),d0
	add.l	SPEEDY(a6),d0
	cmp.l	#LAND<<16,d0
	blt	.air
	move.l	#LAND<<16,d0
	move.l	#-LEAP,SPEEDY(a6)
	move.w	#161,THUD(a6)
	move.w	#1,HIT(a6)
.air:	move.l	d0,BALLY(a6)
	rts

; The large ball has burst into small ones, which fly off from where it was.
; They start at half the speed if it was in the air, or they'd go over the top.
Burst:	lea	SWARM(a6),a0
	lea	Flights(pc),a1
	moveq	#0,d3
	move.l	BALLY(a6),d2
	cmp.l	#LAND<<16,d2
	beq	.down
	moveq	#1,d3
.down:	add.l	#((SIZE-SMALL)/2)<<16,d2
	moveq	#MOST-1,d0
.each:	move.l	BALLX(a6),d1
	add.l	#((SIZE-SMALL)/2)<<16,d1
	move.l	d1,(a0)+
	move.l	d2,(a0)+
	move.l	(a1)+,(a0)+
	move.l	(a1)+,d1
	asr.l	d3,d1
	move.l	d1,(a0)+
	clr.l	(a0)+
	dbra	d0,.each
	move.w	#MOST,COUNT(a6)
	rts
Flights: dc.l	-210000,-900000, 170000,-820000, -90000,-700000, 250000,-960000, 60000,-780000

MoveSwarm:
	lea	SWARM(a6),a0
	move.w	COUNT(a6),d7
	subq.w	#1,d7
.each:	move.l	(a0),d0
	move.l	8(a0),d1
	add.l	d1,d0
	bmi	.side
	cmp.l	#(WIDE-STAKENW)<<16,d0
	ble	.across
.side:	neg.l	8(a0)
	sub.l	d1,d0
.across: move.l	d0,(a0)
	asr.l	#8,d1			; it rolls as it goes, faster if it's fast
	asr.l	#3,d1
	add.l	d1,16(a0)
	add.l	#GRAVITY,12(a0)
	move.l	4(a0),d0
	add.l	12(a0),d0
	cmp.l	#SLAND<<16,d0
	blt	.air
	move.l	#SLAND<<16,d0
	; Back up as fast as it started, which is different for each.
	lea	Flights(pc),a1
	moveq	#MOST-1,d1
	sub.w	d7,d1
	move.l	4(a1,d1.w*8),12(a0)
	move.w	#90,d2			; and its own note
	sub.w	d1,d2
	sub.w	d1,d2
	sub.w	d1,d2
	move.w	d2,THUD(a6)
	move.w	(a0),d1
	move.w	d1,HEARDX(a6)
.air:	move.l	d0,4(a0)
	lea	20(a0),a0
	dbra	d7,.each
	rts

; ---- Makes the copper's list of blits for the screen being drawn, and starts it.
Draw:	addq.l	#1,NUMBER(a6)
	move.l	BACK(a6),d7
	lsl.l	#3,d7			; the blitter counts in bits
	lea	BLITS,a3
	cmp.w	#1,SCENE(a6)
	bne	.whole
	bsr	Wipe
.whole:	move.l	OLDB(a6),a4
	move.w	COUNT(a6),d0
	bne	.swarm
	move.w	BALLX(a6),d6		; where it goes
	swap	d6
	move.w	BALLY(a6),d6
	move.l	(a4),d0
	beq	.where			; nothing was drawn here
	subq.l	#1,d0
	beq	.large
	bsr	MendAll
	bra	.where
	; The wall again where the ball and shadow were, in bands; but not where the middle of the ball is going to be.
.large:	move.l	4(a4),d5
	move.l	d6,-(sp)
	add.l	#(HOLEX<<16)+HOLEY,d6
	lea	BallMends(pc),a4
	move.w	(a4)+,d2
.band:	move.l	(a4)+,d4
	add.l	d5,d4
	move.l	(a4)+,d3
	movem.l	d2/d5/a4,-(sp)
	move.w	d4,d0			; is it all between the hole's top and bottom?
	sub.w	d6,d0
	bmi	.all
	cmp.w	#HOLEH-BAND,d0
	bgt	.all
	move.w	d3,d2			; its right end
	swap	d4
	add.w	d4,d2
	swap	d6
	move.w	d6,d1
	add.w	#HOLEW,d1
	move.w	d2,d0
	sub.w	d1,d0			; how much there is to the hole's right
	ble	.left
	movem.l	d1/d3/d4,-(sp)
	move.w	d0,d3
	move.w	d1,d4
	swap	d4
	bsr	Mend
	movem.l	(sp)+,d1/d3/d4
.left:	move.w	d6,d0
	swap	d6
	sub.w	d4,d0			; and to its left
	swap	d4
	tst.w	d0
	ble	.next
	move.w	d0,d3
.all:	bsr	Mend
.next:	movem.l	(sp)+,d2/d5/a4
	dbra	d2,.band
	move.l	(sp)+,d6
.where:	move.l	OLDB(a6),a4
	move.l	#1,(a4)
	move.l	d6,4(a4)
	move.l	#(TAKENH<<16)+TAKENW,8(a4)
	; The wall, less what the shadow and the ball's edge keep from it, goes to the screen.
	move.l	d6,d4
	move.l	#WALL<<3,d0
	move.l	#TAKEN<<3,d1
	move.l	#TAKENW<<16,d3
	lea	BallTakes(pc),a0
	bsr	Take
	; The edge is added to that, and the rest of the ball just copied.
	move.l	TURN(a6),d1
	lsr.l	#8,d1
	and.l	#STEPS-1,d1
	mulu.l	#SIZE*SIZE*2,d1
	add.l	#BALLS,d1
	lsl.l	#3,d1
	move.l	#SIZE<<16,d3
	lea	BallAdds(pc),a0
	bsr	Add
	lea	BallCopies(pc),a0
	bsr	Copy
	bra	.finish

	; Small ones: all that was drawn is mended, and then each goes on.
.swarm:	bsr	MendAll
	move.l	OLDB(a6),a4
	move.w	COUNT(a6),d6
	clr.l	(a4)
	move.w	d6,2(a4)
	addq.l	#4,a4
	lea	SWARM(a6),a1
	subq.w	#1,d6
	moveq	#0,d5
.each:	move.w	(a1),d4
	swap	d4
	move.w	4(a1),d4
	move.l	d4,(a4)+
	move.l	#(STAKENH<<16)+STAKENW,(a4)+
	move.l	d7,d0
	move.l	#STAKEN<<3,d1
	move.l	#STAKENW<<16,d3
	lea	SmallTakes(pc),a0
	bsr	Take
	move.l	16(a1),d1		; which picture
	lsr.l	#8,d1
	and.l	#7,d1
	add.l	d5,d1
	mulu.l	#SMALL*SMALL*2,d1
	add.l	#SMALLS,d1
	lsl.l	#3,d1
	move.l	#SMALL<<16,d3
	lea	SmallAdds(pc),a0
	bsr	Add
	lea	SmallCopies(pc),a0
	bsr	Copy
	addq.l	#8,d5			; the next colour
	cmp.w	#40,d5
	bne	.colour
	moveq	#0,d5
.colour: lea	20(a1),a1
	dbra	d6,.each

	; Last it says which frame's done, and that there's no more.
.finish: move.l	#GENERALW,(a3)+
	move.l	NUMBER(a6),(a3)+
	move.l	#$554,(a3)+		; COPRETC
	clr.l	(a3)+
	move.l	#BLITS,COPBLITLC(a5)
	move.l	#$00010001,COINTREW(a5)
	; While the blitter works there's time for more of the wall that the next frames show.
	cmp.w	#1,SCENE(a6)
	beq	Prepare
	rts

; All that was drawn on this screen is mended, by the list at a4.
MendAll: move.l	(a4)+,d2
	beq	.none
.each:	move.l	(a4)+,d4
	move.l	(a4)+,d3
	movem.l	d2/a4,-(sp)
	bsr	Mend
	movem.l	(sp)+,d2/a4
	subq.l	#1,d2
	bne	.each
.none:	rts

; Pieces of a picture at d1, whose width is d3, put on the screen at d4 by the list at a0. Take has them taken from
; what's at d0, Add has them added to what's on the screen, and Copy has them as they are.
; They leave d1, d3 and d4.
Take:	move.l	#TAKE,a2
	bra	Pieces
Add:	move.l	d7,d0
	move.l	#ADD,a2
; The registers that are the same for each are written once.
Pieces:	move.l	#$0001024C,(a3)+	; two registers from BLTASRCPTX
	move.l	d0,(a3)+
	move.l	d1,(a3)+
	move.l	#$00030258,(a3)+	; and four from BLTDSRCPTX
	move.l	d7,(a3)+
	move.l	#WIDE<<16,d2
	move.l	d2,(a3)+
	move.l	d3,(a3)+
	move.l	d2,(a3)+
	move.w	(a0)+,d2
.each:	lea	10*4(a3),a5
	move.l	#COPBLITLC,(a3)+	; where to go on when it's done
	move.l	a5,(a3)+
	move.l	#$00040268,(a3)+	; five from the size on
	move.l	(a0)+,d0
	move.l	(a0)+,(a3)+
	move.l	d0,a5
	add.l	d4,d0
	move.l	d0,(a3)+
	move.l	a5,(a3)+
	move.l	d0,(a3)+
	move.l	a2,(a3)+
	move.l	#$54C,(a3)+		; COPRET
	clr.l	(a3)+
	dbra	d2,.each
	lea	$DFF000,a5
	rts
Copy:	move.l	#$0000024C,(a3)+	; BLTASRCPTX
	move.l	d1,(a3)+
	move.l	#$00030258,(a3)+
	move.l	d7,(a3)+
	move.l	d3,(a3)+
	move.l	d3,(a3)+
	move.l	#WIDE<<16,(a3)+
	move.w	(a0)+,d2
.each:	lea	10*4(a3),a5
	move.l	#COPBLITLC,(a3)+
	move.l	a5,(a3)+
	move.l	#$00040268,(a3)+
	move.l	(a0)+,d0
	move.l	(a0)+,(a3)+
	move.l	d0,(a3)+
	clr.l	(a3)+
	add.l	d4,d0
	move.l	d0,(a3)+
	move.l	#COPY,(a3)+
	move.l	#$54C,(a3)+
	clr.l	(a3)+
	dbra	d2,.each
	lea	$DFF000,a5
	rts

; The new wall comes down over the old one. What of it was copied since this screen was last drawn on goes there: the
; last two frames' lines. The blitter has little time left over from the ball, so it's a few at a time.
FALL	EQU	4
Wipe:	moveq	#0,d4
	move.w	WIPED(a6),d4
	beq	.none
	cmp.w	#HIGH+FALL,d4
	bhi	.none
	move.w	d4,d3
	cmp.w	#HIGH,d3
	bls	.end
	move.w	#HIGH,d3
.end:	sub.w	#2*FALL,d4
	bpl	.top
	moveq	#0,d4
.top:	sub.w	d4,d3
	swap	d3
	move.w	#WIDE,d3
	bra	Mend
.none:	rts
Prepare: move.w	WIPED(a6),d0
	cmp.w	#HIGH+FALL,d0
	bhi	.none
	addq.w	#FALL,WIPED(a6)
	cmp.w	#HIGH,d0
	bhs	.none
	mulu.w	#WIDE*2,d0
	lea	NEWWALL,a0
	add.l	d0,a0
	lea	WALL,a1
	add.l	d0,a1
	move.w	#(WIDE/2*FALL)-1,d1
.lines:	move.l	(a0)+,(a1)+
	dbra	d1,.lines
.none:	rts

; Two of the ball's pictures are changed for the better ones, d0 being how many have been.
Freshen: move.l	d0,d1
	addq.w	#2,FRESH(a6)
	mulu.l	#SIZE*SIZE*2,d1
	lea	LITBALLS,a0
	add.l	d1,a0
	add.l	#BALLS,d1
	move.l	d1,a1
	move.w	#(SIZE*SIZE/8)-1,d0
.copy:	move.l	(a0)+,(a1)+
	move.l	(a0)+,(a1)+
	move.l	(a0)+,(a1)+
	move.l	(a0)+,(a1)+
	move.l	(a0)+,(a1)+
	move.l	(a0)+,(a1)+
	move.l	(a0)+,(a1)+
	move.l	(a0)+,(a1)+
	dbra	d0,.copy
	rts

; The wall copied to the screen at d4 (x, y), as large as d3 (height, width).
Mend:	move.l	d5,-(sp)
	move.l	#WALL<<3,d0
	moveq	#0,d1
	move.l	#WIDE<<16,d2
	move.l	d2,a1
	move.l	#COPY,a2
	moveq	#0,d5
	bsr	Blit
	move.l	(sp)+,d5
	rts

; Adds a blit to the list at a3: from A at d0 and B at d1, whose widths are d2 and a1, to the screen at d7. d3 is
; the height and width, d4 the place on the screen (and in A), d5 the place in B, and a2 the function.
Blit:	lea	17*4(a3),a0
	move.l	#COPBLITLC,(a3)+	; where to go on when it's done
	move.l	a0,(a3)+
	move.l	#$0001024C,(a3)+	; two registers from BLTASRCPTX
	move.l	d0,(a3)+
	move.l	d1,(a3)+
	move.l	#$00080258,(a3)+	; nine from BLTDSRCPTX, BLTFUNCX the last
	move.l	d7,(a3)+
	move.l	d2,(a3)+
	move.l	a1,(a3)+
	move.l	#WIDE<<16,(a3)+
	move.l	d3,(a3)+
	move.l	d4,(a3)+
	move.l	d5,(a3)+
	move.l	d4,(a3)+
	move.l	a2,(a3)+
	move.l	#$54C,(a3)+		; COPRET
	clr.l	(a3)+
	rts

; ---- The last scene: the ray-traced picture, put where the screens were. The three colours come from their own
; places in memory, so they can slide in one by one.
ToHybrid:
	move.w	#1,FOUND(a6)
	move.w	#4,BAR(a6)		; there's nothing more to wait for
	clr.w	CLICKED(a6)
	lea	PULL(a6),a0
	moveq	#6,d0
.still:	clr.l	(a0)+
	dbra	d0,.still
	move.w	#$0100,DMACON(a5)	; nothing to see while it's put there
	lea	BUFFER0,a0
	move.l	#(BLUES+(3*PLANE)-BUFFER0)/4-1,d0
	moveq	#0,d1
.black:	move.l	d1,(a0)+
	subq.l	#1,d0
	bpl	.black
	lea	RAY,a0
	lea	BLUES,a1
	moveq	#2,d2
.plane:	move.l	#(WIDE*HIGH/4)-1,d0
.copy:	move.l	(a0)+,(a1)+
	subq.l	#1,d0
	bpl	.copy
	lea	WIDE*SLIDE(a1),a1
	dbra	d2,.plane
	move.l	#COPRAY,COP1LCX(a5)
	move.l	#$80000300,DMACONX(a5)
	rts

ALONE	EQU	360			; frames until the colours are together, and still
Hybrid:	tst.w	CLICKED(a6)
	beq	.stay
	clr.w	CLICKED(a6)
	move.w	#1,CHOSEN(a6)
	bra	ToBalls
.stay:	move.w	SINCE(a6),d0
	cmp.w	#ALONE,d0
	bhs	Pulling
	; Each swings, less and less.
	lea	SINE,a0
	lea	COPRAY+12,a1
	move.l	#BLUES,d5
	move.w	#ALONE,d4		; how long until it's still
	moveq	#2,d3
.plane:	move.w	d4,d1
	sub.w	d0,d1
	bpl	.moving
	moveq	#0,d1
.moving: move.w	d0,d2
	lsl.w	#3,d2
	move.w	d3,d6
	mulu.w	#341,d6
	add.w	d6,d2
	and.w	#1023,d2
	move.w	(a0,d2.w*2),d2
	muls.w	d1,d2			; 360 times 32767 at most
	divs.l	#ALONE*32768/95,d2
	muls.w	#WIDE,d2
	add.l	d5,d2
	move.l	d2,(a1)
	addq.l	#8,a1
	add.l	#PLANE,d5
	dbra	d3,.plane
	rts
	; Still, they're the mouse's. It pulls each as if by a spring, and the three springs aren't alike: so blue goes with
	; it nearly at once, green after that and red last. When it stops they're let go.
Pulling:
	move.w	MOVED(a6),d1
	beq	.stopped
	clr.w	STILL(a6)
	move.w	#ALONE,SINCE(a6)	; the picture stays as long as it's played with
	swap	d1
	clr.w	d1
	add.l	PULL(a6),d1
	cmp.l	#90<<16,d1
	ble	.below
	move.l	#90<<16,d1
.below:	cmp.l	#-90<<16,d1
	bge	.above
	move.l	#-90<<16,d1
.above:	move.l	d1,PULL(a6)
	bra	.springs
.stopped: addq.w	#1,STILL(a6)
	cmp.w	#10,STILL(a6)
	blo	.springs
	move.w	#10,STILL(a6)
	clr.l	PULL(a6)
	cmp.w	#1570,SINCE(a6)
	blo	.springs
	tst.w	CHOSEN(a6)
	beq	ToBalls
	move.w	#1569,SINCE(a6)
.springs: lea	PULLED(a6),a0
	lea	Springs(pc),a2
	lea	COPRAY+12,a1
	move.l	#BLUES,d5
	moveq	#2,d3
.each:	move.l	(a0),d0
	move.l	4(a0),d1
	move.l	PULL(a6),d2
	sub.l	d0,d2
	divs.l	(a2)+,d2
	add.l	d2,d1
	move.l	d1,d2
	divs.l	(a2)+,d2		; and it loses some of its speed
	sub.l	d2,d1
	add.l	d1,d0
	cmp.l	#94<<16,d0		; there's black for so many lines above and below
	ble	.high
	move.l	#94<<16,d0
	moveq	#0,d1
.high:	cmp.l	#-94<<16,d0
	bge	.low
	move.l	#-94<<16,d0
	moveq	#0,d1
.low:	move.l	d0,(a0)+
	move.l	d1,(a0)+
	add.l	#$8000,d0
	swap	d0
	muls.w	#WIDE,d0
	move.l	d5,d2
	sub.l	d0,d2
	move.l	d2,(a1)
	addq.l	#8,a1
	add.l	#PLANE,d5
	dbra	d3,.each
	rts
; How soft each spring is, and how long it goes on swinging.
Springs: dc.l	12,3, 40,7, 110,12
; Back to the balls.
; The wall's put on both screens again.
ToBalls:
	move.w	#$0100,DMACON(a5)
	lea	WALL,a0
	lea	BUFFER0,a1
	lea	BUFFER1,a2
	move.l	#(BYTES/4)-1,d0
.wall:	move.l	(a0)+,d1
	move.l	d1,(a1)+
	move.l	d1,(a2)+
	subq.l	#1,d0
	bpl	.wall
	clr.l	LIST0(a6)
	clr.l	LIST1(a6)
	clr.w	COUNT(a6)
	move.l	#20<<16,BALLY(a6)
	clr.l	SPEEDY(a6)
	move.l	#COPNEW,COP1LCX(a5)
	move.l	#$80000300,DMACONX(a5)
	move.w	#1,SCENE(a6)
	clr.w	SINCE(a6)
	lea	NewWords(pc),a0
	move.l	a0,CAPTION(a6)
	clr.w	CAPTIME(a6)
	rts

; ---- The words, in the overlay: a line at the top and one at the bottom. When their time's up the next come.
; They're written two letters a frame: all at once would take longer than there is.
Words:	tst.l	SAYLINE(a6)
	bne	.write
	subq.w	#1,CAPTIME(a6)
	bpl	.end
	move.l	CAPTION(a6),a4
	tst.b	(a4)
	bne	.more
	move.w	#$7FFF,CAPTIME(a6)
	rts
.more:	move.w	#245,CAPTIME(a6)
	lea	OVER,a2
	move.l	a2,a0
	move.w	#(34*24)-1,d0
.clear:	clr.l	(a0)+
	dbra	d0,.clear
	bsr	Rebar
	bra	Begins
.write:	bsr	Letter
	tst.l	SAYLINE(a6)
	bne	Letter
.end:	rts

; A line of words from a4, which end with 0, is to be written in the middle of the 14 lines at a2.
; Any "00" there is how much of the last picture's done.
Begins:	move.l	a2,SAYLINE(a6)
	move.l	a4,SAYTEXT(a6)
	move.l	a4,a0
.look:	move.b	(a0)+,d0
	beq	.plain
	cmp.b	#'0',d0
	bne	.look
	cmp.b	#' ',-2(a0)
	bne	.look
	moveq	#0,d0
	move.w	TRACED(a6),d0
	mulu.w	#100,d0
	divu.w	#HIGH,d0
	and.l	#$FFFF,d0
	cmp.w	#99,d0			; two figures, and all of them done isn't said: the picture comes
	bls	.two
	moveq	#99,d0
.two:
	divu.w	#10,d0
	add.b	#'0',d0
	move.b	d0,-1(a0)
	swap	d0
	add.b	#'0',d0
	move.b	d0,(a0)
.plain:	move.l	a4,a0
.long:	tst.b	(a0)+
	bne	.long
	move.l	a0,d5
	sub.l	a4,d5
	subq.l	#1,d5			; letters
	mulu.w	#6,d5
	neg.l	d5
	add.l	#321,d5
	move.l	d5,SAYX(a6)
	rts

; The next letter. After the upper line's last comes the lower one, and after that nothing more.
Letter:	move.l	SAYTEXT(a6),a4
	move.l	SAYLINE(a6),a2
	move.l	SAYX(a6),d5
	moveq	#0,d0
	move.b	(a4)+,d0
	beq	.over
	move.l	a4,SAYTEXT(a6)
	add.l	#12,SAYX(a6)
	sub.w	#',',d0
	bmi	.end
	lea	FONT(pc),a0
	lea	(a0,d0.w*8),a0
	move.l	a2,a1
	moveq	#6,d3
.row:	move.b	(a0)+,d1
	moveq	#0,d2			; each dot's two wide
	moveq	#4,d4
.dot:	lsl.w	#2,d2
	btst	d4,d1
	beq	.none
	addq.w	#3,d2
.none:	dbra	d4,.dot
	bfextu	(a1){d5:10},d4		; and two high, and the other way round where the bar is
	eor.w	d2,d4
	bfins	d4,(a1){d5:10}
	lea	96(a1),a1
	bfextu	(a1){d5:10},d4
	eor.w	d2,d4
	bfins	d4,(a1){d5:10}
	lea	96(a1),a1
	dbra	d3,.row
.end:	rts
.over:	cmp.l	#OVER,a2
	bne	.last
	lea	OVER+(18*96),a2		; the plane goes on where it left off, with the bar's edge
	bra	Begins
.last:	clr.l	SAYLINE(a6)
	move.l	a4,CAPTION(a6)
	rts

OldWords:
	dc.b	"1984",0,"THE BALL AS IT WAS",0
	dc.b	"1984",0,"320 BY 240, A FEW FLAT COLOURS",0
	dc.b	"1984",0,"BUT THE 680"
Cpu1:	dc.b	"30 IS PAINTING ANOTHER",0
	dc.b	"1984",0,"SIXTEEN PICTURES, A PIXEL AT A TIME",0
	dc.b	"1984",0,"WAIT FOR IT TO LAND...",0,0
NewWords:
	dc.b	"AMIGA AAA",0,"640 BY 480 IN 32768 COLOURS",0
	dc.b	"AMIGA AAA",0,"60 FRAMES A SECOND, 16 BITS TO A PIXEL",0
	dc.b	"AMIGA AAA",0,"THE BLITTER ADDS AND TAKES AWAY COLOURS",0
	dc.b	"AMIGA AAA",0,"SO THE SHADOW AND EDGES ARE SOFT",0
	dc.b	"AMIGA AAA",0,"8 CHANNELS OF 16 BIT SOUND",0,0
SwarmWords:
	dc.b	"CHUNKY PIXELS",0,"EVERY ONE HAS ITS OWN SHADOW",0
	dc.b	"CHUNKY PIXELS",0,"80 BLITS A FRAME, STARTED BY THE COPPER",0
	dc.b	"CHUNKY PIXELS",0,"THE PROCESSOR IS TRACING RAYS MEANWHILE",0
	dc.b	"CHUNKY PIXELS",0,"THESE WORDS ARE A PLANE OF THEIR OWN",0,0
TracedWords:
	dc.b	"CHUNKY PIXELS",0,"EVERY ONE HAS ITS OWN SHADOW",0
	dc.b	"CHUNKY PIXELS",0,"80 BLITS A FRAME, STARTED BY THE COPPER",0
	dc.b	"CHUNKY PIXELS",0,"THE LAST PICTURE IS READY AND WAITING",0
	dc.b	"CHUNKY PIXELS",0,"THESE WORDS ARE A PLANE OF THEIR OWN",0,0
AgainWords:
	dc.b	"AMIGA AAA",0,"THE 680"
Cpu2:	dc.b	"30 HAS A RAY TO TRACE FOR EVERY PIXEL",0
	dc.b	"AMIGA AAA",0,"IT HAS DONE 00 PER CENT OF THEM",0
	dc.b	"AMIGA AAA",0,"THE BLITTER AND COPPER DO ALL THIS",0
	dc.b	"AMIGA AAA",0,"IT HAS DONE 00 PER CENT OF THEM",0
	dc.b	"AMIGA AAA",0,"NEARLY THERE...",0,0
RayWords:
	dc.b	"HYBRID PIXELS",0,"RED, GREEN AND BLUE FROM THREE PLACES",0
	dc.b	"HYBRID PIXELS",0,"MOVE THE MOUSE TO PULL THEM APART",0
	dc.b	"HYBRID PIXELS",0,"ITS RIGHT BUTTON BRINGS THE BALLS BACK",0
	dc.b	"HYBRID PIXELS",0,"AND ITS LEFT ONE ENDS THIS",0
	dc.b	"HYBRID PIXELS",0,"24 BITS TO A PIXEL, 16.7 MILLION COLOURS",0
	dc.b	"HYBRID PIXELS",0,"RAY-TRACED BY A 680"
Cpu3:	dc.b	"30 WHILE YOU WATCHED",0
	dc.b	"THE AMIGA THAT NEVER WAS",0,"DESIGNED 1992, SWITCHED ON 2026",0,0
	EVEN

; ---- The bar round the lower words: how much of the new ball the processor has painted, and later how much of the last
; picture. It's in the plane the words are in, and turns over what's there: so they show through it. It fills by eight
; pixels a frame at most.
BARTOP	EQU	OVER+(16*96)
BARTALL	EQU	18
BARWIDE	EQU	WIDE
BARLEFT	EQU	0
FILLED	EQU	BARWIDE-2
Progress:
	move.w	BAR(a6),d6
	beq	.new
	cmp.w	#2,d6
	bne	.there
	cmp.w	#3,READY(a6)		; the small balls are painted without one
	bhs	.new
	rts
.there:	bhi	.last
	move.w	DONE(a6),d0
	move.w	#(2*HIGH)+(10*SIZE)+(4*TAKENH)+160+1000+(STEPS*SIZE),d1
	bra	.much
.last:	cmp.w	#4,d6
	beq	.none
	move.w	TRACED(a6),d0
	move.w	#HIGH,d1
.much:	move.w	BARRED(a6),d5
	cmp.w	#FILLED,d5
	bhs	.full
	cmp.w	READY(a6),d6
	bhs	.some
	move.w	d1,d0			; it's on to something else, so this is all done
.some:	mulu.w	#FILLED,d0
	divu.w	d1,d0
	cmp.w	#FILLED,d0
	bls	.more
	move.w	#FILLED,d0
.more:	sub.w	d5,d0
	bls	.none
	cmp.w	#8,d0
	bls	.fill
	moveq	#8,d0
.fill:	and.l	#$FFFF,d0
	add.w	d0,BARRED(a6)
	and.l	#$FFFF,d5
	add.l	#BARLEFT+1,d5
	bra	Inside
; Once it's full it stays a second.
.full:	addq.w	#1,FULL(a6)
	cmp.w	#60,FULL(a6)
	blo	.none
	addq.w	#1,BAR(a6)
	clr.w	FULL(a6)
	move.l	#BARLEFT,d5
	move.l	#BARWIDE,d0
	lea	BARTOP,a0
	moveq	#BARTALL-1,d1
	bra	Turn
.new:	addq.w	#1,BAR(a6)
	clr.w	BARRED(a6)
	bra	Edge
.none:	rts

; The bar again, after everything in the plane was cleared.
Rebar:	btst	#0,BAR+1(a6)
	beq	.none
	bsr	Edge
	move.l	#BARLEFT+1,d5
	moveq	#0,d0
	move.w	BARRED(a6),d0
	bne	Inside
.none:	rts

Edge:	moveq	#0,d1
	lea	BARTOP,a0
	bsr	.level
	lea	BARTOP+((BARTALL-1)*96),a0
	bsr	.level
	moveq	#1,d0
	move.l	#BARLEFT,d5
	bsr	Inside
	moveq	#1,d0
	move.l	#BARLEFT+BARWIDE-1,d5
	bra	Inside
.level:	move.l	#BARLEFT,d5
	move.l	#BARWIDE,d0
	bra	Turn
Inside:	lea	BARTOP+96,a0
	moveq	#BARTALL-3,d1
; Every dot turned over in d1 + 1 lines from a0, d0 of them from d5 across.
Turn:	moveq	#32,d2
	cmp.l	d2,d0
	bhs	.strip
	move.l	d0,d2
.strip:	move.l	a0,a1
	move.w	d1,d3
.line:	bfchg	(a1){d5:d2}
	lea	96(a1),a1
	dbra	d3,.line
	add.l	d2,d5
	sub.l	d2,d0
	bne	Turn
	rts

; ---- A bounce is heard from where it is, by two channels: one for each side.
Bounce:	move.w	THUD(a6),d2
	beq	.quiet
	move.l	#$3,DMACONX(a5)
	move.w	BALLX(a6),d0		; 0 to 408, and so 560 to 1784 for the right
	tst.w	COUNT(a6)
	beq	.large
	move.w	HEARDX(a6),d0		; 0 to 548
	mulu.w	#190,d0
	lsr.l	#8,d0
.large:
	move.w	d0,d1
	mulu.w	#3,d0
	add.w	#560,d0
	mulu.w	#3,d1
	neg.w	d1
	add.w	#1784,d1
	lea	AUD0LCX(a5),a0
	moveq	#$52,d3			; sixteen bits, once, on the left
	bsr	.start
	move.w	d0,d1
	moveq	#$51,d3			; and on the right
	bsr	.start
	move.l	#$80000203,DMACONX(a5)
.quiet:	rts
.start:	move.l	#BOOM,(a0)
	move.l	#SAMPLES,4(a0)
	move.w	d2,d4
	swap	d4
	clr.w	d4
	move.l	d4,8(a0)
	moveq	#20,d4
	ext.l	d1
	lsl.l	d4,d1
	move.l	d1,12(a0)
	move.l	d3,20(a0)
	lea	24(a0),a0
	rts

; ---- The tune. Channel 2 has the bass, 3 and 4 the chords, 5 and 6 the notes that run, on one side and then,
; quieter, the other, and 7 the drums.
SPEED	EQU	8		; frames to a sixteenth of a bar
Music:	tst.w	PLAYING(a6)
	beq	.end
	; The notes die away a little each frame.
	lea	AUD4LCX+24(a5),a0
	move.w	ARPL(a6),d0
	mulu.w	#58,d0
	lsr.l	#6,d0
	move.w	d0,ARPL(a6)
	bsr	.volume
	lea	AUD4LCX+48(a5),a0
	move.w	ARPR(a6),d0
	mulu.w	#58,d0
	lsr.l	#6,d0
	move.w	d0,ARPR(a6)
	bsr	.volume
	lea	AUD0LCX+48(a5),a0
	move.w	BASS(a6),d0
	mulu.w	#61,d0
	lsr.l	#6,d0
	move.w	d0,BASS(a6)
	bsr	.volume
	subq.w	#1,TICK(a6)
	bpl	.end
	move.w	#SPEED-1,TICK(a6)
	move.w	STEP16(a6),d7
	addq.w	#1,STEP16(a6)
	; Which chord it is, a bar each.
	move.w	d7,d6
	lsr.w	#4,d6
	and.w	#3,d6
	move.w	d7,d5
	and.w	#15,d5
	bne	.chord
	; At the start of a bar the chords change.
	lea	Roots(pc),a1
	move.w	(a1,d6.w*2),d0
	add.w	#12,d0
	lea	AUD0LCX+72(a5),a0
	move.l	#PAD,(a0)
	move.w	#330,d1
	moveq	#$32,d3
	bsr	.wave
	lea	Thirds(pc),a1
	move.w	(a1,d6.w*2),d0
	lea	AUD4LCX(a5),a0
	move.l	#PAD,(a0)
	moveq	#$31,d3
	bsr	.wave
	move.l	#$80010208,DMACONX(a5)
.chord:	; The bass, on some steps, and an octave up on others.
	lea	Low(pc),a1
	move.b	(a1,d5.w),d0
	bmi	.nobass
	ext.w	d0
	lea	Roots(pc),a1
	add.w	(a1,d6.w*2),d0
	add.w	#12,d0			; its wave's twice as long
	lea	AUD0LCX+48(a5),a0
	move.l	#SAW,(a0)
	move.w	#760,d1
	move.w	d1,BASS(a6)
	moveq	#$33,d3
	bsr	.wave
	move.l	#$80000204,DMACONX(a5)
.nobass: ; The notes that run, and the same three steps later.
	move.w	d7,d5
	bsr	.running
	lea	AUD4LCX+24(a5),a0
	move.l	#SAW,(a0)
	move.w	#560,d1
	move.w	d1,ARPL(a6)
	moveq	#$32,d3
	bsr	.wave
	move.w	d7,d5
	subq.w	#3,d5
	bmi	.drums
	bsr	.running
	lea	AUD4LCX+48(a5),a0
	move.l	#SAW,(a0)
	move.w	#340,d1
	move.w	d1,ARPR(a6)
	moveq	#$31,d3
	bsr	.wave
	move.l	#$80060200,DMACONX(a5)
.drums:	move.w	d7,d5
	and.w	#15,d5
	lea	Beats(pc),a1
	moveq	#0,d0
	move.b	(a1,d5.w),d0
	beq	.end
	lea	Drums(pc),a1
	mulu.w	#14,d0
	lea	-14(a1,d0.w),a1
	move.l	#$00080000,DMACONX(a5)
	lea	AUD4LCX+72(a5),a0
	move.l	(a1)+,(a0)
	move.l	(a1)+,4(a0)
	move.l	(a1)+,8(a0)
	moveq	#0,d0
	move.w	(a1)+,d0
	moveq	#20,d1
	lsl.l	d1,d0
	move.l	d0,12(a0)
	move.l	#$53,20(a0)
	move.l	#$80080200,DMACONX(a5)
.end:	rts
.volume: moveq	#20,d1
	lsl.l	d1,d0
	move.l	d0,12(a0)
	rts
; A channel at a0 plays note d0 as loud as d1, by its control d3.
.wave:	lea	NOTES(pc),a1
	moveq	#0,d2
	move.w	(a1,d0.w*2),d2
	swap	d2
	move.l	d2,8(a0)
	move.l	#8192,4(a0)
	moveq	#0,d0
	move.w	d1,d0
	moveq	#20,d2
	lsl.l	d2,d0
	move.l	d0,12(a0)
	move.l	d3,20(a0)
	rts
; The running note of step d5, as d0. It uses d6.
.running: move.w	d5,d6
	lsr.w	#4,d6
	and.w	#3,d6
	and.w	#15,d5
	lea	Order(pc),a1
	moveq	#0,d0
	move.b	(a1,d5.w),d0
	lsl.w	#2,d6
	add.w	d6,d0
	lea	Chords(pc),a1
	move.b	(a1,d0.w),d0
	rts

Roots:	dc.w	0,-4,3,-2		; A, F, C and G
Thirds:	dc.w	27,24,31,26
Chords:	dc.b	36,39,43,48, 32,36,39,44, 39,43,46,51, 34,38,41,46
Order:	dc.b	0,1,2,3,2,1,3,2,0,1,2,3,1,2,3,2
Low:	dc.b	0,-1,0,-1,12,-1,0,-1,0,-1,0,12,0,-1,12,-1
Beats:	dc.b	1,0,3,0,2,0,3,0,1,0,1,3,2,0,3,3
Drums:	dc.l	KICK,4000,160<<16
	dc.w	1000
	dc.l	SNARE,4000,150<<16
	dc.w	560
	dc.l	HAT,1600,120<<16
	dc.w	260
	EVEN

; ---- A monitor of 31.5 kHz: 640 by 480, sixty times a second.
Monitor:
	move.w	#$0010,BEAMCON0(a5)	; the start-up's settings let go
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
	move.w	#$0410,BEAMCON0(a5)
	move.w	#0,BPLCON1(a5)
	move.w	#$0040,BPLCON2(a5)	; the words before the picture
	move.w	#0,BPL1MOD(a5)
	move.w	#0,BPL2MOD(a5)
	move.l	#(40<<16)+258,DIWSTRTX(a5)
	move.l	#(520<<16)+898,DIWSTOPX(a5)
	move.w	#$8036,DDFSTRT(a5)	; forty pixels before the window
	move.w	#$80CE,DDFSTOP(a5)
	move.l	#0,COLORNW(a5)
	move.l	#-1,BLTPMSKX(a5)
	lea	OVER,a0			; no words yet
	move.w	#(96*36/4)-1,d0
.over:	clr.l	(a0)+
	dbra	d0,.over
	; The screens' lists. They begin once the beam has begun a frame, and no more.
	lea	COPOLD,a0
	move.l	#$2220,d0		; chunky pixels, at 28.6 MHz, in a black border
	bsr	.screen
	move.l	#$303060,d2
	move.l	d2,d5
	moveq	#0,d3
	bsr	.bands
	lea	COPNEW,a0
	move.l	#$2220,d0
	bsr	.screen
	move.l	#$601088,d2		; dark on the wall, and gold on the floor
	move.l	#$FFA018,d5
	move.l	#$000410,d3
	bsr	.bands
	lea	COPRAY,a0
	move.l	#$1220,d0		; hybrid ones
	bsr	.screen
	move.l	#$FFA018,d2
	move.l	d2,d5
	move.l	#$000D20,d3
	bsr	.bands
	move.l	#COPOLD,COP1LCX(a5)
	; The blitter in bursts and before the processor, and the copper by longwords.
	move.l	#$80000EC0,DMACONX(a5)
	rts
; Planes 1, 3 and 5 for the picture, though a chunky one has only the first, and 2 for the words.
.screen: move.l	#(36<<16)+1,(a0)+	; just before the picture, so the blitter has until then
	move.l	#$07FF8000,(a0)+
	move.l	#BPL1PTX,(a0)+
	move.l	#BUFFER0,(a0)+
	move.l	#BPL1PTX+8,(a0)+
	move.l	#BUFFER0,(a0)+
	move.l	#BPL1PTX+16,(a0)+
	move.l	#BUFFER0,(a0)+
	move.l	#BPL1PTX+4,(a0)+
	move.l	#OVER,(a0)+
	move.l	#BPLCON3,(a0)+
	move.l	d0,(a0)+
	move.l	#BPLCON0,(a0)+
	move.l	#$9401<<16,(a0)+	; in the half of the bus an even word's on
	rts
.end:	move.l	#$07FF07FD,(a0)+
	move.l	#$07FF87FC,(a0)+
	rts
; The words' plane is fetched only for the lines there are any on, which leaves the blitter more time. Their colour,
; d2 at first for the upper ones and d5 for the lower, changes by d3 for each line of their dots.
.bands:	move.w	#40,d1
	move.w	d1,d0
	bsr	.open
	bsr	.band
	move.w	d1,d0
	bsr	.shut
	; Round the lower ones there's the bar as well, two lines more above and below.
	move.l	d5,d2
	move.w	#502,d1
	move.w	#500,d0
	bsr	.open
	bsr	.band
	move.w	d1,d0
	addq.w	#2,d0
	bsr	.shut
	bra	.end
.open:	subq.w	#1,d0
	bsr	.wait
	move.l	#COLOR9,(a0)+
	move.l	d2,(a0)+
	move.l	#DMACONX,(a0)+
	move.l	#$80008000,(a0)+
	rts
.band:	moveq	#6,d4
.line:	move.w	d1,d0
	bsr	.wait
	move.l	#COLOR9,(a0)+
	move.l	d2,(a0)+
	add.l	d3,d2
	addq.w	#2,d1
	dbra	d4,.line
	rts
.shut:	addq.w	#1,d0
	bsr	.wait
	move.l	#DMACONX,(a0)+
	move.l	#$00008000,(a0)+
	rts
; Until line d0.
.wait:	and.l	#$FFFF,d0
	swap	d0
	addq.w	#1,d0
	move.l	d0,(a0)+
	move.l	#$07FF8000,(a0)+
	rts

; ---- Sines, by turning a point round: 1024 to a turn.
BuildSine:
	lea	SINE,a0
	move.l	#32767<<14,d0		; the cosine and the sine
	moveq	#0,d1
	move.w	#1023,d7
.each:	move.l	d1,d2
	moveq	#14,d3
	add.l	#1<<13,d2
	asr.l	d3,d2
	move.w	d2,(a0)+
	; By a 1024th of a turn: 6.283185 / 1024, in 2^32nds. Each uses the other as it has become, which keeps it round.
	move.l	d1,d5
	bsr	.part
	sub.l	d3,d0
	move.l	d0,d5
	bsr	.part
	add.l	d3,d1
	dbra	d7,.each
	rts
	; d3 is d5 times 26353589 (402 and 8117), over 2^32. In halves, as a 68060 can't make 64 bits at once.
.part:	moveq	#0,d3
	move.w	d5,d3
	move.l	d3,d4
	mulu.w	#8117,d3
	clr.w	d3
	swap	d3
	mulu.w	#402,d4
	add.l	d4,d3
	swap	d5
	move.w	d5,d4
	muls.w	#8117,d4
	add.l	d4,d3
	swap	d3
	ext.l	d3			; the top half, with its sign
	muls.w	#402,d5
	add.l	d5,d3
	rts

; ---- 1984. A plain wall with purple lines, on both screens as well.
OldWall:
	lea	WALL,a0
	move.w	#$56B5,d1
	move.w	d1,d0
	swap	d0
	move.w	d1,d0
	move.l	#(BYTES/4)-1,d1
.fill:	move.l	d0,(a0)+
	subq.l	#1,d1
	bpl	.fill
	lea	WALL,a2
	move.w	#$5415,d7
	bsr	Lines
	lea	WALL,a0
	lea	BUFFER0,a1
	lea	BUFFER1,a2
	move.l	#(BYTES/4)-1,d0
.copy:	move.l	(a0)+,d1
	move.l	d1,(a1)+
	move.l	d1,(a2)+
	subq.l	#1,d0
	bpl	.copy
	move.l	#$80000300,DMACONX(a5)	; and there's something to see
	rts

; The flat ball, a dot to four pixels, in sixteen pictures.
OldBalls:
	move.l	#(SIZE/2)-1,SPAN(a6)
	lea	PIXELS,a2
	lea	COVER,a3
	bsr	MapBall
	; What it covers, a dot to four pixels too, for its shadow.
	lea	COVER+(SIZE*SIZE/2),a0	; from the end, as it's put where it's taken from
	lea	COVER+(SIZE*SIZE*2),a1
	move.w	#(SIZE/2)-1,d7
.crow:	move.l	a1,a2
	move.l	a1,a3
	sub.w	#SIZE*2,a3
	move.w	#(SIZE/2)-1,d6
.cdot:	move.w	-(a0),d0
	cmp.w	#128,d0
	bhs	.in
	moveq	#0,d0
	bra	.put
.in:	move.w	#256,d0
.put:	move.w	d0,-(a2)
	move.w	d0,-(a2)
	move.w	d0,-(a3)
	move.w	d0,-(a3)
	dbra	d6,.cdot
	sub.w	#SIZE*4,a1
	dbra	d7,.crow
	lea	BALLS,a4
	moveq	#0,d5
.ball:	lea	PIXELS,a2
	lea	COVER,a3
	move.w	#(SIZE/2)-1,d7
.row:	move.w	#(SIZE/2)-1,d6
.dot:	moveq	#0,d3
	tst.w	(a3)+
	addq.l	#2,a3
	beq	.none
	move.w	d5,d0
	add.w	(a2),d0
	btst	#12,d0
	sne	d1
	cmp.w	#128,4(a2)		; which row of checks
	slo	d2
	cmp.b	d1,d2
	beq	.white
	move.w	#$7C00,d3
	bra	.none
.white:	move.w	#$7FFF,d3
.none:	addq.l	#8,a2
	move.w	d3,(SIZE*2)(a4)
	move.w	d3,(SIZE*2)+2(a4)
	move.w	d3,(a4)+
	move.w	d3,(a4)+
	dbra	d6,.dot
	lea	SIZE*2(a4),a4
	lea	SIZE*2(a3),a3
	dbra	d7,.row
	add.w	#512,d5
	cmp.w	#STEPS*512,d5
	bne	.ball
	rts

; ---- The better wall: lit from the upper left, with the purple lines; and the floor before it.
NewWall:
	lea	NEWWALL,a0
	moveq	#0,d7			; down
.row:	moveq	#0,d6			; across
.pixel:	move.w	d6,d0
	sub.w	#250,d0
	muls.w	d0,d0
	move.w	d7,d1
	sub.w	#170,d1
	muls.w	d1,d1
	add.l	d1,d0
	moveq	#11,d1
	lsr.l	d1,d0
	neg.w	d0
	add.w	#226,d0
	cmp.w	#FLOOR,d7
	blt	.wall
	sub.w	#22,d0
.wall:	and.l	#$FFFF,d0
	move.l	d0,d1			; red, green and blue in tens of bits
	sub.w	#16,d0
	move.l	d0,d2
	subq.w	#8,d2
	swap	d0
	lsl.l	#4,d0
	lsl.l	#8,d2
	lsl.l	#2,d2
	or.l	d2,d0
	or.l	d1,d0
	bsr	Dither
	move.w	d0,(a0)+
	addq.w	#1,d6
	cmp.w	#WIDE,d6
	bne	.pixel
	addq.w	#1,d7
	addq.w	#2,DONE(a6)
	cmp.w	#HIGH,d7
	bne	.row
	lea	NEWWALL,a2
	move.w	#$5475,d7

; The lines on the wall at a2, in colour d7: down the wall, and out along the floor.
FLOOR	EQU	420
NEAR	EQU	460
Lines:	moveq	#40,d6
.down:	move.w	d6,d0
	move.w	#20,d1
	move.w	d6,d2
	move.w	#FLOOR,d3
	bsr	Line
	move.w	d6,d2
	sub.w	#320,d2
	muls.w	#9,d2
	asr.l	#3,d2
	add.w	#320,d2
	move.w	d6,d0
	move.w	#FLOOR,d1
	move.w	#NEAR,d3
	bsr	Line
	add.w	#40,d6
	cmp.w	#600,d6
	ble	.down
	; Across the wall.
	moveq	#20,d6
.over:	moveq	#40,d0
	move.w	d6,d1
	move.w	#601,d2
	move.w	d6,d3
	bsr	Line
	add.w	#40,d6
	cmp.w	#FLOOR,d6
	ble	.over
	; And the floor, wider as it's nearer.
	lea	Floors(pc),a4
.near:	move.w	(a4)+,d6
	beq	.end
	move.w	d6,d0
	sub.w	#FLOOR,d0
	muls.w	#35,d0
	divs.w	#NEAR-FLOOR,d0
	add.w	#280,d0
	move.w	#320,d2
	add.w	d0,d2
	neg.w	d0
	add.w	#320,d0
	move.w	d6,d1
	move.w	d6,d3
	bsr	Line
	bra	.near
.end:	rts
Floors:	dc.w	425,433,445,NEAR,0

; A line from d0, d1 to d2, d3, right or down, two pixels thick, on the picture at a2 in colour d7.
Line:	movem.l	d4-d6/a0,-(sp)
	ext.l	d0
	ext.l	d2
	sub.w	d0,d2
	ext.l	d2
	sub.w	d1,d3
	ext.l	d3
	mulu.w	#WIDE*2,d1
	lea	(a2,d1.l),a0
	lea	(a0,d0.w*2),a0
	; The way it goes most is a step each time; the other gathers up.
	moveq	#2,d4			; across, and in bytes
	move.l	d2,d5
	bpl	.right
	neg.l	d5
	moveq	#-2,d4
.right:	cmp.l	d5,d3
	bgt	.steep
	move.l	d5,d1			; flat ones here are level
	bra	.next0
.flat:	move.w	d7,(a0)
	move.w	d7,WIDE*2(a0)
	add.l	d4,a0
.next0:	dbra	d1,.flat
	bra	.end
.steep:	move.l	d3,d1
	move.l	d3,d6
	lsr.l	#1,d6
.down:	move.w	d7,(a0)
	move.w	d7,2(a0)
	lea	WIDE*2(a0),a0
	sub.l	d5,d6
	bpl	.next
	add.l	d3,d6
	add.l	d4,a0
.next:	dbra	d1,.down
.end:	movem.l	(sp)+,d4-d6/a0
	rts

; A colour of eight bits a gun, ten apart, in d0, for the pixel at d6 across and d7 down: made into five bits, some
; a step brighter than others so that the ones between seem to be there. It uses d1 and d2.
Dither:	moveq	#3,d1
	and.w	d6,d1
	moveq	#3,d2
	and.w	d7,d2
	lsl.w	#2,d2
	add.w	d1,d2
	add.l	Steps(pc,d2.w*4),d0
	move.l	d0,d1
	lsr.l	#3,d1
	and.w	#$1F,d1
	move.l	d0,d2
	lsr.l	#8,d2
	and.w	#$3E0,d2
	or.w	d2,d1
	moveq	#13,d2
	lsr.l	d2,d0
	and.w	#$7C00,d0
	or.w	d1,d0
	rts

STEP	MACRO
	dc.l	(\1<<20)+(\1<<10)+\1
	ENDM
Steps:	STEP	0
	STEP	4
	STEP	1
	STEP	5
	STEP	6
	STEP	2
	STEP	7
	STEP	3
	STEP	1
	STEP	5
	STEP	0
	STEP	4
	STEP	7
	STEP	3
	STEP	6
	STEP	2

; ---- The balls' colours: for each, and for 256 strengths of light, 17 mixtures of its two paints.
BuildShades:
	lea	SHADES,a0
	lea	Paints(pc),a2
.ball:	moveq	#0,d7
.light:	move.w	d7,d0			; the light, of 256
	mulu.w	#5,d0
	lsr.w	#2,d0
	sub.w	#64,d0
	bpl	.lit
	moveq	#0,d0
.lit:	move.w	d0,d1			; what every part of it reflects
	mulu.w	#205,d1
	lsr.l	#8,d1
	add.w	#62,d1
	mulu.w	#257,d0			; and its shine: that to the 32nd power
	moveq	#4,d2
.power:	mulu.w	d0,d0
	clr.w	d0
	swap	d0
	dbra	d2,.power
	mulu.w	#210,d0
	swap	d0
	move.w	d0,d6
	moveq	#0,d5
.mix:	moveq	#0,d4
	moveq	#2,d3
	move.l	a2,a1
.gun:	moveq	#16,d0
	sub.w	d5,d0
	mulu.w	(a1)+,d0
	move.w	(a1)+,d2
	mulu.w	d5,d2
	add.l	d2,d0
	mulu.w	d1,d0
	moveq	#12,d2
	lsr.l	d2,d0
	add.w	d6,d0
	cmp.w	#248,d0
	ble	.below
	move.w	#248,d0
.below:	and.l	#$FFFF,d0
	moveq	#10,d2
	lsl.l	d2,d4
	or.l	d0,d4
	dbra	d3,.gun
	move.l	d4,(a0)+
	addq.w	#1,d5
	cmp.w	#17,d5
	bne	.mix
	addq.w	#1,d7
	cmp.w	#256,d7
	bne	.light
	lea	12(a2),a2
	tst.w	(a2)
	bne	.ball
	rts

; White and red, and then the small ones: each's red, green and blue.
Paints:	dc.w	246,232, 246,18, 252,30
	dc.w	240,24, 246,90, 252,236
	dc.w	250,250, 246,176, 230,16
	dc.w	240,20, 250,180, 246,70
	dc.w	250,170, 236,30, 252,226
	dc.w	0

; ---- Everything about a ball's pixels that doesn't change as it turns, to a2. For each: how far round it is (4096
; to a check), how fast that changes, how much of the pixel is in an odd row of checks, and how the light falls. And
; to a3, how much of it the ball covers, of 256.
MapBall:
	move.w	SPAN+2(a6),d7
	neg.w	d7
.row:	move.w	SPAN+2(a6),d6
	neg.w	d6
.pixel:	move.w	d6,d0
	muls.w	d0,d0
	move.w	d7,d1
	muls.w	d1,d1
	add.l	d1,d0
	move.l	d0,d5
	; How much of it the ball covers, from its distance to the edge.
	lsl.l	#8,d0
	bsr	Root
	neg.l	d0
	move.l	SPAN(a6),d1
	lsl.l	#4,d1
	add.l	d1,d0
	lsl.l	#3,d0
	add.l	#128,d0
	bpl	.some
	moveq	#0,d0
.some:	cmp.l	#256,d0
	ble	.most
	move.l	#256,d0
.most:	move.w	d0,(a3)+
	bne	.there
	clr.l	(a2)
	clr.l	4(a2)
	bra	.next
.there:	; How near it is: the sphere's third side.
	move.l	SPAN(a6),d0
	mulu.l	d0,d0
	sub.l	d5,d0
	bpl	.front
	moveq	#0,d0
.front:	moveq	#14,d1
	lsl.l	d1,d0
	bsr	Root
	move.l	d0,d5			; z
	move.w	d6,d3
	ext.l	d3
	lsl.l	#7,d3			; x
	move.w	d7,d4
	ext.l	d4
	lsl.l	#7,d4			; y
	; The light, from the upper left and in front.
	move.l	d3,d0
	muls.l	#-92,d0
	move.l	d4,d1
	muls.l	#-123,d1
	add.l	d1,d0
	move.l	d5,d1
	mulu.l	#205,d1
	add.l	d1,d0
	move.l	SPAN(a6),d1
	lsl.l	#7,d1
	divs.l	d1,d0
	add.l	#64,d0
	bpl	.lit
	moveq	#0,d0
.lit:	mulu.w	#205,d0
	lsr.l	#8,d0
	cmp.w	#255,d0
	ble	.dim
	move.w	#255,d0
.dim:	mulu.w	#17*4,d0
	move.w	d0,6(a2)
	bsr	Lean
.next:	addq.l	#8,a2
	addq.w	#2,d6
	move.w	SPAN+2(a6),d0
	addq.w	#2,d0
	cmp.w	d0,d6
	bne	.pixel
	add.w	#10,DONE(a6)
	addq.w	#2,d7
	cmp.w	d0,d7
	bne	.row
	rts

; Where a place on a ball is on its checks, to (a2), 2(a2) and 4(a2) as above: the place is d3 across, d4 down and d5
; near, 128 to a half pixel. It uses d0 to d5.
Lean:	; Leaning over by twenty degrees.
	move.l	d3,d0
	muls.l	#61584,d0
	move.l	d4,d1
	muls.l	#22415,d1
	add.l	d1,d0
	swap	d0
	ext.l	d0
	muls.l	#61584,d4
	muls.l	#22415,d3
	sub.l	d3,d4
	swap	d4
	ext.l	d4
	; How far round.
	lsl.l	#8,d0
	move.l	d5,d1
	lsl.l	#8,d1
	bsr	Angle
	lsr.l	#4,d2
	move.w	d2,(a2)
	move.l	d5,d0
	mulu.l	#1608,d0
	swap	d0
	move.w	d0,2(a2)
	; How far up, and so which row of checks.
	muls.l	#26981,d4
	asr.l	#6,d4
	move.l	d4,d0
	move.l	d1,d3
	bsr	Angle
	lsr.l	#4,d2
	moveq	#14,d0
	lsr.l	d0,d3
	move.w	d2,d0
	move.w	d3,d1
	bsr	Check
	move.w	d0,4(a2)
	rts

; An angle d0, 4096 to a check: how much of a pixel there is in an odd check, 0 to 256, where the angle changes by
; d1 for a pixel (as 256ths of the whole pixel to a unit). It uses d2.
Check:	move.w	d0,d2
	and.w	#$0FFF,d2
	cmp.w	#$0800,d2
	blt	.near
	neg.w	d2
	add.w	#$1000,d2
.near:	mulu.w	d1,d2
	lsr.l	#8,d2
	cmp.l	#128,d2
	ble	.edge
	move.w	#128,d2
.edge:	btst	#12,d0
	bne	.odd
	neg.w	d2
.odd:	move.w	#128,d0
	add.w	d2,d0
	rts

; The whole square root of d0. It uses d1 and d2. Newton's way, from a guess as long as half its bits.
Root:	bfffo	d0{0:32},d1
	beq	.zero
	neg.l	d1
	add.l	#33,d1
	lsr.l	#1,d1
	moveq	#1,d2
	lsl.l	d1,d2			; above the root, or at it
	exg	d2,d0			; d0 is the guess, and d2 what it's the root of
.better: move.l	d2,d1
	divu.l	d0,d1
	add.l	d0,d1
	lsr.l	#1,d1
	cmp.l	d0,d1
	bhs	.found
	move.l	d1,d0
	bra	.better
.zero:	moveq	#0,d0
.found:	rts

; The angle whose opposite side is d0 and whose adjacent one, not below 0, is d1: in d2, 1048576 to a turn. d1 is
; then the long side, times 1.6468. Each step turns it half as far as the last, whichever way brings it to level.
Angle:	movem.l	d3-d5/a0,-(sp)
	lea	ATAN(pc),a0
	moveq	#0,d2
	moveq	#0,d3
.step:	move.l	d0,d4
	asr.l	d3,d4
	move.l	d1,d5
	asr.l	d3,d5
	tst.l	d0
	bmi	.under
	add.l	d4,d1
	sub.l	d5,d0
	add.l	(a0)+,d2
	bra	.on
.under:	sub.l	d4,d1
	add.l	d5,d0
	sub.l	(a0)+,d2
.on:	addq.w	#1,d3
	cmp.w	#12,d3			; near enough
	bne	.step
	movem.l	(sp)+,d3-d5/a0
	rts

; ---- A picture of a ball, d3 pixels across, to a4: from its map at a2 and cover at a3, turned by d5.
PaintBall:
	movem.l	d5/d6,-(sp)
	move.w	d3,a1
	moveq	#0,d7
.row:	moveq	#0,d6
.pixel:	move.w	(a3)+,d4
	bne	.there
	addq.l	#8,a2
	clr.w	(a4)+
	bra	.next
.there:	move.w	d5,d0
	add.w	(a2),d0
	move.w	2(a2),d1
	bsr	Check
	; It's of one paint where just one of the ways round and up is odd.
	move.w	4(a2),d1
	bsr	Either
	lsr.w	#4,d0
	move.l	SHADE(a6),a0
	add.w	6(a2),a0
	move.l	(a0,d0.w*4),d0
	addq.l	#8,a2
	cmp.w	#256,d4
	beq	.whole
	; At the edge there's only so much of it.
	move.l	d0,d1
	move.l	d0,d2
	and.l	#$3FF,d0
	mulu.w	d4,d0
	lsr.l	#8,d0
	lsr.l	#8,d1
	lsr.l	#2,d1
	and.l	#$3FF,d1
	mulu.w	d4,d1
	lsl.l	#2,d1
	and.l	#$FFC00,d1
	or.l	d1,d0
	swap	d2
	lsr.w	#4,d2
	mulu.w	d4,d2
	lsr.l	#8,d2
	swap	d2
	clr.w	d2
	lsl.l	#4,d2
	or.l	d2,d0
.whole:	bsr	Dither
	move.w	d0,(a4)+
.next:	addq.w	#1,d6
	cmp.w	a1,d6
	bne	.pixel
	addq.w	#1,d7
	addq.w	#1,DONE(a6)
	cmp.w	a1,d7
	bne	.row
	movem.l	(sp)+,d5/d6
	rts

; How much of a pixel is in just one of two things, that have d0 and d1 of it, of 256. It uses d2.
Either:	move.w	d0,d2
	mulu.w	d1,d2
	lsr.l	#7,d2
	add.w	d1,d0
	sub.w	d2,d0
	rts

; ---- What the ball and its shadow keep from what's behind, to a0. Under the ball (whose cover is at a1) all of it
; goes, at its edge as much as is covered, and in the shadow four parts in ten, less towards its own edge, which is
; softer.
BuildTaken:
	moveq	#0,d7
.row:	moveq	#0,d6
.pixel:	moveq	#0,d4			; the ball's part
	cmp.w	#SIZE,d6
	bge	.shade
	cmp.w	#SIZE,d7
	bge	.shade
	move.w	(a1)+,d4
.shade:	move.w	d6,d0			; the shadow's, from the distance to its middle
	sub.w	#AWAYX+(SIZE/2),d0
	move.w	d7,d1
	sub.w	#AWAYY+(SIZE/2),d1
	move.w	#SIZE/2,d3
	bsr	Shadow
	move.w	d0,(a0)+
	addq.w	#1,d6
	cmp.w	#TAKENW,d6
	bne	.pixel
	addq.w	#1,d7
	addq.w	#4,DONE(a6)
	cmp.w	#TAKENH,d7
	bne	.row
	rts

BuildSmallTaken:
	lea	STAKEN,a0
	lea	SCOVER,a1
	moveq	#0,d7
.row:	moveq	#0,d6
.pixel:	moveq	#0,d4
	cmp.w	#SMALL,d6
	bge	.shade
	cmp.w	#SMALL,d7
	bge	.shade
	move.w	(a1)+,d4
.shade:	move.w	d6,d0
	sub.w	#SAWAYX+(SMALL/2),d0
	move.w	d7,d1
	sub.w	#SAWAYY+(SMALL/2),d1
	move.w	#SMALL/2,d3
	bsr	Shadow
	move.w	d0,(a0)+
	addq.w	#1,d6
	cmp.w	#STAKENW,d6
	bne	.pixel
	addq.w	#1,d7
	cmp.w	#STAKENH,d7
	bne	.row
	rts

; The pixel for one covered by d4, and d0 and d1 from the middle of a shadow with a radius of d3.
Shadow:	muls.w	d0,d0
	muls.w	d1,d1
	add.l	d1,d0
	lsl.l	#8,d0
	bsr	Root
	neg.l	d0
	ext.l	d3
	lsl.l	#4,d3
	add.l	d3,d0
	bpl	.in
	moveq	#0,d0
.in:	cmp.l	#192,d0			; twelve pixels of it are soft
	ble	.soft
	move.l	#192,d0
.soft:	mulu.w	#137,d0			; to 102 of 256
	lsr.l	#8,d0
	cmp.w	#256,d4
	beq	.all
	; What's left of the wall is what neither has.
	neg.w	d0
	add.w	#256,d0
	neg.w	d4
	add.w	#256,d4
	mulu.w	d4,d0
	lsr.l	#8,d0
	neg.w	d0
	add.w	#256,d0
	mulu.w	#190,d0			; of a wall that's about so bright
	lsr.l	#8,d0
	bra	.put
.all:	move.w	#248,d0
.put:	and.l	#$FFFF,d0
	move.l	d0,d1
	moveq	#10,d2
	lsl.l	d2,d1
	or.l	d1,d0
	lsl.l	d2,d1
	or.l	d1,d0
	bra	Dither

; ---- The sound of a bounce: two waves that fall as they die away, and a little noise at the start.
SAMPLES	EQU	15000
BuildBoom:
	lea	BOOM,a0
	lea	Thump(pc),a1
	bra	Drum

; The tune's sounds: three drums, and two waves made of sines that each go round a whole number of times.
BuildMusic:
	lea	KICK,a0
	lea	Kick(pc),a1
	bsr	Drum
	add.w	#200,DONE(a6)
	lea	SNARE,a0
	lea	Snare(pc),a1
	bsr	Drum
	add.w	#200,DONE(a6)
	lea	HAT,a0
	lea	Hat(pc),a1
	bsr	Drum
	add.w	#200,DONE(a6)
	lea	SAW,a0
	lea	SawParts(pc),a1
	bsr	Parts
	add.w	#200,DONE(a6)
	lea	PAD,a0
	lea	PadParts(pc),a1
	bra	Parts

; Samples to a0, by the numbers at a1: how many, the wave's steps at first and in the end (65536 to a turn), how loud
; it is and how slowly it dies, a second wave 2.75 times as fast, likewise, and noise.
Drum:	movem.l	d5-d7/a2-a4,-(sp)
	lea	SINE,a2
	move.w	(a1)+,d7
	subq.w	#1,d7
	moveq	#0,d6
	move.w	(a1)+,d6
	swap	d6
	moveq	#0,d5
	move.w	(a1)+,d5
	swap	d5
	move.l	d5,a4
	moveq	#0,d1			; where the first wave is, and the second
	moveq	#0,d2
	movem.w	(a1),d3-d5		; how loud
	lsl.l	#8,d3
	lsl.l	#8,d4
	lsl.l	#8,d5
.next:	move.l	d6,d0
	sub.l	a4,d0
	asr.l	#8,d0
	asr.l	#4,d0
	sub.l	d0,d6
	move.l	d6,d0
	swap	d0
	add.w	d0,d1
	mulu.w	#11,d0
	lsr.l	#2,d0
	add.w	d0,d2
	moveq	#6,d0
	move.w	d1,-(sp)
	move.w	d2,-(sp)
	lsr.w	d0,d1
	lsr.w	d0,d2
	move.w	(a2,d1.w*2),d1
	move.w	(a2,d2.w*2),d2
	move.l	d3,d0
	lsr.l	#8,d0
	muls.w	d0,d1
	move.l	d1,a3
	move.l	d4,d0
	lsr.l	#8,d0
	muls.w	d0,d2
	add.l	d2,a3
	bsr	Random
	move.l	d5,d1
	lsr.l	#8,d1
	muls.w	d1,d0
	add.l	d0,a3
	move.l	a3,d0
	add.l	d0,d0
	swap	d0
	move.w	d0,(a0)+
	move.w	(sp)+,d2
	move.w	(sp)+,d1
	; Each dies away at its own rate.
	move.l	d3,d0
	lsr.l	#8,d0
	mulu.w	6(a1),d0
	lsr.l	#6,d0
	sub.l	d0,d3
	move.l	d4,d0
	lsr.l	#8,d0
	mulu.w	8(a1),d0
	lsr.l	#6,d0
	sub.l	d0,d4
	move.l	d5,d0
	lsr.l	#8,d0
	mulu.w	10(a1),d0
	lsr.l	#6,d0
	sub.l	d0,d5
	dbra	d7,.next
	movem.l	(sp)+,d5-d7/a2-a4
	rts

; How many, the steps, how loud each is, and what goes of each at a time, of 16384.
Thump:	dc.w	SAMPLES,600,390,$6000,$3000,$2800,8,16,64
Kick:	dc.w	4000,1500,130,$7000,$0800,$1000,24,200,300
Snare:	dc.w	4000,700,560,$3000,$1800,$5000,60,80,40
Hat:	dc.w	1600,9000,9000,0,$0800,$5000,0,120,120

; A noise: d0, a word.
Random:	move.l	NOISE(a6),d0
	move.l	d0,-(sp)
	lsl.l	#8,d0
	lsl.l	#5,d0
	eor.l	d0,(sp)
	move.l	(sp),d0
	clr.w	d0
	swap	d0
	lsr.w	#1,d0
	eor.l	d0,(sp)
	move.l	(sp),d0
	lsl.l	#5,d0
	eor.l	d0,(sp)
	move.l	(sp)+,d0
	move.l	d0,NOISE(a6)
	rts

; 8192 samples to a0, of sines from the list at a1: how many times each goes round, and how loud, 32768 being full.
Parts:	movem.l	d5-d7/a2,-(sp)
	lea	SINE,a2
	moveq	#0,d7
.next:	move.l	a1,a3
	moveq	#0,d3
.part:	move.w	(a3)+,d0
	beq	.all
	mulu.w	d7,d0
	lsr.l	#3,d0
	and.w	#1023,d0
	move.w	(a2,d0.w*2),d0
	muls.w	(a3)+,d0
	add.l	d0,d3
	bra	.part
.all:	add.l	d3,d3
	swap	d3
	move.w	d3,(a0)+
	addq.w	#1,d7
	cmp.w	#8192,d7
	bne	.next
	movem.l	(sp)+,d5-d7/a2
	rts

; A saw's sines, each half as loud as... its number says, twice over a little out of tune; and a softer fifth.
SawParts:
	dc.w	128,9000,129,9000,256,4500,258,4500,384,3000,387,3000,512,2200,516,2200,640,1500,768,1000,896,700,0
PadParts:
	dc.w	128,7000,129,7000,192,4500,193,4500,256,2400,258,2400,384,1800,387,1500,512,800,576,700,0

; ---- The last picture: a ball over a floor of checks at sunset, with a ray for every pixel, and another from where
; it strikes the ball to see what's mirrored there. Lengths are in 16ths, and directions 16384 long.
BALLR	EQU	150*16
BALLDY	EQU	-52
BALLDZ	EQU	560
BELOW	EQU	-235*16		; the floor
Trace:	bsr	BuildSky
	lea	RAY,a4
	moveq	#0,d7
.row:	moveq	#0,d6
.pixel:	; Every other pixel of the plain sky is as good halfway between those beside it.
	btst	#0,d6
	beq	.wanted
	bsr	.plain
	beq	.wanted
	cmp.w	#WIDE-1,d6
	beq	.wanted
	addq.l	#1,a4
	bra	.done
.wanted: ; Which way it goes: d, and u, which is that made 16384 long.
	move.w	d6,d3
	ext.l	d3
	sub.l	#320,d3
	move.l	#222,d4
	sub.w	d7,d4
	ext.l	d4
	move.l	#BALLDZ,d5
	move.l	d3,d0
	muls.w	d0,d0
	move.l	d4,d1
	muls.w	d1,d1
	add.l	d1,d0
	add.l	#BALLDZ*BALLDZ,d0
	lsl.l	#8,d0
	; Along a row it's nearly what it was for the last pixel, so one step from that finds it.
	tst.w	d6
	beq	.first
	move.l	d0,d1
	move.l	LENGTH(a6),d0
	divu.l	d0,d1
	add.l	d1,d0
	lsr.l	#1,d0
	bra	.long
.first:	bsr	Root
.long:	move.l	d0,LENGTH(a6)
	moveq	#18,d2
	lea	RAYU(a6),a1
	move.l	d3,d1
	lsl.l	d2,d1
	divs.l	d0,d1
	move.l	d1,(a1)
	move.l	d4,d1
	lsl.l	d2,d1
	divs.l	d0,d1
	move.l	d1,4(a1)
	move.l	d5,d1
	lsl.l	d2,d1
	divs.l	d0,d1
	move.l	d1,8(a1)
	movem.l	d3-d7/a4,-(sp)
	lea	EYE(a6),a0
	lea	BEHIND(a6),a2
	bsr	Look
	movem.l	(sp)+,d3-d7/a4
	; The ball's inside this square.
	cmp.w	#320-168,d6
	blt	.miss
	cmp.w	#320+168,d6
	bgt	.miss
	cmp.w	#274-168,d7
	blt	.miss
	cmp.w	#274+168,d7
	bgt	.miss
	; How far along it's nearest to the ball's middle, and how near that is.
	move.l	d4,d0
	muls.w	#BALLDY,d0
	add.l	#BALLDZ*BALLDZ,d0
	lsl.l	#8,d0
	divs.l	LENGTH(a6),d0
	move.l	d0,d2
	muls.w	d0,d0
	neg.l	d0
	add.l	#((BALLDY*BALLDY)+(BALLDZ*BALLDZ))*256,d0
	bpl	.apart
	moveq	#0,d0
.apart:	move.l	d0,ACROSS(a6)
	neg.l	d0
	add.l	#BALLR*BALLR,d0
	ble	.miss
	move.l	d2,-(sp)
	bsr	Root
	move.l	(sp)+,d2
	sub.l	d0,d2			; how far it is to the ball
	lsl.l	#4,d2
	; Where, and which way the ball faces there.
	lea	POINT(a6),a0
	lea	NORMAL(a6),a1
	muls.l	d2,d3
	divs.l	LENGTH(a6),d3
	move.l	d3,(a0)+
	move.l	d3,(a1)+
	muls.l	d2,d4
	divs.l	LENGTH(a6),d4
	move.l	d4,(a0)+
	sub.l	#BALLDY*16,d4
	move.l	d4,(a1)+
	muls.l	d2,d5
	divs.l	LENGTH(a6),d5
	move.l	d5,(a0)
	sub.l	#BALLDZ*16,d5
	move.l	d5,(a1)
	; How squarely it's met, and the way it goes on: u less twice that much of the ball's own way.
	lea	RAYU(a6),a0
	move.l	d3,d0
	muls.l	(a0)+,d0
	move.l	d4,d1
	muls.l	(a0)+,d1
	add.l	d1,d0
	move.l	d5,d1
	muls.l	(a0),d1
	add.l	d1,d0
	divs.l	#BALLR,d0
	move.l	d0,FACING(a6)
	add.l	d0,d0
	lea	RAYU(a6),a0
	lea	RAYR(a6),a1
	muls.l	d0,d3
	divs.l	#BALLR,d3
	muls.l	d0,d4
	divs.l	#BALLR,d4
	muls.l	d0,d5
	divs.l	#BALLR,d5
	move.l	(a0)+,d0
	sub.l	d3,d0
	move.l	d0,(a1)+
	move.l	(a0)+,d0
	sub.l	d4,d0
	move.l	d0,(a1)+
	move.l	(a0)+,d0
	sub.l	d5,d0
	move.l	d0,(a1)+
	movem.l	d6-d7/a4,-(sp)
	lea	POINT(a6),a0
	lea	RAYR(a6),a1
	lea	MIRROR(a6),a2
	bsr	Look
	; Its paint there, by the same sums as the other balls'.
	lea	NORMAL(a6),a0
	move.l	(a0)+,d3
	muls.l	#10,d3
	move.l	(a0)+,d4
	muls.l	#-10,d4
	move.l	(a0),d5
	muls.l	#-10,d5
	bpl	.near
	moveq	#0,d5
.near:	lea	MAPPED(a6),a2
	bsr	Lean
	move.w	(a2),d0
	add.w	#1200,d0
	move.w	2(a2),d1
	bsr	Check
	move.w	4(a2),d1
	bsr	Either
	move.w	d0,a3
	; The light that falls on it.
	lea	NORMAL(a6),a0
	bsr	Sunward
	divs.l	#BALLR,d0
	bpl	.day
	moveq	#0,d0
.day:	mulu.w	#205,d0
	moveq	#12,d1
	lsr.l	d1,d0
	add.w	#72,d0
	move.w	d0,d5
	; How much of a mirror it is: more, the less squarely it's met.
	move.l	FACING(a6),d0
	add.l	#16384,d0
	asr.l	#2,d0
	bpl	.front
	moveq	#0,d0
.front:	move.l	d0,d1
	mulu.w	d0,d1
	moveq	#12,d2
	lsr.l	d2,d1
	mulu.w	d0,d1
	lsr.l	d2,d1
	mulu.w	#192,d1
	lsr.l	d2,d1
	add.w	#26,d1
	move.l	d1,d4
	; And the sun itself, seen in it.
	lea	RAYR(a6),a0
	bsr	Sunward
	moveq	#14,d1
	asr.l	d1,d0
	bpl	.sun
	moveq	#0,d0
.sun:	moveq	#4,d1
	bsr	Power
	mulu.w	#200,d0
	lsr.l	#4,d0			; 256ths
	move.l	d0,a1
	; How much of the pixel it has.
	move.l	ACROSS(a6),d0
	bsr	Root
	neg.l	d0
	add.l	#BALLR,d0
	muls.l	#17,d0
	bpl	.edge
	moveq	#0,d0
.edge:	cmp.l	#256,d0
	ble	.inside
	move.l	#256,d0
.inside: move.l	d0,d7
	lea	MIRROR(a6),a0
	lea	BEHIND(a6),a2
	lea	RayPaint(pc),a4
	moveq	#2,d6
.gun:	move.w	(a4)+,d0		; white, then red
	move.w	(a4)+,d1
	sub.w	d0,d1
	move.w	a3,d2
	muls.w	d2,d1
	asr.l	#8,d1
	add.w	d1,d0
	mulu.w	d5,d0			; lit: 256ths
	; The mirror's part.
	move.l	(a0)+,d1
	sub.l	d0,d1
	muls.l	d4,d1
	asr.l	#8,d1
	add.l	d1,d0
	add.l	a1,d0
	cmp.l	#255*256,d0
	ble	.full
	move.l	#255*256,d0
.full:	; And what's behind, at the edge.
	sub.l	(a2),d0
	muls.l	d7,d0
	asr.l	#8,d0
	add.l	d0,(a2)+
	dbra	d6,.gun
	movem.l	(sp)+,d6-d7/a4
.miss:	; Red goes to the last plane, and blue to the first.
	lea	BEHIND(a6),a2
	bsr	.byte
	move.b	d0,WIDE*HIGH*2(a4)
	bsr	.byte
	move.l	a4,a0
	add.l	#WIDE*HIGH,a0
	move.b	d0,(a0)
	bsr	.byte
	move.b	d0,(a4)+
	btst	#0,d6
	bne	.done
	bsr	.plain
	beq	.done
	tst.w	d6
	beq	.done
	lea	-3(a4),a0
	moveq	#2,d2
.between: moveq	#0,d0
	moveq	#0,d1
	move.b	(a0),d0
	move.b	2(a0),d1
	add.w	d1,d0
	lsr.w	#1,d0
	move.b	d0,1(a0)
	add.l	#WIDE*HIGH,a0
	dbra	d2,.between
.done:	addq.w	#1,d6
	cmp.w	#WIDE,d6
	bne	.pixel
	addq.w	#1,d7
	move.w	d7,TRACED(a6)
	cmp.w	#HIGH,d7
	bne	.row
	rts
; Whether there's only sky about d6, d7: it isn't equal if so.
.plain:	cmp.w	#222,d7
	bge	.no
	cmp.w	#274-168,d7
	blt	.yes
	cmp.w	#320-169,d6
	blt	.yes
	cmp.w	#320+170,d6
	bgt	.yes
.no:	moveq	#0,d0
	rts
.yes:	moveq	#1,d0
	rts
.byte:	move.l	(a2)+,d0
	bpl	.positive
	moveq	#0,d0
.positive: cmp.l	#255*256,d0
	ble	.under
	move.l	#255*256,d0
.under:	lsr.l	#8,d0
	cmp.w	#460,d7			; darker where the words will be
	blt	.light
	lsr.w	#2,d0
.light:	rts

RayPaint: dc.w	244,228, 244,16, 250,24

; The three numbers at a0 times the way to the sun, which is 4096 long, added up: d0. It uses d1.
Sunward: move.l	(a0),d0
	muls.l	#-1519,d0
	move.l	4(a0),d1
	muls.l	#1519,d1
	add.l	d1,d0
	move.l	8(a0),d1
	muls.l	#-3524,d1
	add.l	d1,d0
	rts

; d0, of 4096, multiplied by itself d1+1 times over. It uses d2.
Power:	moveq	#12,d2
.again:	mulu.l	d0,d0
	lsr.l	d2,d0
	dbra	d1,.again
	rts

; The sky's tables, a colour (three words, in 256ths) to eight bytes. First by how far up, 1024 to straight up; then
; what the sun adds, by how nearly it's looked at (67108864 is straight at it), 65536 to a place, and last the same
; from FINE on, 2048 to a place.
FINE	EQU	(1<<26)-(1024*2048)
BuildSky:
	lea	SKYTAB,a2
	moveq	#0,d7
.sky:	; Orange, then pink, then a dark blue.
	move.l	d7,d5
	mulu.l	#1498,d5
	moveq	#10,d0
	lsr.l	d0,d5
	cmp.l	#4096,d5
	ble	.low
	move.l	#4096,d5
.low:	move.l	d5,d0
	mulu.l	d0,d0
	moveq	#12,d1
	lsr.l	d1,d0
	add.l	d5,d5
	neg.l	d5
	add.l	#12288,d5
	mulu.l	d0,d5
	lsr.l	d1,d5
	move.l	d7,d6
	sub.l	#1200,d6
	bpl	.high
	moveq	#0,d6
.high:	mulu.l	#456,d6
	moveq	#10,d0
	lsr.l	d0,d6
	cmp.l	#4096,d6
	ble	.top
	move.l	#4096,d6
.top:	lea	Skies(pc),a3
	moveq	#2,d4
.gun:	movem.w	(a3)+,d1-d2
	sub.l	d1,d2
	muls.l	d5,d2
	asr.l	#4,d2
	lsl.l	#8,d1
	add.l	d2,d1
	moveq	#0,d2
	move.w	(a3)+,d2
	lsl.l	#8,d2
	sub.l	d1,d2
	asr.l	#4,d2
	muls.l	d6,d2
	asr.l	#8,d2
	add.l	d2,d1
	move.w	d1,(a2)+
	dbra	d4,.gun
	addq.l	#2,a2
	add.l	#16,d7
	cmp.l	#16384,d7
	bne	.sky
	moveq	#0,d7
.wide:	move.l	d7,d0
	bsr	.sun
	add.l	#65536,d7
	cmp.l	#1<<26,d7
	bne	.wide
	move.l	#FINE,d7
.fine:	move.l	d7,d0
	bsr	.sun
	add.l	#2048,d7
	cmp.l	#1<<26,d7
	bne	.fine
	rts
; The sun: a round thing, and two glows.
.sun:	move.l	d0,d4
	moveq	#8,d1
	lsr.l	d1,d4
	sub.l	#261800,d4
	bpl	.disc
	moveq	#0,d4
.disc:	muls.l	#300,d4
	cmp.l	#255*256,d4
	ble	.round
	move.l	#255*256,d4
.round:	moveq	#14,d1
	lsr.l	d1,d0
	moveq	#3,d1
	bsr	Power
	move.l	d0,d3
	moveq	#3,d1
	bsr	Power
	exg	d0,d3			; d0 is the wide glow, and d3 the narrow
	lea	Glows(pc),a3
	moveq	#2,d6
.glow:	move.w	(a3)+,d1
	mulu.w	d0,d1
	lsr.l	#4,d1
	move.w	(a3)+,d2
	mulu.w	d3,d2
	lsr.l	#4,d2
	add.l	d2,d1
	add.l	d4,d1
	cmp.l	#255*256,d1
	ble	.under
	move.l	#255*256,d1
.under:	move.w	d1,(a2)+
	dbra	d6,.glow
	addq.l	#2,a2
	rts

; What's seen from the place at a0 in the direction at a1: three colours to a2, in 256ths. It uses everything but a5,
; a6 and the stack.
Look:	move.w	6(a1),d7
	bpl	.up
	moveq	#0,d7
.up:	lea	SKYTAB,a3
	lsr.w	#4,d7
	lea	(a3,d7.w*8),a4
	; The sun, by how nearly it's looked at: finer sums where that's nearly straight.
	move.w	2(a1),d0
	muls.w	#1700,d0
	move.w	6(a1),d1
	muls.w	#620,d1
	add.l	d1,d0
	move.w	10(a1),d1
	muls.w	#3674,d1
	add.l	d1,d0
	bpl	.sun
	moveq	#0,d0
.sun:	lea	8192(a3),a3
	moveq	#16,d1
	sub.l	#FINE,d0
	bmi	.wide
	lea	8192(a3),a3
	moveq	#11,d1
	bra	.place
.wide:	add.l	#FINE,d0
.place:	lsr.l	d1,d0
	cmp.w	#1023,d0
	bls	.within
	move.w	#1023,d0
.within: lea	(a3,d0.w*8),a3
	move.l	a2,d7
	moveq	#0,d1
	moveq	#0,d2
	move.w	(a4)+,d1
	move.w	(a3)+,d2
	add.l	d2,d1
	move.l	d1,(a2)+
	moveq	#0,d1
	move.w	(a4)+,d1
	move.w	(a3)+,d2
	add.l	d2,d1
	move.l	d1,(a2)+
	moveq	#0,d1
	move.w	(a4)+,d1
	move.w	(a3)+,d2
	add.l	d2,d1
	move.l	d1,(a2)
	move.l	d7,a2
	; Below, the floor's before it.
	move.l	4(a1),d7
	neg.l	d7
	cmp.l	#64,d7
	bgt	.floor
	rts
.floor:	move.l	4(a0),d6
	sub.l	#BELOW,d6		; how far above it is
	move.l	(a1),d3
	muls.l	d6,d3
	divs.l	d7,d3
	add.l	(a0),d3			; where it's met: across
	move.l	8(a1),d4
	muls.l	d6,d4
	divs.l	d7,d4
	add.l	8(a0),d4		; and away
	move.l	d6,d5
	moveq	#10,d0
	lsl.l	d0,d5
	divs.l	d7,d5			; how far off
	bne	.far
	moveq	#1,d5
.far:	; The checks, less sharp as they're farther, and so more in the way they're looked along.
	move.l	#1146880,d1
	divu.l	d5,d1
	move.l	d1,-(sp)
	mulu.l	d6,d1
	lsr.l	#4,d1
	divu.l	d5,d1
	move.l	d4,d0
	add.l	d0,d0
	bsr	Check
	move.l	(sp)+,d1
	move.w	d0,-(sp)
	move.l	d3,d0
	add.l	d0,d0
	bsr	Check
	move.w	(sp)+,d1
	bsr	Either
	move.w	d0,a3
	; Is the ball between there and the sun?
	moveq	#0,d6			; how dark
	neg.l	d3
	cmp.l	#20000,d3
	bgt	.light
	cmp.l	#-20000,d3
	blt	.light
	neg.l	d4
	add.l	#BALLDZ*16,d4
	cmp.l	#20000,d4
	bgt	.light
	cmp.l	#-20000,d4
	blt	.light
	move.l	#(BALLDY*16)-BELOW,d1
	move.l	d3,d0
	muls.l	#-1519,d0
	muls.l	#1519,d1
	add.l	d1,d0
	move.l	d4,d1
	muls.l	#-3524,d1
	add.l	d1,d0
	bmi	.light
	moveq	#12,d1
	lsr.l	d1,d0
	mulu.l	d0,d0
	neg.l	d0
	muls.l	d3,d3
	add.l	d3,d0
	muls.l	d4,d4
	add.l	d4,d0
	add.l	#((BALLDY*16)-BELOW)*((BALLDY*16)-BELOW),d0
	neg.l	d0
	add.l	#BALLR*BALLR,d0
	bmi	.light
	divu.l	#22500,d0
	mulu.w	#563,d0
	lsr.l	#8,d0
	cmp.w	#256,d0
	ble	.dark
	move.w	#256,d0
.dark:	mulu.w	#159,d0
	lsr.l	#8,d0
	move.w	d0,d6
.light:	neg.w	d6
	add.w	#256,d6
	; And the sky's colour comes over it all as it's farther.
	move.l	d5,d4
	mulu.l	#699,d4
	lsr.l	#8,d4
	cmp.l	#16384,d4
	ble	.haze
	move.l	#16384,d4
.haze:	lsr.l	#2,d4
	lea	Tiles(pc),a1
	move.l	a2,a4
	moveq	#2,d7
.tile:	move.w	(a1)+,d0
	move.w	(a1)+,d1
	sub.w	d0,d1
	move.w	a3,d2
	muls.w	d2,d1
	asr.l	#8,d1
	add.w	d1,d0
	mulu.w	d6,d0
	move.l	(a4),d1
	sub.l	d0,d1
	asr.l	#4,d1
	muls.l	d4,d1
	asr.l	#8,d1
	add.l	d1,d0
	move.l	d0,(a4)+
	dbra	d7,.tile
	rts

; For red, green and blue: the three colours of the sky, and the sun's two glows.
Skies:	dc.w	255,196,26, 178,84,30, 120,140,92
Glows:	dc.w	60,140, 36,112, 18,70
Tiles:	dc.w	92,236, 36,232, 120,244	; the floor's two

	CNOP	0,4
; ---- Tables. The angles whose tangents are 1, a half, a quarter and so on, 1048576 to a turn.
ATAN:	dc.l	131072,77376,40884,20753,10417,5213,2607,1304
	dc.l	652,326,163,81
; A note's period in 64ths of a colour clock, for waves of 64 samples: from the A of 55 Hz up, by semitones.
NOTES:	dc.w	65083,61430,57982,54728,51656,48757,46020,43437,40999,38698,36526,34476
	dc.w	32541,30715,28991,27364,25828,24378,23010,21719,20500,19349,18263,17238
	dc.w	16271,15357,14496,13682,12914,12189,11505,10859,10250,9675,9132,8619
	dc.w	8135,7679,7248,6841,6457,6095,5753,5430,5125,4837,4566,4310
	dc.w	4068,3839,3624,3420,3229,3047,2876,2715,2562,2419,2283,2155
	dc.w	2034
; Five by seven dots a letter, from the comma to Z.
FONT:
	dc.b	$00,$00,$00,$00,$04,$04,$08,0	; ,
	dc.b	$00,$00,$00,$0E,$00,$00,$00,0	; -
	dc.b	$00,$00,$00,$00,$00,$0C,$0C,0	; .
	dc.b	$00,$00,$00,$00,$00,$00,$00,0	; /
	dc.b	$0E,$13,$15,$15,$15,$19,$0E,0	; 0
	dc.b	$04,$0C,$04,$04,$04,$04,$0E,0	; 1
	dc.b	$0E,$11,$01,$06,$08,$10,$1F,0	; 2
	dc.b	$1E,$01,$01,$0E,$01,$01,$1E,0	; 3
	dc.b	$02,$06,$0A,$12,$1F,$02,$02,0	; 4
	dc.b	$1F,$10,$1E,$01,$01,$11,$0E,0	; 5
	dc.b	$0E,$10,$10,$1E,$11,$11,$0E,0	; 6
	dc.b	$1F,$01,$02,$04,$08,$08,$08,0	; 7
	dc.b	$0E,$11,$11,$0E,$11,$11,$0E,0	; 8
	dc.b	$0E,$11,$11,$0F,$01,$01,$0E,0	; 9
	dc.b	$00,$00,$00,$00,$00,$00,$00,0	; :
	dc.b	$00,$00,$00,$00,$00,$00,$00,0	; ;
	dc.b	$00,$00,$00,$00,$00,$00,$00,0	; <
	dc.b	$00,$00,$00,$00,$00,$00,$00,0	; =
	dc.b	$00,$00,$00,$00,$00,$00,$00,0	; >
	dc.b	$00,$00,$00,$00,$00,$00,$00,0	; ?
	dc.b	$00,$00,$00,$00,$00,$00,$00,0	; @
	dc.b	$0E,$11,$11,$1F,$11,$11,$11,0	; A
	dc.b	$1E,$11,$11,$1E,$11,$11,$1E,0	; B
	dc.b	$0E,$11,$10,$10,$10,$11,$0E,0	; C
	dc.b	$1E,$11,$11,$11,$11,$11,$1E,0	; D
	dc.b	$1F,$10,$10,$1E,$10,$10,$1F,0	; E
	dc.b	$1F,$10,$10,$1E,$10,$10,$10,0	; F
	dc.b	$0E,$11,$10,$17,$11,$11,$0E,0	; G
	dc.b	$11,$11,$11,$1F,$11,$11,$11,0	; H
	dc.b	$0E,$04,$04,$04,$04,$04,$0E,0	; I
	dc.b	$07,$02,$02,$02,$02,$12,$0C,0	; J
	dc.b	$11,$12,$14,$18,$14,$12,$11,0	; K
	dc.b	$10,$10,$10,$10,$10,$10,$1F,0	; L
	dc.b	$11,$1B,$15,$15,$11,$11,$11,0	; M
	dc.b	$11,$19,$15,$13,$11,$11,$11,0	; N
	dc.b	$0E,$11,$11,$11,$11,$11,$0E,0	; O
	dc.b	$1E,$11,$11,$1E,$10,$10,$10,0	; P
	dc.b	$0E,$11,$11,$11,$15,$12,$0D,0	; Q
	dc.b	$1E,$11,$11,$1E,$14,$12,$11,0	; R
	dc.b	$0F,$10,$10,$0E,$01,$01,$1E,0	; S
	dc.b	$1F,$04,$04,$04,$04,$04,$04,0	; T
	dc.b	$11,$11,$11,$11,$11,$11,$0E,0	; U
	dc.b	$11,$11,$11,$11,$11,$0A,$04,0	; V
	dc.b	$11,$11,$11,$15,$15,$1B,$11,0	; W
	dc.b	$11,$11,$0A,$04,$0A,$11,$11,0	; X
	dc.b	$11,$11,$0A,$04,$04,$04,$04,0	; Y
	dc.b	$1F,$01,$02,$04,$08,$10,$1F,0	; Z
; ---- How the balls are cut up to be drawn, in bands of 12 lines or 16: x, y, height and width of each piece. Blending
; takes three times as long as copying, so only edges and shadows have it.
BallTakes:	dc.w	30
	dc.w	48,0,12,96,30,12,12,24,138,12,12,42,18,24,12,18
	dc.w	156,24,12,40,10,36,12,16,166,36,12,42,4,48,12,14
	dc.w	174,48,12,42,0,60,12,12,180,60,12,42,0,72,12,8
	dc.w	184,72,12,42,0,84,12,6,186,84,12,44,0,96,12,6
	dc.w	186,96,12,44,0,108,12,8,184,108,12,46,0,120,12,12
	dc.w	180,120,12,50,4,132,12,14,174,132,12,52,10,144,12,16
	dc.w	166,144,12,56,18,156,12,18,156,156,12,60,30,168,12,24
	dc.w	138,168,12,70,48,180,12,148,84,192,12,96
BallAdds:	dc.w	29
	dc.w	48,0,12,96,30,12,12,24,138,12,12,24,18,24,12,18
	dc.w	156,24,12,18,10,36,12,16,166,36,12,16,4,48,12,14
	dc.w	174,48,12,14,0,60,12,12,180,60,12,12,0,72,12,8
	dc.w	184,72,12,8,0,84,12,6,186,84,12,6,0,96,12,6
	dc.w	186,96,12,6,0,108,12,8,184,108,12,8,0,120,12,12
	dc.w	180,120,12,12,4,132,12,14,174,132,12,14,10,144,12,16
	dc.w	166,144,12,16,18,156,12,18,156,156,12,18,30,168,12,24
	dc.w	138,168,12,24,48,180,12,96
BallCopies:	dc.w	13
	dc.w	54,12,12,84,36,24,12,120,26,36,12,140,18,48,12,156
	dc.w	12,60,12,168,8,72,12,176,6,84,12,180,6,96,12,180
	dc.w	8,108,12,176,12,120,12,168,18,132,12,156,26,144,12,140
	dc.w	36,156,12,120,54,168,12,84
BallMends:	dc.w	16
	dc.w	48,0,12,96,30,12,12,150,18,24,12,178,10,36,12,198
	dc.w	4,48,12,212,0,60,12,222,0,72,12,226,0,84,12,230
	dc.w	0,96,12,230,0,108,12,230,0,120,12,230,4,132,12,222
	dc.w	10,144,12,212,18,156,12,198,30,168,12,178,48,180,12,148
	dc.w	84,192,12,96
SmallTakes:	dc.w	6
	dc.w	2,0,16,62,0,16,16,8,56,16,16,18,0,32,16,8
	dc.w	56,32,16,18,2,48,16,70,20,64,10,40
SmallAdds:	dc.w	5
	dc.w	2,0,16,60,0,16,16,8,56,16,16,8,0,32,16,8
	dc.w	56,32,16,8,2,48,16,60
SmallCopies:	dc.w	1
	dc.w	8,16,16,48,8,32,16,48
	CNOP	0,4
ENDS:
