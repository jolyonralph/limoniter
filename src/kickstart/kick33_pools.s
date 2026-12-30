; exec's memory pools. 3.1's have a fault, which SetPatch puts right in a Kickstart that says it's version 40; this one
; doesn't, so it has its own.
;
; Small pieces are cut from puddles, each with a MemHeader that exec's Allocate and Deallocate work on. One larger than
; the pool's threshold is memory of its own.
	RSRESET
p_Puddles RS.B	12				; a MinList of them
p_Large	RS.B	12				; and of the large pieces
p_Kind	RS.L	1				; what kind of memory
p_Puddle RS.L	1				; how large a puddle is
p_Limit	RS.L	1				; and the most that's cut from one
p_SIZE	RS.B	0
	RSRESET
u_Node	RS.B	8
u_Size	RS.L	1				; with all of this
	RS.L	1
u_PIECE	RS.B	0				; where a large piece begins
u_Header RS.B	32
u_SIZE	RS.B	0				; and a puddle's memory
mh_Free	EQU	28

PoolCalls: dc.w	CreatePool-MemTag,DeletePool-MemTag,AllocPooled-MemTag,FreePooled-MemTag

; d0 the kind, d1 a puddle's size, d2 the most from one: the pool in d0, or nothing.
CreatePool:
	movem.l	d3-d5,-(sp)
	move.l	d0,d3
	addq.l	#7,d1
	and.w	#-8,d1
	move.l	d1,d4
	move.l	d2,d5
	moveq	#0,d0
	cmp.l	d4,d5
	bhi	.end
	moveq	#p_SIZE,d0
	moveq	#1,d1
	jsr	AllocMem(a6)
	tst.l	d0
	beq	.end
	move.l	d0,a0
	move.l	a0,8(a0)			; both lists empty
	clr.l	4(a0)
	lea	4(a0),a1
	move.l	a1,(a0)
	lea	p_Large(a0),a1
	move.l	a1,8(a1)
	addq.l	#4,a1
	clr.l	(a1)
	move.l	a1,p_Large(a0)
	move.l	d3,p_Kind(a0)
	move.l	d4,p_Puddle(a0)
	move.l	d5,p_Limit(a0)
.end:	movem.l	(sp)+,d3-d5
	rts

; All of the pool a0.
DeletePool:
	movem.l	a2-a3,-(sp)
	move.l	a0,d0
	beq	.end
	move.l	a0,a3
	move.l	a3,a2
	bsr	.each
	lea	p_Large(a3),a2
	bsr	.each
	move.l	a3,a1
	moveq	#p_SIZE,d0
	jsr	-210(a6)			; FreeMem
.end:	movem.l	(sp)+,a2-a3
	rts
.each:	move.l	(a2),a1
	move.l	(a1),d0
	beq	.none
	move.l	d0,(a2)
	move.l	u_Size(a1),d0
	jsr	-210(a6)
	bra	.each
.none:	rts

; d0 bytes from the pool a0: where, in d0, or nothing.
AllocPooled:
	movem.l	d2/a2-a3,-(sp)
	move.l	a0,a3
	move.l	d0,d2
	beq	.end
	addq.l	#7,d2
	and.w	#-8,d2
	cmp.l	p_Limit(a3),d2
	bhi	.large
	move.l	(a3),a2
.look:	tst.l	(a2)
	beq	.another
	cmp.l	u_Header+mh_Free(a2),d2
	bhi	.next
	lea	u_Header(a2),a0
	move.l	d2,d0
	jsr	-186(a6)			; Allocate
	tst.l	d0
	bne	.cut
.next:	move.l	(a2),a2
	bra	.look
.another:
	move.l	p_Puddle(a3),d0
	cmp.l	d2,d0				; the most, rounded up, can be a little over
	bhs	.wide
	move.l	d2,d0
.wide:	moveq	#u_SIZE,d1
	add.l	d1,d0
	bsr	.new
	beq	.end
	move.l	d0,a2
	lea	u_Header(a2),a0
	clr.l	(a0)+
	clr.l	(a0)+
	move.l	#$0A000000,(a0)+		; a list's node, of memory
	clr.w	(a0)+
	move.w	p_Kind+2(a3),(a0)+
	lea	u_SIZE(a2),a1
	move.l	a1,(a0)+			; its only piece, lowest and highest
	move.l	a1,(a0)+
	move.l	a2,d0
	add.l	u_Size(a2),d0
	move.l	d0,(a0)+
	sub.l	a1,d0
	move.l	d0,(a0)
	clr.l	(a1)
	move.l	d0,4(a1)
	move.l	a3,a0
	bsr	.add
	lea	u_Header(a2),a0
	move.l	d2,d0
	jsr	-186(a6)
.cut:	btst	#0,p_Kind+1(a3)			; to be clear?
	beq	.end
	move.l	d0,a0
	lsr.l	#3,d2
.clear:	clr.l	(a0)+
	clr.l	(a0)+
	subq.l	#1,d2
	bne	.clear
.end:	tst.l	d0
	movem.l	(sp)+,d2/a2-a3
	rts
.large:	moveq	#u_PIECE,d0
	add.l	d2,d0
	bsr	.new
	beq	.end
	move.l	d0,a2
	lea	p_Large(a3),a0
	bsr	.add
	moveq	#u_PIECE,d0
	add.l	a2,d0
	bra	.end
; d0 bytes of memory, with how many kept in it.
.new:	move.l	d0,-(sp)
	move.l	p_Kind(a3),d1
	jsr	AllocMem(a6)
	move.l	(sp)+,d1
	tst.l	d0
	beq	.no
	move.l	d0,a0
	move.l	d1,u_Size(a0)
	tst.l	d0
.no:	rts
; a2 to the head of the list a0.
.add:	move.l	(a0),a1
	move.l	a1,(a2)
	move.l	a0,4(a2)
	move.l	a2,(a0)
	move.l	a2,4(a1)
	rts

; d0 bytes at a1 back to the pool a0.
FreePooled:
	movem.l	a2-a3,-(sp)
	move.l	a1,d1
	beq	.end
	addq.l	#7,d0
	and.w	#-8,d0
	beq	.end
	cmp.l	p_Limit(a0),d0
	bhi	.large
	move.l	(a0),a2
.look:	tst.l	(a2)
	beq	.end				; it's none of the pool's
	cmp.l	a2,a1
	blo	.next
	cmp.l	u_Header+24(a2),a1
	blo	.this
.next:	move.l	(a2),a2
	bra	.look
.this:	lea	u_Header(a2),a0
	jsr	-192(a6)			; Deallocate
	move.l	u_Size(a2),d0
	moveq	#u_SIZE,d1
	sub.l	d1,d0
	cmp.l	u_Header+mh_Free(a2),d0
	bne	.end				; some of the puddle's still used
	move.l	a2,a1
	bra	.free
.large:	lea	-u_PIECE(a1),a1
.free:	move.l	(a1),a0				; out of its list, and back to the system
	move.l	4(a1),a3
	move.l	a0,(a3)
	move.l	a3,4(a0)
	move.l	u_Size(a1),d0
	jsr	-210(a6)
.end:	movem.l	(sp)+,a2-a3
	rts
