"""Makes tables.bin, what the DSP's MP3 decoder looks things up in, and tables.h with where each is in it (bytes)."""
import json, math, struct, sys

s = json.load(open(sys.argv[1]))
words, places = [], {}

def dsp(v):
    """AT&T's floating point: a two's complement mantissa of 1 to 2, or -2 to -1, and an exponent more by 128."""
    if v == 0:
        return 0
    m, e = math.frexp(v)            # 0.5 to 1
    m, e = m * 2, e - 1
    if m == -1:
        m, e = -2.0, e - 1
    f = round(m * (1 << 23))
    if f == 1 << 24:
        f, e = 1 << 23, e + 1
    if f == -(1 << 23):
        f, e = -(1 << 24), e - 1
    fraction = f - (1 << 23) if f > 0 else f + (1 << 24)
    return (0x80000000 if f < 0 else 0) | fraction << 8 | e + 128

def place(name, values):
    places[name] = len(words) * 4
    words.extend(values)

def floats(name, values):
    place(name, [dsp(v) for v in values])

# |x| to the power of four thirds, and the same less than nothing.
powers = [n ** (4 / 3) for n in range(8207)]
floats('POWERS', powers)
floats('NEGATIVE', [-p for p in powers])

# Huffman codes, eight bits at a time. A leaf: bits 0-4 the code's length, 5-9 that and its signs', 10-13 x, 18-21 y,
# 24 whether x has a sign, 30 whether more bits may follow. Another table: bit 31, 0-4 the eight bits gone, 5-9 how far
# down the next bits are to be shifted, and from 10 where it is in longwords.
def codes(entries):
    table = []
    def level(at, prefix, depth, width):
        for i in range(1 << width):
            code = prefix << width | i
            leaf = [(c, l, e) for c, l, e in entries if l <= depth + width and code >> (depth + width - l) == c]
            if leaf:
                (_, l, e), = leaf
                table[at + i] = e(l - depth)
                continue
            longer = [l for c, l, _ in entries if l > depth + width and c >> (l - depth - width) == code]
            if not longer:
                table[at + i] = 1 | 1 << 5          # no such code: a bit's skipped
                continue
            more = min(8, max(longer) - depth - width)
            there = len(table)
            table.extend([0] * (1 << more))
            table[at + i] = 1 << 31 | width | (32 - more) << 5 | there << 10
            level(there, code, depth + width, more)
    table.extend([0] * 256)
    level(0, 0, 0, 8)
    return table

for t, (c, bits) in s['pairs'].items():
    side = int(len(c) ** 0.5)
    more = int(t) >= 16
    def leaf(i):
        x, y = divmod(i, side)
        nx, ny = x > 0, y > 0
        return lambda l: l | (l + nx + ny) << 5 | x << 10 | y << 18 | nx << 24 | (more and 15 in (x, y)) << 30
    place(f'PAIRS_{t}', codes([(c[i], bits[i], leaf(i)) for i in range(len(c))]))
for name, (c, bits) in zip('AB', s['quads']):
    # Which of four aren't nothing, from the top bit down.
    place(f'QUADS_{name}', codes([(c[i], bits[i], (lambda i: lambda l: l | i << 28)(i)) for i in range(16)]))

# The alias butterflies: eight cs and eight ca.
ci = [-0.6, -0.535, -0.33, -0.185, -0.095, -0.041, -0.0142, -0.0037]
floats('ALIAS', [1 / math.sqrt(1 + c * c) for c in ci] + [c / math.sqrt(1 + c * c) for c in ci])

# 36 points from 18: those that aren't another's mirror image, 0 to 8 and 18 to 26.
pi = math.pi
def long(i, k):
    return math.cos(pi / 72 * (2 * i + 19) * (2 * k + 1))
floats('LONG', [long(i, k) for i in [*range(9), *range(18, 27)] for k in range(18)])
# And their windows, with the mirror's sign in them, for each of the four sorts of block: 0 to 17 and 18 to 35.
def window(sort, i):
    whole = math.sin(pi / 36 * (i + 0.5))
    if sort == 1:
        return whole if i < 18 else 1 if i < 24 else math.sin(pi / 12 * (i - 18 + 0.5)) if i < 30 else 0
    if sort == 3:
        return 0 if i < 6 else math.sin(pi / 12 * (i - 6 + 0.5)) if i < 12 else 1 if i < 18 else whole
    return whole
floats('WINDOWS', [window(sort, i) * (-1 if 9 <= i < 18 else 1) for sort in range(4) for i in range(36)])
# Three blocks of 12 from 18 lines that take turns, windowed and added up.
short = [[0.0] * 18 for _ in range(36)]
for w in range(3):
    for i in range(12):
        for k in range(6):
            short[6 + 6 * w + i][3 * k + w] += math.sin(pi / 12 * (i + 0.5)) * math.cos(pi / 24 * (2 * i + 7) * (2 * k + 1))
floats('SHORT', [v for row in short for v in row])

# 32 lines to the synthesis window's vector: points 16 to 31 and 49 to 64, each of 16 sums (even) or differences (odd).
floats('MATRIX', [math.cos(m * (2 * k + 1) * pi / 64) for m in [*range(16, 32), *range(49, 65)] for k in range(16)])
# The window, twice round, by the age of what it's for. For each of the first sixteen samples and its mirror image.
d = s['window']
def taps(j):
    row = []
    for n in range(32):
        i, odd = divmod((15 - n) % 16, 2)
        if j <= 16:
            v = d[64 * i + 32 + j if odd else 64 * i + j]
        else:
            v = d[64 * i + 32 + j] if odd else -d[64 * i + j]
        row.append(v * 32768)
    return row
floats('TAPS', [v for j in range(17) for m in ([j] if j in (0, 16) else [j, 32 - j]) for v in taps(m)])

open('tables.bin', 'wb').write(struct.pack(f'>{len(words)}I', *words))
with open('tables.h', 'w') as h:
    for name, at in places.items():
        h.write(f'#define T_{name} {at}\n')
with open('bands.h', 'w') as h:
    for name in 'long', 'short':
        h.write(f'static const short {name}_bands[9][{len(s[name][0])}] = {{\n' + ''.join('    {' + ', '.join(map(str, r)) + '},\n' for r in s[name]) + '};\n')
    # What the left has of a sound both share, by its place: and for the right, from the other end.
    left = [math.tan(p * pi / 12) / (1 + math.tan(p * pi / 12)) if p < 6 else 1 for p in range(7)]
    for name, more in ('shared_whole', 1), ('shared_half', math.sqrt(2)):
        h.write(f'static const unsigned {name}[7] = {{' + ', '.join(f'{dsp(v * more):#x}' for v in left) + '};\n')
    h.write('static const unsigned quarters[4] = {' + ', '.join(f'{dsp(2 ** (q / 4)) & ~0xFF:#x}' for q in range(4)) + '};\n')
print(len(words) * 4, 'bytes', places)
with open('tables.inc', 'w') as h:
    for name, at in places.items():
        h.write(f'T_{name} = {at}\n')
