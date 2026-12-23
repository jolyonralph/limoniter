; Limoniter's hard disk ROM for the XT's fixed disk adapter (ports 320h to 323h, DMA channel 3), at C8000h.
;
; Written for Limoniter from the IBM XT Technical Reference's description of the adapter (its registers, the
; six-byte command block, the status and sense bytes) and of INT 13h for fixed disks; no IBM or Xebec code. The
; BIOS finds it in its scan of the option ROMs and calls it: it takes INT 13h for drives 80h and 81h (handing the
; floppies' calls on to the old INT 13h, kept at INT 40h), INT 19h to start from C: when there's no floppy, and
; points INT 41h and 46h at the drives' tables, which Limoniter fills in for the disks it's given.

        bits 16
        cpu 8086
        org 0

BDA     equ 40h
TIMERLO equ 6Ch
HDST    equ 74h
HDNUM   equ 75h

        db 55h,0AAh
        db 16                   ; 8K
        jmp init

        times 20h-($-$$) db 0
; Two drives' tables, as the AT's: cylinders (word), heads, two words unused here, the precompensation cylinder,
; a byte, the control byte, three bytes, the landing zone (word), sectors a track, a byte. Cylinders 0 for none.
hd_tables:
        times 32 db 0

init:   push ax
        push bx
        push ds
        xor ax,ax
        mov ds,ax
        cli
        mov ax,[13h*4]
        mov [40h*4],ax
        mov ax,[13h*4+2]
        mov [40h*4+2],ax
        mov word [13h*4],hd_int13
        mov [13h*4+2],cs
        mov word [19h*4],hd_int19
        mov [19h*4+2],cs
        mov word [41h*4],hd_tables
        mov [41h*4+2],cs
        mov word [46h*4],hd_tables+16
        mov [46h*4+2],cs
        sti
        mov ax,BDA
        mov ds,ax
        xor bl,bl
        cmp word [cs:hd_tables],0
        je .c1
        inc bl
        cmp word [cs:hd_tables+16],0
        je .c1
        inc bl
.c1:    mov [HDNUM],bl
        mov byte [HDST],0
        call hd_reset
        pop ds
        pop bx
        pop ax
        retf

; INT 19h: the floppy in A first, then the hard disk.
hd_int19:
        sti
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
        cmp ah,80h
        je .hard
        dec si
        jnz .try
.hard:  mov ax,0201h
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

; INT 13h for the hard disks; the floppies' calls go on to the BIOS's.
hd_int13:
        cmp dl,80h
        jae .mine
        int 40h
        retf 2
.mine:  sti
        push bx
        push cx
        push dx
        push si
        push di
        push bp
        push ds
        push es
        mov bp,sp
        sub sp,4
        mov [bp-2],ax
        mov si,BDA
        mov ds,si
        mov al,dl
        and al,7Fh
        cmp al,[HDNUM]
        jb .drive
        mov ah,01h
        cmp byte [bp-1],08h
        je .far8
        jmp .fail
.far8:
        xor ax,ax
        mov [bp+12],ax
        mov [bp+10],ax
        mov ah,07h
        jmp .fail
.drive: mov [bp-4],al           ; the drive, 0 or 1
        mov ah,[bp-1]
        cmp ah,00h
        je .reset
        cmp ah,01h
        je .status
        cmp ah,02h
        je .read
        cmp ah,03h
        je .write
        cmp ah,04h
        je .verify
        cmp ah,05h
        je .format
        cmp ah,08h
        jne .far7
        jmp .params
.far7:
        cmp ah,09h
        je .reset
        cmp ah,0Ch
        je .seek
        cmp ah,0Dh
        je .reset
        cmp ah,10h
        je .ready
        cmp ah,11h
        je .recal
        cmp ah,14h
        jne .far6
        jmp .ok
.far6:
        cmp ah,15h
        jne .far5
        jmp .type
.far5:
        mov ah,01h
        jmp .fail
.reset: call hd_reset
        jmp .result
.status:
        mov al,[HDST]
        mov ah,al
        jmp .done
.read:  mov al,47h
        mov bl,08h
        jmp .transfer
.write: mov al,4Bh
        mov bl,0Ah
.transfer:
        call hd_dma
        jnc .far4
        jmp .fail
.far4:
        mov dx,323h
        mov al,01h
        out dx,al
        call hd_block
        jmp .result
.verify:
        mov dx,323h
        xor al,al
        out dx,al
        mov bl,05h
        call hd_block
        jmp .result
.format:
        mov dx,323h
        xor al,al
        out dx,al
        mov bl,06h
        call hd_block
        jmp .result
.seek:  mov dx,323h
        xor al,al
        out dx,al
        mov bl,0Bh
        call hd_block
        jmp .result
.ready: mov bl,00h
        call hd_simple
        jmp .result
.recal: mov bl,01h
        call hd_simple
        jmp .result
.params:
        mov bl,[bp-4]
        xor bh,bh
        mov cl,4
        shl bx,cl
        mov ax,[cs:hd_tables+bx]
        dec ax
        mov ch,al
        mov cl,ah
        and cl,3
        ror cl,1
        ror cl,1
        or cl,[cs:hd_tables+bx+14]
        mov dh,[cs:hd_tables+bx+2]
        dec dh
        mov dl,[HDNUM]
        mov [bp+12],cx
        mov [bp+10],dx
        xor ah,ah
        jmp .done
.type:  mov bl,[bp-4]
        xor bh,bh
        mov cl,4
        shl bx,cl
        mov ax,[cs:hd_tables+bx]
        mov cl,[cs:hd_tables+bx+2]
        xor ch,ch
        mul cx
        mov cl,[cs:hd_tables+bx+14]
        mul cx
        mov [bp+12],dx
        mov [bp+10],ax
        mov byte [HDST],0
        mov sp,bp
        pop es
        pop ds
        pop bp
        pop di
        pop si
        pop dx
        pop cx
        pop bx
        mov ah,03h
        clc
        retf 2
.ok:    xor ah,ah
.result:
        test ah,ah
        jnz .fail
.done:  mov [HDST],ah
        mov al,[bp-2]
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
.fail:  mov [HDST],ah
        xor al,al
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

; DMA channel 3 for the caller's ES:BX and AL sectors (in [bp-2]): AL the mode. CF and AH 09h if it would cross a
; 64K boundary.
hd_dma: push bx
        push cx
        push dx
        cli
        out 0Ch,al
        out 0Bh,al
        mov bx,[bp+14]
        mov ax,[bp+0]
        mov cl,4
        rol ax,cl
        mov ch,al
        and al,0F0h
        add ax,bx
        adc ch,0
        and ch,0Fh
        out 06h,al
        mov dx,ax
        mov al,ah
        out 06h,al
        mov al,ch
        out 82h,al
        mov al,[bp-2]
        xor ah,ah
        mov cl,9
        shl ax,cl
        dec ax
        out 07h,al
        mov bx,ax
        mov al,ah
        out 07h,al
        sti
        add dx,bx
        jc .cross
        mov al,3
        out 0Ah,al
        pop dx
        pop cx
        pop bx
        clc
        ret
.cross: mov ah,09h
        pop dx
        pop cx
        pop bx
        stc
        ret

; A command with an address: BL the command, the caller's CX, DH and AL (sectors, or the interleave) as INT 13h
; had them. AH the error.
hd_block:
        mov al,[bp-4]
        mov cl,5
        shl al,cl
        mov dx,[bp+10]
        and dh,1Fh
        or al,dh
        mov bh,al               ; drive and head
        mov cx,[bp+12]
        mov al,cl
        and al,3Fh
        jz .s0
        dec al
.s0:    and cl,0C0h
        or cl,al                ; cylinder's top bits and sector
        mov dl,[bp-2]           ; sectors
        call hd_command
        ret

; A command with no address: BL the command, for the drive in [bp-4]. AH the error.
hd_simple:
        mov al,[bp-4]
        mov cl,5
        shl al,cl
        mov bh,al
        xor cx,cx
        xor dl,dl
        call hd_command
        ret

; Resets the adapter and tells it each drive's shape. AH the error.
hd_reset:
        push bx
        push cx
        push dx
        push si
        mov dx,321h
        out dx,al
        xor si,si
.d:     mov al,[HDNUM]
        xor ah,ah
        cmp si,ax
        jae .ok
        mov ax,si
        mov cl,5
        shl al,cl
        mov bh,al
        mov bl,0Ch
        xor cx,cx
        xor dl,dl
        mov dx,323h
        xor al,al
        out dx,al
        xor dl,dl
        mov ah,1                ; with the drive's table after
        call hd_command_with_table
        test ah,ah
        jnz .x
        inc si
        jmp .d
.ok:    xor ah,ah
.x:     pop si
        pop dx
        pop cx
        pop bx
        ret

; The command block BL, BH, CL, CH, DL, 0 sent; for the reset's drives (AH 1), the drive's table after it.
hd_command:
        xor ah,ah
hd_command_with_table:
        push bx
        push cx
        push dx
        push si
        push di
        mov di,ax               ; AH: the table after
        mov si,dx               ; DL: the sectors
        mov dx,322h
        out dx,al               ; select
        mov al,0Dh
        call hd_wait
        jnc .far3
        jmp .tout
.far3:
        mov al,bl
        call hd_send
        jnc .far2
        jmp .tout
.far2:
        mov al,bh
        call hd_send
        jnc .far1
        jmp .tout
.far1:
        mov al,cl
        call hd_send
        jc .tout
        mov al,ch
        call hd_send
        jc .tout
        mov ax,si
        call hd_send            ; sectors
        jc .tout
        xor al,al
        call hd_send            ; control
        jc .tout
        mov ax,di
        test ah,ah
        jz .status
        ; the eight bytes of the drive's shape
        mov si,bx
        mov cl,8
        shr si,cl
        mov cl,5
        shr si,cl               ; the drive
        mov cl,4
        shl si,cl
        add si,hd_tables
        mov al,[cs:si+1]
        call hd_data
        mov al,[cs:si]
        call hd_data
        mov al,[cs:si+2]
        call hd_data
        mov al,[cs:si+1]
        call hd_data
        mov al,[cs:si]
        call hd_data
        mov al,[cs:si+6]
        call hd_data
        mov al,[cs:si+5]
        call hd_data
        mov al,0Bh
        call hd_data
.status:
        mov al,0Fh
        call hd_wait
        jc .tout
        mov dx,320h
        in al,dx
        test al,02h
        jz .good
        call hd_sense
        jmp .x
.good:  xor ah,ah
        jmp .x
.tout:  mov ah,80h
        mov dx,321h
        out dx,al
.x:     pop di
        pop si
        pop dx
        pop cx
        pop bx
        ret

; Waits up to ten seconds for the status register (low four bits) to read AL: CF set if it doesn't.
hd_wait:
        push bx
        push cx
        push dx
        push ds
        mov bl,al
        mov cx,BDA
        mov ds,cx
        mov cx,[TIMERLO]
        mov dx,321h
.w:     in al,dx
        and al,0Fh
        cmp al,bl
        je .ok
        mov ax,[TIMERLO]
        sub ax,cx
        cmp ax,182
        jb .w
        stc
        jmp .x
.ok:    clc
.x:     pop ds
        pop dx
        pop cx
        pop bx
        ret

; A command byte AL, when the adapter asks for it.
hd_send:
        push ax
        mov al,0Dh
        call hd_wait
        pop ax
        jc .x
        push dx
        mov dx,320h
        out dx,al
        pop dx
        clc
.x:     ret

; A data byte AL out, when the adapter asks for it.
hd_data:
        push ax
        mov al,09h
        call hd_wait
        pop ax
        jc .x
        push dx
        mov dx,320h
        out dx,al
        pop dx
.x:     ret

; After an error: REQUEST SENSE, and its error code turned into INT 13h's. AH the error.
hd_sense:
        push bx
        push cx
        push dx
        mov dx,323h
        xor al,al
        out dx,al
        mov dx,322h
        out dx,al
        mov al,0Dh
        call hd_wait
        jc .bad
        mov al,03h
        call hd_send
        mov al,[bp-4]
        mov cl,5
        shl al,cl
        call hd_send
        xor al,al
        call hd_send
        call hd_send
        call hd_send
        call hd_send
        mov al,0Bh
        call hd_wait
        jc .bad
        mov dx,320h
        in al,dx
        mov bl,al
        mov cx,3
.r:     mov al,0Bh
        call hd_wait
        jc .bad
        in al,dx
        loop .r
        mov al,0Fh
        call hd_wait
        in al,dx
        mov al,bl
        and al,3Fh
        mov ah,0AAh
        cmp al,04h
        je .x
        mov ah,04h
        cmp al,14h
        je .x
        cmp al,21h
        je .x
        mov ah,40h
        cmp al,15h
        je .x
        mov ah,01h
        cmp al,20h
        je .x
        mov ah,10h
        cmp al,11h
        je .x
        mov ah,20h
        jmp .x
.bad:   mov ah,80h
.x:     pop dx
        pop cx
        pop bx
        ret

        times 2000h-1-($-$$) db 0
        db 0                    ; the checksum, set by Limoniter
