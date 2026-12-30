# compare.py ANSWERS : what K33Test said (its file, or what came down the serial port) beside what's expected. CC0.
import pathlib, sys
def read(path):
    lines = (line.strip('\0\r ') for line in pathlib.Path(path).read_text('latin-1').splitlines())
    return dict(line.split('=', 1) for line in lines if '=' in line)
want, got = read(pathlib.Path(__file__).parent / 'results/expected.txt'), read(sys.argv[1])
wrong = 0
for name, value in want.items():
    if got.get(name) != value:
        look = name.startswith('~'); wrong += not look
        print('look ' if look else 'WRONG', name, 'expected', value, 'got', got.get(name, 'nothing'))
print(f'{len(want)} answers, {wrong} wrong')
sys.exit(wrong > 0)
