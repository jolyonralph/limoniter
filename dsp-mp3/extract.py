"""The standard's tables (ISO/IEC 11172-3, Tables B.3, B.7 and B.8, and 13818-3's), as numbers, from a source that has them.

Only run once: `standard.json` is what it made. The Huffman code words and the window are the standard's own; everything
else a decoder needs is worked out in tables.py."""
import json, re, sys
src = open(sys.argv[1] + '/layer3/codebooks.rs').read()
syn = open(sys.argv[1] + '/synthesis.rs').read()
def numbers(text, name):
    body = re.search(name + r'\s*:\s*\[[^\]]*\]\s*=\s*\[(.*?)\];', text, re.S).group(1)
    return [float(v) if '.' in v else int(v, 0) for v in re.findall(r'-?(?:0x[0-9A-Fa-f]+|\d+(?:\.[\d_]*)?(?:e-?\d+)?)', body.replace('_', ''))]
out = {'pairs': {}}
for t in (1, 2, 3, 5, 6, 7, 8, 9, 10, 11, 12, 13, 15, 16, 24):
    out['pairs'][t] = [numbers(src, f'MPEG_CODES_{t}'), numbers(src, f'MPEG_BITS_{t}')]
out['quads'] = [[numbers(src, f'MPEG_QUADS_CODES_{q}'), numbers(src, f'MPEG_QUADS_BITS_{q}')] for q in 'AB']
out['window'] = numbers(syn, 'SYNTHESIS_D')
assert len(out['window']) == 512
for codes, bits in list(out['pairs'].values()) + out['quads']:
    assert len(codes) == len(bits) and sum(2.0 ** -b for b in bits) <= 1
com = open(sys.argv[1] + '/layer3/common.rs').read()
def rows(name):
    body = com[com.index(name + ':'):]
    body = re.sub(r'//.*', '', body[body.index('=') + 1:body.index('\n];')])
    return [[int(v) for v in re.findall(r'\d+', row)] for row in re.findall(r'\[([\d\s,]*\d[\d\s,]*)', body)]
out['long'] = rows('SFB_LONG_BANDS')
# Of one of three blocks.
out['short'] = [[v // 3 for v in row[::3]] for row in rows('SFB_SHORT_BANDS')]
assert [len(r) for r in out['long'] + out['short']] == [23] * 9 + [14] * 9 and all(r[-1] == 576 for r in out['long']) and all(r[-1] == 192 for r in out['short'])
json.dump(out, open('standard.json', 'w'))
print({t: len(c) for t, (c, _) in out['pairs'].items()}, out['window'][:3], max(out['window']))
