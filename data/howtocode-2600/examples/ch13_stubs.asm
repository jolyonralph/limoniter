; ch13_stubs.asm: the part of ch13_superchip.asm that's the same in all four of its banks. CC0. It starts at $FFD0, and
; has no labels, since it's included four times: the addresses beside it are given names in ch13_superchip.asm.

        sta     BANK3                   ; $FFD0, Start
        jmp     Reset
        sta     BANK0                   ; $FFD6, ReadText: A is the message's byte Y
        lda     Text,y
        sta     BANK3                   ; A stays as it is: the write goes to the cartridge, which only sees where
        rts
        sta     BANK1                   ; $FFE0, ReadFont: A is the byte (Letter),Y
        lda     (Letter),y
        sta     BANK3
        rts
