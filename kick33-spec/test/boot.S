| What a disk needs to start: find DOS among the ROM's modules and hand its start back to whoever read this block. CC0.
| In: a6 exec. Out: d0 0 and a0 where to go on, or d0 not 0 if there's no DOS.
	.text
boot:	lea	name(%pc),%a1
	jsr	-96(%a6)			| FindResident
	movea.l	%d0,%a0
	tst.l	%d0
	beq.s	none
	movea.l	22(%a0),%a0			| rt_Init
	moveq	#0,%d0
	rts
none:	moveq	#1,%d0
	rts
name:	.asciz	"dos.library"
	.even
