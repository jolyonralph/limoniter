// ch14_load.dsp - the first thing the DSP3210 does, wherever in memory this is: it takes the job's address and a program
// into its own memory, and goes there.
//
// The AAA Programming Manual, chapter 14. CC0: use it for anything.

    dauc = r0
    r3 = pc + given - . - 8     // pc is two instructions on from here
    r1 = *r3++
    nop                         // what's loaded isn't there for the next instruction
    *0xF1D0 = r1
    r2 = (ushort24) 0xF220; r2 = r2 <<| 0x5003
    r4 = r2
    r5 = *r3++                  // longwords, less one
    nop
    do 2, r5                    // three instructions, for each
    r1 = *r3++
    nop
    *r2++ = r1
    goto r4
    nop
// What comes next is the 68040's to put here: the job's address, the longwords there are, less one, and the program.
given:
