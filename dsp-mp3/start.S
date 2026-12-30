| Where the player begins, its calls to the system, and what it has for the DSP.
	.text
	.globl	_start, call, decoder, tables
_start:	movem.l	%d2-%d7/%a2-%a6,-(%sp)
	jsr	player
	movem.l	(%sp)+,%d2-%d7/%a2-%a6
	rts
| long call(void *base, long offset, const long registers[13]): d0 to d7 and a0 to a4. The answer's d0.
call:	movem.l	%d2-%d7/%a2-%a6,-(%sp)
	move.l	48(%sp),%a6
	move.l	52(%sp),%a5
	add.l	%a6,%a5
	move.l	56(%sp),%a4
	movem.l	(%a4),%d0-%d7/%a0-%a4
	jsr	(%a5)
	movem.l	(%sp)+,%d2-%d7/%a2-%a6
	rts
	.balign	4
decoder: .incbin "build/decode.bin"
	.balign	4
tables:	.incbin "build/tables.bin"
