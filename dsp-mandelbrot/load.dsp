// Where the DSP begins, wherever in memory this is: it takes the job's address and the program into its own memory.
    dauc = r0
    r3 = pc + given - . - 8
    r1 = *r3++
    nop
    *0xF1D0 = r1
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
    .word 0
