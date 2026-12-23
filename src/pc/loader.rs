//! A floppy that starts a .COM program with no DOS: an ordinary 360K FAT disk with the program on it (so DOS can
//! read it too), whose boot sector is Limoniter's own loader. It reads the program into 1000:0100h, makes it a
//! program segment prefix, and answers the DOS calls a small program makes most (characters and strings in and
//! out, the interrupt vectors, the version, ending); then it starts it. For anything more the program needs DOS.

use crate::media::write::{Addition, Blank, writer};
use std::path::Path;

const LOADER: &str = "
        bits 16
        cpu 8086
        org 7C3Eh
start:  cli
        xor ax,ax
        mov ds,ax
        mov ss,ax
        mov sp,7C00h
        sti
        mov word [20h*4],exit
        mov [20h*4+2],ax
        mov word [21h*4],i21
        mov [21h*4+2],ax
        mov ax,1000h
        mov es,ax
        mov bx,100h
        mov si,[first]
        mov di,[count]
.load:  test di,di
        jz .run
        mov ax,si
        xor dx,dx
        div word [7C18h]
        mov cl,dl
        inc cl
        xor dx,dx
        div word [7C1Ah]
        mov dh,dl
        mov ch,al
        xor dl,dl
        mov ax,0201h
        int 13h
        jc .load
        add bx,512
        inc si
        dec di
        jmp .load
.run:   mov ax,1000h
        mov ds,ax
        mov es,ax
        mov word [0],20CDh
        mov word [2],0A000h
        mov word [80h],0D00h
        cli
        mov ss,ax
        mov sp,0FFFEh
        mov word [ss:0FFFEh],0
        sti
        jmp 1000h:0100h
i21:    sti
        cmp ah,4Ch
        jne .not_exit
        jmp exit
.not_exit:
        test ah,ah
        jnz .not_end
        jmp exit
.not_end:
        cmp ah,9
        je .str
        cmp ah,2
        je .chr
        cmp ah,6
        je .direct
        cmp ah,1
        je .echo
        cmp ah,7
        je .key
        cmp ah,8
        je .key
        cmp ah,0Bh
        je .check
        cmp ah,25h
        je .setv
        cmp ah,35h
        je .getv
        cmp ah,30h
        jne .unknown
        jmp .ver
.unknown:
        xor al,al
        iret
.str:   push si
        mov si,dx
.s1:    lodsb
        cmp al,'$'
        je .s2
        call out
        jmp .s1
.s2:    pop si
        iret
.chr:   mov al,dl
        call out
        iret
.direct:
        cmp dl,0FFh
        jne .chr
        mov ah,1
        int 16h
        jz .none
        xor ah,ah
        int 16h
        mov ah,6
        cmp ah,0
        retf 2
.none:  xor al,al
        mov ah,6
        cmp al,al
        retf 2
.echo:  xor ah,ah
        int 16h
        call out
        mov ah,1
        iret
.key:   push ax
        xor ah,ah
        int 16h
        pop bx
        mov ah,bh
        iret
.check: mov ah,1
        int 16h
        mov al,0
        jz .c0
        mov al,0FFh
.c0:    mov ah,0Bh
        iret
.setv:  push es
        push di
        xor di,di
        mov es,di
        mov di,ax
        and di,0FFh
        shl di,1
        shl di,1
        mov [es:di],dx
        mov [es:di+2],ds
        pop di
        pop es
        iret
.getv:  push di
        xor di,di
        mov es,di
        mov di,ax
        and di,0FFh
        shl di,1
        shl di,1
        mov bx,[es:di]
        mov es,[es:di+2]
        pop di
        iret
.ver:   mov ax,0002h
        xor bx,bx
        xor cx,cx
        iret
out:    push ax
        push bx
        mov ah,0Eh
        mov bx,7
        int 10h
        pop bx
        pop ax
        ret
exit:   push cs
        pop ds
        mov si,ended
.e:     lodsb
        test al,al
        jz .h
        call out
        jmp .e
.h:     sti
        hlt
        jmp .h
ended:  db 13,10,'(The program has ended.)',0
        times 7DFAh-7C3Eh-($-$$) db 0
first:  dw 0
count:  dw 0
";

/// A 360K floppy with the program on it as `name`, which starts it when the PC starts.
pub fn com_floppy(name: &str, program: &[u8]) -> Result<Vec<u8>, String> {
    let mut volume = writer("loader.img", Blank::PcFloppy360.make("LIMONITER"))?;
    volume.add(None, &Addition { name: name.to_string(), bytes: program.to_vec(), ..Default::default() })?;
    let mut disk = volume.bytes().to_vec();
    let (first, count) = file_sectors(&disk, name).ok_or_else(|| crate::i18n::tr("The program couldn't be found on its floppy.").to_string())?;
    let isa = crate::asm::x86::X86;
    let made = crate::asm::assemble(&isa, Path::new("loader.asm"), LOADER, &|_| Err(String::new()));
    if !made.ok() {
        return Err(format!("loader.asm: {:?}", made.problems));
    }
    let code = made.image(0x7C3E, 0x7DFE);
    disk[0x3E..0x1FE].copy_from_slice(&code);
    disk[0..3].copy_from_slice(&[0xEB, 0x3C, 0x90]);
    disk[0x1FA..0x1FC].copy_from_slice(&first.to_le_bytes());
    disk[0x1FC..0x1FE].copy_from_slice(&count.to_le_bytes());
    disk[0x1FE] = 0x55;
    disk[0x1FF] = 0xAA;
    Ok(disk)
}

/// Where a file in the root of a FAT12 floppy starts and how many sectors it has (a new disk's files are in one
/// piece).
fn file_sectors(disk: &[u8], name: &str) -> Option<(u16, u16)> {
    let word = |at: usize| u16::from_le_bytes([disk[at], disk[at + 1]]);
    let per_cluster = u16::from(disk[0x0D]);
    let reserved = word(0x0E);
    let fats = u16::from(disk[0x10]);
    let roots = word(0x11);
    let fat_size = word(0x16);
    let root = reserved + fats * fat_size;
    let data = root + roots * 32 / 512;
    let (stem, ending) = name.rsplit_once('.').unwrap_or((name, ""));
    let mut short = [b' '; 11];
    for (i, b) in stem.bytes().take(8).enumerate() {
        short[i] = b.to_ascii_uppercase();
    }
    for (i, b) in ending.bytes().take(3).enumerate() {
        short[8 + i] = b.to_ascii_uppercase();
    }
    (0..usize::from(roots)).find_map(|n| {
        let at = usize::from(root) * 512 + n * 32;
        let entry = disk.get(at..at + 32)?;
        (entry[..11] == short).then(|| {
            let cluster = u16::from_le_bytes([entry[26], entry[27]]);
            let size = u32::from_le_bytes([entry[28], entry[29], entry[30], entry[31]]);
            (data + (cluster - 2) * per_cluster, size.div_ceil(512) as u16)
        })
    })
}
