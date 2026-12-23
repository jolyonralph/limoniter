; Limoniter's own video BIOS for its EGA and VGA: an option ROM the PC's BIOS finds at C000:0000 and calls at
; C000:0003. It takes over INT 10h (keeping the board's own at INT 42h, as IBM's cards do) and gives the modes,
; text, graphics characters, pixels, scrolling, palettes, fonts and the EGA's and VGA's information calls.
; Written for Limoniter from the published descriptions of INT 10h; no IBM code. Assembled by Limoniter's own
; x86 assembler when the card is made; the mode tables, fonts and DAC colours are put in by Limoniter
; (src/pc/video_rom.rs) at the labels below that are left empty.

cpu 8086
bits 16
org 0

KIND_TEXT   equ 0
KIND_CGA4   equ 1
KIND_CGA2   equ 2
KIND_PLANAR equ 3
KIND_256    equ 4

; The BIOS data area, in segment 40h.
B_EQUIP     equ 0x10
B_MODE      equ 0x49
B_COLS      equ 0x4A
B_PAGESIZE  equ 0x4C
B_PAGESTART equ 0x4E
B_CURPOS    equ 0x50
B_CURTYPE   equ 0x60
B_PAGE      equ 0x62
B_CRTC      equ 0x63
B_MODEREG   equ 0x65
B_PALETTE   equ 0x66
B_ROWS      equ 0x84
B_CHARH     equ 0x85
B_INFO      equ 0x87
B_SWITCHES  equ 0x88
B_VGAFLAGS  equ 0x89

; The caller's registers, as INT 10h's entry pushes them, from BP.
F_AX equ 0
F_BX equ 2
F_CX equ 4
F_DX equ 6
F_SI equ 8
F_DI equ 10
F_BP equ 12
F_DS equ 14
F_ES equ 16

rom_start:
    db 0x55, 0xAA
rom_blocks:
    db 0
    jmp init

; Filled in by Limoniter.
card_vga:    db 0           ; 1 on the VGA
monitor:     db 0           ; 0 enhanced colour, 1 colour (200 lines), 2 monochrome
memory_code: db 3           ; 0 for 64K up to 3 for 256K
switches:    db 9
    db 'Limoniter video BIOS', 0

; ---------------------------------------------------------------------------------------------------------------
; Start-up: called far by the board's BIOS.
init:
    push ax
    push bx
    push cx
    push dx
    push si
    push di
    push ds
    push es
    push bp
    xor ax, ax
    mov ds, ax
    mov ax, [0x40]
    mov [0x108], ax
    mov ax, [0x42]
    mov [0x10A], ax
    mov word [0x40], int10
    mov [0x42], cs
    mov word [0x7C], font8 + 1024
    mov [0x7E], cs
    mov word [0x10C], font8
    mov [0x10E], cs
    mov ax, 0x40
    mov ds, ax
    mov al, [cs:memory_code]
    mov cl, 5
    shl al, cl
    cmp byte [cs:monitor], 2
    jne .colour
    or al, 2
.colour:
    mov [B_INFO], al
    mov al, [cs:switches]
    mov [B_SWITCHES], al
    mov byte [B_VGAFLAGS], 0x10
    mov ax, 0x0003
    cmp byte [cs:monitor], 2
    jne .set
    mov al, 7
.set:
    int 0x10
    pop bp
    pop es
    pop ds
    pop di
    pop si
    pop dx
    pop cx
    pop bx
    pop ax
    retf

; ---------------------------------------------------------------------------------------------------------------
; INT 10h.
int10:
    sti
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
    mov bp, sp
    push ax
    mov ax, 0x40
    mov ds, ax
    pop ax
    cmp ah, 0x1A
    ja .done
    push bx
    mov bl, ah
    xor bh, bh
    shl bx, 1
    mov si, [cs:bx+functions]
    pop bx
    call si
.done:
    pop ax
    pop bx
    pop cx
    pop dx
    pop si
    pop di
    pop bp
    pop ds
    pop es
    iret

functions:
    dw set_mode, set_cursor_type, set_cursor_pos, get_cursor_pos, light_pen, select_page, scroll_up, scroll_down
    dw read_char, write_char_attr, write_char, cga_palette, write_pixel, read_pixel, teletype, get_mode
    dw palette, fonts, alt_select, write_string, nothing, nothing, nothing, nothing
    dw nothing, nothing, display_combination

nothing:
    ret

light_pen:
    mov byte [bp+F_AX+1], 0
    ret

; ---------------------------------------------------------------------------------------------------------------
; Small helpers. All need DS = 40h.

; AL = the kind of the current mode. Keeps everything else.
cur_kind:
    push bx
    mov bl, [B_MODE]
    and bx, 0x1F
    mov al, [cs:bx+kinds]
    pop bx
    ret

kinds:
    db KIND_TEXT, KIND_TEXT, KIND_TEXT, KIND_TEXT, KIND_CGA4, KIND_CGA4, KIND_CGA2, KIND_TEXT
    db 0xFF, 0xFF, 0xFF, 0xFF, 0xFF
    db KIND_PLANAR, KIND_PLANAR, KIND_PLANAR, KIND_PLANAR, KIND_PLANAR, KIND_PLANAR, KIND_256
    times 12 db 0xFF

; ES = the current mode's video memory. Changes AX.
vseg:
    call cur_kind
    cmp al, KIND_TEXT
    jne .graphics
    mov ax, 0xB800
    cmp byte [B_MODE], 7
    jne .set
    mov ax, 0xB000
    jmp .set
.graphics:
    cmp al, KIND_PLANAR
    jae .a000
    mov ax, 0xB800
    jmp .set
.a000:
    mov ax, 0xA000
.set:
    mov es, ax
    ret

; CRTC register AL = AH.
crtc_out:
    push dx
    mov dx, [B_CRTC]
    out dx, ax
    pop dx
    ret

; Graphics controller register AL = AH.
gc_out:
    push dx
    mov dx, 0x3CE
    out dx, ax
    pop dx
    ret

; Sequencer register AL = AH.
seq_out:
    push dx
    mov dx, 0x3C4
    out dx, ax
    pop dx
    ret

; Resets the attribute controller's flip-flop. Changes AL.
ac_reset:
    push dx
    mov dx, [B_CRTC]
    add dx, 6
    in al, dx
    pop dx
    ret

; Attribute controller register AL = AH, leaving the display on. Changes AL.
ac_out:
    push dx
    push ax
    call ac_reset
    pop ax
    mov dx, 0x3C0
    out dx, al
    xchg al, ah
    out dx, al
    xchg al, ah
    mov al, 0x20
    out dx, al
    pop dx
    ret

; SI = the mode AL's table entry; carry set if the card has no such mode.
mode_entry:
    cmp al, 0x13
    ja .bad
    push ax
    push cx
    xor ah, ah
    mov cl, 6
    shl ax, cl
    add ax, mode_table
    mov si, ax
    pop cx
    pop ax
    cmp byte [cs:si], 0
    je .bad
    clc
    ret
.bad:
    stc
    ret

; SI = the font AL lines high; carry set if there's none.
font_for_height:
    mov si, font8
    cmp al, 8
    je .ok
    mov si, font14
    cmp al, 14
    je .ok
    mov si, font16
    cmp al, 16
    je .ok
    stc
    ret
.ok:
    clc
    ret

; ---------------------------------------------------------------------------------------------------------------
; AH = 0: set the mode AL (bit 7: keep the memory).
set_mode:
    mov al, [bp+F_AX]
    mov ah, al
    and al, 0x7F
    call mode_entry
    jnc .ok
    ret
.ok:
    mov [B_MODE], al
    and ah, 0x80
    and byte [B_INFO], 0x7F
    or [B_INFO], ah
    mov bl, al
    xor bh, bh
    mov al, [cs:si]
    xor ah, ah
    mov [B_COLS], ax
    mov al, [cs:si+1]
    mov [B_ROWS], al
    mov al, [cs:si+2]
    mov [B_CHARH], ax
    mov ax, [cs:si+3]
    mov [B_PAGESIZE], ax
    xor ax, ax
    mov [B_PAGESTART], ax
    mov [B_PAGE], al
    mov di, B_CURPOS
    mov cx, 8
.cursors:
    mov [di], ax
    add di, 2
    loop .cursors
    mov dx, 0x3B4
    test byte [cs:si+9], 1
    jz .port
    mov dx, 0x3D4
.port:
    mov [B_CRTC], dx
    mov al, [cs:bx+cga_mode_regs]
    mov [B_MODEREG], al
    mov al, 0x30
    cmp bl, 6
    jne .pal
    mov al, 0x3F
.pal:
    mov [B_PALETTE], al
    ; The equipment word's display bits: 11 for monochrome, 10 for colour.
    mov ax, [B_EQUIP]
    or al, 0x30
    cmp dx, 0x3B4
    je .equip
    and al, 0xEF
.equip:
    mov [B_EQUIP], ax

    ; The registers.
    mov dx, 0x3C4
    mov ax, 0x0100
    out dx, ax
    mov cx, 4
    mov bx, 5
    mov al, 1
.seq:
    mov ah, [cs:si+bx]
    out dx, ax
    inc al
    inc bx
    loop .seq
    mov al, [cs:si+9]
    mov dx, 0x3C2
    out dx, al
    mov dx, 0x3C4
    mov ax, 0x0300
    out dx, ax
    mov dx, [B_CRTC]
    mov ax, 0x0011
    out dx, ax
    xor al, al
    mov bx, 10
    mov cx, 25
.crtc:
    mov ah, [cs:si+bx]
    out dx, ax
    inc al
    inc bx
    loop .crtc
    call ac_reset
    mov dx, 0x3C0
    xor al, al
    mov bx, 35
    mov cx, 20
.ac:
    out dx, al
    xchg al, ah
    mov al, [cs:si+bx]
    out dx, al
    xchg al, ah
    inc al
    inc bx
    loop .ac
    cmp byte [cs:card_vga], 0
    je .gc
    mov al, 0x14
    out dx, al
    xor al, al
    out dx, al
.gc:
    mov dx, 0x3CE
    xor al, al
    mov bx, 55
    mov cx, 9
.gcl:
    mov ah, [cs:si+bx]
    out dx, ax
    inc al
    inc bx
    loop .gcl

    call load_dac
    call cur_kind
    cmp al, KIND_TEXT
    jne .graphics_font
    ; Text: the font into plane 2.
    mov al, [B_CHARH]
    call font_for_height
    jc .fonts_done
    push ds
    call font_planes
    mov bh, [B_CHARH]
    xor bl, bl
    xor dx, dx
    mov cx, 256
    push cs
    pop ds
    call load_font
    pop ds
    call text_planes
    jmp .fonts_done
.graphics_font:
    mov al, [B_CHARH]
    call font_for_height
    jc .fonts_done
    push ds
    xor ax, ax
    mov ds, ax
    mov [0x10C], si
    mov [0x10E], cs
    pop ds
.fonts_done:
    test byte [B_INFO], 0x80
    jnz .no_clear
    call vseg
    call cur_kind
    mov bl, al
    xor ax, ax
    mov cx, 0x8000
    cmp bl, KIND_PLANAR
    jae .clear
    mov cx, 0x2000
    cmp bl, KIND_TEXT
    jne .clear
    mov ax, 0x0720
    mov cx, 0x4000
.clear:
    xor di, di
    rep stosw
.no_clear:
    call ac_reset
    mov dx, 0x3C0
    mov al, 0x20
    out dx, al
    mov cx, 0x0607
    cmp byte [B_MODE], 7
    jne .shape
    mov cx, 0x0B0C
    cmp byte [B_CHARH], 14
    je .shape
    mov cx, 0x0607
.shape:
    mov [B_CURTYPE], cx
    call cursor_shape
    call update_cursor
    ret

; The CGA's mode register as it would have been, for programs that look at 40:65.
cga_mode_regs:
    db 0x2C, 0x28, 0x2D, 0x29, 0x2A, 0x2E, 0x1E, 0x29
    times 12 db 0

; VGA: loads the DAC for the current mode.
load_dac:
    cmp byte [cs:card_vga], 0
    jne .near1
    jmp .done
.near1:
    mov dx, 0x3C6
    mov al, 0xFF
    out dx, al
    mov dx, 0x3C8
    xor al, al
    out dx, al
    inc dx
    mov si, dac_256
    mov cx, 768
    mov al, [B_MODE]
    cmp al, 0x13
    je .load
    mov cx, 192
    mov si, dac_mono
    cmp al, 7
    je .load
    cmp al, 0x0F
    je .load
    mov si, dac_cga
    cmp al, 4
    jb .ega
    cmp al, 6
    jbe .load
    cmp al, 0x0D
    je .load
    cmp al, 0x0E
    je .load
.ega:
    mov si, dac_ega
.load:
    mov al, [cs:si]
    out dx, al
    inc si
    loop .load
.done:
    ret

; Planes set for reaching the fonts in plane 2.
font_planes:
    mov ax, 0x0402
    call seq_out
    mov ax, 0x0704
    call seq_out
    mov ax, 0x0204
    call gc_out
    mov ax, 0x0005
    call gc_out
    mov ax, 0x0406
    call gc_out
    ret

; Planes back as the current mode has them.
text_planes:
    mov al, [B_MODE]
    call mode_entry
    jc .done
    mov al, 2
    mov ah, [cs:si+6]
    call seq_out
    mov al, 4
    mov ah, [cs:si+8]
    call seq_out
    mov al, 4
    mov ah, [cs:si+55+4]
    call gc_out
    mov al, 5
    mov ah, [cs:si+55+5]
    call gc_out
    mov al, 6
    mov ah, [cs:si+55+6]
    call gc_out
.done:
    ret

; Copies CX characters of BH lines each from DS:SI into font block BL from character DX. Changes all but BP.
load_font:
    push bp
    mov al, bh
    xor ah, ah
    and al, 0x1F
    mov bp, ax
    and bx, 7
    shl bx, 1
    mov di, [cs:bx+block_offsets]
    mov ax, dx
    push cx
    mov cl, 5
    shl ax, cl
    pop cx
    add di, ax
    mov ax, 0xA000
    mov es, ax
.char:
    push cx
    mov cx, bp
    rep movsb
    mov cx, 32
    sub cx, bp
    xor al, al
    rep stosb
    pop cx
    loop .char
    pop bp
    ret

block_offsets:
    dw 0x0000, 0x4000, 0x8000, 0xC000, 0x2000, 0x6000, 0xA000, 0xE000

; ---------------------------------------------------------------------------------------------------------------
; AH = 1: the cursor's shape, CH start and CL end as on the CGA.
set_cursor_type:
    mov cx, [bp+F_CX]
    mov [B_CURTYPE], cx
    call cursor_shape
    ret

; Programs the cursor from CX (CGA-style), stretched to the character height unless emulation is off.
cursor_shape:
    call cur_kind
    cmp al, KIND_TEXT
    jne .done
    mov ah, ch
    mov bl, cl
    test ah, 0x20
    jnz .set
    mov bh, [B_CHARH]
    cmp bh, 8
    jbe .set
    test byte [B_INFO], 1
    jnz .set
    cmp bl, 7
    ja .set
    cmp ah, 4
    jb .end
    add ah, bh
    sub ah, 9
.end:
    cmp bl, 4
    jb .set
    add bl, bh
    sub bl, 9
.set:
    cmp byte [cs:card_vga], 0
    jne .vga
    inc bl
.vga:
    mov al, 0x0A
    call crtc_out
    mov ah, bl
    mov al, 0x0B
    call crtc_out
.done:
    ret

; AH = 2: the cursor of page BH to row DH, column DL.
set_cursor_pos:
    mov bl, bh
    and bx, 7
    shl bx, 1
    mov [bx+B_CURPOS], dx
    mov al, [bp+F_BX+1]
    cmp al, [B_PAGE]
    jne .done
    call update_cursor
.done:
    ret

; Puts the CRTC's cursor where the active page's is.
update_cursor:
    call cur_kind
    cmp al, KIND_TEXT
    jne .done
    mov bl, [B_PAGE]
    xor bh, bh
    shl bx, 1
    mov dx, [bx+B_CURPOS]
    mov al, dh
    mul byte [B_COLS]
    xor dh, dh
    add ax, dx
    mov dx, [B_PAGESTART]
    shr dx, 1
    add ax, dx
    mov bx, ax
    mov al, 0x0E
    mov ah, bh
    call crtc_out
    mov al, 0x0F
    mov ah, bl
    call crtc_out
.done:
    ret

; AH = 3: page BH's cursor in DX, the shape in CX.
get_cursor_pos:
    mov bl, bh
    and bx, 7
    shl bx, 1
    mov ax, [bx+B_CURPOS]
    mov [bp+F_DX], ax
    mov ax, [B_CURTYPE]
    mov [bp+F_CX], ax
    ret

; AH = 5: show page AL.
select_page:
    and al, 7
    mov [B_PAGE], al
    xor ah, ah
    mul word [B_PAGESIZE]
    mov [B_PAGESTART], ax
    mov bx, ax
    call cur_kind
    cmp al, KIND_TEXT
    jne .start
    shr bx, 1
.start:
    mov al, 0x0C
    mov ah, bh
    call crtc_out
    mov al, 0x0D
    mov ah, bl
    call crtc_out
    call update_cursor
    ret

; ---------------------------------------------------------------------------------------------------------------
; Where things are in memory.

; DI = the text cell of page BH at row DH, column DL. Changes AX.
cell_addr:
    push dx
    mov al, bh
    xor ah, ah
    mul word [B_PAGESIZE]
    mov di, ax
    pop dx
    push dx
    mov al, dh
    mul byte [B_COLS]
    xor dh, dh
    add ax, dx
    shl ax, 1
    add di, ax
    pop dx
    ret

; DI = the start of graphics line CX in a mode of kind AL. Changes AX and DX.
gline:
    cmp al, KIND_PLANAR
    jne .not_planar
    mov ax, cx
    mul word [B_COLS]
    add ax, [B_PAGESTART]
    mov di, ax
    ret
.not_planar:
    cmp al, KIND_256
    jne .cga
    mov ax, 320
    mul cx
    mov di, ax
    ret
.cga:
    mov ax, cx
    shr ax, 1
    mov dx, 80
    mul dx
    mov di, ax
    test cl, 1
    jz .even
    add di, 0x2000
.even:
    ret

; AL = bytes a character column takes in a graphics mode of kind AL.
col_bytes:
    cmp al, KIND_256
    je .eight
    cmp al, KIND_CGA4
    je .two
    mov al, 1
    ret
.two:
    mov al, 2
    ret
.eight:
    mov al, 8
    ret

; AL = the lines of a character row in a graphics mode of kind AL.
row_lines:
    cmp al, KIND_PLANAR
    jne .eight
    mov al, [B_CHARH]
    ret
.eight:
    mov al, 8
    ret

; ---------------------------------------------------------------------------------------------------------------
; AH = 6 and 7: scroll a window up or down.
scroll_up:
scroll_down:
    mov ax, [bp+F_AX]
    mov bx, [bp+F_BX]
    mov cx, [bp+F_CX]
    mov dx, [bp+F_DX]
    call scroll
    ret

; AH = 6 (up) or 7 (down), AL lines (0 for all), BH the fill, CH/CL top left, DH/DL bottom right.
scroll:
    push bp
    mov bp, sp
    sub sp, 24
    ; Locals: -2 top, -4 left, -6 bottom, -8 right, -10 lines, -12 fill, -14 direction, -16 kind,
    ; -18 width, -20 row lines, -22 column bytes, -24 count.
    push ax
    mov al, [B_COLS]
    dec al
    cmp dl, al
    jbe .right_ok
    mov dl, al
.right_ok:
    mov al, [B_ROWS]
    cmp dh, al
    jbe .bottom_ok
    mov dh, al
.bottom_ok:
    pop ax
    cmp ch, dh
    jbe .near2
    jmp .out
.near2:
    cmp cl, dl
    jbe .near3
    jmp .out
.near3:
    xor bl, bl
    mov [bp-12], bx
    mov bl, ch
    xor bh, bh
    mov [bp-2], bx
    mov bl, cl
    mov [bp-4], bx
    mov bl, dh
    mov [bp-6], bx
    mov bl, dl
    mov [bp-8], bx
    mov bl, ah
    mov [bp-14], bx
    mov bl, al
    mov [bp-10], bx
    mov bl, dl
    sub bl, cl
    inc bl
    mov [bp-18], bx
    mov bl, dh
    sub bl, ch
    inc bl
    cmp byte [bp-10], 0
    je .all
    cmp [bp-10], bl
    jbe .lines_ok
.all:
    mov [bp-10], bx
.lines_ok:
    call cur_kind
    xor ah, ah
    mov [bp-16], ax
    push ax
    call row_lines
    mov [bp-20], ax
    pop ax
    call col_bytes
    xor ah, ah
    mov [bp-22], ax
    call vseg
    ; Rows to move: height - lines.
    mov ax, [bp-6]
    sub ax, [bp-2]
    inc ax
    sub ax, [bp-10]
    mov [bp-24], ax
    xor si, si
    cmp byte [bp-14], 7
    je .down
.up_move:
    cmp si, [bp-24]
    jae .up_fill
    mov ax, [bp-2]
    add ax, si
    mov ah, al
    add al, [bp-10]
    call row_move
    inc si
    jmp .up_move
.up_fill:
    mov si, [bp-6]
    mov cx, [bp-10]
.up_fill_row:
    mov ax, si
    call row_fill
    dec si
    loop .up_fill_row
    jmp .out
.down:
    cmp si, [bp-24]
    jae .down_fill
    mov ax, [bp-6]
    sub ax, si
    mov ah, al
    sub al, [bp-10]
    call row_move
    inc si
    jmp .down
.down_fill:
    mov si, [bp-2]
    mov cx, [bp-10]
.down_fill_row:
    mov ax, si
    call row_fill
    inc si
    loop .down_fill_row
.out:
    mov sp, bp
    pop bp
    ret

; Copies character row AL to row AH between the scroll's columns. Keeps SI and CX.
row_move:
    push si
    push cx
    cmp byte [bp-16], KIND_TEXT
    jne .graphics
    mov bh, [B_PAGE]
    mov dh, al
    mov dl, [bp-4]
    push ax
    call cell_addr
    mov si, di
    pop ax
    mov dh, ah
    call cell_addr
    mov cx, [bp-18]
    push ds
    push es
    pop ds
    rep movsw
    pop ds
    jmp .done
.graphics:
    ; Planar: write mode 1 copies through the latches.
    push ax
    cmp byte [bp-16], KIND_PLANAR
    jne .not_planar
    mov ax, 0x0105
    call gc_out
.not_planar:
    pop ax
    mov bx, ax
    xor cx, cx
.line:
    cmp cx, [bp-20]
    jb .near4
    jmp .lines_done
.near4:
    push cx
    push bx
    ; Source line: row BL * lines + CX.
    mov al, bl
    mul byte [bp-20]
    add ax, cx
    push ax
    mov al, bh
    mul byte [bp-20]
    add ax, cx
    mov cx, ax
    mov al, [bp-16]
    call gline
    mov bx, di
    pop cx
    mov al, [bp-16]
    call gline
    mov si, di
    mov di, bx
    mov ax, [bp-4]
    mul byte [bp-22]
    add si, ax
    add di, ax
    mov ax, [bp-18]
    mul byte [bp-22]
    mov cx, ax
    push ds
    push es
    pop ds
    rep movsb
    pop ds
    pop bx
    pop cx
    inc cx
    jmp .line
.lines_done:
    cmp byte [bp-16], KIND_PLANAR
    jne .done
    mov ax, 0x0005
    call gc_out
.done:
    pop cx
    pop si
    ret

; Fills character row AL between the scroll's columns. Keeps SI and CX.
row_fill:
    push si
    push cx
    cmp byte [bp-16], KIND_TEXT
    jne .graphics
    mov bh, [B_PAGE]
    mov dh, al
    mov dl, [bp-4]
    call cell_addr
    mov cx, [bp-18]
    mov ah, [bp-11]
    mov al, ' '
    rep stosw
    jmp .done
.graphics:
    push ax
    cmp byte [bp-16], KIND_PLANAR
    jne .not_planar
    mov ax, 0x0F01
    call gc_out
    mov ah, [bp-11]
    xor al, al
    call gc_out
.not_planar:
    pop ax
    mov bl, al
    xor cx, cx
.line:
    cmp cx, [bp-20]
    jae .lines_done
    push cx
    push bx
    mov al, bl
    mul byte [bp-20]
    add ax, cx
    mov cx, ax
    mov al, [bp-16]
    call gline
    mov ax, [bp-4]
    mul byte [bp-22]
    add di, ax
    mov ax, [bp-18]
    mul byte [bp-22]
    mov cx, ax
    mov al, [bp-11]
    rep stosb
    pop bx
    pop cx
    inc cx
    jmp .line
.lines_done:
    mov ax, 0x0001
    call gc_out
    mov ax, 0x0000
    call gc_out
.done:
    pop cx
    pop si
    ret

; ---------------------------------------------------------------------------------------------------------------
; AH = 8: the character and attribute at page BH's cursor (text modes).
read_char:
    call cur_kind
    cmp al, KIND_TEXT
    jne .graphics
    mov bl, bh
    and bx, 7
    shl bx, 1
    mov dx, [bx+B_CURPOS]
    mov bh, [bp+F_BX+1]
    call cell_addr
    call vseg
    mov ax, [es:di]
    mov [bp+F_AX], ax
    ret
.graphics:
    mov word [bp+F_AX], 0
    ret

; AH = 9: character AL, attribute (or colour) BL, CX times at page BH's cursor.
write_char_attr:
    mov si, 1
    jmp write_chars

; AH = 0Ah: character AL CX times, the attribute kept (text) or colour BL (graphics).
write_char:
    xor si, si
write_chars:
    mov bl, bh
    and bx, 7
    shl bx, 1
    mov dx, [bx+B_CURPOS]
    call cur_kind
    cmp al, KIND_TEXT
    jne .graphics
    mov bh, [bp+F_BX+1]
    call cell_addr
    call vseg
    mov cx, [bp+F_CX]
    mov al, [bp+F_AX]
    mov ah, [bp+F_BX]
.text:
    jcxz .done
    mov [es:di], al
    test si, si
    jz .keep
    mov [es:di+1], ah
.keep:
    add di, 2
    dec cx
    jmp .text
.graphics:
    mov cx, [bp+F_CX]
.g:
    jcxz .done
    push cx
    push dx
    mov al, [bp+F_AX]
    mov bl, [bp+F_BX]
    call draw_char
    pop dx
    pop cx
    inc dl
    dec cx
    jmp .g
.done:
    ret

; Draws character AL in colour BL (bit 7: exclusive or) at graphics row DH, column DL. Keeps BP.
draw_char:
    push bp
    mov bp, sp
    sub sp, 14
    ; Locals: -2 character, -4 colour, -6 row, -8 column, -10 lines, -12 kind, -14 line.
    xor ah, ah
    mov [bp-2], ax
    mov [bp-4], bx
    mov al, dh
    mov [bp-6], ax
    mov al, dl
    mov [bp-8], ax
    call cur_kind
    mov [bp-12], ax
    call row_lines
    xor ah, ah
    mov [bp-10], ax
    call vseg
    cmp byte [bp-12], KIND_PLANAR
    jne .lines
    mov ax, 0x0005
    call gc_out
    mov ax, 0x0F01
    call gc_out
    xor ah, ah
    test byte [bp-4], 0x80
    jz .func
    mov ah, 0x18
.func:
    mov al, 3
    call gc_out
.lines:
    mov word [bp-14], 0
.line:
    mov cx, [bp-14]
    cmp cx, [bp-10]
    jb .near5
    jmp .end
.near5:
    ; DI = the line's address at the column.
    mov ax, [bp-6]
    mul byte [bp-10]
    add ax, [bp-14]
    mov cx, ax
    mov al, [bp-12]
    call gline
    mov al, [bp-12]
    call col_bytes
    mul byte [bp-8]
    add di, ax
    ; CH = the glyph's line, from the font at INT 43h.
    push ds
    xor ax, ax
    mov ds, ax
    lds si, [0x10C]
    mov al, [bp-2]
    mul byte [bp-10]
    add si, ax
    add si, [bp-14]
    mov ch, [si]
    pop ds
    mov bl, [bp-4]
    mov al, [bp-12]
    cmp al, KIND_PLANAR
    jne .near6
    jmp .planar
.near6:
    cmp al, KIND_256
    jne .near7
    jmp .vga256
.near7:
    cmp al, KIND_CGA4
    je .cga4
    ; Two colours: the glyph as it is.
    mov al, ch
    test bl, 1
    jnz .cga2_on
    xor al, al
.cga2_on:
    test bl, 0x80
    jz .cga2_store
    xor al, [es:di]
.cga2_store:
    mov [es:di], al
    jmp .next
.cga4:
    and bl, 3
    xor ax, ax
    mov cl, 8
.cga4_bit:
    shl ax, 1
    shl ax, 1
    shl ch, 1
    jnc .cga4_off
    or al, bl
.cga4_off:
    dec cl
    jnz .cga4_bit
    test byte [bp-4], 0x80
    jz .cga4_store
    xor ah, [es:di]
    xor al, [es:di+1]
.cga4_store:
    mov [es:di], ah
    mov [es:di+1], al
    jmp .next
.vga256:
    mov cl, 8
.vga256_bit:
    xor al, al
    shl ch, 1
    jnc .vga256_off
    mov al, bl
.vga256_off:
    stosb
    dec cl
    jnz .vga256_bit
    jmp .next
.planar:
    test bl, 0x80
    jnz .planar_xor
    mov ax, 0x0000
    call gc_out
    mov ax, 0xFF08
    call gc_out
    mov al, [es:di]
    mov [es:di], al
.planar_xor:
    mov ah, bl
    and ah, 0x0F
    xor al, al
    call gc_out
    mov ah, ch
    mov al, 8
    call gc_out
    mov al, [es:di]
    mov [es:di], al
.next:
    inc word [bp-14]
    jmp .line
.end:
    cmp byte [bp-12], KIND_PLANAR
    jne .out
    call graphics_defaults
.out:
    mov sp, bp
    pop bp
    ret

; The graphics controller as the planar modes leave it: write mode 0, no set/reset, replace, all bits.
graphics_defaults:
    mov ax, 0xFF08
    call gc_out
    mov ax, 0x0001
    call gc_out
    mov ax, 0x0000
    call gc_out
    mov ax, 0x0003
    call gc_out
    mov ax, 0x0005
    call gc_out
    ret

; ---------------------------------------------------------------------------------------------------------------
; AH = 0Bh: the CGA's palette. BH = 0: background and border BL; BH = 1: palette BL.
cga_palette:
    call palette_format
    cmp bh, 0
    jne .select
    mov al, [B_PALETTE]
    and al, 0xE0
    mov ah, bl
    and ah, 0x1F
    or al, ah
    mov [B_PALETTE], al
    mov al, bl
    call rgbi_to_ac
    push ax
    mov al, 0x11
    call ac_out
    pop ax
    call cur_kind
    cmp al, KIND_TEXT
    jne .near8
    jmp .done
.near8:
    cmp al, KIND_CGA2
    jne .near9
    jmp .done
.near9:
    xor al, al
    call ac_out
    call cur_kind
    cmp al, KIND_CGA4
    je .near10
    jmp .done
.near10:
    jmp .set_three
.select:
    mov al, [B_PALETTE]
    and al, 0xDF
    test bl, 1
    jz .zero
    or al, 0x20
.zero:
    mov [B_PALETTE], al
    call cur_kind
    cmp al, KIND_CGA4
    jne .done
.set_three:
    ; Colours 1 to 3: green, red, brown or cyan, magenta, white, bright if the background's bit 4 says.
    mov bl, 2
    test byte [B_PALETTE], 0x20
    jz .three
    mov bl, 3
.three:
    mov cx, 3
    mov dl, 1
.each:
    mov al, bl
    test byte [B_PALETTE], 0x10
    jz .dim
    or al, 8
.dim:
    call rgbi_to_ac
    mov al, dl
    call ac_out
    add bl, 2
    inc dl
    loop .each
.done:
    ret

; Sets DI to 1 when the mode's attribute values are RGBI with intensity in bit 4 (the 200-line modes), else 0.
palette_format:
    push ax
    push si
    mov al, [B_MODE]
    call mode_entry
    mov di, 0
    jc .done
    cmp byte [cs:si+35+8], 0x10
    jne .done
    mov di, 1
.done:
    pop si
    pop ax
    ret

; AH = the attribute value for RGBI colour AL, as palette_format said (DI).
rgbi_to_ac:
    mov ah, al
    and ah, 7
    test di, di
    jz .ega
    test al, 8
    jz .done
    or ah, 0x10
    ret
.ega:
    test al, 8
    jz .brown
    or ah, 0x38
    ret
.brown:
    cmp ah, 6
    jne .done
    mov ah, 0x14
.done:
    ret

; ---------------------------------------------------------------------------------------------------------------
; AH = 0Ch: pixel at CX, DX in colour AL (bit 7: exclusive or).
write_pixel:
    call cur_kind
    cmp al, KIND_TEXT
    jne .near11
    jmp .done
.near11:
    push ax
    call vseg
    pop ax
    mov bx, cx
    mov cx, dx
    push ax
    call gline
    pop ax
    mov cx, bx
    mov bl, [bp+F_AX]
    cmp al, KIND_256
    jne .near12
    jmp .vga256
.near12:
    cmp al, KIND_PLANAR
    jne .near13
    jmp .planar
.near13:
    cmp al, KIND_CGA4
    je .cga4
    ; Two colours.
    mov ax, cx
    shr ax, 1
    shr ax, 1
    shr ax, 1
    add di, ax
    and cl, 7
    mov ah, 0x80
    shr ah, cl
    mov al, bl
    and al, 1
    jz .off2
    mov al, ah
.off2:
    test bl, 0x80
    jnz .xor2
    not ah
    and ah, [es:di]
    or al, ah
    mov [es:di], al
    ret
.xor2:
    xor [es:di], al
    ret
.cga4:
    mov ax, cx
    shr ax, 1
    shr ax, 1
    add di, ax
    and cl, 3
    mov al, 3
    sub al, cl
    shl al, 1
    mov cl, al
    mov ah, 3
    shl ah, cl
    mov al, bl
    and al, 3
    shl al, cl
    test bl, 0x80
    jnz .xor4
    not ah
    and ah, [es:di]
    or al, ah
    mov [es:di], al
    ret
.xor4:
    xor [es:di], al
    ret
.vga256:
    add di, cx
    mov [es:di], bl
    ret
.planar:
    mov ax, cx
    shr ax, 1
    shr ax, 1
    shr ax, 1
    add di, ax
    and cl, 7
    mov ah, 0x80
    shr ah, cl
    mov al, 8
    call gc_out
    mov ax, 0x0005
    call gc_out
    mov ax, 0x0F01
    call gc_out
    mov ah, bl
    and ah, 0x0F
    xor al, al
    call gc_out
    xor ah, ah
    test bl, 0x80
    jz .func
    mov ah, 0x18
.func:
    mov al, 3
    call gc_out
    mov al, [es:di]
    mov [es:di], al
    call graphics_defaults
.done:
    ret

; AH = 0Dh: the colour of the pixel at CX, DX in AL.
read_pixel:
    call cur_kind
    cmp al, KIND_TEXT
    jne .near14
    jmp .done
.near14:
    push ax
    call vseg
    pop ax
    mov bx, cx
    mov cx, dx
    push ax
    call gline
    pop ax
    mov cx, bx
    cmp al, KIND_256
    je .vga256
    cmp al, KIND_PLANAR
    je .planar
    cmp al, KIND_CGA4
    je .cga4
    mov ax, cx
    shr ax, 1
    shr ax, 1
    shr ax, 1
    add di, ax
    and cl, 7
    mov al, [es:di]
    shl al, cl
    rol al, 1
    and al, 1
    jmp .store
.cga4:
    mov ax, cx
    shr ax, 1
    shr ax, 1
    add di, ax
    and cl, 3
    mov al, 3
    sub al, cl
    shl al, 1
    mov cl, al
    mov al, [es:di]
    shr al, cl
    and al, 3
    jmp .store
.vga256:
    add di, cx
    mov al, [es:di]
    jmp .store
.planar:
    mov ax, cx
    shr ax, 1
    shr ax, 1
    shr ax, 1
    add di, ax
    and cl, 7
    mov ch, 0x80
    shr ch, cl
    xor bl, bl
    mov ah, 3
.plane:
    mov al, 4
    call gc_out
    shl bl, 1
    test [es:di], ch
    jz .zero
    or bl, 1
.zero:
    dec ah
    jns .plane
    mov ax, 0x0004
    call gc_out
    mov al, bl
.store:
    mov [bp+F_AX], al
.done:
    ret

; ---------------------------------------------------------------------------------------------------------------
; AH = 0Eh: teletype character AL in colour BL (graphics) on the active page.
teletype:
    mov bh, [B_PAGE]
    xor ah, ah
    call tty
    ret

; Writes AL as a teletype on page BH: BL the colour (graphics) or attribute, AH bit 0 set to write the attribute in
; text modes too. Changes all but BP.
tty:
    push ax
    push bx
    mov bl, bh
    and bx, 7
    shl bx, 1
    mov dx, [bx+B_CURPOS]
    pop bx
    pop ax
    cmp al, 7
    jne .near15
    jmp .bell
.near15:
    cmp al, 8
    jne .near16
    jmp .back
.near16:
    cmp al, 10
    jne .near17
    jmp .line
.near17:
    cmp al, 13
    jne .near18
    jmp .cr
.near18:
    push ax
    push bx
    push dx
    call cur_kind
    mov cl, al
    pop dx
    pop bx
    pop ax
    cmp cl, KIND_TEXT
    jne .graphics
    push ax
    call cell_addr
    call vseg
    pop ax
    mov [es:di], al
    test ah, 1
    jz .advance
    mov [es:di+1], bl
    jmp .advance
.graphics:
    push bx
    push dx
    call draw_char
    pop dx
    pop bx
.advance:
    inc dl
    cmp dl, [B_COLS]
    jae .near19
    jmp .place
.near19:
    xor dl, dl
.line:
    inc dh
    cmp dh, [B_ROWS]
    ja .near20
    jmp .place
.near20:
    mov dh, [B_ROWS]
    ; Scroll the page up a line, filled with the attribute at the cursor (text) or nothing.
    push bx
    push dx
    call cur_kind
    xor bh, bh
    cmp al, KIND_TEXT
    jne .fill
    pop dx
    push dx
    mov bh, [B_PAGE]
    call cell_addr
    call vseg
    mov bh, [es:di+1]
.fill:
    mov ax, 0x0601
    xor cx, cx
    mov dh, [B_ROWS]
    mov dl, [B_COLS]
    dec dl
    call scroll
    pop dx
    pop bx
    jmp .place
.cr:
    xor dl, dl
    jmp .place
.back:
    test dl, dl
    jz .place
    dec dl
    jmp .place
.bell:
    call beep
    ret
.place:
    push bx
    mov bl, bh
    and bx, 7
    shl bx, 1
    mov [bx+B_CURPOS], dx
    pop bx
    cmp bh, [B_PAGE]
    jne .done
    call update_cursor
.done:
    ret

; A short beep on the speaker.
beep:
    mov al, 0xB6
    out 0x43, al
    mov ax, 1331
    out 0x42, al
    mov al, ah
    out 0x42, al
    in al, 0x61
    mov ah, al
    or al, 3
    out 0x61, al
    mov cx, 0xC000
.wait:
    loop .wait
    mov al, ah
    out 0x61, al
    ret

; AH = 0Fh: the mode in AL, columns in AH, the active page in BH.
get_mode:
    mov al, [B_INFO]
    and al, 0x80
    or al, [B_MODE]
    mov ah, [B_COLS]
    mov [bp+F_AX], ax
    mov al, [B_PAGE]
    mov [bp+F_BX+1], al
    ret

; ---------------------------------------------------------------------------------------------------------------
; AH = 10h: the palette and, on the VGA, the DAC.
palette:
    cmp al, 0x00
    je .one
    cmp al, 0x01
    jne .near21
    jmp .overscan
.near21:
    cmp al, 0x02
    jne .near22
    jmp .all
.near22:
    cmp al, 0x03
    jne .near23
    jmp .blink
.near23:
    cmp byte [cs:card_vga], 0
    je .done
    cmp al, 0x07
    jne .near24
    jmp .read_one
.near24:
    cmp al, 0x08
    jne .near25
    jmp .read_overscan
.near25:
    cmp al, 0x09
    jne .near26
    jmp .read_all
.near26:
    cmp al, 0x10
    jne .near27
    jmp .dac_one
.near27:
    cmp al, 0x12
    jne .near28
    jmp .dac_block
.near28:
    cmp al, 0x15
    jne .near29
    jmp .dac_read
.near29:
    cmp al, 0x17
    jne .near30
    jmp .dac_read_block
.near30:
    cmp al, 0x18
    jne .near31
    jmp .set_mask
.near31:
    cmp al, 0x19
    jne .near32
    jmp .get_mask
.near32:
    cmp al, 0x1A
    jne .near33
    jmp .colour_page
.near33:
.done:
    ret
.one:
    mov al, bl
    and al, 0x1F
    mov ah, bh
    call ac_out
    ret
.overscan:
    mov al, 0x11
    mov ah, bh
    call ac_out
    ret
.all:
    mov si, dx
    xor bl, bl
.all_each:
    mov ah, [es:si]
    mov al, bl
    call ac_out
    inc si
    inc bl
    cmp bl, 16
    jb .all_each
    mov ah, [es:si]
    mov al, 0x11
    call ac_out
    ret
.blink:
    mov al, [B_MODE]
    call mode_entry
    jc .done
    mov ah, [cs:si+35+0x10]
    and ah, 0xF7
    and byte [B_MODEREG], 0xDF
    test bl, 1
    jz .blink_set
    or ah, 0x08
    or byte [B_MODEREG], 0x20
.blink_set:
    mov al, 0x10
    call ac_out
    ret
.read_one:
    mov al, bl
    call ac_read
    mov [bp+F_BX+1], al
    ret
.read_overscan:
    mov al, 0x11
    call ac_read
    mov [bp+F_BX+1], al
    ret
.read_all:
    mov di, dx
    xor bl, bl
.read_each:
    mov al, bl
    call ac_read
    mov [es:di], al
    inc di
    inc bl
    cmp bl, 17
    jb .read_each
    ret
.dac_one:
    mov al, bl
    mov dx, 0x3C8
    out dx, al
    inc dx
    mov al, [bp+F_DX+1]
    out dx, al
    mov al, ch
    out dx, al
    mov al, cl
    out dx, al
    ret
.dac_block:
    mov al, bl
    mov si, dx
    mov dx, 0x3C8
    out dx, al
    inc dx
    mov ax, cx
    shl cx, 1
    add cx, ax
    test cx, cx
    jnz .near34
    jmp .done
.near34:
.dac_block_each:
    mov al, [es:si]
    out dx, al
    inc si
    loop .dac_block_each
    ret
.dac_read:
    mov al, bl
    mov dx, 0x3C7
    out dx, al
    add dx, 2
    in al, dx
    mov [bp+F_DX+1], al
    in al, dx
    mov [bp+F_CX+1], al
    in al, dx
    mov [bp+F_CX], al
    ret
.dac_read_block:
    mov al, bl
    mov di, dx
    mov dx, 0x3C7
    out dx, al
    add dx, 2
    mov ax, cx
    shl cx, 1
    add cx, ax
    test cx, cx
    jnz .near35
    jmp .done
.near35:
.dac_read_each:
    in al, dx
    mov [es:di], al
    inc di
    loop .dac_read_each
    ret
.set_mask:
    mov al, bl
    mov dx, 0x3C6
    out dx, al
    ret
.get_mask:
    mov dx, 0x3C6
    in al, dx
    mov [bp+F_BX], al
    ret
.colour_page:
    mov word [bp+F_BX], 0
    ret

; AL = the VGA's attribute controller register AL.
ac_read:
    push dx
    push ax
    call ac_reset
    pop ax
    mov dx, 0x3C0
    out dx, al
    inc dx
    in al, dx
    push ax
    call ac_reset
    mov dx, 0x3C0
    mov al, 0x20
    out dx, al
    pop ax
    pop dx
    ret

; ---------------------------------------------------------------------------------------------------------------
; AH = 11h: fonts.
fonts:
    cmp al, 0x30
    jne .near36
    jmp .info
.near36:
    cmp al, 0x20
    jne .near37
    jmp .int1f
.near37:
    cmp al, 0x21
    jne .near38
    jmp .user_graphics
.near38:
    cmp al, 0x22
    jne .near39
    jmp .g14
.near39:
    cmp al, 0x23
    jne .near40
    jmp .g8
.near40:
    cmp al, 0x24
    jne .near41
    jmp .g16
.near41:
    cmp al, 0x03
    jne .near42
    jmp .block
.near42:
    mov ah, al
    and ah, 0x0F
    cmp ah, 0x04
    jbe .near43
    jmp .done
.near43:
    cmp ah, 0x03
    jne .near44
    jmp .done
.near44:
    ; Loads: 0 the caller's, 1 8x14, 2 8x8, 4 8x16; 1xh also sets the screen for the height.
    push ds
    call font_planes
    mov al, [bp+F_AX]
    and al, 0x0F
    cmp al, 0
    jne .rom
    mov bx, [bp+F_BX]
    mov cx, [bp+F_CX]
    mov dx, [bp+F_DX]
    mov si, [bp+F_BP]
    push es
    pop ds
    call load_font
    jmp .loaded
.rom:
    mov bh, 14
    cmp al, 1
    je .rom_font
    mov bh, 8
    cmp al, 2
    je .rom_font
    mov bh, 16
.rom_font:
    mov al, bh
    call font_for_height
    jc .loaded
    mov bl, [bp+F_BX]
    mov cx, 256
    xor dx, dx
    push cs
    pop ds
    call load_font
.loaded:
    pop ds
    call text_planes
    test byte [bp+F_AX], 0x10
    jz .done
    mov al, [bp+F_AX]
    mov bh, 14
    and al, 0x0F
    cmp al, 1
    je .recalc
    mov bh, 8
    cmp al, 2
    je .recalc
    mov bh, 16
    cmp al, 4
    je .recalc
    mov bh, [bp+F_BX+1]
.recalc:
    call recalc
.done:
    ret
.block:
    mov ah, bl
    mov al, 3
    call seq_out
    ret
.int1f:
    push ds
    xor ax, ax
    mov ds, ax
    mov ax, [bp+F_BP]
    mov [0x7C], ax
    mov [0x7E], es
    pop ds
    ret
.user_graphics:
    push ds
    xor ax, ax
    mov ds, ax
    mov ax, [bp+F_BP]
    mov [0x10C], ax
    mov [0x10E], es
    pop ds
    mov [B_CHARH], cx
    ret
.g14:
    mov si, font14
    mov cx, 14
    jmp .graphics_rom
.g8:
    mov si, font8
    mov cx, 8
    jmp .graphics_rom
.g16:
    mov si, font16
    mov cx, 16
.graphics_rom:
    push ds
    xor ax, ax
    mov ds, ax
    mov [0x10C], si
    mov [0x10E], cs
    pop ds
    mov [B_CHARH], cx
    ret
.info:
    mov ax, [B_CHARH]
    mov [bp+F_CX], ax
    mov al, [B_ROWS]
    mov [bp+F_DX], al
    mov bl, bh
    xor bh, bh
    cmp bl, 7
    jbe .near45
    jmp .done
.near45:
    cmp bl, 1
    ja .rom_pointer
    ; 0: INT 1Fh's, 1: INT 43h's.
    push ds
    xor ax, ax
    mov ds, ax
    mov si, 0x7C
    test bl, bl
    jz .vector
    mov si, 0x10C
.vector:
    mov ax, [si]
    mov [bp+F_BP], ax
    mov ax, [si+2]
    mov [bp+F_ES], ax
    pop ds
    ret
.rom_pointer:
    shl bx, 1
    mov ax, [cs:bx+font_pointers]
    mov [bp+F_BP], ax
    mov [bp+F_ES], cs
    ret

font_pointers:
    dw 0, 0, font14, font8, font8 + 1024, font14, font16, font16

; Sets the text screen for characters BH lines high: rows, the CRTC's character height, the cursor.
recalc:
    call cur_kind
    cmp al, KIND_TEXT
    je .near46
    jmp .done
.near46:
    mov al, [B_MODE]
    call mode_entry
    jnc .near47
    jmp .done
.near47:
    ; Lines on the screen: the mode's rows times its height.
    mov al, [cs:si+1]
    inc al
    mul byte [cs:si+2]
    div bh
    mov cl, al
    dec al
    mov [B_ROWS], al
    mov al, bh
    xor ah, ah
    mov [B_CHARH], ax
    ; The page: rows times columns times two.
    mov al, cl
    mul byte [B_COLS]
    shl ax, 1
    mov [B_PAGESIZE], ax
    mov ah, [cs:si+10+9]
    and ah, 0xE0
    mov al, bh
    dec al
    or ah, al
    mov al, 9
    call crtc_out
    mov al, cl
    mul bh
    dec ax
    mov ah, al
    mov al, 0x12
    call crtc_out
    mov ah, bh
    dec ah
    mov al, 0x14
    cmp byte [B_MODE], 7
    jne .cursor
    call crtc_out
.cursor:
    mov cx, [B_CURTYPE]
    call cursor_shape
.done:
    ret

; ---------------------------------------------------------------------------------------------------------------
; AH = 12h: alternate select.
alt_select:
    cmp bl, 0x10
    je .info
    cmp byte [cs:card_vga], 0
    je .done
    cmp bl, 0x30
    jne .near48
    jmp .ok
.near48:
    cmp bl, 0x31
    jne .near49
    jmp .ok
.near49:
    cmp bl, 0x32
    jne .near50
    jmp .ok
.near50:
    cmp bl, 0x33
    jne .near51
    jmp .ok
.near51:
    cmp bl, 0x34
    je .emulation
    cmp bl, 0x36
    je .screen
.done:
    ret
.info:
    xor ax, ax
    cmp word [B_CRTC], 0x3B4
    jne .colour
    inc ah
.colour:
    mov al, [cs:memory_code]
    mov [bp+F_BX], ax
    mov al, [B_SWITCHES]
    and al, 0x0F
    xor ah, ah
    mov [bp+F_CX], ax
    ret
.emulation:
    and byte [B_INFO], 0xFE
    and al, 1
    or [B_INFO], al
    jmp .ok
.screen:
    push ax
    mov dx, 0x3C4
    mov al, 1
    out dx, al
    inc dx
    in al, dx
    pop bx
    and al, 0xDF
    test bl, 1
    jz .on
    or al, 0x20
.on:
    out dx, al
.ok:
    mov byte [bp+F_AX], 0x12
    ret

; ---------------------------------------------------------------------------------------------------------------
; AH = 13h: write string ES:BP, CX long, at DH, DL on page BH; AL bit 0 moves the cursor, bit 1 says the string
; has an attribute after each character (else BL is used).
write_string:
    mov bl, bh
    and bx, 7
    shl bx, 1
    push word [bx+B_CURPOS]
    push bx
    mov [bx+B_CURPOS], dx
    mov si, [bp+F_BP]
    mov cx, [bp+F_CX]
.each:
    jcxz .end
    push cx
    mov al, [es:si]
    inc si
    mov bl, [bp+F_BX]
    test byte [bp+F_AX], 2
    jz .attr
    mov bl, [es:si]
    inc si
.attr:
    push si
    push es
    mov bh, [bp+F_BX+1]
    mov ah, 1
    call tty
    pop es
    pop si
    pop cx
    dec cx
    jmp .each
.end:
    pop bx
    pop ax
    test byte [bp+F_AX], 1
    jnz .done
    mov [bx+B_CURPOS], ax
    mov al, [bp+F_BX+1]
    cmp al, [B_PAGE]
    jne .done
    call update_cursor
.done:
    ret

; ---------------------------------------------------------------------------------------------------------------
; AH = 1Ah: the display combination (VGA).
display_combination:
    cmp byte [cs:card_vga], 0
    je .done
    mov bx, 0x0008
    cmp word [B_CRTC], 0x3B4
    jne .colour
    mov bx, 0x0007
.colour:
    cmp al, 0
    jne .set
    mov [bp+F_BX], bx
.set:
    mov byte [bp+F_AX], 0x1A
.done:
    ret

; ---------------------------------------------------------------------------------------------------------------
; Filled in by Limoniter: the modes' registers, the DAC's colours and the fonts.
mode_table:
    times 20 * 64 db 0
dac_ega:
    times 192 db 0
dac_cga:
    times 192 db 0
dac_mono:
    times 192 db 0
dac_256:
    times 768 db 0
font8:
    times 2048 db 0
font14:
    times 256 * 14 db 0
font16:
    times 256 * 16 db 0
rom_checksum:
    db 0
rom_end:
