; Limoniter's own PC BIOS, for its built-in IBM PC, XT, Compaq Portable, PCjr, Tandy 1000 and Amstrad PC1512 and PC1640.
;
; Written for Limoniter from the IBM PC and XT Technical References' descriptions of what the BIOS does (the
; interrupts, their registers, the data area at 40:0, the fixed addresses programs jump to), the 8259's, 8253's,
; 8237's, 8255's, 765's and 6845's data sheets, and Ralf Brown's interrupt list. No IBM code is copied.
;
; It fills the 64K at F0000h. The main code is at the bottom; from E000h the routines programs reach at IBM's
; fixed addresses (each a jump to the code), the tables kept where IBM keeps them, and the 8x8 font's first half
; at FA6Eh, which Limoniter fills in when it builds the ROM, as it does the second half at D800h (INT 1Fh), the
; model byte at FFFEh and the features byte at FFE0h.
;
; Assembled by Limoniter's own x86 assembler when the machine is first switched on.

        bits 16
        cpu 8086
        org 0

; The data area, at segment 40h.
BDA      equ 40h
EQUIP    equ 10h
MEMSIZE  equ 13h
KBFLAG   equ 17h
KBFLAG1  equ 18h
ALTINP   equ 19h
BUFHEAD  equ 1Ah
BUFTAIL  equ 1Ch
KBBUF    equ 1Eh
SEEKST   equ 3Eh
MOTORST  equ 3Fh
MOTORCNT equ 40h
DSKST    equ 41h
NECST    equ 42h
VMODE    equ 49h
VCOLS    equ 4Ah
VPAGESZ  equ 4Ch
VSTART   equ 4Eh
CURPOS   equ 50h
CURTYPE  equ 60h
VPAGE    equ 62h
CRTPORT  equ 63h
CRTMODE  equ 65h
CRTPAL   equ 66h
ROMCALL  equ 67h
TIMERLO  equ 6Ch
TIMERHI  equ 6Eh
TIMEROF  equ 70h
BREAKF   equ 71h
RESETF   equ 72h
HDNUM    equ 75h
BUFSTART equ 80h
BUFEND   equ 82h
VROWS    equ 84h
VCHARH   equ 85h
JRPAGE   equ 8Ah            ; the PCjr's and Tandy's page register, as last written
TRUEMEM  equ 15h            ; the PCjr's and Tandy's memory with the picture's share
FDRATE   equ 90h            ; a byte a drive: the data rate that last worked (0 500K, 1 300K, 2 250K)

; ---------------------------------------------------------------------------------------------------------------
; Power on and reset.

post:   cli
        cld
        xor ax,ax
        out 0A0h,al             ; no NMIs
        mov al,99h
        out 63h,al              ; the 8255: A and C in, B out
        mov al,0B0h
        out 61h,al              ; keyboard clock held low (it resets), parity and I/O checks off
        ; The 8259: edge-triggered, one chip, vectors from 8, 8086 mode, buffered.
        mov al,13h
        out 20h,al
        mov al,08h
        out 21h,al
        mov al,09h
        out 21h,al
        mov al,0FFh
        out 21h,al
        ; The 8253: counter 1 asks for a refresh every 15 microseconds, counter 0 ticks 18.2 times a second.
        mov al,54h
        out 43h,al
        mov al,18
        out 41h,al
        mov al,36h
        out 43h,al
        xor al,al
        out 40h,al
        out 40h,al
        ; The 8237: cleared, then channel 0 reads round the whole 64K for the refresh.
        out 0Dh,al
        out 08h,al
        out 00h,al
        out 00h,al
        mov al,0FFh
        out 01h,al
        out 01h,al
        mov al,58h
        out 0Bh,al
        mov al,41h
        out 0Bh,al
        mov al,42h
        out 0Bh,al
        mov al,43h
        out 0Bh,al
        xor al,al
        out 80h,al
        out 81h,al
        out 82h,al
        out 83h,al
        out 0Ah,al              ; channel 0 unmasked
        ; The first 64K cleared: the vectors, the data area and where DOS goes.
        xor ax,ax
        mov es,ax
        xor di,di
        mov cx,8000h
        rep stosw
        mov ax,30h
        mov ss,ax
        mov sp,100h
        ; The memory: found 16K at a time above the first 64K.
        mov bx,1000h
.mem:   cmp bx,0A000h
        jae .memdone
        mov es,bx
        mov word [es:0],0AA55h
        cmp word [es:0],0AA55h
        jne .memdone
        mov word [es:0],055AAh
        cmp word [es:0],055AAh
        jne .memdone
        mov word [es:0],0
        add bx,400h
        jmp .mem
.memdone:
        mov ax,BDA
        mov ds,ax
        mov ax,bx
        mov cl,6
        shr ax,cl
        mov [MEMSIZE],ax
        test byte [cs:features],6
        jz .allmine
        ; The PCjr's and Tandy's picture is in the last 16K, which DOS isn't told of.
        mov [TRUEMEM],ax
        sub ax,16
        mov [MEMSIZE],ax
.allmine:
        call read_switches
        xor ah,ah
        mov [EQUIP],ax
        mov ax,KBBUF
        mov [BUFHEAD],ax
        mov [BUFTAIL],ax
        mov [BUFSTART],ax
        add ax,32
        mov [BUFEND],ax
        mov word [FDRATE],0202h
        mov word [FDRATE+2],0202h
        ; The vectors: everything to an IRET, then the BIOS's own.
        xor ax,ax
        mov es,ax
        xor di,di
        mov cx,256
.iv:    mov ax,dummy_int
        stosw
        mov ax,cs
        stosw
        loop .iv
        mov si,vectors
        mov di,8*4
        mov cx,24
.vt:    mov ax,[cs:si]
        add si,2
        stosw
        mov ax,cs
        stosw
        loop .vt
        mov word [es:2*4],nmi_int
        mov word [es:5*4],int05
        xor ax,ax
        mov di,60h*4
        mov cx,16
        rep stosw
        ; The display the switches say.
        mov al,[EQUIP]
        and al,30h
        jz .novideo
        mov ah,0
        mov bl,7
        cmp al,30h
        je .setv
        mov bl,1
        cmp al,10h
        je .setv
        mov bl,3
.setv:  mov al,bl
        int 10h
.novideo:
        ; The keyboard's clock let go: it has reset, and says so.
        mov al,0F8h
        out 61h,al
        mov al,078h
        out 61h,al
        mov al,0BCh             ; the timer, the keyboard and the floppy disk
        out 21h,al
        sti
        ; The option ROMs from C0000h (an EGA's or VGA's first), every 2K, each checked and called.
        mov dx,0C000h
.rom:   cmp dx,0F000h
        jae .romdone
        mov es,dx
        cmp word [es:0],0AA55h
        jne .romnext
        xor bx,bx
        mov bh,[es:2]
        shl bx,1                ; blocks of 512 bytes, in bytes
        xor si,si
        xor ah,ah
.sum:   add ah,[es:si]
        inc si
        dec bx
        jnz .sum
        test ah,ah
        jnz .romnext
        push dx
        push ds
        mov word [ROMCALL],3
        mov [ROMCALL+2],es
        call far [ROMCALL]
        pop ds
        pop dx
        mov es,dx
        mov al,[es:2]
        xor ah,ah
        mov cl,5
        shl ax,cl               ; paragraphs
        add ax,7Fh
        and ax,0FF80h
        add dx,ax
        jmp .rom
.romnext:
        add dx,80h
        jmp .rom
.romdone:
        mov ax,BDA
        mov ds,ax
        xor ah,ah
        xor dl,dl
        int 13h
        ; Who it is, and the memory.
        mov si,banner
        call print
        mov ax,[MEMSIZE]
        test byte [cs:features],6
        jz .mem1
        mov ax,[TRUEMEM]
.mem1:  call print_number
        mov si,kbytes
        call print
        int 19h

; The equipment switches into AL: the 5150 has SW1 on port A while port B's bit 7 is set; the XT has it on port C,
; four switches at a time.
read_switches:
        test byte [cs:features],4      ; the Tandy has the PC's model byte and the XT's switches
        jnz .xt
        cmp byte [cs:0FFFEh],0FFh
        jne .xt
        in al,61h
        or al,80h
        out 61h,al
        in al,60h
        mov ah,al
        in al,61h
        and al,7Fh
        out 61h,al
        mov al,ah
        ret
.xt:    in al,61h
        and al,0F7h
        out 61h,al
        in al,62h
        and al,0Fh
        mov ah,al
        in al,61h
        or al,08h
        out 61h,al
        in al,62h
        mov cl,4
        shl al,cl
        or ah,al
        in al,61h
        and al,0F7h
        out 61h,al
        mov al,ah
        ret

; Prints the text at CS:SI, ended by a zero, through INT 10h.
print:  push ax
        push bx
.p:     mov al,[cs:si]
        inc si
        test al,al
        jz .done
        mov ah,0Eh
        mov bx,7
        int 10h
        jmp .p
.done:  pop bx
        pop ax
        ret

; Prints AX in decimal.
print_number:
        push ax
        push bx
        push cx
        push dx
        mov bx,10
        xor cx,cx
.d:     xor dx,dx
        div bx
        push dx
        inc cx
        test ax,ax
        jnz .d
.o:     pop ax
        add al,'0'
        mov ah,0Eh
        mov bx,7
        int 10h
        loop .o
        pop dx
        pop cx
        pop bx
        pop ax
        ret

banner: db 'Limoniter PC BIOS   ',0
kbytes: db 'K',13,10,13,10,0

vectors:
        dw int08, int09, hw_irq, hw_irq, hw_irq, hw_irq, int0e, hw_irq
        dw int10, int11, int12, int13, int14, int15, int16, int17
        dw int18, int19, int1a, dummy_int, dummy_int, video_params, disk_params, font_hi

; ---------------------------------------------------------------------------------------------------------------
; The small ones.

dummy_int:
        iret

nmi_int:
        iret

int05:  iret

; An interrupt from a line no one has claimed: it's acknowledged so the others go on.
hw_irq: push ax
        mov al,20h
        out 20h,al
        pop ax
        iret

; INT 11h: the equipment word.
int11:  push ds
        mov ax,BDA
        mov ds,ax
        mov ax,[EQUIP]
        pop ds
        iret

; INT 12h: the memory, K.
int12:  push ds
        mov ax,BDA
        mov ds,ax
        mov ax,[MEMSIZE]
        pop ds
        iret

; INT 14h: no serial ports: every call times out.
int14:  mov ah,80h
        iret

; INT 17h: no printers: every call times out.
int17:  mov ah,01h
        iret

; INT 15h: the cassette and the AT's services aren't there.
int15:  cmp ah,6
        ja .not_amstrad
        test byte [cs:features],1
        jnz amstrad15
.not_amstrad:
        cmp ah,4Fh
        je .intercept
        cmp ah,90h
        je .ok
        cmp ah,91h
        je .ok
        mov ah,86h
        stc
        retf 2
.intercept:
        stc
        retf 2
.ok:    xor ah,ah
        clc
        retf 2

; The Amstrad's own: its mouse, the memory its batteries keep, its 16 colours' planes and its ROM's version.
amstrad15:
        push bx
        mov bl,ah
        xor bh,bh
        shl bx,1
        jmp [cs:bx+.calls]
.calls: dw .mouse,.keep,.kept,.write_planes,.read_plane,.edge,.version
; 0: how far the mouse has gone since the last time, in CX and DX.
.mouse: pop bx
        cli
        in al,78h
        cbw
        mov cx,ax
        in al,7Ah
        cbw
        mov dx,ax
        xor al,al
        out 78h,al
        out 7Ah,al
        sti
        jmp .fine
; 1: byte BL kept at AL.
.keep:  pop bx
        cmp al,40h
        jae .outside
        out 70h,al
        mov al,bl
        out 71h,al
        jmp .fine
; 2: the byte kept at AL, in AL.
.kept:  pop bx
        cmp al,40h
        jae .outside
        out 70h,al
        jmp $+2
        in al,71h
        jmp .fine
; 3: the planes writing goes to, 4: the one reading comes from, 5: the border.
.write_planes:
        mov bx,3DDh
        jmp .port
.read_plane:
        mov bx,3DEh
        jmp .port
.edge:  mov bx,3DFh
.port:  push dx
        mov dx,bx
        out dx,al
        pop dx
        pop bx
        jmp .fine
; 6: the version, as its last ROM says.
.version:
        pop bx
        mov bx,3
.fine:  xor ah,ah
        clc
        retf 2
.outside:
        mov ah,1
        stc
        retf 2

; INT 18h: where ROM BASIC would start. Limoniter's BIOS has none, so it says so and tries the disks again.
int18:  sti
        mov si,nobasic
        call print
        xor ah,ah
        int 16h
        int 19h

nobasic: db 13,10,'No system disk. Put a DOS disk in drive A and press a key.',13,10,0

; INT 19h: the first sector of the floppy in A, else of the hard disk, read to 0:7C00h and started.
int19:  sti
        xor ax,ax
        mov ds,ax
        mov es,ax
        mov si,3
.try:   xor ah,ah
        xor dl,dl
        int 13h
        mov ax,0201h
        mov bx,7C00h
        mov cx,0001h
        xor dx,dx
        int 13h
        jnc .floppy
        cmp ah,80h              ; no disk: no use trying again
        je .hard
        dec si
        jnz .try
.hard:  mov ax,BDA
        mov ds,ax
        cmp byte [HDNUM],0
        je .none
        xor ax,ax
        mov ds,ax
        mov ax,0201h
        mov bx,7C00h
        mov cx,0001h
        mov dx,0080h
        int 13h
        jc .none
        cmp word [es:7DFEh],0AA55h
        jne .none
        mov dl,80h
        jmp 0:7C00h
.floppy:
        xor dx,dx
        jmp 0:7C00h
.none:  int 18h

; INT 08h: the timer's tick: the time of day, the floppy motors' time to go off, and INT 1Ch.
int08:  sti
        push ax
        push dx
        push ds
        mov ax,BDA
        mov ds,ax
        add word [TIMERLO],1
        adc word [TIMERHI],0
        cmp word [TIMERHI],18h
        jne .t1
        cmp word [TIMERLO],0B0h
        jne .t1
        xor ax,ax
        mov [TIMERLO],ax
        mov [TIMERHI],ax
        mov byte [TIMEROF],1
.t1:    cmp byte [MOTORCNT],0
        je .t2
        dec byte [MOTORCNT]
        jnz .t2
        and byte [MOTORST],0F0h
        mov al,0Ch
        mov dx,3F2h
        out dx,al
.t2:    int 1Ch
        cli
        mov al,20h
        out 20h,al
        pop ds
        pop dx
        pop ax
        iret

; INT 1Ah: the time of day; on a machine with a clock chip (the PC1512), its time and date too.
int1a:  sti
        push ds
        push bx
        mov bx,BDA
        mov ds,bx
        cmp ah,0
        je .read
        cmp ah,1
        je .set
        test byte [cs:features],1
        jz .bad
        cmp ah,2
        je .rtctime
        cmp ah,4
        je .rtcdate
        cmp ah,3
        je .settime
        cmp ah,5
        je .setdate
.bad:   pop bx
        pop ds
        stc
        retf 2
.read:  cli
        mov al,[TIMEROF]
        mov byte [TIMEROF],0
        mov cx,[TIMERHI]
        mov dx,[TIMERLO]
        jmp .ok
.set:   cli
        mov [TIMERHI],cx
        mov [TIMERLO],dx
        mov byte [TIMEROF],0
        jmp .ok
.rtctime:
        mov al,4
        call rtc_read
        mov ch,al
        mov al,2
        call rtc_read
        mov cl,al
        mov al,0
        call rtc_read
        mov dh,al
        xor dl,dl
        jmp .ok
.rtcdate:
        mov al,9
        call rtc_read
        mov cl,al
        mov ch,19h
        cmp al,80h
        jae .c19
        mov ch,20h
.c19:   mov al,8
        call rtc_read
        mov dh,al
        mov al,7
        call rtc_read
        mov dl,al
        jmp .ok
.settime:
        mov al,4
        mov ah,ch
        call rtc_write
        mov al,2
        mov ah,cl
        call rtc_write
        mov al,0
        mov ah,dh
        call rtc_write
        jmp .ok
.setdate:
        mov al,9
        mov ah,cl
        call rtc_write
        mov al,8
        mov ah,dh
        call rtc_write
        mov al,7
        mov ah,dl
        call rtc_write
.ok:    sti
        pop bx
        pop ds
        clc
        retf 2

rtc_read:
        out 70h,al
        in al,71h
        ret

rtc_write:
        out 70h,al
        mov al,ah
        out 71h,al
        ret

; ---------------------------------------------------------------------------------------------------------------
; The keyboard: INT 09h takes each scan code from the 8255 and puts what it means in the buffer; INT 16h gives it
; out.

int09:  sti
        push ax
        push bx
        push cx
        push dx
        push si
        push di
        push ds
        push es
        mov ax,BDA
        mov ds,ax
        in al,60h
        mov ah,al
        in al,61h
        mov bl,al
        or al,80h
        out 61h,al
        mov al,bl
        out 61h,al
        mov al,ah
        cmp al,0FFh
        jne .far20
        jmp .done
.far20:
        mov bl,al
        and bl,7Fh
        xor bh,bh
        test al,80h
        jz .far19
        jmp .release
.far19:
        cmp bl,1Dh
        je .ctrl_dn
        cmp bl,2Ah
        je .lsh_dn
        cmp bl,36h
        je .rsh_dn
        cmp bl,38h
        je .alt_dn
        cmp bl,3Ah
        je .caps_dn
        cmp bl,45h
        je .num_dn
        cmp bl,46h
        je .scroll_dn
        cmp bl,52h
        jne .far18
        jmp .ins_dn
.far18:
        jmp .key
.ctrl_dn:
        or byte [KBFLAG],04h
        jmp .done
.lsh_dn:
        or byte [KBFLAG],02h
        jmp .done
.rsh_dn:
        or byte [KBFLAG],01h
        jmp .done
.alt_dn:
        or byte [KBFLAG],08h
        jmp .done
.caps_dn:
        test byte [KBFLAG1],40h
        jz .far17
        jmp .done
.far17:
        or byte [KBFLAG1],40h
        xor byte [KBFLAG],40h
        jmp .done
.num_dn:
        test byte [KBFLAG1],20h
        jz .far16
        jmp .done
.far16:
        or byte [KBFLAG1],20h
        xor byte [KBFLAG],20h
        jmp .done
.scroll_dn:
        test byte [KBFLAG],04h
        jnz .break
        test byte [KBFLAG1],10h
        jz .far15
        jmp .done
.far15:
        or byte [KBFLAG1],10h
        xor byte [KBFLAG],10h
        jmp .done
.break: mov byte [BREAKF],80h
        mov ax,[BUFSTART]
        mov [BUFHEAD],ax
        mov [BUFTAIL],ax
        int 1Bh
        xor ax,ax
        jmp .put
.ins_dn:
        call pad_digits
        jz .far14
        jmp .key
.far14:
        test byte [KBFLAG1],80h
        jz .far13
        jmp .done
.far13:
        or byte [KBFLAG1],80h
        xor byte [KBFLAG],80h
        mov ax,5200h
        jmp .put
.release:
        cmp bl,1Dh
        jne .r1
        and byte [KBFLAG],0FBh
        jmp .done
.r1:    cmp bl,2Ah
        jne .r2
        and byte [KBFLAG],0FDh
        jmp .done
.r2:    cmp bl,36h
        jne .r3
        and byte [KBFLAG],0FEh
        jmp .done
.r3:    cmp bl,38h
        jne .r4
        and byte [KBFLAG],0F7h
        mov al,[ALTINP]
        mov byte [ALTINP],0
        test al,al
        jnz .far12
        jmp .done
.far12:
        xor ah,ah
        jmp .put
.r4:    cmp bl,3Ah
        jne .r5
        and byte [KBFLAG1],0BFh
        jmp .done
.r5:    cmp bl,45h
        jne .r6
        and byte [KBFLAG1],0DFh
        jmp .done
.r6:    cmp bl,46h
        jne .r7
        and byte [KBFLAG1],0EFh
        jmp .done
.r7:    cmp bl,52h
        je .far11
        jmp .done
.far11:
        and byte [KBFLAG1],07Fh
        jmp .done
.key:   mov al,[KBFLAG]
        test al,08h
        jz .far10
        jmp .alt
.far10:
        test al,04h
        jz .far9
        jmp .ctrl
.far9:
        cmp bl,3Bh
        jb .main
        cmp bl,45h
        jb .fkey
        cmp bl,47h
        jnb .far8
        jmp .done
.far8:
        cmp bl,54h
        jb .pad
        mov ah,bl
        xor al,al
        jmp .put
.main:  cmp bl,37h
        jne .m1
        test byte [KBFLAG],03h
        jz .m1
        int 5
        jmp .done
.m1:    xor ah,ah
        test byte [KBFLAG],03h
        jz .m1a
        mov ah,1
.m1a:   call is_letter
        jnc .m2
        test byte [KBFLAG],40h
        jz .m2
        xor ah,1                ; Caps Lock turns the letters round
.m2:    test ah,ah
        jnz .shifted
        mov al,[cs:normal_tbl+bx]
        jmp .m3
.shifted:
        mov al,[cs:shift_tbl+bx]
.m3:    cmp al,0FFh
        jne .far7
        jmp .done
.far7:
        mov ah,bl
        jmp .put
.fkey:  mov ah,bl
        test byte [KBFLAG],03h
        jz .f1
        add ah,19h
.f1:    xor al,al
        jmp .put
.pad:   cmp bl,4Ah
        je .minus
        cmp bl,4Eh
        je .plus
        mov ah,bl
        call pad_digits
        jz .padkey
        mov al,[cs:pad_tbl+bx-47h]
        jmp .put
.padkey:
        xor al,al
        jmp .put
.minus: mov ax,4A2Dh
        jmp .put
.plus:  mov ax,4E2Bh
        jmp .put
.alt:   test al,04h
        jz .alt1
        cmp bl,53h
        jne .alt1
        mov word [RESETF],1234h
        jmp 0F000h:0E05Bh
.alt1:  cmp bl,47h
        jb .alt2
        cmp bl,53h
        jae .alt2
        mov al,[cs:pad_tbl+bx-47h]
        sub al,'0'
        cmp al,9
        jbe .far6
        jmp .done
.far6:
        mov cl,al
        mov al,[ALTINP]
        mov ah,10
        mul ah
        add al,cl
        mov [ALTINP],al
        jmp .done
.alt2:  cmp bl,02h
        jb .done
        cmp bl,0Dh
        ja .alt3
        mov ah,bl
        add ah,76h
        xor al,al
        jmp .put
.alt3:  cmp bl,3Bh
        jb .alt4
        cmp bl,44h
        ja .alt4
        mov ah,bl
        add ah,2Dh
        xor al,al
        jmp .put
.alt4:  call is_letter
        jnc .alt5
        mov ah,bl
        xor al,al
        jmp .put
.alt5:  cmp bl,39h
        jne .done
        mov ax,3920h
        jmp .put
.ctrl:  cmp bl,3Bh
        jb .c_main
        cmp bl,44h
        ja .c_pad
        mov ah,bl
        add ah,23h
        xor al,al
        jmp .put
.c_main:
        cmp bl,37h
        jne .c1
        mov ax,7200h
        jmp .put
.c1:    mov al,[cs:ctrl_tbl+bx]
        cmp al,0FFh
        je .done
        mov ah,bl
        jmp .put
.c_pad: cmp bl,47h
        jb .done
        cmp bl,53h
        ja .done
        mov ah,[cs:ctrl_pad_tbl+bx-47h]
        test ah,ah
        jz .done
        xor al,al
.put:   call put_key
.done:  cli
        mov al,20h
        out 20h,al
        pop es
        pop ds
        pop di
        pop si
        pop dx
        pop cx
        pop bx
        pop ax
        iret

; Whether the keypad's keys type digits now: Num Lock or Shift, but not both. ZF clear if so.
pad_digits:
        push ax
        mov al,[KBFLAG]
        mov ah,al
        and ah,03h
        jz .ns
        mov ah,20h
.ns:    and al,20h
        xor al,ah
        pop ax
        ret

; Whether the key in BL is a letter: CF set if so.
is_letter:
        cmp bl,10h
        jb .no
        cmp bl,19h
        jbe .yes
        cmp bl,1Eh
        jb .no
        cmp bl,26h
        jbe .yes
        cmp bl,2Ch
        jb .no
        cmp bl,32h
        jbe .yes
.no:    clc
        ret
.yes:   stc
        ret

; Puts AX in the keyboard buffer, unless it's full. DS is the data area.
put_key:
        push bx
        push si
        mov bx,[BUFTAIL]
        mov si,bx
        add si,2
        cmp si,[BUFEND]
        jb .p1
        mov si,[BUFSTART]
.p1:    cmp si,[BUFHEAD]
        je .full
        mov [bx],ax
        mov [BUFTAIL],si
.full:  pop si
        pop bx
        ret

; The characters each key types, by scan code: plain, with Shift, with Ctrl (FFh: nothing).
normal_tbl:
        db 0FFh,1Bh,'1234567890-=',08h,09h
        db 'qwertyuiop[]',0Dh,0FFh
        db 'asdfghjkl;',27h,'`',0FFh,'\'
        db 'zxcvbnm,./',0FFh,'*',0FFh,' '
shift_tbl:
        db 0FFh,1Bh,'!@#$%^&*()_+',08h,00h
        db 'QWERTYUIOP{}',0Dh,0FFh
        db 'ASDFGHJKL:"~',0FFh,'|'
        db 'ZXCVBNM<>?',0FFh,'*',0FFh,' '
ctrl_tbl:
        db 0FFh,1Bh,0FFh,00h,0FFh,0FFh,0FFh,1Eh,0FFh,0FFh,0FFh,0FFh,1Fh,0FFh,7Fh,0FFh
        db 11h,17h,05h,12h,14h,19h,15h,09h,0Fh,10h,1Bh,1Dh,0Ah,0FFh
        db 01h,13h,04h,06h,07h,08h,0Ah,0Bh,0Ch,0FFh,0FFh,0FFh,0FFh,1Ch
        db 1Ah,18h,03h,16h,02h,0Eh,0Dh,0FFh,0FFh,0FFh,0FFh,0FFh,0FFh,' '
pad_tbl:
        db '789-456+1230.'
ctrl_pad_tbl:
        db 77h,0,84h,0,73h,0,74h,0,75h,0,76h,0,0

; INT 16h: 0 waits for a key, 1 looks for one, 2 the shift keys, 5 puts one in; 10h to 12h the same.
int16:  sti
        push bx
        push ds
        mov bx,BDA
        mov ds,bx
        cmp ah,10h
        jb .k0
        sub ah,10h
.k0:    test ah,ah
        jz .read
        cmp ah,1
        je .peek
        cmp ah,2
        je .shift
        cmp ah,5
        je .store
        jmp .ret
.read:  cli
        mov bx,[BUFHEAD]
        cmp bx,[BUFTAIL]
        jne .r1
        sti
        hlt
        jmp .read
.r1:    mov ax,[bx]
        add bx,2
        cmp bx,[BUFEND]
        jb .r2
        mov bx,[BUFSTART]
.r2:    mov [BUFHEAD],bx
        sti
        jmp .ret
.peek:  cli
        mov bx,[BUFHEAD]
        mov ax,[bx]
        cmp bx,[BUFTAIL]
        sti
        pop ds
        pop bx
        retf 2
.shift: mov al,[KBFLAG]
        jmp .ret
.store: push ax
        mov ax,cx
        call put_key
        pop ax
        xor al,al
.ret:   pop ds
        pop bx
        iret

; ---------------------------------------------------------------------------------------------------------------
; INT 13h: the floppy disks, through the 765 and DMA channel 2. A hard disk ROM takes the calls for 80h and up
; before these see them.

int13:  sti
        cmp dl,80h
        jb .floppy
        mov ah,01h
        stc
        retf 2
.floppy:
        push bx
        push cx
        push dx
        push si
        push di
        push bp
        push ds
        push es
        mov bp,sp
        sub sp,8
        mov si,BDA
        mov ds,si
        cmp ah,0
        je .reset
        cmp ah,1
        je .status
        cmp ah,2
        je .rw
        cmp ah,3
        je .rw
        cmp ah,4
        je .rw
        cmp ah,5
        je .rw
        cmp ah,8
        je .params
        cmp ah,15h
        je .type
        cmp ah,16h
        je .changed
        cmp ah,17h
        je .ok
        cmp ah,18h
        je .settype
        mov ah,01h
        jmp .fail
.reset: call fd_reset
        mov ah,[DSKST]
        test ah,ah
        jnz .fail
        jmp .done
.status:
        mov al,[DSKST]
        mov ah,al
        jmp .done2
.rw:    call fd_rw
        test ah,ah
        jnz .fail
        jmp .done2
.params:
        call fd_drives
        cmp dl,al
        jae .noparams
        mov dl,al
        mov bx,0004h
        mov cx,4F12h
        mov dh,1
        mov di,disk_params
        push cs
        pop es
        mov [bp+0],es           ; ES and DI back to the caller
        mov [bp+6],di
        mov [bp+14],bx
        mov [bp+12],cx
        mov [bp+10],dx
        xor ax,ax
        jmp .done2
.noparams:
        xor ax,ax
        mov [bp+12],ax
        mov [bp+10],ax
        mov ah,01h
        jmp .fail
.type:  call fd_drives
        cmp dl,al
        mov ah,0
        jae .done2
        mov ah,01h              ; a floppy drive without the change line
        jmp .done2
.changed:
        mov ah,06h
        jmp .fail
.settype:
        mov di,disk_params
        push cs
        pop es
        mov [bp+0],es
        mov [bp+6],di
.ok:    xor ah,ah
        jmp .done2
.done:  xor ah,ah
.done2: mov [DSKST],ah
        mov sp,bp
        pop es
        pop ds
        pop bp
        pop di
        pop si
        pop dx
        pop cx
        pop bx
        clc
        retf 2
.fail:  mov [DSKST],ah
        mov sp,bp
        pop es
        pop ds
        pop bp
        pop di
        pop si
        pop dx
        pop cx
        pop bx
        stc
        retf 2

; The number of floppy drives, from the equipment word, in AL.
fd_drives:
        mov al,[EQUIP]
        test al,1
        jz .none
        mov cl,6
        shr al,cl
        inc al
        ret
.none:  xor al,al
        ret

; Resets the controller: reset, the four interrupts it gives after, and SPECIFY. [DSKST] says how it went.
fd_reset:
        push ax
        push cx
        push dx
        cli
        mov byte [DSKST],0
        and byte [SEEKST],0F0h  ; every drive to be recalibrated
        mov al,[MOTORST]
        mov cl,4
        shl al,cl
        or al,08h
        mov dx,3F2h
        out dx,al
        or al,04h
        out dx,al
        sti
        call fd_wait_int
        jc .bad
        mov cx,4
.sense: push cx
        call fd_sense
        pop cx
        loop .sense
        mov al,03h
        call fd_out
        mov al,[cs:disk_params]
        call fd_out
        mov al,[cs:disk_params+1]
        call fd_out
        jmp .x
.bad:   mov byte [DSKST],20h
.x:     pop dx
        pop cx
        pop ax
        ret

; Waits for the controller's interrupt, which INT 0Eh marks in SEEKST's top bit: CF set if a second goes by
; without one.
fd_wait_int:
        push ax
        push cx
        mov cx,[TIMERLO]
.w:     cli
        test byte [SEEKST],80h
        jnz .ok
        sti
        hlt
        mov ax,[TIMERLO]
        sub ax,cx
        cmp ax,19
        jb .w
        pop cx
        pop ax
        stc
        ret
.ok:    and byte [SEEKST],7Fh
        sti
        pop cx
        pop ax
        clc
        ret

; A byte to the controller, when it asks for one: CF set if it doesn't.
fd_out: push dx
        push cx
        push ax
        mov dx,3F4h
        xor cx,cx
.o:     in al,dx
        and al,0C0h
        cmp al,80h
        je .go
        loop .o
        pop ax
        stc
        jmp .x
.go:    pop ax
        inc dx
        out dx,al
        clc
.x:     pop cx
        pop dx
        ret

; A byte from the controller, into AL: CF set if it hasn't one.
fd_in:  push dx
        push cx
        mov dx,3F4h
        xor cx,cx
.i:     in al,dx
        and al,0C0h
        cmp al,0C0h
        je .go
        loop .i
        stc
        jmp .x
.go:    inc dx
        in al,dx
        clc
.x:     pop cx
        pop dx
        ret

; SENSE INTERRUPT STATUS: ST0 in AL, the cylinder in AH.
fd_sense:
        mov al,08h
        call fd_out
        call fd_in
        mov ah,al
        call fd_in
        xchg al,ah
        ret

; The result bytes into NECST, up to seven.
fd_results:
        push cx
        push dx
        push di
        mov di,NECST
        mov cx,7
.r:     mov dx,3F4h
        push cx
        xor cx,cx
.w:     in al,dx
        test al,80h
        jnz .rq
        loop .w
        pop cx
        stc
        jmp .x
.rq:    pop cx
        test al,40h
        jz .end
        inc dx
        in al,dx
        mov [di],al
        inc di
        loop .r
.end:   clc
.x:     pop di
        pop dx
        pop cx
        ret

; The drive's motor on and selected (DL the drive), with time for it to stay on.
fd_motor:
        push ax
        push cx
        push dx
        mov byte [MOTORCNT],0FFh
        mov cl,dl
        mov al,1
        shl al,cl
        or [MOTORST],al
        mov al,[MOTORST]
        mov cl,4
        shl al,cl
        or al,0Ch
        or al,dl
        mov dx,3F2h
        out dx,al
        pop dx
        pop cx
        pop ax
        ret

; Seeks drive DL, head DH, to cylinder CH, recalibrating it first if it hasn't been. AH the error, 0 if none.
fd_seek:
        push cx
        push dx
        mov al,1
        mov cl,dl
        shl al,cl
        test [SEEKST],al
        jnz .cal
        push ax
        mov si,2
.recal: mov al,07h
        call fd_out
        mov al,dl
        call fd_out
        call fd_wait_int
        jc .tout
        call fd_sense
        test al,10h             ; it stopped before track 0: once more
        jz .recok
        dec si
        jnz .recal
        pop ax
        mov ah,40h
        jmp .x
.tout:  pop ax
        mov ah,80h
        jmp .x
.recok: pop ax
        or [SEEKST],al
.cal:   pop dx
        pop cx
        push cx
        push dx
        mov al,0Fh
        call fd_out
        mov al,dh
        and al,1
        shl al,1
        shl al,1
        or al,dl
        call fd_out
        mov al,ch
        call fd_out
        call fd_wait_int
        mov ah,80h
        jc .x
        call fd_sense
        mov ah,40h
        test al,0C0h
        jnz .x
        xor ah,ah
.x:     pop dx
        pop cx
        ret

; DMA channel 2 for a transfer: AL the mode, ES:BX the buffer, SI the bytes. CF set (AH 09h) if it would cross a
; 64K boundary.
fd_dma: push cx
        push dx
        cli
        out 0Ch,al
        out 0Bh,al
        mov ax,es
        mov cl,4
        rol ax,cl
        mov ch,al
        and al,0F0h
        add ax,bx
        adc ch,0
        and ch,0Fh
        out 04h,al
        mov dx,ax
        mov al,ah
        out 04h,al
        mov al,ch
        out 81h,al
        mov ax,si
        dec ax
        out 05h,al
        mov al,ah
        out 05h,al
        sti
        add dx,ax
        jc .cross
        mov al,2
        out 0Ah,al
        pop dx
        pop cx
        clc
        ret
.cross: mov ah,09h
        pop dx
        pop cx
        stc
        ret

; Read (2), write (3), verify (4) or format (5): AH, with AL sectors, CH cylinder, CL sector, DH head, DL drive,
; ES:BX the buffer. AH comes back the error, AL the sectors moved.
fd_rw:  mov [bp-2],ax           ; in INT 13h's frame: the call and its operands
        mov [bp-4],cx
        push ax
        call fd_drives
        cmp dl,al
        pop ax
        jb .drive
        mov ax,8000h
        jmp .out
.drive: mov byte [bp-6],3       ; tries
.again: mov ax,[bp-2]
        mov cx,[bp-4]
        call fd_motor
        ; The data rate the drive last read at.
        mov bl,dl
        xor bh,bh
        mov al,[FDRATE+bx]
        push dx
        mov dx,3F7h
        out dx,al
        pop dx
        mov bx,[bp+14]          ; the caller's BX
        call fd_seek
        test ah,ah
        jz .far5
        jmp .err
.far5:
        ; The DMA: what way, and how much.
        mov ax,[bp-2]
        xor ah,ah
        mov si,ax
        mov cl,9
        shl si,cl
        mov al,46h
        cmp byte [bp-1],3
        jne .d1
        mov al,4Ah
.d1:    cmp byte [bp-1],4
        jne .d2
        mov al,42h
.d2:    cmp byte [bp-1],5
        jne .d3
        mov al,4Ah
        mov ax,[bp-2]
        xor ah,ah
        shl ax,1
        shl ax,1
        mov si,ax
        mov al,4Ah
.d3:    call fd_dma
        jnc .far4
        jmp .err
.far4:
        mov cx,[bp-4]
        cmp byte [bp-1],5
        je .format
        mov al,0E6h             ; read: multi-track, MFM, skip deleted
        cmp byte [bp-1],3
        jne .c1
        mov al,0C5h             ; write
.c1:    call fd_out
        mov al,dh
        and al,1
        shl al,1
        shl al,1
        or al,dl
        call fd_out
        mov al,ch
        call fd_out
        mov al,dh
        call fd_out
        mov al,cl
        and al,3Fh
        call fd_out
        mov al,[cs:disk_params+3]
        call fd_out
        ; The last sector: the track's, or the last asked for if that's further.
        mov al,cl
        and al,3Fh
        add al,[bp-2]
        dec al
        cmp al,[cs:disk_params+4]
        jae .c2
        mov al,[cs:disk_params+4]
.c2:    call fd_out
        mov al,[cs:disk_params+5]
        call fd_out
        mov al,[cs:disk_params+6]
        call fd_out
        jmp .wait
.format:
        mov al,4Dh
        call fd_out
        mov al,dh
        and al,1
        shl al,1
        shl al,1
        or al,dl
        call fd_out
        mov al,[cs:disk_params+3]
        call fd_out
        mov al,[bp-2]
        call fd_out
        mov al,[cs:disk_params+7]
        call fd_out
        mov al,[cs:disk_params+8]
        call fd_out
.wait:  call fd_wait_int
        jc .timeout
        call fd_results
        mov ah,20h
        jc .err
        mov al,[NECST]
        test al,0C0h
        jz .good
        mov al,[NECST+1]
        mov ah,04h
        test al,80h
        jnz .err
        mov ah,10h
        test al,20h
        jnz .err
        mov ah,08h
        test al,10h
        jnz .err
        mov ah,04h
        test al,04h
        jnz .err
        mov ah,03h
        test al,02h
        jnz .err
        mov ah,02h
        test al,01h
        jnz .err
        mov ah,20h
        jmp .err
.timeout:
        mov ah,80h
        call fd_reset
        jmp .fail
.err:   cmp ah,03h
        je .fail
        cmp ah,09h
        je .fail
        push ax
        call fd_reset
        ; No address marks found may be the wrong data rate: another next time (250K, 500K, 300K, round again).
        ; Anything else is tried again at the same rate.
        cmp ah,02h
        jne .same
        mov bl,dl
        xor bh,bh
        mov al,[FDRATE+bx]
        and al,3
        push bx
        mov bl,al
        mov al,[cs:next_rate+bx]
        pop bx
        mov [FDRATE+bx],al
.same:  pop ax
        dec byte [bp-6]
        jz .fail
        jmp .again
.fail:  xor al,al
        jmp .out
.good:  mov ax,[bp-2]
        xor ah,ah
.out:   mov byte [MOTORCNT],37
        ret

next_rate:
        db 1,2,0,2

; INT 0Eh: the floppy controller's interrupt.
int0e:  push ax
        push ds
        mov ax,BDA
        mov ds,ax
        or byte [SEEKST],80h
        mov al,20h
        out 20h,al
        pop ds
        pop ax
        iret

; ---------------------------------------------------------------------------------------------------------------
; INT 10h: the display: CGA's modes 0 to 6 and MDA's 7 (Hercules' text is MDA's), and on the PCjr and Tandy 8 (160x200
; in 16 colours), 9 (320x200 in 16) and 0Ah (640x200 in 4), with the PCjr's palette and page calls.

int10:  sti
        cld
        push es
        push ds
        push bp
        push di
        push si
        push dx
        push cx
        push bx
        push ax
        mov bp,sp
        mov si,BDA
        mov ds,si
        cmp ah,14h
        jae v_ret
        mov si,ax
        mov al,ah
        xor ah,ah
        shl ax,1
        xchg si,ax
        jmp [cs:si+v_table]

v_table:
        dw v_setmode, v_curtype, v_setcur, v_getcur, v_pen, v_page, v_scroll, v_scroll
        dw v_readchar, v_writeca, v_writec, v_palette, v_wpixel, v_rpixel, v_tty, v_getmode
        dw v_jrpal, v_ret, v_ret, v_string

v_ret:  pop ax
        pop bx
        pop cx
        pop dx
        pop si
        pop di
        pop bp
        pop ds
        pop es
        iret

; ES to the display's memory.
vseg:   push ax
        mov ax,0B800h
        cmp byte [VMODE],7
        jne .c
        mov ah,0B0h
.c:     mov es,ax
        pop ax
        ret

; CF set in a graphics mode (4, 5, 6, and 8 to 0Ah).
is_graphics:
        cmp byte [VMODE],4
        jb .no
        cmp byte [VMODE],7
        je .no
        stc
        ret
.no:    clc
        ret

; CRTC register AH set to AL.
vcrt:   push dx
        mov dx,[CRTPORT]
        xchg al,ah
        out dx,al
        inc dx
        xchg al,ah
        out dx,al
        pop dx
        ret

; The hardware cursor to page VPAGE's cursor.
hw_cursor:
        push ax
        push bx
        push dx
        mov bl,[VPAGE]
        xor bh,bh
        shl bx,1
        mov dx,[CURPOS+bx]
        call cell_offset
        mov bx,[VSTART]
        shr bx,1
        add ax,bx
        mov bx,ax
        mov ah,14
        mov al,bh
        call vcrt
        mov ah,15
        mov al,bl
        call vcrt
        pop dx
        pop bx
        pop ax
        ret

; The character cell at row DH, column DL, counted in cells: AX.
cell_offset:
        push dx
        mov al,dh
        mul byte [VCOLS]
        pop dx
        push dx
        xor dh,dh
        add ax,dx
        pop dx
        ret

; The start of page BH, in bytes: AX.
page_start:
        push dx
        mov al,bh
        xor ah,ah
        mul word [VPAGESZ]
        pop dx
        ret

; AH 0: a mode, AL (bit 7: the memory isn't cleared).
v_setmode:
        and al,7Fh
        test byte [cs:features],6
        jz .pc
        jmp jr_setmode
.pc:
        mov ah,[EQUIP]
        and ah,30h
        mov dx,3D4h
        cmp ah,30h
        jne .cga
        mov al,7
        mov dx,3B4h
        jmp .set
.cga:   cmp al,7
        jb .far3
        jmp v_ret
.far3:
.set:   mov [VMODE],al
        mov [CRTPORT],dx
        mov bl,al
        xor bh,bh
        mov al,[cs:mode_regs+bx]
        mov [CRTMODE],al
        mov al,[cs:mode_cols+bx]
        xor ah,ah
        mov [VCOLS],ax
        mov byte [VROWS],24
        mov byte [VCHARH],8
        mov bl,[cs:crt_index+bx]
        mov si,bx
        shl si,1
        mov ax,[cs:page_lens+si]
        mov [VPAGESZ],ax
        mov cl,4
        shl bx,cl
        add bx,video_params
        add dx,4
        mov al,[CRTMODE]
        and al,0F7h
        out dx,al
        sub dx,4
        mov cx,16
        xor ah,ah
.crt:   mov al,ah
        out dx,al
        inc dx
        mov al,[cs:bx]
        out dx,al
        dec dx
        inc bx
        inc ah
        loop .crt
        cmp dx,3D4h
        jne .planes
        ; The PC1512's planes back to all written and the first read (nothing on other CGAs).
        push dx
        mov dx,3DDh
        mov al,0Fh
        out dx,al
        inc dx
        xor al,al
        out dx,al
        pop dx
        jmp .clear
.planes:
        ; A Hercules card back to text only.
        push dx
        mov dx,3BFh
        xor al,al
        out dx,al
        pop dx
.clear: call vseg
        test byte [bp+0],80h
        jnz .noclear
        xor di,di
        mov cx,2000h
        cmp byte [VMODE],7
        jne .c1
        mov cx,0800h
.c1:    mov ax,0720h
        call is_graphics
        jnc .c2
        xor ax,ax
.c2:    rep stosw
.noclear:
        xor ax,ax
        mov [VSTART],ax
        mov [VPAGE],al
        mov di,CURPOS
        push ds
        pop es
        mov cx,8
        rep stosw
        mov word [CURTYPE],0607h
        cmp byte [VMODE],7
        jne .ct
        mov word [CURTYPE],0B0Ch
.ct:    add dx,4
        mov al,[CRTMODE]
        out dx,al
        inc dx
        mov al,30h
        cmp byte [VMODE],6
        jne .p
        mov al,3Fh
.p:     mov [CRTPAL],al
        out dx,al
        jmp v_ret

; AH 1: the cursor's lines, CH to CL.
v_curtype:
        mov [CURTYPE],cx
        mov ah,10
        mov al,ch
        call vcrt
        mov ah,11
        mov al,cl
        call vcrt
        jmp v_ret

; AH 2: page BH's cursor to row DH, column DL.
v_setcur:
        call set_cursor
        jmp v_ret

set_cursor:
        push bx
        mov bl,bh
        xor bh,bh
        cmp bl,8
        jae .x
        shl bx,1
        mov [CURPOS+bx],dx
        shr bx,1
        cmp bl,[VPAGE]
        jne .x
        call hw_cursor
.x:     pop bx
        ret

; AH 3: page BH's cursor: DX, and its lines in CX.
v_getcur:
        call get_cursor
        mov [bp+6],dx
        mov ax,[CURTYPE]
        mov [bp+4],ax
        jmp v_ret

get_cursor:
        push bx
        mov bl,bh
        and bx,7
        shl bx,1
        mov dx,[CURPOS+bx]
        pop bx
        ret

; AH 4: no light pen.
v_pen:  mov byte [bp+1],0
        jmp v_ret

; AH 5: the page shown, AL.
v_page: test al,80h
        jz .show
        test byte [cs:features],6
        jz .none
        jmp jr_pages
.none:  jmp v_ret
.show:  mov [VPAGE],al
        mov bh,al
        call page_start
        mov [VSTART],ax
        shr ax,1
        mov bx,ax
        mov ah,12
        mov al,bh
        call vcrt
        mov ah,13
        mov al,bl
        call vcrt
        call hw_cursor
        jmp v_ret

; AH 6 and 7: the window from CH,CL to DH,DL scrolled up or down AL lines (0: cleared), the new lines in BH.
v_scroll:
        call scroll
        jmp v_ret

; Scroll with the registers as INT 10h has them, AH 6 up or 7 down.
scroll: push ax
        push bx
        push cx
        push dx
        push si
        push di
        push bp
        mov bp,sp
        sub sp,10
        cmp dl,[VCOLS]
        jb .w
        mov dl,[VCOLS]
        dec dl
.w:     cmp dh,24
        jbe .h
        mov dh,24
.h:     cmp cl,dl
        jbe .far2
        jmp .x
.far2:
        cmp ch,dh
        jbe .far1
        jmp .x
.far1:
        mov [bp-2],cx           ; top left
        mov [bp-4],dx           ; bottom right
        mov [bp-6],bh           ; fill
        mov [bp-5],ah           ; which way
        mov bl,dl
        sub bl,cl
        inc bl
        xor bh,bh
        mov [bp-8],bx           ; width
        mov bl,dh
        sub bl,ch
        inc bl
        mov [bp-10],bx          ; height
        test al,al
        jz .all
        cmp al,bl
        jb .n
.all:   mov al,bl
.n:     xor ah,ah
        mov si,ax               ; lines to move by
        call vseg
        mov cx,[bp-10]
        sub cx,si               ; rows moved
        cmp byte [bp-5],6
        jne .down
        mov dl,[bp-1]           ; destination row: the top
        jcxz .fillup
.up:    mov al,dl
        xor ah,ah
        add ax,si
        mov ah,al               ; source row
        mov al,dl               ; destination row
        call row_copy
        inc dl
        loop .up
.fillup:
        mov cx,si
.fu:    mov al,dl
        call row_fill
        inc dl
        loop .fu
        jmp .x
.down:  mov dl,[bp-3]           ; destination row: the bottom
        jcxz .filldown
.dn:    mov al,dl
        xor ah,ah
        sub ax,si
        mov ah,al
        mov al,dl
        call row_copy
        dec dl
        loop .dn
.filldown:
        mov cx,si
.fd:    mov al,dl
        call row_fill
        dec dl
        loop .fd
.x:     mov sp,bp
        pop bp
        pop di
        pop si
        pop dx
        pop cx
        pop bx
        pop ax
        ret

; In the scroll's frame: copies the window's part of row AH to row AL.
row_copy:
        cmp byte [VMODE],8
        jb .pc
        jmp jr_row_copy
.pc:
        push ax
        push bx
        push cx
        push dx
        push si
        push di
        push ds
        mov bl,ah
        call row_addr           ; destination
        mov di,si
        mov al,bl
        call row_addr           ; source
        call is_graphics
        jc .g
        mov cx,[bp-8]
        mov ax,es
        mov ds,ax
        rep movsw
        jmp .x
.g:     ; four lines in each half, each the window's width in bytes
        mov dx,[bp-8]
        cmp byte [VMODE],6
        je .g1
        shl dx,1
.g1:    mov bx,8
        mov ax,es
        mov ds,ax
.gl:    mov cx,dx
        push si
        push di
        rep movsb
        pop di
        pop si
        dec bx
        jz .x
        test bl,1
        jnz .odd
        sub si,2000h-80
        sub di,2000h-80
        jmp .gl
.odd:   add si,2000h
        add di,2000h
        jmp .gl
.x:     pop ds
        pop di
        pop si
        pop dx
        pop cx
        pop bx
        pop ax
        ret

; In the scroll's frame: fills the window's part of row AL.
row_fill:
        cmp byte [VMODE],8
        jb .pc
        jmp jr_row_fill
.pc:
        push ax
        push bx
        push cx
        push dx
        push si
        push di
        call row_addr
        mov di,si
        call is_graphics
        jc .g
        mov cx,[bp-8]
        mov ah,[bp-6]
        mov al,' '
        rep stosw
        jmp .x
.g:     mov dx,[bp-8]
        cmp byte [VMODE],6
        je .g1
        shl dx,1
.g1:    mov bx,8
        mov al,[bp-6]
.gl:    mov cx,dx
        push di
        rep stosb
        pop di
        dec bx
        jz .x
        test bl,1
        jnz .odd
        sub di,2000h-80
        jmp .gl
.odd:   add di,2000h
        jmp .gl
.x:     pop di
        pop si
        pop dx
        pop cx
        pop bx
        pop ax
        ret

; The address of row AL at the window's left (from the scroll's frame), in SI.
row_addr:
        push ax
        push dx
        call is_graphics
        jc .g
        mul byte [VCOLS]
        mov dl,[bp-2]
        xor dh,dh
        add ax,dx
        shl ax,1
        add ax,[VSTART]
        mov si,ax
        jmp .x
.g:     xor ah,ah
        mov dx,320
        mul dx
        mov dl,[bp-2]
        xor dh,dh
        cmp byte [VMODE],6
        je .g1
        shl dx,1
.g1:    add ax,dx
        mov si,ax
.x:     pop dx
        pop ax
        ret

; AH 8: the character and attribute at page BH's cursor.
v_readchar:
        call vseg
        call get_cursor
        call is_graphics
        jc .g
        call cell_offset
        shl ax,1
        mov si,ax
        call page_start
        add si,ax
        mov ax,[es:si]
        mov [bp+0],ax
        jmp v_ret
.g:     cmp byte [VMODE],8
        jb .cga
        call jr_read_char
        jmp .got
.cga:   call graphics_read_char
.got:
        xor ah,ah
        mov [bp+0],ax
        jmp v_ret

; AH 9: character AL, attribute (or colour) BL, CX times at page BH's cursor. AH 0Ah: the character only.
v_writeca:
        mov ah,1
        call write_chars
        jmp v_ret
v_writec:
        xor ah,ah
        call write_chars
        jmp v_ret

; Character AL, BL its attribute (written if AH is 1) or colour, CX times, at page BH's cursor.
write_chars:
        push ax
        push bx
        push cx
        push dx
        push di
        call vseg
        call get_cursor
        jcxz .x
        call is_graphics
        jc .g
        push ax
        call cell_offset
        shl ax,1
        mov di,ax
        call page_start
        add di,ax
        pop ax
        test ah,ah
        jz .conly
        mov ah,bl
        rep stosw
        jmp .x
.conly: stosb
        inc di
        loop .conly
        jmp .x
.g:     call graphics_char
        inc dl
        cmp dl,[VCOLS]
        jae .x
        loop .g
.x:     pop di
        pop dx
        pop cx
        pop bx
        pop ax
        ret

; Draws character AL in colour BL (bit 7: exclusive-or) at row DH, column DL of a graphics mode. ES the display.
graphics_char:
        cmp byte [VMODE],8
        jb .pc
        jmp jr_char
.pc:
        push ax
        push bx
        push cx
        push dx
        push si
        push di
        push ds
        mov ch,[VMODE]
        push dx
        xor ah,ah
        mov si,ax
        shl si,1
        shl si,1
        shl si,1
        cmp al,80h
        jae .hi
        add si,font_lo
        push cs
        pop ds
        jmp .addr
.hi:    sub si,400h
        xor ax,ax
        mov ds,ax
        add si,[7Ch]
        mov ds,[7Eh]
.addr:  pop dx
        mov al,dh
        xor ah,ah
        push dx
        mov di,320
        mul di
        pop dx
        mov di,ax
        xor dh,dh
        cmp ch,6
        je .mono
        shl dx,1
        add di,dx
        mov dh,bl
        and dh,3
        mov cx,8
.c:     mov al,[si]
        inc si
        call expand
        test bl,80h
        jz .cs
        xor [es:di],ax
        jmp .cn
.cs:    mov [es:di],ax
.cn:    call next_line
        loop .c
        jmp .x
.mono:  add di,dx
        mov cx,8
.m:     mov al,[si]
        inc si
        test bl,80h
        jz .ms
        xor [es:di],al
        jmp .mn
.ms:    mov [es:di],al
.mn:    call next_line
        loop .m
.x:     pop ds
        pop di
        pop si
        pop dx
        pop cx
        pop bx
        pop ax
        ret

; DI from a scan line to the next, the halves taking turns: CX says which line this was (8 the first).
next_line:
        test cl,1
        jnz .back
        add di,2000h
        ret
.back:  sub di,2000h-80
        ret

; A font line in AL to two bits a dot in colour DH: AX, its first byte in AL.
expand: push cx
        push dx
        mov dl,al
        xor ax,ax
        mov cx,8
.e:     shl ax,1
        shl ax,1
        shl dl,1
        jnc .z
        or al,dh
.z:     loop .e
        xchg al,ah
        pop dx
        pop cx
        ret

; The character at row DH, column DL of a graphics mode, matched against the font: AL (0 if none matches).
graphics_read_char:
        push bx
        push cx
        push dx
        push si
        push di
        push ds
        push es
        sub sp,8
        mov bx,sp
        mov ch,[VMODE]
        mov al,dh
        xor ah,ah
        push dx
        mov di,320
        mul di
        pop dx
        mov di,ax
        xor dh,dh
        cmp ch,6
        je .m
        shl dx,1
.m:     add di,dx
        mov cl,8
.l:     mov al,[es:di]
        cmp ch,6
        je .s
        ; two bits a dot to one: a dot that isn't the background is set
        mov ah,[es:di+1]
        xchg al,ah
        push cx
        mov cx,8
        xor dl,dl
.b:     shl dl,1
        test ax,0C000h
        jz .bz
        or dl,1
.bz:    shl ax,1
        shl ax,1
        loop .b
        pop cx
        mov al,dl
.s:     mov [ss:bx],al
        inc bx
        push cx
        call next_line
        pop cx
        dec cl
        jnz .l
        ; compare with each character
        push ss
        pop ds
        push cs
        pop es
        mov di,font_lo
        xor dx,dx
.f:     mov si,sp
        mov cx,8
        push di
        repe cmpsb
        pop di
        je .found
        add di,8
        inc dl
        cmp dl,128
        jne .f2
        xor ax,ax
        mov es,ax
        mov di,[es:7Ch]
        mov es,[es:7Eh]
.f2:    test dl,dl
        jnz .f
        xor al,al
        jmp .x
.found: mov al,dl
.x:     add sp,8
        pop es
        pop ds
        pop di
        pop si
        pop dx
        pop cx
        pop bx
        ret

; AH 0Bh: BH 0 the background (or border) colour BL; BH 1 the palette BL.
v_palette:
        test byte [cs:features],6
        jz .pc
        jmp jr_palette
.pc:
        mov al,[CRTPAL]
        test bh,bh
        jnz .pal
        and al,0E0h
        and bl,1Fh
        or al,bl
        jmp .set
.pal:   and al,0DFh
        test bl,1
        jz .set
        or al,20h
.set:   mov [CRTPAL],al
        mov dx,[CRTPORT]
        add dx,5
        out dx,al
        jmp v_ret

; Where the dot at column CX, row DX is in a graphics mode: ES:DI, its bits' shift in CL, the mask (unshifted) in AH.
pixel_addr:
        call vseg
        mov ax,dx
        shr ax,1
        mov di,80
        push dx
        mul di
        pop dx
        mov di,ax
        test dl,1
        jz .e
        add di,2000h
.e:     mov ax,cx
        cmp byte [VMODE],6
        je .m
        shr ax,1
        shr ax,1
        add di,ax
        and cl,3
        mov al,3
        sub al,cl
        shl al,1
        mov cl,al
        mov ah,3
        ret
.m:     mov cl,3
        shr ax,cl
        add di,ax
        mov cx,[bp+4]
        and cl,7
        mov al,7
        sub al,cl
        mov cl,al
        mov ah,1
        ret

; AH 0Ch: a dot of colour AL (bit 7: exclusive-or) at column CX, row DX.
v_wpixel:
        call is_graphics
        jnc .x
        cmp byte [VMODE],8
        jb .pc
        jmp jr_wpixel
.pc:    mov bl,al
        call pixel_addr
        mov al,bl
        and al,ah
        shl al,cl
        shl ah,cl
        test bl,80h
        jnz .xor
        not ah
        and [es:di],ah
        or [es:di],al
        jmp .x
.xor:   xor [es:di],al
.x:     jmp v_ret

; AH 0Dh: the dot at column CX, row DX.
v_rpixel:
        call is_graphics
        jnc .x
        cmp byte [VMODE],8
        jb .pc
        jmp jr_rpixel
.pc:
        call pixel_addr
        mov al,[es:di]
        shr al,cl
        and al,ah
        mov [bp+0],al
.x:     jmp v_ret

; AH 0Eh: AL written as a teletype would, on the page shown, in colour BL in a graphics mode.
v_tty:  call tty
        jmp v_ret

tty:    push ax
        push bx
        push cx
        push dx
        push si
        push di
        mov bh,[VPAGE]
        call get_cursor
        cmp al,7
        je .bell
        cmp al,8
        je .bs
        cmp al,0Dh
        je .cr
        cmp al,0Ah
        je .lf
        mov cx,1
        xor ah,ah
        call write_chars
        inc dl
        cmp dl,[VCOLS]
        jb .set
        xor dl,dl
.lf:    inc dh
        cmp dh,24
        jbe .set
        mov dh,24
        ; the screen up a line, the new one in the attribute where the cursor is
        call set_cursor
        xor bl,bl
        call is_graphics
        jc .gs
        call vseg
        push dx
        call cell_offset
        shl ax,1
        mov di,ax
        call page_start
        add di,ax
        mov bl,[es:di+1]
        pop dx
.gs:    mov bh,bl
        mov ax,0601h
        xor cx,cx
        push dx
        mov dh,24
        mov dl,[VCOLS]
        dec dl
        call scroll
        pop dx
        mov bh,[VPAGE]
        jmp .set
.bs:    test dl,dl
        jz .set
        dec dl
        jmp .set
.cr:    xor dl,dl
        jmp .set
.bell:  call beep
        jmp .x
.set:   call set_cursor
.x:     pop di
        pop si
        pop dx
        pop cx
        pop bx
        pop ax
        ret

; A short beep from the speaker.
beep:   push ax
        push cx
        push ds
        mov al,0B6h
        out 43h,al
        mov ax,0533h
        out 42h,al
        mov al,ah
        out 42h,al
        in al,61h
        push ax
        or al,03h
        out 61h,al
        mov ax,BDA
        mov ds,ax
        mov cx,[TIMERLO]
.w:     mov ax,[TIMERLO]
        sub ax,cx
        cmp ax,4
        jb .w
        pop ax
        out 61h,al
        pop ds
        pop cx
        pop ax
        ret

; AH 0Fh: the mode in AL, the columns in AH, the page in BH.
v_getmode:
        mov al,[VMODE]
        mov ah,[VCOLS]
        mov [bp+0],ax
        mov al,[VPAGE]
        mov [bp+3],al
        jmp v_ret

; AH 13h: the string at ES:BP, CX long, at row DH, column DL of page BH; AL bit 0 moves the cursor after it, bit 1
; says the string has an attribute after each character (else they're all BL).
v_string:
        sub sp,4
        mov [bp-2],ax           ; the call
        mov es,[bp+16]
        mov si,[bp+12]
        push dx
        call get_cursor
        mov [bp-4],dx           ; where the cursor was
        pop dx
        call set_cursor
        jcxz .end
.c:     mov al,[es:si]
        inc si
        test byte [bp-2],2
        jz .a
        mov bl,[es:si]
        inc si
.a:     cmp al,7
        je .ctl
        cmp al,8
        je .ctl
        cmp al,0Ah
        je .ctl
        cmp al,0Dh
        je .ctl
        push cx
        push es
        mov cx,1
        mov ah,1
        call write_chars
        pop es
        pop cx
        call get_cursor
        inc dl
        cmp dl,[VCOLS]
        jb .mv
        xor dl,dl
        inc dh
        cmp dh,25
        jb .mv
        mov dh,24
        call set_cursor
        push es
        mov al,0Ah
        call tty
        pop es
        jmp .nx
.mv:    call set_cursor
        jmp .nx
.ctl:   push es
        call tty
        pop es
.nx:    loop .c
.end:   test byte [bp-2],1
        jnz .keep
        mov dx,[bp-4]
        call set_cursor
.keep:  mov sp,bp
        jmp v_ret

crt_index:
        db 0,0,1,1,2,2,2,3

; ---------------------------------------------------------------------------------------------------------------
; The PCjr's and the Tandy 1000's screen. In the routines below CH is the mode, and a cell of characters is four bytes
; wide in modes 8 and 9 (two dots a byte) and two in mode 0Ah (eight dots' low bits, then their high bits).

; The gate array's register AH set to AL: through 3DAh alone on the PCjr, with the data at 3DEh on the Tandy.
jr_gate:
        push ax
        push dx
        mov dx,3DAh
        test byte [cs:features],2
        jz .tandy
        push ax
        in al,dx                ; the next write is an address
        pop ax
        xchg al,ah
        out dx,al
        xchg al,ah
        out dx,al
        in al,dx
        jmp .x
.tandy: xchg al,ah
        out dx,al
        mov dx,3DEh
        xchg al,ah
        out dx,al
.x:     pop dx
        pop ax
        ret

; AH 0 here: mode AL.
jr_setmode:
        cmp al,0Ah
        ja .no
        cmp al,7
        jne .do
.no:    jmp v_ret
.do:    mov [VMODE],al
        mov word [CRTPORT],3D4h
        mov bl,al
        xor bh,bh
        mov al,[cs:jr_cols+bx]
        xor ah,ah
        mov [VCOLS],ax
        mov byte [VROWS],24
        mov byte [VCHARH],8
        shl bx,1
        mov ax,[cs:jr_lens+bx]
        mov [VPAGESZ],ax
        shr bx,1
        mov al,[cs:jr_modes+bx]
        mov [CRTMODE],al
        ; The picture off while it changes.
        and al,0F7h
        mov dx,3D8h
        out dx,al
        test byte [cs:features],2
        jz .t1
        mov al,[cs:jr_reg0+bx]
        and al,0F7h
        xor ah,ah
        call jr_gate
        mov al,[cs:jr_masks+bx]
        mov ah,1
        call jr_gate
        mov al,[cs:jr_reg3+bx]
        jmp .t2
.t1:    mov ax,010Fh
        call jr_gate
        mov al,[cs:tandy_reg3+bx]
.t2:    mov ah,3
        call jr_gate
        mov ax,0200h            ; a black border
        call jr_gate
        ; The palette: each colour itself, or in the modes of two and four colours, the CGA's.
        mov cx,16
        mov ax,1000h
.pal:   call jr_gate
        inc ah
        inc al
        loop .pal
        call jr_four
        mov al,[cs:jr_pagereg+bx]
        mov [JRPAGE],al
        mov dx,3DFh
        out dx,al
        ; The 6845.
        push bx
        mov bl,[cs:jr_crt+bx]
        mov cl,4
        shl bx,cl
        add bx,jr_params
        mov dx,3D4h
        mov cx,16
        xor ah,ah
.crt:   mov al,ah
        out dx,al
        inc dx
        mov al,[cs:bx]
        out dx,al
        dec dx
        inc bx
        inc ah
        loop .crt
        pop bx
        test byte [bp+0],80h
        jnz .noclear
        push es
        call vseg
        xor di,di
        mov cx,2000h
        cmp bl,9
        jb .c1
        mov cx,4000h
.c1:    mov ax,0720h
        call is_graphics
        jnc .c2
        xor ax,ax
.c2:    rep stosw
        pop es
.noclear:
        xor ax,ax
        mov [VSTART],ax
        mov [VPAGE],al
        mov di,CURPOS
        push ds
        pop es
        mov cx,8
        rep stosw
        mov word [CURTYPE],0607h
        mov al,30h
        cmp bl,6
        jne .p
        mov al,3Fh
.p:     mov [CRTPAL],al
        mov dx,3D9h
        out dx,al
        mov al,[CRTMODE]
        dec dx
        out dx,al
        test byte [cs:features],2
        jz .done
        mov al,[cs:jr_reg0+bx]
        xor ah,ah
        call jr_gate
.done:  jmp v_ret

; The first palette registers for the modes of two and four colours: on the Tandy modes 4 to 6 go by the CGA's own
; colour register, so only 0Ah needs them.
jr_four:
        push ax
        mov ah,[VMODE]
        cmp ah,0Ah
        je .four
        test byte [cs:features],2
        jz .x
        cmp ah,4
        je .four
        cmp ah,5
        je .four
        cmp ah,6
        jne .x
        mov ax,110Fh
        call jr_gate
        jmp .x
.four:  mov ax,110Bh
        call jr_gate
        mov ax,120Dh
        call jr_gate
        mov ax,130Fh
        call jr_gate
.x:     pop ax
        ret

; AH 5 with AL 80h to 83h: the pages the processor sees (81h: BL) and the picture's from (82h: BH), or both (83h).
; They come back in BL and BH.
jr_pages:
        cmp al,83h
        ja .x
        mov ah,[JRPAGE]
        test al,1
        jz .nocpu
        and ah,0C7h
        push cx
        mov cl,3
        mov ch,bl
        and ch,7
        shl ch,cl
        or ah,ch
        pop cx
.nocpu: test al,2
        jz .nocrt
        and ah,0F8h
        and bh,7
        or ah,bh
.nocrt: mov [JRPAGE],ah
        mov al,ah
        mov dx,3DFh
        out dx,al
        mov bh,al
        and bh,7
        mov bl,al
        shr bl,1
        shr bl,1
        shr bl,1
        and bl,7
        mov [bp+2],bx
.x:     jmp v_ret

; AH 0Bh: the background or the palette, as on a CGA.
jr_palette:
        cmp byte [VMODE],8
        jae .gate
        test byte [cs:features],2
        jnz .gate
        jmp v_palette.pc        ; the Tandy's CGA colour register
.gate:  test bh,bh
        jnz .pal
        mov al,bl
        and al,0Fh
        mov ah,2
        call jr_gate
        call is_graphics
        jnc .x
        mov ah,10h
        call jr_gate
        jmp .x
.pal:   mov al,0Ah
        test bl,1
        jz .set
        inc al
.set:   cmp byte [VMODE],4
        je .four
        cmp byte [VMODE],5
        jne .x
.four:  mov ah,11h
.f:     call jr_gate
        add al,2
        inc ah
        cmp ah,14h
        jb .f
.x:     jmp v_ret

; AH 10h: AL 0 palette register BL to BH, 1 the border to BH, 2 all of them and the border from ES:DX.
v_jrpal:
        test byte [cs:features],6
        jz .x
        cmp al,1
        je .border
        ja .all
        mov ah,bl
        and ah,0Fh
        or ah,10h
        mov al,bh
        call jr_gate
        jmp .x
.border:
        mov ah,2
        mov al,bh
        call jr_gate
        jmp .x
.all:   cmp al,2
        jne .x
        mov si,dx
        mov ah,10h
        mov cx,16
.a:     mov al,[es:si]
        inc si
        call jr_gate
        inc ah
        loop .a
        mov al,[es:si]
        mov ah,2
        call jr_gate
.x:     jmp v_ret

; Where scan line AX of mode CH starts in the display's memory: DI.
jr_line:
        push ax
        push dx
        cmp ch,8
        jne .four
        xor di,di
        shr ax,1
        jnc .even
        mov di,2000h
.even:  mov dx,80
        mul dx
        jmp .x
.four:  mov di,ax
        and di,3
        ror di,1
        ror di,1
        ror di,1
        shr ax,1
        shr ax,1
        mov dx,160
        mul dx
.x:     add di,ax
        pop dx
        pop ax
        ret

; Cells in DX to bytes, in mode CH.
jr_cells:
        shl dx,1
        cmp ch,0Ah
        je .x
        shl dx,1
.x:     ret

; Character AL in colour BL (bit 7: exclusive-or) at row DH, column DL. ES the display.
jr_char:
        push ax
        push bx
        push cx
        push dx
        push si
        push di
        push bp
        push ds
        mov ch,[VMODE]
        push dx
        xor ah,ah
        mov si,ax
        shl si,1
        shl si,1
        shl si,1
        cmp al,80h
        jae .hi
        add si,font_lo
        push cs
        pop ds
        jmp .addr
.hi:    sub si,400h
        xor ax,ax
        mov ds,ax
        add si,[7Ch]
        mov ds,[7Eh]
.addr:  pop dx
        mov al,dh
        xor ah,ah
        shl ax,1
        shl ax,1
        shl ax,1
        mov bp,ax               ; the scan line
        xor dh,dh
        call jr_cells
        mov cl,8
.l:     mov ax,bp
        call jr_line
        add di,dx
        mov ah,[si]
        inc si
        cmp ch,0Ah
        je .two
        push cx
        mov cx,4
.b:     xor al,al
        mov bh,bl
        and bh,0Fh
        shl ah,1
        jnc .z1
        mov al,bh
        shl al,1
        shl al,1
        shl al,1
        shl al,1
.z1:    shl ah,1
        jnc .z2
        or al,bh
.z2:    call jr_put
        inc di
        loop .b
        pop cx
        jmp .n
.two:   xor al,al
        test bl,1
        jz .p1
        mov al,ah
.p1:    call jr_put
        inc di
        xor al,al
        test bl,2
        jz .p2
        mov al,ah
.p2:    call jr_put
.n:     inc bp
        dec cl
        jnz .l
        pop ds
        pop bp
        pop di
        pop si
        pop dx
        pop cx
        pop bx
        pop ax
        ret

; AL to ES:DI, or exclusive-or'd with it if BL's bit 7 is set.
jr_put: test bl,80h
        jnz .xor
        mov [es:di],al
        ret
.xor:   xor [es:di],al
        ret

; The character at row DH, column DL, matched against the font as shapes: AL (0 if none matches).
jr_read_char:
        push bx
        push cx
        push dx
        push si
        push di
        push bp
        push ds
        push es
        sub sp,8
        mov si,sp
        mov ch,[VMODE]
        mov al,dh
        xor ah,ah
        shl ax,1
        shl ax,1
        shl ax,1
        mov bp,ax
        xor dh,dh
        call jr_cells
        mov cl,8
.l:     mov ax,bp
        call jr_line
        add di,dx
        cmp ch,0Ah
        je .two
        push cx
        mov cx,4
        xor bl,bl
.b:     mov al,[es:di]
        inc di
        shl bl,1
        test al,0F0h
        jz .b1
        inc bl
.b1:    shl bl,1
        test al,0Fh
        jz .b2
        inc bl
.b2:    loop .b
        pop cx
        jmp .s
.two:   mov bl,[es:di]
        or bl,[es:di+1]
.s:     mov [ss:si],bl
        inc si
        inc bp
        dec cl
        jnz .l
        ; compare with each character
        push ss
        pop ds
        push cs
        pop es
        mov di,font_lo
        xor dx,dx
.f:     mov si,sp
        mov cx,8
        push di
        repe cmpsb
        pop di
        je .found
        add di,8
        inc dl
        cmp dl,128
        jne .f2
        xor ax,ax
        mov es,ax
        mov di,[es:7Ch]
        mov es,[es:7Eh]
.f2:    test dl,dl
        jnz .f
.found: mov al,dl
        add sp,8
        pop es
        pop ds
        pop bp
        pop di
        pop si
        pop dx
        pop cx
        pop bx
        ret

; In the scroll's frame (BP): copies the window's part of row AH to row AL.
jr_row_copy:
        push ax
        push bx
        push cx
        push dx
        push si
        push di
        mov bx,ax
        mov ch,[VMODE]
        xor cl,cl
.l:     mov al,bh
        call jr_window
        mov si,di
        mov al,bl
        call jr_window
        push cx
        push ds
        mov cx,dx
        push es
        pop ds
        rep movsb
        pop ds
        pop cx
        inc cl
        cmp cl,8
        jb .l
        pop di
        pop si
        pop dx
        pop cx
        pop bx
        pop ax
        ret

; In the scroll's frame: fills the window's part of row AL.
jr_row_fill:
        push ax
        push bx
        push cx
        push dx
        push di
        mov bl,al
        mov ch,[VMODE]
        xor cl,cl
.l:     mov al,bl
        call jr_window
        push cx
        mov cx,dx
        mov al,[bp-6]
        rep stosb
        pop cx
        inc cl
        cmp cl,8
        jb .l
        pop di
        pop dx
        pop cx
        pop bx
        pop ax
        ret

; In the scroll's frame: line CL of row AL at the window's left: DI, and the window's width in bytes: DX.
jr_window:
        push ax
        xor ah,ah
        shl ax,1
        shl ax,1
        shl ax,1
        add al,cl
        call jr_line
        mov dl,[bp-2]
        xor dh,dh
        call jr_cells
        add di,dx
        mov dx,[bp-8]
        call jr_cells
        pop ax
        ret

; The dot at column CX, row DX: its byte ES:DI, CH the mode, and the dot's bit (0Ah) or 0Fh or 0F0h in AH.
jr_dot: call vseg
        mov si,cx
        mov ch,[VMODE]
        mov ax,dx
        call jr_line
        mov ax,si
        cmp ch,0Ah
        je .two
        shr ax,1
        add di,ax
        mov ah,0F0h
        test si,1
        jz .x
        mov ah,0Fh
.x:     ret
.two:   mov cl,al
        and cl,7
        shr ax,1
        shr ax,1
        shr ax,1
        shl ax,1
        add di,ax
        mov ah,80h
        shr ah,cl
        ret

jr_wpixel:
        mov bl,al
        call jr_dot
        cmp ch,0Ah
        je .two
        mov al,bl
        and al,0Fh
        test ah,0F0h
        jz .low
        shl al,1
        shl al,1
        shl al,1
        shl al,1
.low:   test bl,80h
        jnz .xor
        not ah
        and [es:di],ah
.xor:   xor [es:di],al
        jmp v_ret
.two:   mov bh,2
.p:     xor al,al
        test bl,1
        jz .p1
        mov al,ah
.p1:    test bl,80h
        jnz .p2
        not ah
        and [es:di],ah
        not ah
.p2:    xor [es:di],al
        inc di
        mov al,bl
        shr bl,1
        and al,80h
        or bl,al
        dec bh
        jnz .p
        jmp v_ret

jr_rpixel:
        call jr_dot
        cmp ch,0Ah
        je .two
        mov al,[es:di]
        and al,ah
        test ah,0F0h
        jz .x
        shr al,1
        shr al,1
        shr al,1
        shr al,1
        jmp .x
.two:   xor al,al
        test [es:di],ah
        jz .t1
        inc al
.t1:    test [es:di+1],ah
        jz .x
        or al,2
.x:     mov [bp+0],al
        jmp v_ret

; For each mode from 0 to 0Ah: the columns, the page's length, the CGA's (and Tandy's) mode register, the PCjr's mode
; register, its palette mask and its second mode register, the Tandy's, the page register (which 16K the processor
; and the picture use, and how the lines lie), and which of the 6845's settings.
jr_cols:
        db 40,40,80,80,40,40,80,0,20,40,80
jr_lens:
        dw 0800h,0800h,1000h,1000h,4000h,4000h,4000h,0,4000h,8000h,8000h
jr_modes:
        db 2Ch,28h,2Dh,29h,2Ah,2Eh,1Eh,0,0Ah,0Bh,0Bh
jr_reg0:
        db 0Ch,08h,0Dh,09h,0Ah,0Eh,0Eh,0,1Ah,1Bh,0Bh
jr_masks:
        db 0Fh,0Fh,0Fh,0Fh,03h,03h,01h,0,0Fh,0Fh,03h
jr_reg3:
        db 02h,02h,02h,02h,00h,00h,08h,0,00h,00h,00h
tandy_reg3:
        db 00h,00h,00h,00h,00h,00h,00h,0,10h,10h,00h
jr_pagereg:
        db 3Fh,3Fh,3Fh,3Fh,7Fh,7Fh,7Fh,0,7Fh,0F6h,0F6h
jr_crt:
        db 0,0,1,1,2,2,2,0,2,3,3
jr_params:
        db 38h,28h,2Ch,06h,1Fh,06h,19h,1Ch,02h,07h,06h,07h,00h,00h,00h,00h
        db 71h,50h,5Ah,0Ch,1Fh,06h,19h,1Ch,02h,07h,06h,07h,00h,00h,00h,00h
        db 38h,28h,2Ch,06h,7Fh,06h,64h,70h,02h,01h,26h,07h,00h,00h,00h,00h
        db 71h,50h,5Ah,0Eh,3Fh,06h,32h,38h,02h,03h,26h,07h,00h,00h,00h,00h

; The byte programs know a Tandy 1000 by: 21h there, filled in by Limoniter.
        times 0C000h-($-$$) db 0FFh
tandy_id:
        db 0FFh

; The second half of the 8x8 font, for INT 1Fh: filled in by Limoniter.
        times 0D800h-($-$$) db 0FFh
font_hi:
        times 1024 db 0

; ---------------------------------------------------------------------------------------------------------------
; The fixed addresses.

        times 0E000h-($-$$) db 0FFh
        db 'Limoniter PC BIOS. Written for Limoniter; no IBM code.',0

        times 0E05Bh-($-$$) db 0FFh
reset:  jmp post

        times 0E2C3h-($-$$) db 0FFh
        jmp nmi_int

        times 0E6F2h-($-$$) db 0FFh
        jmp int19

        times 0E739h-($-$$) db 0FFh
        jmp int14

        times 0E82Eh-($-$$) db 0FFh
        jmp int16

        times 0E987h-($-$$) db 0FFh
        jmp int09

        times 0EC59h-($-$$) db 0FFh
        jmp int13

        times 0EF57h-($-$$) db 0FFh
        jmp int0e

        times 0EFC7h-($-$$) db 0FFh
; The floppy parameters (INT 1Eh): step rate and head unload, head load and DMA, motor off ticks, 512 bytes a
; sector, the track's last sector, the gap, the data length, the format gap, the format's fill, head settle ms,
; motor start eighths of a second.
disk_params:
        db 0DFh,02h,25h,02h,09h,2Ah,0FFh,50h,0F6h,0Fh,04h

        times 0EFD2h-($-$$) db 0FFh
        jmp int17

        times 0F045h-($-$$) db 0FFh
        jmp int10

        times 0F0A4h-($-$$) db 0FFh
; The 6845's registers for 40 and 80 columns, graphics and MDA (INT 1Dh), then each mode's page length, columns
; and mode register.
video_params:
        db 38h,28h,2Dh,0Ah,1Fh,06h,19h,1Ch,02h,07h,06h,07h,00h,00h,00h,00h
        db 71h,50h,5Ah,0Ah,1Fh,06h,19h,1Ch,02h,07h,06h,07h,00h,00h,00h,00h
        db 38h,28h,2Dh,0Ah,7Fh,06h,64h,70h,02h,01h,06h,07h,00h,00h,00h,00h
        db 61h,50h,52h,0Fh,19h,06h,19h,19h,02h,0Dh,0Bh,0Ch,00h,00h,00h,00h
page_lens:
        dw 0800h,1000h,4000h,1000h
mode_cols:
        db 40,40,80,80,40,40,80,80
mode_regs:
        db 2Ch,28h,2Dh,29h,2Ah,2Eh,1Eh,29h

        times 0F841h-($-$$) db 0FFh
        jmp int12

        times 0F84Dh-($-$$) db 0FFh
        jmp int11

        times 0F859h-($-$$) db 0FFh
        jmp int15

        times 0FA6Eh-($-$$) db 0FFh
; The first half of the 8x8 font: filled in by Limoniter.
font_lo:
        times 1024 db 0

        times 0FE6Eh-($-$$) db 0FFh
        jmp int1a

        times 0FEA5h-($-$$) db 0FFh
        jmp int08

        times 0FF53h-($-$$) db 0FFh
        iret
        jmp int05

        times 0FFE0h-($-$$) db 0FFh
; Bit 0: there's a clock chip at 70h (the PC1512 and PC1640); bit 1: a PCjr; bit 2: a Tandy 1000. Set by Limoniter.
features:
        db 0

        times 0FFF0h-($-$$) db 0FFh
        jmp 0F000h:0E05Bh
        db '12/23/26'
        times 0FFFEh-($-$$) db 0FFh
        db 0FEh
        db 0
