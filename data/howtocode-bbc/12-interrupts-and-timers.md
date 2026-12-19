# 12. Interrupts and timers

[‹ Sound](11-sound.md) · [Contents](README.md) · [Discs and tapes ›](13-discs-and-tapes.md)

An interrupt stops the 6502 between two instructions, sends it to a routine, and then lets it go on as if nothing had happened. The MOS lives by them. This chapter puts one of yours in front, to change a colour half way down the picture.

Before you do: if all you want is to be called once a frame, use **event 4** ([chapter 4](04-the-mos.md)). It's less work, and works on everything.

## Where they come from

On the BBC Micro, two chips make most of them, both **6522 VIAs**. Each has two ports, two timers and some other things, and sixteen registers.

| | Address | |
|---|---|---|
| System VIA | `&FE40` | the MOS's. Vertical sync, the keyboard, the joysticks' end of conversion, and a timer that goes off a hundred times a second |
| User VIA | `&FE60` | **yours**, apart from the printer's port |

The MOS's hundredth of a second runs the clock, the sound and the keyboard's repeat. That's why you shouldn't leave interrupts off for long: much over 2 milliseconds, and something will be missed.

In each VIA, register 13 says which of its interrupts have happened, and register 14 which are allowed:

| Bit | |
|---|---|
| 7 | any of them (in 13); 1 to allow and 0 to stop (writing 14) |
| 6 | timer 1 |
| 5 | timer 2 |
| 1 | CA1: on the system VIA, **the vertical sync** |
| 0 | CA2: on the system VIA, the keyboard |

## Going first

Every interrupt goes through **IRQ1V**, at `&204`, before the MOS has looked to see what it is. When you get there:

- the MOS has put **A in `&FC`**, so A is free
- X and Y haven't been saved. Keep them if you use them.

Then either it's yours, and you deal with it, load A from `&FC` and `RTI`; or it isn't, and you jump to the address that was in the vector before. There's nothing between.

You mustn't call the MOS from here. If you want to take as little of its time as possible, use **IRQ2V** at `&206`, where the interrupts go that the MOS didn't recognise. It's later by as long as the MOS takes to look at all its own.

## Timer 1

The user VIA's timer 1 counts down, 1 a microsecond, and interrupts as it gets past zero. Write the low half of the count to `&FE64`, then the high half to `&FE65`, and it's away. Read `&FE64`, and the interrupt is cleared. Bit 6 of `&FE6B` makes it start again by itself; with 0 there it goes once.

Once is what we want, because we're going to start it again at each vertical sync.

## Two colours of sky

`ch12_split.asm` changes the background from red to blue half way down. The sum is the whole trick:

- The vertical sync's interrupt comes 30 lines before the top of the picture ([chapter 6](06-the-6845-and-the-video-ula.md)).
- We want line 128.
- So that's 158 lines, at 64 microseconds each: 10,112.
- Less 12 lines, because we come early. More about that below.
- Less what it takes to start the timer and to get to the palette, so that the change happens off the edge of the picture. 44 was found by trying it.

```asm
.interrupt
  LDA sys_ifr : AND #2 : BNE vertical_sync
  BIT user_ifr : BVS timer      \ BIT puts bit 6 in V
  JMP (old)
.timer
  LDA user_t1l                  \ clears the interrupt
.not_yet
  LDA user_t1h : CMP #&FD : BCS not_yet
  BACKGROUND 4
  LDA #&40 : STA sys_ier        \ the MOS's timer waits
  LDA irq_a
  RTI
.vertical_sync
  LDA #LO(delay) : STA user_t1l
  LDA #HI(delay) : STA user_t1h
  BACKGROUND 1
  LDA #&C0 : STA sys_ier        \ and goes on
  JMP (old)                     \ the MOS wants it too
```

![Red at the top and blue at the bottom, with a line of text in each](images/split.png)

Four things in it are worth a closer look.

**The vertical sync is shared.** We notice it, use it, and pass it on without clearing it. If we cleared it, `OSBYTE 19` would never come back, and nor would event 4.

**The interlace is off.** Normally the BBC Micro shifts every other picture down by half a line, and that moves the vertical sync by half a line against the picture. The split would tremble. Register 8 of the 6845 set to 0 stops it, and you'll want that for anything timed this way.

**It comes early, and waits.** The MOS has a timer of its own, 100 times a second, and while it's being dealt with, our interrupt has to wait. That can be several lines, and the split jumps down the screen for a frame or two, every few seconds. It's easy to miss when you test it, and everybody else will see it. So ours is set 12 lines early, and then watches the timer, which carries on past 0 to `&FFFF` and down. When its top half gets to `&FC`, 12 lines have gone, however late we started.

**The MOS's timer is held** from the split to the vertical sync, or the same thing would happen to the vertical sync's interrupt, and we'd start counting late. Writing `&40` to `&FE4E` stops timer 1's interrupts, and `&C0` starts them again. It's less than a hundredth of a second, so the MOS misses nothing: its interrupt is only late.

What's left is a few microseconds, since an interrupt waits for the instruction it's in to finish. So the changeover is aimed at the edge of the picture, where there are 24 microseconds in every 64 in which nobody can see it.

For more than one split, start the timer again in the timer's own part, and count which one you're at.

## The other timer

Timer 2 of the user VIA is yours as well, and it's good for **timing code**. Set it to `&FFFF`, run the routine, and read it: what's gone is how many microseconds it took, or half the cycles. Interrupts land in the middle of it, so do it between an `SEI` and a `CLI`.

## The Electron

It has no VIAs, and no timers to set. Its ULA gives two interrupts a frame at fixed places, and one of them is in the middle of the picture. [Chapter 17](17-the-electron.md) uses it.

## Putting it back

Whatever you change, put back before you leave: the vector, with interrupts off; and your timer's permission to interrupt, by writing `&40` to `&FE6E`. A timer that goes off after your program has gone will jump into whatever has been loaded over it. It doesn't happen straight away, which makes it hard to find.

[‹ Sound](11-sound.md) · [Contents](README.md) · [Discs and tapes ›](13-discs-and-tapes.md)
