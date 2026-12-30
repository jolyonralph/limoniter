| Where the program begins, and calls to the libraries. CC0.
	.text
	.globl	_start, call
_start:	movem.l	%d2-%d7/%a2-%a6,-(%sp)
	jsr	test
	movem.l	(%sp)+,%d2-%d7/%a2-%a6
	rts
| long call(void *base, long offset, long registers[13]): d0 to d7 and a0 to a4. The answer is d0.
call:	movem.l	%d2-%d7/%a2-%a6,-(%sp)
	move.l	48(%sp),%a6
	move.l	52(%sp),%a5
	add.l	%a6,%a5
	move.l	56(%sp),%a4
	movem.l	(%a4),%d0-%d7/%a0-%a4
	jsr	(%a5)
	movem.l	(%sp)+,%d2-%d7/%a2-%a6
	rts
