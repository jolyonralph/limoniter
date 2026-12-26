//! A bootable DOS floppy made from files: a boot sector of our own that loads FreeDOS's KERNEL.SYS, and a plain
//! FAT12 file system with everything in its root folder. Retro, Machines, Tests starts its machines from one.

use std::path::Path;

const SECTOR: usize = 512;

/// The boot sector's code from byte 62. KERNEL.SYS is the disk's first file and so lies in one piece from the first
/// sector of data: it's read a sector at a time to 0060:0000, over where the boot sector was, which moves up 64K first;
/// there it's started with the drive in BL, as FreeDOS's own
/// boot sector does.
const BOOT_CODE: &str = "
        bits 16
        cpu 8086
        org 7C3Eh
start:  cli
        xor ax,ax
        mov ds,ax
        cld
        mov ax,1000h
        mov es,ax
        mov si,7C00h
        mov di,si
        mov cx,100h
        rep movsw
        jmp 1000h:moved
moved:  mov ss,ax
        mov sp,7C00h
        mov ds,ax
        sti
        mov [drive],dl
        mov ax,60h
        mov es,ax
next:   mov ax,[lba]
        xor dx,dx
        div word [7C18h]
        mov cl,dl
        inc cl
        xor dx,dx
        div word [7C1Ah]
        mov ch,al
        mov dh,dl
        mov dl,[drive]
        mov di,4
again:  mov ax,0201h
        xor bx,bx
        int 13h
        jnc read
        xor ah,ah
        int 13h
        dec di
        jnz again
        mov si,bad
say:    lodsb
        or al,al
        jz stop
        mov ah,0Eh
        mov bx,7
        int 10h
        jmp say
stop:   hlt
        jmp stop
read:   mov ax,es
        add ax,20h
        mov es,ax
        inc word [lba]
        dec word [left]
        jnz next
        mov bl,[drive]
        xor bh,bh
        jmp 60h:0
bad:    db 'The disk could not be read.',0
drive:  db 0
lba     equ 7DFAh
left    equ 7DFCh
";

/// The floppies made: bytes, sectors a cluster, root entries, media byte, sectors a table, sectors a track.
const SHAPES: [(usize, usize, usize, u8, usize, u16); 2] = [(368_640, 2, 112, 0xFD, 2, 9), (737_280, 2, 112, 0xF9, 3, 9)];

/// A name as a directory has it.
pub fn short_name(name: &str) -> Result<[u8; 11], String> {
    let (stem, ending) = name.split_once('.').unwrap_or((name, ""));
    let fine = |s: &str, most: usize| s.len() <= most && s.bytes().all(|c| c.is_ascii_graphic() && !b".\"*+,/:;<=>?[\\]|".contains(&c));
    if stem.is_empty() || !fine(stem, 8) || !fine(ending, 3) {
        return Err(crate::i18n::tf!("{name} isn't a name DOS can have."));
    }
    let mut out = [b' '; 11];
    for (to, from) in out[..8].iter_mut().zip(stem.bytes()) {
        *to = from.to_ascii_uppercase();
    }
    for (to, from) in out[8..].iter_mut().zip(ending.bytes()) {
        *to = from.to_ascii_uppercase();
    }
    Ok(out)
}

/// Makes the smallest floppy that holds the files, the first of them the kernel. `label` is up to eleven characters.
pub fn make(label: &str, files: &[(&str, &[u8])]) -> Result<Vec<u8>, String> {
    let shape = SHAPES.iter().find(|(bytes, per_cluster, root, _, fat, _)| {
        let data = bytes / SECTOR - 1 - 2 * fat - root * 32 / SECTOR;
        files.iter().map(|(_, b)| b.len().div_ceil(per_cluster * SECTOR)).sum::<usize>() <= data / per_cluster && files.len() < *root
    });
    let &(bytes, per_cluster, root, media, fat_sectors, per_track) = shape.ok_or_else(|| crate::i18n::tr("The files don't fit on a floppy.").to_string())?;
    let isa = crate::asm::x86::X86;
    let made = crate::asm::assemble(&isa, Path::new("boot.asm"), BOOT_CODE, &|_| Err(String::new()));
    if !made.ok() {
        return Err(made.problems.iter().map(|p| format!("{p:?}")).collect::<Vec<_>>().join("\n"));
    }
    let code = made.image(0x7C3E, made.highest().unwrap_or(0x7C3E));
    let root_at = 1 + 2 * fat_sectors;
    let data_at = root_at + root * 32 / SECTOR;
    let mut disk = vec![0u8; bytes];
    disk[data_at * SECTOR..].fill(0xF6);
    let mut word = |at: usize, n: usize| disk[at..at + 2].copy_from_slice(&(n as u16).to_le_bytes());
    word(11, SECTOR);
    word(14, 1);
    word(17, root);
    word(19, bytes / SECTOR);
    word(22, fat_sectors);
    word(24, usize::from(per_track));
    word(26, 2);
    word(510, 0xAA55);
    word(0x1FA, data_at);
    word(0x1FC, files.first().map_or(1, |(_, b)| b.len().div_ceil(SECTOR).max(1)));
    disk[..11].copy_from_slice(b"\xEB\x3C\x90LIMONITR");
    disk[13] = per_cluster as u8;
    disk[16] = 2;
    disk[21] = media;
    disk[62..62 + code.len()].copy_from_slice(&code);
    let mut fat = vec![0u8; fat_sectors * SECTOR];
    let mut link = |cluster: usize, to: usize| {
        let at = cluster * 3 / 2;
        if cluster.is_multiple_of(2) {
            fat[at] = to as u8;
            fat[at + 1] = fat[at + 1] & 0xF0 | (to >> 8) as u8;
        } else {
            fat[at] = fat[at] & 0x0F | (to << 4) as u8;
            fat[at + 1] = (to >> 4) as u8;
        }
    };
    link(0, 0xF00 | usize::from(media));
    link(1, 0xFFF);
    // 1 January 2026, so the same files always make the same disk.
    let date = ((2026 - 1980) << 9 | 1 << 5 | 1u16).to_le_bytes();
    let mut volume = [b' '; 11];
    for (to, from) in volume.iter_mut().zip(label.bytes()) {
        *to = from.to_ascii_uppercase();
    }
    disk[root_at * SECTOR..][..11].copy_from_slice(&volume);
    disk[root_at * SECTOR + 11] = 0x08;
    disk[root_at * SECTOR + 24..][..2].copy_from_slice(&date);
    let mut cluster = 2;
    for (slot, (name, content)) in files.iter().enumerate() {
        let entry = root_at * SECTOR + (slot + 1) * 32;
        disk[entry..entry + 11].copy_from_slice(&short_name(name)?);
        disk[entry + 11] = 0x20;
        disk[entry + 24..entry + 26].copy_from_slice(&date);
        disk[entry + 28..entry + 32].copy_from_slice(&(content.len() as u32).to_le_bytes());
        let clusters = content.len().div_ceil(per_cluster * SECTOR);
        if clusters > 0 {
            disk[entry + 26..entry + 28].copy_from_slice(&(cluster as u16).to_le_bytes());
            let at = (data_at + (cluster - 2) * per_cluster) * SECTOR;
            disk[at..at + content.len()].copy_from_slice(content);
            for n in 0..clusters {
                link(cluster + n, if n + 1 == clusters { 0xFFF } else { cluster + n + 1 });
            }
            cluster += clusters;
        }
    }
    for copy in 0..2 {
        disk[(1 + copy * fat_sectors) * SECTOR..][..fat.len()].copy_from_slice(&fat);
    }
    Ok(disk)
}

/// A little program that's DOS's shell: it goes to drive C, runs one program there with nothing else in memory (a
/// shell of FreeDOS's size leaves too little for some), and when that ends starts the real shell from drive A.
const STARTER: &str = "
        bits 16
        cpu 8086
        org 100h
        mov sp,stack
        mov bx,40h
        mov ah,4Ah
        int 21h
        mov ax,cs
        mov [block1+4],ax
        mov [block2+4],ax
        mov dl,2
        mov ah,0Eh
        int 21h
        mov dx,folder
        mov ah,3Bh
        int 21h
        mov dx,program
        mov bx,block1
        call run
        jnc ended
        mov dx,missing
        mov ah,9
        int 21h
        jmp shell
ended:  mov ax,0003h
        int 10h
; The shell finds its AUTOEXEC.BAT on the drive it's started from.
shell:  xor dl,dl
        mov ah,0Eh
        int 21h
        mov dx,command
        mov bx,block2
        call run
        jmp shell
run:    push ds
        pop es
        mov ax,4B00h
        int 21h
        mov ax,cs
        mov ds,ax
        mov es,ax
        ret
block1: dw 0,args1,0,0,0,0,0
block2: dw 0,args2,0,0,0,0,0
missing: db 'The program could not be started.',13,10,'$'
command: db 'A:\\COMMAND.COM',0
args2:  db 7,' A:\\ /P',13
";

/// The starter for a program on drive C, such as `KEEN1.EXE` or `GEMAPPS\\GEMSYS\\GEMVDI.EXE`, begun in its own folder with
/// its arguments.
pub fn starter(program: &str, arguments: &str) -> Result<Vec<u8>, String> {
    let bytes = |text: &str| text.bytes().map(|b| b.to_string()).collect::<Vec<_>>().join(",");
    let tail = if arguments.is_empty() { String::new() } else { format!(" {arguments}") };
    let args = format!("args1: db {}{}{},13\n", tail.len(), if tail.is_empty() { "" } else { "," }, bytes(&tail));
    // Within the 1K it keeps for itself: the PSP, this, and the stack above it.
    let source = format!("{STARTER}folder: db {},0\nprogram: db {},0\n{args}stack equ 400h\n", bytes(&format!("\\{}", program.rsplit_once('\\').map_or("", |(f, _)| f))), bytes(&format!("C:\\{program}")));
    let made = crate::asm::assemble(&crate::asm::x86::X86, Path::new("run.asm"), &source, &|_| Err(String::new()));
    if !made.ok() || made.highest().is_none_or(|h| h > 0x340) {
        return Err(made.problems.iter().map(|p| format!("{p:?}")).collect::<Vec<_>>().join("\n"));
    }
    Ok(made.image(0x100, made.highest().unwrap_or(0x100)))
}
