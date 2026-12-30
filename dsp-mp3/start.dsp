// Where the DSP begins, wherever in memory this is: it takes what's given below and the decoder into its own memory.
begin:
    dauc = r0
    r3 = pc + given - . - 8
    r1 = *r3++                  // tables, work, the first job and the sound
    nop
    *0xF1D0 = r1
    r1 = *r3++
    nop
    *0xF1D4 = r1
    r1 = *r3++
    nop
    *0xF1D8 = r1
    r1 = *r3++
    nop
    *0xF204 = r1
    r2 = (ushort24) 0xF220; r2 = r2 <<| 0x5003
    r4 = r2
    r5 = *r3++                  // longwords, less one
    nop
    do 2, r5
    r1 = *r3++
    nop                         // it isn't there until the next
    *r2++ = r1
    goto r4
    nop
given:
    .word 0, 0, 0, 0
