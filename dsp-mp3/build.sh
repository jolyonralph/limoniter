#!/bin/bash
# The DSP's part: tables.bin, and decode.bin, which begins with start.dsp's. dspasm and mp3jobs are in $BIN: cargo build --release --examples -p limoniter-dsp3210.
set -e
BIN=${BIN:-/root/lwt/target-amiga/release/examples}; DSPASM=${DSPASM:-$BIN/dspasm}
cd "$(dirname "$0")"; mkdir -p build
python3 tables.py standard.json > build/tables.txt; mv tables.bin tables.h tables.inc bands.h build/
cat build/tables.inc decode.dsp > build/all.dsp
$DSPASM build/all.dsp 5003F220 build/inner.bin > build/inner.txt
$DSPASM start.dsp 0 build/start.bin > build/start.txt
python3 - <<'P'
inner = open('build/inner.bin', 'rb').read(); start = open('build/start.bin', 'rb').read()
assert len(inner) <= 0x10000 - 0xF220, f'{len(inner)} bytes is too many for the DSP'
assert len(inner) // 4 <= 2048
open('build/decode.bin', 'wb').write(start + (len(inner) // 4 - 1).to_bytes(4, 'big') + inner)
open('build/decode.h', 'w').write(f'#define GIVEN {len(start) - 16}\n')
print(len(inner), 'bytes of', 0x10000 - 0xF220, 'in the DSP')
P
