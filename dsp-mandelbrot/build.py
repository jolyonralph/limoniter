#!/usr/bin/env python3
"""The DSP3210's part of the AAA Tests' Mandelbrot, assembled and put into src/starters/amiga_aaa_tests.s.

With --check nothing's written, and it fails if what's there isn't what the sources make. dspasm is the example of that name:
cargo build --release --examples -p limoniter-dsp3210; $DSPASM says where it is."""
import os, re, subprocess, sys, tempfile
here = os.path.dirname(os.path.abspath(__file__))
starter = os.path.join(here, '../src/starters/amiga_aaa_tests.s')
dspasm = os.environ.get('DSPASM', '/root/lwt/target-amiga/release/examples/dspasm')

def assembled(name, origin):
    with tempfile.TemporaryDirectory() as d:
        out = os.path.join(d, 'out')
        subprocess.run([dspasm, os.path.join(here, name), origin, out], check=True, stdout=subprocess.DEVNULL)
        return open(out, 'rb').read()

def longs(b):
    w = ['$' + b[i:i + 4].hex().upper() for i in range(0, len(b), 4)]
    return ''.join('\tdc.l\t' + ','.join(w[i:i + 8]) + '\n' for i in range(0, len(w), 8))

program, loader = assembled('mandelbrot.dsp', '5003F220'), assembled('load.dsp', '0')
assert len(program) <= 0x10000 - 0xF220, 'too long for the DSP'
new = 'DspProgram:\n' + longs(loader[:-4]) + f'DspJob:\tdc.l\t0,{len(program) // 4 - 1}\n' + longs(program)
text = open(starter).read()
old = re.search(r'DspProgram:\n(?:(?:DspJob:)?\tdc\.l\t.*\n)+', text).group()
if '--check' in sys.argv:
    sys.exit(old != new and 'amiga_aaa_tests.s has another program than these sources make')
open(starter, 'w').write(text.replace(old, new))
