// Mandelbrot's set on a DSP3210, for the AAA Tests disk: how many times each pixel goes round before it's away.
//
// It works down the picture a row at a time, eight rows ahead of the computer at most, and runs in its own memory at
// $5003F220. build.py assembles it and puts it into amiga_aaa_tests.s.
//
// When the picture's traced, each row is one pixel: J_WIDE is 1, and the computer puts the next pixel's place in J_COLUMNS'
// only number and J_ROWS' next (which goes round after 1024), and then lets one more row begin by J_TAKEN.
//
// The job, in longwords, in memory that the computer has no cache of:
J_COLUMNS = 0           // the numbers across and down, with 28 bits after the point
J_ROWS = 4
J_RING = 8              // eight rows of counts, 16 bits each, 2048 bytes apart
J_WIDE = 12
J_HIGH = 16
J_MOST = 20             // times round before it's taken never to go
J_DONE = 24             // rows that are ready, and rows the computer's finished with
J_TAKEN = 28

JOB = 0xF1D0            // given by the loader
X = 0xF100              // then Y, and the pixel's own two numbers
MINE = 0x5003

begin:
    dauc = r0
    r14 = *JOB
    r1 = (ushort24) X; r1 = r1 <<| MINE
    r2 = r1 + 4
    r3 = r1 + 8
    r4 = r1 + 12
    r6 = (ushort24) lo(minus_four); r6 = r6 <<| MINE
    r7 = r6 + 4                // 1/2^28
    r8 = r14 + J_COLUMNS; r10 = *r8
    r8 = r14 + J_RING; r21 = *r8
    r8 = r14 + J_MOST; r20 = *r8
    nop; r15 = r20 - 1
    r19 = 0
row:
    r8 = r14 + J_TAKEN
    r13 = *r8
    nop
    r13 = r19 - r13
    r13 - 8
    if(ge) pcgoto row
    nop
    r8 = r14 + J_ROWS; r11 = *r8
    r5 = r19; r5 = r5 & 1023
    r5 = r5 << 2
    r11 = r11 + r5
    a0 = float32(*r11++)
    r5 = r19; r5 = r5 & 7
    r5 = r5 << 11
    r5 = r5 + r21
    *r4 = a0 = a0 * *r7
    r9 = r10
    r8 = r14 + J_WIDE; r17 = *r8
    nop
    r17 = r17 - 2
pixel:
    a0 = float32(*r9++)
    nop
    *r1 = r0
    *r2 = r0
    r18 = r15
    *r3 = a0 = a0 * *r7
    a0 = *r1                    // nothing
    a1 = *r1
    a2 = *r6
    nop
    nop
    nop
    nop
// Six of the eight are for the numbers. x and y are each in an accumulator, which a multiplication sees three
// instructions late, and in memory, which has them after four: whichever still has the old one is used.
    .late
round:
    a0 = *r3 + a0 * a0              // the new x: its own, and the square of the old
    a2 = *r6 + a0 * a0              // how far away the old ones were, less 4
    a1 = *r4 + a0 * a1              // the new y: its own, and twice the old ones' product
    if(agt) pcgoto away             // as it was four ago, in the round before
    *r2 = a1 = a1 + *r1 * *r2
    *r1 = a0 = a0 - *r2 * *r2
    if(r18-- >= 0) pcgoto round
    a2 = a2 + *r2 * *r2
    .late off
    pcgoto store
    r8 = r20
away:
    r8 = r15 - r18
    r8 = r8 - 1
store:
    *r5++ = (short) r8
    if(r17-- >= 0) pcgoto pixel
    nop
    r19 = r19 + 1
    r8 = r14 + J_DONE
    *r8 = r19
    r8 = r14 + J_HIGH
    r8 = *r8
    nop
    r19 - r8
    if(lt) pcgoto row
    nop
stop:
    pcgoto stop
    nop
minus_four:
    .float -4.0
    .float 3.7252902984619140625e-9
