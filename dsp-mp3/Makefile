# DSPlayer, with GCC for the 68000 family, Python and dspasm (see build.sh). Apache-2.0, as Limoniter is.
CC = m68k-linux-gnu-gcc-11
LD = m68k-linux-gnu-ld
FLAGS = -m68030 -msoft-float -O2 -fomit-frame-pointer -ffreestanding -fno-builtin -fno-strict-aliasing -fno-pic -fno-stack-protector -fno-asynchronous-unwind-tables -fwrapv -fno-delete-null-pointer-checks -nostdinc -Wall
build/DSPlayer: start.S player.c layer3.c layer3.h link.ld hunk.py build/decode.bin
	$(CC) -m68030 -c start.S -o build/start.o
	$(CC) $(FLAGS) -std=gnu99 -c player.c -o build/player.o
	$(CC) $(FLAGS) -std=gnu99 -c layer3.c -o build/layer3.o
	cd build && $(LD) -q -e _start -Ttext 0 -z max-page-size=4 -T ../link.ld -o DSPlayer.elf start.o player.o layer3.o $$($(CC) -m68030 -msoft-float -print-libgcc-file-name)
	python3 hunk.py build/DSPlayer.elf $@
build/decode.bin: decode.dsp start.dsp tables.py standard.json build.sh
	bash build.sh
