#!/bin/bash
# build.sh: AAA-Demo-Disk.adf from the sources in this repository, with a boot block of our own. CC0.
# It needs limoniter (or LIMONITER=path), amitools' xdftool (or XDFTOOL=path), Python 3 and, for the boot block's code,
# the m68k-linux-gnu tools (kick33-spec/test/Makefile), or BOOT=file with it already assembled.
set -e
cd "$(dirname "$0")"; top=../..; made=$(mktemp -d); trap 'rm -r "$made"' EXIT
for p in Tests:amiga_aaa_tests Bench:amiga_bench Boing:amiga_aaa_boing; do
    "${LIMONITER:-limoniter}" --assemble $top/src/starters/${p#*:}.s "$made/${p%%:*}"
done
if [ -z "$BOOT" ]; then
    BOOT=$made/boot.bin
    m68k-linux-gnu-gcc -m68000 -c $top/kick33-spec/test/boot.S -o "$made/boot.o"
    m68k-linux-gnu-objcopy -O binary -j .text "$made/boot.o" "$BOOT"
fi
echo Tests > "$made/start"
"${XDFTOOL:-xdftool}" "$made/disk.adf" format "AAA Demos" ofs + makedir s + write "$made/start" s/startup-sequence \
    + write "$made/Tests" Tests + write "$made/Bench" Bench + write "$made/Boing" Boing + write ReadMe ReadMe
python3 $top/kick33-spec/test/bootblock.py "$BOOT" "$made/disk.adf"
cp "$made/disk.adf" AAA-Demo-Disk.adf
