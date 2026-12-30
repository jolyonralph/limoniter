; Limoniter's own driver for a SCSI hard disk on a Macintosh Plus, SE or Classic, put on the disks Limoniter makes. The
; Start Manager reads it into the system heap from where the disk's first block says, and calls its first byte with the
; disk's SCSI ID in D5. It gives the disk a driver and a drive, whose blocks are those of one partition, through the SCSI
; Manager. What it does is what Inside Macintosh asks of a driver: volumes II (the Device Manager), IV and V (SCSI).

UTableBase  equ $11C            ; the unit table, and how many entries it has
UnitNtryCnt equ $1D2
DrvQHead    equ $30A            ; the first in the queue of drives
VCBQHead    equ $358            ; the first in the queue of volumes
JIODone     equ $8FC

start:
        bra.w   install

; Limoniter fills these in: where the partition begins, and how many blocks it has.
first:  dc.l    0
size:   dc.l    0
id:     dc.w    0
drive:  dc.w    0
told:   dc.w    0

; The driver: it reads, writes, has controls and a status, and is called every half second or so till it's told the
; System that there's a disk in its drive.
driver:
        dc.w    $6F00,30,0,0
        dc.w    open-driver,prime-driver,control-driver,status-driver,open-driver
        dc.b    10,".Limoniter",0
        even

open:
        moveq   #0,d0
        rts

; Read and write: the place is worked out by the Device Manager, from the start of the partition.
prime:
        movem.l d1-d7/a0-a4,-(sp)
        move.l  a0,a3
        move.l  a1,a4
        clr.l   $28(a3)
        move.l  $24(a3),d7              ; how many bytes: whole blocks
        moveq   #-50,d0
        move.w  d7,d1
        and.w   #$1FF,d1
        bne     primed
        moveq   #0,d0
        tst.l   d7
        beq     primed
        move.l  16(a4),d6
        moveq   #9,d1
        lsr.l   d1,d6
        move.l  d7,d5
        lsr.l   d1,d5
        move.l  d6,d0
        add.l   d5,d0
        cmp.l   size(pc),d0
        bhi.s   beyond
        add.l   first(pc),d6
        ; The command, READ(10) or WRITE(10), and where its bytes go, made on the stack.
        lea     -32(sp),sp
        move.l  sp,a2
        move.w  #$2800,(a2)
        cmp.b   #2,7(a3)
        beq.s   reading
        move.w  #$2A00,(a2)
reading:
        move.l  d6,2(a2)
        clr.b   6(a2)
        move.b  d5,8(a2)
        lsr.w   #8,d5
        move.b  d5,7(a2)
        clr.b   9(a2)
        move.w  #1,10(a2)               ; add to the address as it goes
        move.l  $20(a3),12(a2)
        move.l  d7,16(a2)
        move.w  #7,20(a2)               ; and stop
        clr.l   22(a2)
        clr.l   26(a2)
        bsr.s   transfer
        lea     32(sp),sp
        tst.w   d0
        bne.s   primed
        move.l  d7,$28(a3)
        add.l   d7,16(a4)
        bra.s   primed
beyond: moveq   #-50,d0
primed:
        movem.l (sp)+,d1-d7/a0-a4

; The end of a call: back to the caller if it asked for that, or on to the next in the queue.
done:
        ext.l   d0
        btst    #1,6(a0)
        bne.s   back
        move.l  JIODone.w,-(sp)
back:   rts

; The command and the places at A2, done: D0 is 0, or an error.
transfer:
        moveq   #0,d4
        clr.w   -(sp)
        move.w  #1,-(sp)                ; SCSIGet
        dc.w    $A815
        move.w  (sp)+,d0
        bne.s   failed
        clr.w   -(sp)
        move.w  id(pc),-(sp)
        move.w  #2,-(sp)                ; SCSISelect
        dc.w    $A815
        move.w  (sp)+,d0
        bne.s   failed
        clr.w   -(sp)
        move.l  a2,-(sp)
        move.w  #10,-(sp)
        move.w  #3,-(sp)                ; SCSICmd
        dc.w    $A815
        move.w  (sp)+,d4
        bne.s   complete
        clr.w   -(sp)
        pea     10(a2)
        move.w  #5,-(sp)                ; SCSIRead
        cmp.b   #$28,(a2)
        beq.s   go
        move.w  #6,(sp)                 ; or SCSIWrite
go:     dc.w    $A815
        move.w  (sp)+,d4
complete:
        clr.w   -(sp)
        pea     22(a2)
        pea     24(a2)
        move.l  #600,-(sp)
        move.w  #4,-(sp)                ; SCSIComplete
        dc.w    $A815
        or.w    (sp)+,d4
        or.w    22(a2),d4               ; the disk's own word on it
        beq.s   good
failed: moveq   #-36,d0
        rts
good:   moveq   #0,d0
        rts

control:
        move.w  $1A(a0),d0
        cmp.w   #1,d0                   ; stop what's going on: nothing ever is
        beq.s   stopped
        cmp.w   #65,d0
        beq.s   tick
        cmp.w   #5,d0                   ; verify, format and eject: there's nothing to do
        blt.s   unknown
        cmp.w   #7,d0
        bgt.s   unknown
        moveq   #0,d0
        bra     done
unknown:
        moveq   #-17,d0
        bra     done
stopped:
        moveq   #0,d0
        rts

; Now the System's running, it's told of the disk, unless it has the volume already.
tick:
        movem.l d1-d2/a0-a2,-(sp)
        lea     told(pc),a2
        tst.w   (a2)
        bne.s   ticked
        move.w  #1,(a2)
        and.w   #$DFFF,4(a1)            ; that's all it wanted the time for
        move.w  drive(pc),d1
        move.l  VCBQHead.w,d0
volumes:
        beq.s   tell
        move.l  d0,a0
        cmp.w   72(a0),d1
        beq.s   ticked
        move.l  (a0),d0
        bra.s   volumes
tell:   moveq   #0,d0
        move.w  d1,d0
        move.w  #7,a0
        dc.w    $A02F                   ; PostEvent: a disk's been put in
ticked: movem.l (sp)+,d1-d2/a0-a2
        moveq   #0,d0
        bra     done

status:
        move.w  $1A(a0),d0
        cmp.w   #8,d0
        beq.s   about
        moveq   #-18,d0
        bra     done
; The drive's status: no track, not locked, a disk that can't be put out, and its place in the queue.
about:  movem.l d1/a0-a2,-(sp)
        lea     $1C(a0),a2
        clr.w   (a2)+
        move.l  #$00080100,(a2)+
        move.w  drive(pc),d1
        move.l  DrvQHead.w,d0
drives: beq.s   told2
        move.l  d0,a0
        move.l  (a0),d0
        cmp.w   6(a0),d1
        bne.s   again
        moveq   #7,d1
copy:   move.w  (a0)+,(a2)+
        dbra    d1,copy
        bra.s   told2
again:  tst.l   d0
        bra.s   drives
told2:  movem.l (sp)+,d1/a0-a2
        moveq   #0,d0
        bra     done

install:
        movem.l d0-d7/a0-a6,-(sp)
        and.w   #7,d5
        lea     id(pc),a4
        move.w  d5,(a4)
        move.w  d5,d6
        add.w   #32,d6                  ; its place in the unit table
        cmp.w   UnitNtryCnt.w,d6
        bge     installed
        moveq   #52,d0
        dc.w    $A722                   ; NewHandle, in the system heap, cleared
        tst.w   d0
        bne     installed
        dc.w    $A029                   ; HLock
        move.l  a0,d3
        move.l  (a0),a1
        lea     driver(pc),a2
        move.l  a2,(a1)
        move.w  (a2),d0
        or.w    #$20,d0                 ; it's open
        move.w  d0,4(a1)
        move.w  2(a2),34(a1)
        move.w  d6,d7
        not.w   d7                      ; its reference number
        move.w  d7,24(a1)
        move.l  UTableBase.w,a3
        lsl.w   #2,d6
        move.l  d3,(a3,d6.w)
        ; A drive number nobody has.
        moveq   #8,d4
number: move.l  DrvQHead.w,d0
look:   beq.s   free
        move.l  d0,a0
        cmp.w   6(a0),d4
        beq.s   taken
        move.l  (a0),d0
        bra.s   look
taken:  addq.w  #1,d4
        bra.s   number
free:   lea     drive(pc),a4
        move.w  d4,(a4)
        moveq   #20,d0
        dc.w    $A71E                   ; NewPtr, in the system heap, cleared
        tst.w   d0
        bne.s   installed
        move.l  #$00080000,(a0)+        ; not locked, and it can't be put out
        move.w  #1,4(a0)
        move.l  size(pc),d0
        move.w  d0,12(a0)
        swap    d0
        move.w  d0,14(a0)
        move.w  d4,d0
        swap    d0
        move.w  d7,d0
        dc.w    $A04E                   ; AddDrive
installed:
        movem.l (sp)+,d0-d7/a0-a6
        moveq   #0,d0
        rts
