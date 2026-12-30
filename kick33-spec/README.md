# Kickstart 3.3, for both ROMs

- `SPEC.md`: what 3.3 adds to 3.1, as programs see it.
- `test/`: K33Test, which asks all of it, with its source. `K33Test.adf` starts it.
- `results/expected.txt`: what it says when all's well. `compare.py ANSWERS` shows what differs.

To run it with no window (Limoniter's Amiga by itself):

    amirun --model aaa --rom KICKSTART --adf K33Test.adf --frames 3300 --serial --out DIR --accelerator 68040-40
    python3 compare.py DIR/serial.bin

`--model a5000` is the one with a 68040 at 33 MHz. A stock `aaa`, a 68EC030, needs about 9000 frames.
CC0, all of it.
