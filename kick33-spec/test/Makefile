# K33Test, with GCC for the 68000 family and Python. CC0.
CC = m68k-linux-gnu-gcc-11
LD = m68k-linux-gnu-ld
FLAGS = -m68030 -msoft-float -O1 -fomit-frame-pointer -ffreestanding -fno-builtin -fno-strict-aliasing -fno-pic -fno-stack-protector -fno-asynchronous-unwind-tables -fwrapv -nostdinc -w
K33Test: start.S k33test.c link.ld hunk.py
	@mkdir -p build
	$(CC) -m68030 -c start.S -o build/start.o
	$(CC) $(FLAGS) -std=gnu99 -c k33test.c -o build/k33test.o
	cd build && $(LD) -q -e _start -Ttext 0 -z max-page-size=4 -T ../link.ld -o K33Test.elf start.o k33test.o $$($(CC) -m68030 -msoft-float -print-libgcc-file-name)
	python3 hunk.py build/K33Test.elf K33Test
boot: boot.S bootblock.py
	@mkdir -p build
	$(CC) -m68000 -c boot.S -o build/boot.o
	m68k-linux-gnu-objcopy -O binary -j .text build/boot.o build/boot.bin
	python3 bootblock.py build/boot.bin ../K33Test.adf
