//! A mouse driver for the Amstrad PC1512's and PC1640's own mouse, whose own MOUSE.COM came on Amstrad's disks: a .COM
//! program that stays in memory and answers INT 33h. The mouse is two counters, at ports 78h and 7Ah, and two keys for
//! its buttons; nothing says it has moved, so it's looked at four times a timer tick.

use std::path::Path;

const DRIVER: &str = "
        bits 16
        cpu 8086
        org 100h
        jmp install

old8:   dd 0
old9:   dd 0
tick:   db 0
busy:   db 0
button: dw 0
x:      dw 320
y:      dw 100
low_x:  dw 0
high_x: dw 639
low_y:  dw 0
high_y: dw 199
gone_x: dw 0
gone_y: dw 0
wanted: dw 0
handler: dd 0
event:  dw 0

; The timer, at four times its rate: the mouse each time, and the old timer's work every fourth.
int8:   push ax
        push bx
        push cx
        push dx
        push si
        push di
        push bp
        push ds
        push es
        push cs
        pop ds
        cld
        inc byte [tick]
        test byte [tick],3
        jnz .ours
        pushf
        call far [old8]
        jmp .look
.ours:  mov al,20h
        out 20h,al
.look:  call look
        pop es
        pop ds
        pop bp
        pop di
        pop si
        pop dx
        pop cx
        pop bx
        pop ax
        iret

look:   mov word [event],0
        cli
        mov dx,78h
        in al,dx
        cbw
        mov bx,ax
        xor al,al
        out dx,al
        mov dx,7Ah
        in al,dx
        cbw
        mov cx,ax
        xor al,al
        out dx,al
        sti
        mov ax,bx
        or ax,cx
        jz .done
        or word [event],1
        add [gone_x],bx
        add [gone_y],cx
        mov ax,[x]
        add ax,bx
        mov dx,[low_x]
        mov bx,[high_x]
        call within
        mov [x],ax
        mov ax,[y]
        add ax,cx
        mov dx,[low_y]
        mov bx,[high_y]
        call within
        mov [y],ax
.done:  jmp tell

; AX kept between DX and BX.
within: cmp ax,dx
        jge .low
        mov ax,dx
.low:   cmp ax,bx
        jle .high
        mov ax,bx
.high:  ret

; The program's own routine, if it asked for one of the things that happened. DS is ours.
tell:   mov ax,[event]
        and ax,[wanted]
        jz .none
        cmp byte [busy],0
        jne .none
        mov byte [busy],1
        mov bx,[button]
        mov cx,[x]
        mov dx,[y]
        mov si,[gone_x]
        mov di,[gone_y]
        sti
        call far [handler]
        push cs
        pop ds
        mov byte [busy],0
.none:  ret

; The keyboard: the two codes that are the mouse's buttons are ours.
int9:   push ax
        push ds
        push cs
        pop ds
        in al,60h
        mov ah,al
        and al,7Fh
        cmp al,7Eh
        je .left
        cmp al,7Dh
        je .right
        pop ds
        pop ax
        jmp far [cs:old9]
.left:  mov al,1
        jmp .which
.right: mov al,2
.which: push bx
        push cx
        push dx
        push si
        push di
        push bp
        push es
        cld
        xor bh,bh
        mov bl,al
        test ah,80h
        jnz .up
        or [button],bx
        mov cx,2
        jmp .say
.up:    not bx
        and [button],bx
        mov cx,4
.say:   cmp al,1
        je .set
        shl cx,1
        shl cx,1
.set:   mov [event],cx
        in al,61h
        mov ah,al
        or al,80h
        out 61h,al
        mov al,ah
        out 61h,al
        mov al,20h
        out 20h,al
        call tell
        pop es
        pop bp
        pop di
        pop si
        pop dx
        pop cx
        pop bx
        pop ds
        pop ax
        iret

int33:  push ds
        push cs
        pop ds
        or ax,ax
        jz .reset
        cmp ax,3
        je .where
        cmp ax,4
        je .move
        cmp ax,7
        je .wide
        cmp ax,8
        je .tall
        cmp ax,0Bh
        je .gone
        cmp ax,0Ch
        jne .not_c
        jmp .call
.not_c: cmp ax,21h
        je .reset
        cmp ax,14h
        jne .no
        jmp .swap
.no:    jmp .end
.reset: mov ax,0FFFFh
        mov bx,2
        mov word [x],320
        mov word [y],100
        mov word [low_x],0
        mov word [high_x],639
        mov word [low_y],0
        mov word [high_y],199
        mov word [wanted],0
        mov byte [busy],0
        jmp .end
.where: mov bx,[button]
        mov cx,[x]
        mov dx,[y]
        jmp .end
.move:  mov [x],cx
        mov [y],dx
        jmp .end
.wide:  mov [low_x],cx
        mov [high_x],dx
        jmp .end
.tall:  mov [low_y],cx
        mov [high_y],dx
        jmp .end
.gone:  xor cx,cx
        xchg cx,[gone_x]
        xor dx,dx
        xchg dx,[gone_y]
        jmp .end
.call:  cli
        mov [wanted],cx
        mov [handler],dx
        mov [handler+2],es
        sti
        jmp .end
.swap:  cli
        xchg cx,[wanted]
        xchg dx,[handler]
        push ax
        mov ax,es
        xchg ax,[handler+2]
        mov es,ax
        pop ax
        sti
.end:   pop ds
        iret
last:

install: mov ax,3508h
        int 21h
        mov [old8],bx
        mov [old8+2],es
        mov ax,3509h
        int 21h
        mov [old9],bx
        mov [old9+2],es
        mov dx,int33
        mov ax,2533h
        int 21h
        mov dx,int9
        mov ax,2509h
        int 21h
        cli
        mov dx,int8
        mov ax,2508h
        int 21h
        mov al,36h
        out 43h,al
        xor al,al
        out 40h,al
        mov al,40h
        out 40h,al
        sti
        mov dx,words
        mov ah,9
        int 21h
        mov es,[2Ch]
        mov ah,49h
        int 21h
        mov dx,last
        mov cl,4
        add dx,15
        shr dx,cl
        mov ax,3100h
        int 21h
words:  db 'Amstrad mouse ready.',13,10,'$'
";

/// The driver as a .COM program.
pub fn driver() -> Result<Vec<u8>, String> {
    let made = crate::asm::assemble(&crate::asm::x86::X86, Path::new("mouse.asm"), DRIVER, &|_| Err(String::new()));
    if !made.ok() {
        return Err(made.problems.iter().map(|p| format!("{p:?}")).collect::<Vec<_>>().join("\n"));
    }
    Ok(made.image(0x100, made.highest().unwrap_or(0x100)))
}
