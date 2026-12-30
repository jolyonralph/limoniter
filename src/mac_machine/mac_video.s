; The ROM of the Macintosh SE/30's own screen, which the Mac takes for a video card in slot $E: Limoniter's own, in the form Apple's
; "Designing Cards and Drivers for the Macintosh Family" gives, with a driver for a screen of 512 by 342 black and white dots.
; Limoniter puts the block that says it's a card's ROM after it.

JVBLTask    equ $D28
JIODone     equ $8FC
VIA         equ $1D4            ; the first VIA, whose port B's bit 6 turns the picture's interrupt off
PAGE        equ $8040           ; where the picture is in the video memory
ROW         equ 64
LINES       equ 342

directory:
        dc.l    $01000000+((board-*)&$FFFFFF)
        dc.l    $80000000+((video-*)&$FFFFFF)
        dc.l    $FF000000

board:
        dc.l    $01000000+((boardtype-*)&$FFFFFF)
        dc.l    $02000000+((boardname-*)&$FFFFFF)
        dc.l    $20000009
        dc.l    $22000000+((primary-*)&$FFFFFF)
        dc.l    $FF000000
boardtype:
        dc.w    1,0,0,0
boardname:
        dc.b    "Macintosh SE/30",0
        even

; Run before nearly anything else is: grey, and no interrupts yet. A0 has what it's told and answers in.
primary:
        dc.l    primaryend-primary
        dc.b    2,1
        dc.w    0
        dc.l    4
        movem.l d0-d2/a0-a1,-(sp)
        move.w  #1,2(a0)
        moveq   #0,d0
        move.b  (a0),d0
        bsr     slotbase
        add.l   #PAGE,a1
        bsr     grey
        movem.l (sp)+,d0-d2/a0-a1
        rts

; D0, a slot, to A1, the address of its first megabyte in either way of addressing.
slotbase:
        move.l  d0,d1
        lsl.l   #4,d1
        or.w    d0,d1
        or.w    #$F00,d1
        swap    d1
        clr.w   d1
        lsl.l   #4,d1
        move.l  d1,a1
        rts

; Greys the picture at A1.
grey:
        move.l  #$AAAAAAAA,d0
        move.w  #LINES-1,d1
line:   moveq   #ROW/4-1,d2
dots:   move.l  d0,(a1)+
        dbra    d2,dots
        not.l   d0
        dbra    d1,line
        rts
primaryend:

video:
        dc.l    $01000000+((videotype-*)&$FFFFFF)
        dc.l    $02000000+((videoname-*)&$FFFFFF)
        dc.l    $04000000+((drivers-*)&$FFFFFF)
        dc.l    $07000002
        dc.l    $08000001
        dc.l    $0A000000+((base-*)&$FFFFFF)
        dc.l    $0B000000+((length-*)&$FFFFFF)
        dc.l    $80000000+((mode-*)&$FFFFFF)
        dc.l    $FF000000
videotype:
        dc.w    3,1,1,9
videoname:
        dc.b    "Display_Video_Limoniter_SE30",0
        even
base:   dc.l    0
length: dc.l    $10000

mode:
        dc.l    $01000000+((shape-*)&$FFFFFF)
        dc.l    $02000000+((colours-*)&$FFFFFF)
        dc.l    $03000001
        dc.l    $04000001
        dc.l    $FF000000
shape:
        dc.l    shapeend-shape
        dc.l    PAGE
        dc.w    ROW,0,0,LINES,512,1,0
        dc.l    0
        dc.l    $480000,$480000
        dc.w    0,1,1,1
        dc.l    0
shapeend:
colours:
        dc.l    coloursend-colours
        dc.l    0
        dc.w    0,1
        dc.w    0,$FFFF,$FFFF,$FFFF
        dc.w    1,0,0,0
coloursend:

drivers:
        dc.l    $01000000+((driver-*)&$FFFFFF)
        dc.l    $02000000+((driver-*)&$FFFFFF)
        dc.l    $FF000000

driver:
        dc.l    driverend-driver
header:
        dc.w    $4C00,0,0,0
        dc.w    open-header,done-header,control-header,status-header,close-header
        dc.b    29,".Display_Video_Limoniter_SE30"
        even
        dc.w    1

; Its own memory: the interrupt's place in the queue, and whether that's been turned off.
off     equ 16

open:
        movem.l d1-d2/a0-a3,-(sp)
        move.l  a1,a3
        tst.l   20(a3)
        bne.s   opened
        moveq   #18,d0
        dc.w    $A722                   ; NewHandle, in the system's heap and cleared
        bne.s   full
        move.l  a0,20(a3)
        dc.w    $A029                   ; HLock
        move.l  (a0),a2
        move.w  #6,4(a2)
        move.w  #200,6(a2)
        lea     interrupt(pc),a0
        move.l  a0,8(a2)
        move.l  a3,12(a2)
        bsr.s   install
        bne.s   failed
opened:
        moveq   #0,d0
        bra.s   openend
full:   moveq   #-23,d0
        bra.s   openend
failed: move.l  20(a3),a0
        dc.w    $A023                   ; DisposeHandle
        clr.l   20(a3)
        moveq   #-23,d0
openend:
        movem.l (sp)+,d1-d2/a0-a3
        rts

; A2 has its memory and A3 its control entry.
install:
        move.l  a2,a0
        moveq   #0,d0
        move.b  40(a3),d0
        dc.w    $A075                   ; SIntInstall
        move.l  VIA,a0
        bset    #6,$400(a0)             ; the line's an output, which the ROM leaves to us
        bclr    #6,(a0)
        clr.w   off(a2)
        tst.w   d0
        rts
remove:
        move.l  VIA,a0
        bset    #6,(a0)
        move.l  a2,a0
        moveq   #0,d0
        move.b  40(a3),d0
        dc.w    $A076                   ; SIntRemove
        move.w  #1,off(a2)
        rts

close:
        movem.l d1-d2/a0-a3,-(sp)
        move.l  a1,a3
        move.l  20(a3),d0
        beq.s   closed
        move.l  d0,a0
        move.l  (a0),a2
        tst.w   off(a2)
        bne.s   quiet
        bsr.s   remove
quiet:  move.l  20(a3),a0
        dc.w    $A023
        clr.l   20(a3)
closed: moveq   #0,d0
        movem.l (sp)+,d1-d2/a0-a3
        rts

; The picture's end: the chip's told it's been heard, and what waits for it is done. A1 has the control entry.
interrupt:
        movem.l d1-d3/a0/a2-a3,-(sp)
        move.l  VIA,a0
        bset    #6,(a0)
        bclr    #6,(a0)
        moveq   #0,d0
        move.b  40(a1),d0
        move.l  JVBLTask,a0
        jsr     (a0)
        movem.l (sp)+,d1-d3/a0/a2-a3
        moveq   #1,d0
        rts

; Control and status: A0 has the call and A1 the control entry. A2 is where the answers go.
control:
        movem.l d1-d3/a0-a4,-(sp)
        move.l  a1,a3
        move.l  a0,a4
        move.l  28(a4),a2
        move.w  26(a4),d1
        cmp.w   #7,d1
        bhi.s   nocontrol
        add.w   d1,d1
        move.w  controls(pc,d1.w),d1
        jmp     controls(pc,d1.w)
controls:
        dc.w    reset-controls,good-controls,setmode-controls,nocontrol-controls
        dc.w    good-controls,setgrey-controls,good-controls,setinterrupt-controls
nocontrol:
        moveq   #-17,d0
        bra     finish

reset:  move.w  #$80,(a2)
        clr.w   6(a2)
        bra     where
setmode:
        cmp.w   #$80,(a2)
        bne.s   nocontrol
        tst.w   6(a2)
        bne.s   nocontrol
where:  move.l  42(a3),d0
        add.l   #PAGE,d0
        move.l  d0,8(a2)
        bra     good
setgrey:
        tst.w   6(a2)
        bne.s   nocontrol
        move.l  42(a3),a1
        add.l   #PAGE,a1
        move.l  #$AAAAAAAA,d0
        move.w  #LINES-1,d1
gline:  moveq   #ROW/4-1,d2
gdots:  move.l  d0,(a1)+
        dbra    d2,gdots
        not.l   d0
        dbra    d1,gline
        bra     good
setinterrupt:
        move.b  (a2),d3
        move.l  20(a3),a0
        move.l  (a0),a2
        tst.b   d3
        sne     d3
        and.w   #1,d3
        cmp.w   off(a2),d3
        beq.s   good
        tst.w   d3
        beq.s   on
        bsr     remove
        bra     good
on:     bsr     install
good:   moveq   #0,d0
        bra     finish

status:
        movem.l d1-d3/a0-a4,-(sp)
        move.l  a1,a3
        move.l  a0,a4
        move.l  28(a4),a2
        move.w  26(a4),d1
        cmp.w   #7,d1
        bhi.s   nostatus
        add.w   d1,d1
        move.w  statuses(pc,d1.w),d1
        jmp     statuses(pc,d1.w)
statuses:
        dc.w    nostatus-statuses,nostatus-statuses,getmode-statuses,getentries-statuses
        dc.w    getpages-statuses,where-statuses,getgrey-statuses,getinterrupt-statuses
nostatus:
        moveq   #-18,d0
        bra     finish
getmode:
        move.w  #$80,(a2)
        clr.l   2(a2)
        clr.w   6(a2)
        bra     where
getpages:
        move.w  #1,6(a2)
        bra     good
getgrey:
        clr.b   (a2)
        bra     good
getinterrupt:
        move.l  20(a3),a0
        move.l  (a0),a0
        move.b  off+1(a0),(a2)
        bra     good
; White is 0 and black is 1. A start of -1 has the table say which it wants.
getentries:
        move.l  (a2),a1
        move.w  4(a2),d1
        move.w  6(a2),d2
entry:  move.w  d1,d0
        bpl.s   counted
        move.w  (a1),d0
        bra.s   colour
counted:
        move.w  d1,(a1)
        addq.w  #1,d1
colour: addq.l  #2,a1
        and.w   #1,d0
        subq.w  #1,d0
        move.w  d0,(a1)+
        move.w  d0,(a1)+
        move.w  d0,(a1)+
        dbra    d2,entry
        bra     good

; An immediate call goes straight back, and any other by way of the Device Manager.
finish: move.w  6(a4),d1
        movem.l (sp)+,d1-d3/a0-a4
        btst    #1,6(a0)
        bne.s   done
        move.l  JIODone,-(sp)
done:   rts
driverend:
