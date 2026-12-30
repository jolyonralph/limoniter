// ch14_rings.dsp - a picture by the DSP3210: rings round two places, where they cross. ch14_dsp.s
// takes it in, with INCDSP.
//
// The AAA Programming Manual, chapter 14. CC0: use it for anything.
//
// It waits to be asked for a picture, draws it straight into video RAM, says it's done, and waits again. Its program and
// tables are in its own memory, where they cost it nothing on the bus.

// The job, in video RAM, so that there's no cache between the two processors. Longwords:
J_ASKED = 0             // how many pictures have been asked for, and how many drawn
J_DONE = 4
J_PICTURE = 8           // 256 by 256 pixels of sixteen bits
J_PLACES = 12           // across and down for the one, and then the other

JOB = 0xF1D0            // the job's address, put here by the loader
MINE = 0x5003           // the upper half of its own memory's addresses
ACROSS1 = 0xE000        // for each column, the square of how far it is from the one place and the other
ACROSS2 = 0xE400
TEMP = 0xF100

    .org 0x5003F220             // where ch14_load.dsp puts it
    dauc = r0
    r14 = *JOB
    r1 = (ushort24) TEMP; r1 = r1 <<| MINE
    r2 = r1 + 4
wait:
    r4 = r14 + J_ASKED; r4 = *r4
    r5 = r14 + J_DONE; r5 = *r5
    nop
    r4 - r5
    if(eq) pcgoto wait
    nop

// The squares across, for both places.
    r10 = r14 + J_PLACES
    r11 = (ushort24) ACROSS1; r11 = r11 <<| MINE
    r8 = *r10
    nop
    r8 = 0 - r8
    pccall squares (r18)
    nop
    r10 = r14 + J_PLACES + 8
    r11 = (ushort24) ACROSS2; r11 = r11 <<| MINE
    r8 = *r10
    nop
    r8 = 0 - r8
    pccall squares (r18)
    nop

    r12 = r14 + J_PICTURE; r12 = *r12
    r6 = (ushort24) lo(scale); r6 = r6 <<| MINE
    r19 = 0                     // the row
row:
// How far down it is from each, squared: a2 and a3, scaled as the rest will be.
    r10 = r14 + J_PLACES + 4; r8 = *r10
    r10 = r14 + J_PLACES + 12; r9 = *r10
    r8 = r19 - r8
    r9 = r19 - r9
    *r1 = r8
    *r2 = r9
    a2 = float32(*r1)
    a3 = float32(*r2)
    nop                         // an accumulator's new number is seen by a multiplication three instructions on
    nop
    a2 = a2 * a2
    a3 = a3 * a3
    nop
    nop
    a2 = a2 * *r6
    a3 = a3 * *r6
    r10 = (ushort24) ACROSS1; r10 = r10 <<| MINE
    r11 = (ushort24) ACROSS2; r11 = r11 <<| MINE
    r17 = 254                   // 256, by the way the loop's counted
pixel:
    a0 = a2 + *r10++ * *r6
    a1 = a3 + *r11++ * *r6
    *r1 = a0 = int32(a0)
    *r2 = a1 = int32(a1)
    nop                         // and memory four on
    nop
    nop
    r8 = *r1
    r9 = *r2
    nop
    r8 = r8 ^ r9
    r8 = r8 & 31                // so much red, twice as much green, and blue at its most: five bits of each
    r9 = r8; r9 = r9 << 10
    r8 = r8 << 4
    r9 = r9 | r8
    r9 = r9 | 31
    *r12++ = (short) r9
    if(r17-- >= 0) pcgoto pixel
    nop
    r19 = r19 + 1
    r19 - 256
    if(lt) pcgoto row
    nop

    r5 = r14 + J_DONE
    r4 = *r5
    nop
    r4 = r4 + 1
    *r5 = r4
    pcgoto wait
    nop

// 256 squares at r11, of r8 and the numbers after it.
squares:
    r17 = 254
square:
    *r1 = r8
    r8 = r8 + 1
    a0 = float32(*r1)
    nop
    nop
    nop
    *r11++ = a0 = a0 * a0
    if(r17-- >= 0) pcgoto square
    nop
    return (r18)
    nop

scale:
    .float 0.00390625           // 1/256: the rings are this much closer together the farther out they are
