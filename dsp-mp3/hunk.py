# hunk.py PROGRAM.elf PROGRAM : a program linked at 0 with its relocations kept (ld -q) as an Amiga load file, of one
# hunk for everything in it and one for what is to be cleared. CC0.
import struct, sys
b = open(sys.argv[1], 'rb').read()
at = struct.unpack('>I', b[32:36])[0]; size, count, names = struct.unpack('>3H', b[46:52])
S = [dict(zip('name type flags addr offset size link info align entry'.split(), struct.unpack('>10I', b[at+i*size:at+i*size+40]))) for i in range(count)]
kept = [s for s in S if s['flags'] & 2 and s['size']]
bss = [s for s in kept if s['type'] == 8]; there = [s for s in kept if s['type'] != 8]
edge = min(s['addr'] for s in bss); end = max(s['addr'] + s['size'] for s in bss)
assert max(s['addr'] + s['size'] for s in there) <= edge and min(s['addr'] for s in there) == 0
image = bytearray((edge + 3) // 4 * 4)
for s in there: image[s['addr']:s['addr'] + s['size']] = b[s['offset']:s['offset'] + s['size']]
relocs = [[], []]
for s in S:
    if s['type'] != 4 or not S[s['info']]['flags'] & 2: continue
    for i in range(0, s['size'], 12):
        where, info, _ = struct.unpack('>IIi', b[s['offset'] + i:s['offset'] + i + 12]); kind = info & 255
        symbol = S[s['link']]['offset'] + (info >> 8) * 16; section = struct.unpack('>H', b[symbol + 14:symbol + 16])[0]
        if kind in (0, 4, 5, 6): continue                     # nothing, or by distance
        assert kind == 1, f'a relocation of kind {kind} at {where:x}'
        to = struct.unpack('>I', image[where:where + 4])[0]
        if section < 0xFF00 and S[section]['type'] == 8: relocs[1].append(where); image[where:where + 4] = struct.pack('>I', to - edge & 0xFFFFFFFF)
        else: relocs[0].append(where)
# Distances from the one to the other wouldn't come out right.
L = lambda *n: struct.pack(f'>{len(n)}I', *n)
zero = (end - edge + 3) // 4
out = L(0x3F3, 0, 2, 0, 1, len(image) // 4, zero) + L(0x3E9, len(image) // 4) + image
if relocs[0] or relocs[1]:
    out += L(0x3EC)
    for n, places in enumerate(relocs):
        if places: out += L(len(places), n, *sorted(places))
    out += L(0)
out += L(0x3F2) + L(0x3EB, zero) + L(0x3F2)
open(sys.argv[2], 'wb').write(out)
print(f'{sys.argv[2]}: {len(out)} bytes, {len(image)} loaded and {zero * 4} cleared')
