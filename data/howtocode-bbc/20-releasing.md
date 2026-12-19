# 20. Releasing

[‹ A small whole game](19-a-small-whole-game.md) · [Contents](README.md) · [Further reading ›](21-further-reading.md)

It works on your machine. This chapter is about everybody else's.

## The disc

Give people a disc image: an **`.ssd`** file, which every emulator takes, and every gadget that plays a disc image on a real machine. F9 makes one. **It must start with SHIFT and BREAK**, so it needs a `!BOOT`, which F9's has. Don't make anybody type.

Name the files as DFS likes: seven characters, capitals. If there's a loading picture, let it be quick.

For the Electron, make a **tape** too, a `.uef` file. Most Electrons had nothing else.

Put a text file beside them with the keys, the machines it runs on, and how to reach you.

## Try it on

| | Why |
|---|---|
| a Model B with a DFS | the usual one |
| a Model B with a second processor switched on | is your load address right? ([chapter 15](15-the-tube.md)) |
| a Master | new MOS, new processor, and PAGE is lower |
| an Electron, if you say it runs there | speed |
| a machine with a high PAGE | some have more ROMs than you |
| with no joystick | does it drift? |
| with one | does it work? |

The machine list on the built-in machine's panel does most of those with a click. Then use somebody else's emulator, written by other people from other evidence: **b2**, **BeebEm** or **jsbeeb** for the BBC Micro, and **Elkulator** for the Electron. Where two disagree about your program, you've found something that depends on a detail, and a real machine has the last word.

Best of all, ask somebody who has a real machine. The people at [stardot.org.uk](https://stardot.org.uk/) have all of them, and are kind about it.

## Before you let it go

- **Leave everything as you found it.** Vectors, events, the palette, the joystick channels, the keyboard's buffer. Then ESCAPE, and see that BASIC still works. Run it twice in a row.
- **Turn off what you don't deal with.** If ESCAPE does nothing sensible, stop it with `OSBYTE 200`.
- **Take out the red bands**, the cheat and the `PRINT`s.
- **Play it for an hour.** Then leave the title running all night.
- **Let somebody else play it**, and say nothing. Watch what they press. Whatever they get wrong is in your game and not in them.

## Flashing

Screens that flash quickly, especially red ones and especially whole ones, can give some people a seizure. No more than three flashes a second is the usual advice. If yours does more, change it, or say so at the start, in words, on a screen that stays still.

## Give away the source

You learnt from other people's. Say what licence it has, or nobody can use it: this guide's is CC0, which is the simplest there is. And write down how to build it. In ten years that'll be you, wondering.

[‹ A small whole game](19-a-small-whole-game.md) · [Contents](README.md) · [Further reading ›](21-further-reading.md)
