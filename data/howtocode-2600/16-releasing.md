# 16. Releasing

[‹ A small whole game](15-a-small-whole-game.md) · [Contents](README.md) · [Further reading ›](17-further-reading.md)

## The file

A 2600 cartridge file is the ROM's bytes and nothing else: no header, no name. Its size is 2K, 4K, 8K, 16K or 32K. It's called `.a26` or `.bin`; `.a26` says what it is.

Because there's no header, an emulator has to **guess how it switches banks**, from the size and from the bytes. For the ordinary kinds, it guesses right:

| Size | Taken for |
|---|---|
| 2K, 4K | no banks |
| 8K | F8, unless it looks like something else |
| 16K | F6 |
| 32K | F4 |
| any of those, with the first 128 bytes of each bank repeated | the same, with the Superchip |

If you use anything rarer, name the file for it. Stella takes the kind from the ending: `game.e0`, `game.3f`.

Make one for each TV, and say which is which in the name: `duckrow-ntsc.a26`, `duckrow-pal.a26`. A SECAM one is worth making if the PAL one's colours don't work there ([chapter 9](09-colours-and-tv-systems.md)).

    limoniter --assemble ch15_game.asm duckrow-ntsc.a26 TV=0
    limoniter --assemble ch15_game.asm duckrow-pal.a26 TV=1
    limoniter --assemble ch15_game.asm duckrow-secam.a26 TV=2

## Before you let go of it

- **Every frame is 262 lines** (312 on PAL and SECAM): in the title, in the game, in the change from one to the other, and when everything happens at once. Stella shows the count.
- **It starts from anything.** In Stella, turn on random RAM, random TIA registers, random processor registers and, for a bank-switched game, a random starting bank (its developer settings). Start it twenty times.
- **RESET and SELECT do something sensible**, whenever they're pressed.
- **Black and white**: turn the colour off. Can you still play?
- **Both sockets.** Joystick in the wrong one? Nothing should happen, not something strange.
- **Two emulators.** Stella and MAME were written separately. If they disagree, you're relying on something you don't know about.
- **A real one**, if you can, or somebody who has one. There's more than one model, and their TIAs aren't quite the same at the edges: anything that writes `HMOVE` at an odd moment, or a register on the very cycle it's drawn, is worth a look on several.

## On a real 2600

A **flash cartridge** goes in the slot and takes games from a card or a cable. The Harmony cartridge (<https://harmony.atariage.com/Site/Harmony.html>) takes an SD card, and gives a list to choose from. The PlusCart (<https://github.com/Al-Nafuur/United-Carts-of-Atari>), which grew from the UnoCart, fetches them over Wi-Fi, and its source is published. Check what yours says about bank switching before you use a rare kind.

A **cartridge of its own**, with a label and a box, is still the proper way to finish a 2600 game, and there are people who make them in small runs. AtariAge (<https://atariage.com/>) has been the centre of that for years. They'll want the `.a26`, and to know the bank switching.

## Giving it away

Put in the package:

- the cartridge files, one for each TV;
- a text file: what the controls are, what each switch does, which controller, which TV, and who made it;
- the source, if you're willing. Half of what's in this guide is known because somebody was.

Pouët (<https://www.pouet.net/>) lists demos for the 2600, and AtariAge's forums are where games are shown, played and improved. Post it before it's finished. They'll find the 263-line frame.

[‹ A small whole game](15-a-small-whole-game.md) · [Contents](README.md) · [Further reading ›](17-further-reading.md)
