SECTIONS {
 . = 0;
 .text : { start.o(.text) *(.text .text.*) *(.rodata .rodata.*) . = ALIGN(4); *(.data .data.*) . = ALIGN(4); }
 .bss : { *(.bss .bss.*) *(COMMON) . = ALIGN(4); }
 /DISCARD/ : { *(.comment) *(.note*) *(.eh_frame*) *(.gnu*) }
}
