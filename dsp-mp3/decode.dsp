// MPEG audio layer III on a DSP3210: from Huffman codes to sixteen-bit samples.
//
// The computer reads the file, the frames' headers and side information, and the scale factors, and gives this a job a
// frame: where the bits are, which codes they're in, and by how much each run of lines is to be multiplied. Everything
// after that is done here. This all runs in the chip's own memory at $5003F220, with the filter bank's history in front
// of it; the tables and what's half done are outside.
//
// A job, in longwords. They're in a ring, and are done in turn.
J_STATE = 0             // 1 for one to be done; 2 when it has been
J_CHANNELS = 4
J_GRANULES = 8
J_OUT = 12              // where the samples go, of sixteen bits
J_MS = 16               // whether channels are a sum and a difference
J_BOTH = 20             // for each granule, a list of runs that both channels share, or 0
J_BLOCKS = 28           // a block for each channel of the first granule, then of the second
J_NEXT = 44
J_STEP = 48             // bytes from a sample to the next, and from the left's to the right's
J_APART = 52
J_TOOK = 56             // when it's done, how long it took, in 12,500,000ths of a second
// A block: where its bits are (from a multiple of four), the first and the end of them; pairs in each of three regions;
// their tables, 0 for silence; how many more bits a 15 has; the table of fours; the sort of window for the first two
// bands and the rest; the runs; and how many edges between bands have aliases to be taken out.
// A run: its lines less one; what to multiply by; the first's place; and the step to the next. It ends with -1.
// A shared run: the first line it has, or -1; its lines less one; for the left and right; place; step; its band's place.

// The chip's own memory.
HISTORY = 0xE000        // 17 rows of 2 by 16, for each channel
EACH = 0x880
LINES = 0xF100          // 18 lines, or 16 sums and 16 differences
SUMS = 0xF100
DIFFERENCES = 0xF140
TURNED = 0xF148         // 18 more
BUTTERFLIES = 0xF190    // 16
TABLES = 0xF1D0         // given by whoever loads it
WORK = 0xF1D4           // 18 KB
JOB = 0xF1D8
GRANULE = 0xF1DC
CHANNEL = 0xF1E0
SLOT = 0xF1E4
ENDS = 0xF1E8           // for each channel, bytes of lines that aren't nothing
SECOND = 0xF1EC
REGION = 0xF1F4
END = 0xF1F8
BANDS = 0xF1FC
STARTED = 0xF200
SOUND = 0xF204          // or 0
COUNTER = 0x414
// The sound, on an Amiga whose sixteen bits are the DSP's own: where the ring of it is, in two halves that the serial
// port's DMA goes round by itself.
S_ASK = 0               // 1 to play, 0 to stop
S_STATE = 4             // which it's doing
S_AT = 8                // where to begin, and four bytes less than are left of that half
S_LAST = 12
S_HALF = 16             // the first and the second, and four bytes less than are in one
S_OTHER = 20
S_WHOLE = 24
S_CONTROL = 28          // what the codec's told
S_NOW = 32              // the half that's playing, or where it began in one
IOC = 0x40C
OBUF = 0x408
ODP = 0x424
OCNT = 0x42C
DMAC = 0x430
MINE = 0x5003
// What's half done, for each of two channels.
A_CHANNEL = 0x900
CODED = 0
SPECTRUM = 0x1200
OVERLAP = 0x2400
BANDED = 0x3600

begin:
    dauc = r0
    r1 = -1                     // counting down for ever
    *COUNTER = r1
    r1 = 0x23
    *0x410 = (byte) r1
    r1 = *TABLES
    r2 = (ushort24) T_ALIAS
    r1 = r1 + r2
    r2 = (ushort24) BUTTERFLIES; r2 = r2 <<| MINE
    do 0, 15
    *r2++ = a0 = *r1++
    r1 = (ushort24) HISTORY; r1 = r1 <<| MINE
    do 0, 1087
    *r1++ = r0
    r1 = *WORK
    nop
    r1 = r1 + OVERLAP
    do 0, 1151
    *r1++ = r0
    *SLOT = r0
    r3 = *SOUND
    nop
    r3 - 0
    if(eq) pcgoto wait
    nop
    // The codec's told its rate: frames of that until it says it's heard, by a bit going low, and one with that high.
    r1 = 0x38
    *0x418 = (byte) r1
    r1 = 0x580
    *0x41C = r1
    r1 = (ushort24) 0x220F00
    *IOC = r1
    r4 = r3 + S_CONTROL
    r4 = *r4
    r6 = 3
telling:
    pccall send (r18)
    r1 = r4
    pccall send (r18)
    r1 = r0
    if(r6-- >= 0) pcgoto telling
    nop
    r1 = 0x400
    r1 = r1 << 16
    pccall send (r18)
    r1 = r1 | r4
    pccall send (r18)
    r1 = r0
    pccall send (r18)
    r1 = r0
    r1 = 0x800
    *0x41C = r1
    r1 = (ushort24) 0x20E00
    *IOC = r1

wait:
    pccall sounds (r18)
    nop
    r1 = *JOB
    nop
    r2 = *r1
    nop
    r2 - 1
    if(eq) pcgoto begun
    *GRANULE = r0
    // Not so often that the other processor's slower for it.
    do 0, 150
    nop
    pcgoto wait
    nop

begun:
    r1 = *COUNTER
    nop
    *STARTED = r1
granules:
    pccall sounds (r18)
    *CHANNEL = r0
blocks:
    r1 = *JOB
    r2 = *GRANULE
    nop
    r2 = r2 << 3
    r1 = r1 + r2
    r2 = *CHANNEL
    nop
    r2 = r2 << 2
    r1 = r1 + r2
    r1 = r1 + J_BLOCKS
    r14 = *r1

// Huffman codes. r1 the bits' longwords, r2 the bit it's at, r4 where lines go, r9 the bits from there on.
    nop
    r1 = *r14++
    r2 = *r14++
    r3 = *r14++
    nop
    *END = r3
    r4 = *WORK                  // CODED, which is 0
    r3 = *CHANNEL
    nop
    r3 - 0
    if(eq) pcgoto first
    r5 = *TABLES                // POWERS, which is 0
    r4 = r4 + A_CHANNEL
first:
    r7 = 8
    r15 = 5
    r16 = -1
    r17 = 24
    r18 = 31
    r19 = (ushort24) T_NEGATIVE
    r3 = 2
    *REGION = r3
region:
    r6 = *r14
    r8 = r14 + 12
    r3 = *r8
    r8 = r14 + 24
    r21 = *r8
    r14 = r14 + 4
    r6 = r6 - 1
    if(mi) pcgoto region_done
    r3 - 0
    if(eq) pcgoto silent
    r6 = r6 - 1
pair:
    r8 = r2 >> r15
    r8 = r8 << 2
    r8 = r8 + r1
    r9 = *r8++
    r10 = *r8
    r9 = r9 << r2
    r10 = r10 >> 1
    r11 = r2 ^ r16
    r10 = r10 >> r11
    r9 = r9 | r10
    r8 = r9 >> r17
    r8 = r8 << 2
look:
    r8 = r8 + r3
    r10 = *r8
    nop
    r12 = r10
    r12 = r12 >> 30
    if(ne) pcgoto unusual
    r11 = r10 >> r7
    r9 = r9 << r10              // the code's gone, and the signs are at the top
    r12 = r10 >> r15
    r12 = r12 & 31
    r2 = r2 + r12
    r11 = r11 & 0x3C
    r11 = r11 + r5
    r12 = r9 $>> r18
    r12 = r12 & r19
    r11 = r11 + r12
    r8 = *r11
    r12 = r10 >> r17
    *r4++ = r8
    r9 = r9 << r12
    r11 = r10
    r11 = r11 >> 16
    r11 = r11 & 0x3C
    r11 = r11 + r5
    r12 = r9 $>> r18
    r12 = r12 & r19
    r11 = r11 + r12
    r8 = *r11
    if(r6-- >= 0) pcgoto pair
    *r4++ = r8
region_done:
    r8 = *REGION
    nop
    r8 = r8 - 1
    if(pl) pcgoto region
    *REGION = r8
    pcgoto fours
    nop

silent:                         // r6 is two less than the pairs
    r8 = r6 + r6
    r8 = r8 + 3
    do 0, r8
    *r4++ = r0
    pcgoto region_done
    nop

unusual:
    r12 - 1
    if(eq) pcgoto more_bits
    r12 = r10 & r18
    r9 = r9 << r10              // on to another table
    r2 = r2 + r12
    r8 = r10 >> r15
    r8 = r9 >> r8
    r8 = r8 << 2
    r11 = r10 >> r7
    r11 = r11 & 0x7FFC
    pcgoto look
    r8 = r8 + r11
more_bits:
    r2 = r2 + r12
    r11 = r10 >> r7
    pccall value (r20)
    r11 = r11 & 0x3C
    r11 = r10
    r11 = r11 >> 16
    pccall value (r20)
    r11 = r11 & 0x3C
    if(r6-- >= 0) pcgoto pair
    nop
    pcgoto region_done
    nop
value:                          // of four times what's in r11, the bits after it, and its sign
    r11 - 60
    if(ne) pcgoto signed
    nop
    pccall peek (r13)
    nop
    r8 = 32
    r8 = r8 - r21
    r8 = r9 >> r8
    r2 = r2 + r21
    r8 = r8 << 2
    r11 = r11 + r8
signed:
    r11 - 0
    if(ne) pcgoto its_sign
    nop
    return (r20)
    *r4++ = r0
its_sign:
    pccall peek (r13)
    nop
    r2 = r2 + 1
    r12 = r9 $>> r18
    r12 = r12 & r19
    r11 = r11 + r12
    r11 = r11 + r5
    r8 = *r11
    return (r20)
    *r4++ = r8
peek:                           // r9 = 32 bits from r2
    r8 = r2 >> r15
    r8 = r8 << 2
    r8 = r8 + r1
    r9 = *r8++
    r12 = *r8
    r9 = r9 << r2
    r12 = r12 >> 1
    r8 = r2 ^ r16
    r12 = r12 >> r8
    return (r13)
    r9 = r9 | r12

// Lines of 1, 0 or -1, in fours, until the bits run out.
fours:
    r3 = r14 + 24
    r3 = *r3
    r13 = *END
    r21 = *WORK
    r8 = *CHANNEL
    nop
    r8 - 0
    if(eq) pcgoto places
    nop
    r21 = r21 + A_CHANNEL
places:
    r21 = r21 + 2288            // the last place for four
    r5 = 0x80                   // 1, and what makes -1 of it
    r19 = (ushort24) 0xFF; r19 = r19 <<| 0x8000
four:
    r2 - r13
    if(ge) pcgoto coded
    r4 - r21
    if(gt) pcgoto coded
    nop
    pccall peek (r13)
    nop
    r8 = r9 >> r17
    r8 = r8 << 2
    r8 = r8 + r3
    r10 = *r8
    nop
    r9 = r9 << r10
    r12 = r10 & r18
    r2 = r2 + r12
    do 9, 3
    r8 = r9 $>> r18
    r8 = r8 & r19
    r8 = r8 ^ r5
    r11 = r10 $>> r18
    r8 = r8 & r11
    r11 = r11 & 1
    r9 = r9 << r11
    r2 = r2 + r11
    r10 = r10 << 1
    *r4++ = r8
    r13 = *END
    nop
    r2 - r13
    if(le) pcgoto four
    nop
    r4 = r4 - 16                // that wasn't four, but what follows
coded:
    r21 = r21 - 2288
    r1 = r4 - r21               // bytes of lines
    r8 = 2304
    r8 = r8 - r1
    if(le) pcgoto full
    nop
    r8 = r8 >> 2
    r8 = r8 - 1
    do 0, r8
    *r4++ = r0
full:
    r8 = r14 + 32
    r8 = *r8
    nop
    r8 - 2
    if(ne) pcgoto some
    r2 = r21 + SPECTRUM
    r1 = 2304                   // three blocks at once end anywhere
some:
    r8 = *CHANNEL
    nop
    r8 = r8 << 2
    r9 = (ushort24) ENDS; r9 = r9 <<| MINE
    r9 = r9 + r8
    *r9 = r1

// Each run of lines by its number, and to its place.
    r1 = r14 + 36
    r1 = *r1
    r3 = r2                     // SPECTRUM
    r2 = r21                    // CODED
run:
    r4 = *r1++
    nop
    r4 - 0
    if(mi) pcgoto ran
    a3 = *r1++
    r7 = *r1++
    r15 = *r1++
    r7 = r7 + r3
    do 0, r4
    *r7++r15 = a0 = a3 * *r2++
    pcgoto run
    nop
ran:
    r1 = *JOB
    nop
    r1 = r1 + J_CHANNELS
    r2 = *r1
    r3 = *CHANNEL
    nop
    r3 = r3 + 1
    r3 - r2
    if(lt) pcgoto blocks
    *CHANNEL = r3

// Two channels that are one, or a sum and a difference.
    r2 - 2
    if(ne) pcgoto apart
    r11 = *ENDS
    r12 = *SECOND
    nop
    r11 - r12
    if(lt) r11 = r12
    r10 = r11                   // bytes of lines that are sums and differences
    r13 = *JOB
    r2 = *GRANULE
    nop
    r2 = r2 << 2
    r2 = r2 + r13
    r2 = r2 + J_BOTH
    r1 = *r2
    r2 = *WORK
    nop
    r2 = r2 + SPECTRUM
    r1 - 0
    if(eq) pcgoto unshared
    nop
shared:
    r3 = *r1++
    nop
    r3 - 0
    if(mi) pcgoto unshared
    nop
    r4 = *r1++
    a2 = *r1++
    a3 = *r1++
    r6 = *r1++
    r15 = *r1++
    r7 = *r1++
    r3 - r12
    if(lt) pcgoto shared        // the right one has something there
    r7 - r10
    if(lt) r10 = r7
    r6 = r6 + r2
    r5 = r6 + A_CHANNEL
    r7 = r6                     // by a pointer of its own: one that's stored through can't be read through next
    do 1, r4
    *r5++r15 = a1 = a3 * *r6
    *r7++r15 = a0 = a2 * *r6++r15
    *ENDS = r11
    pcgoto shared
    *SECOND = r11
unshared:
    r13 = r13 + J_MS
    r13 = *r13
    nop
    r13 - 0
    if(eq) pcgoto apart
    nop
    *ENDS = r11
    *SECOND = r11
    r10 = r10 >> 2
    r10 = r10 - 1
    if(mi) pcgoto apart
    r1 = r2
    r2 = r1 + A_CHANNEL
    r3 = r1
    r4 = r2
    do 1, r10
    *r3++ = a0 = *r1 + *r2
    *r4++ = a1 = *r1++ - *r2++
apart:

// From lines to 32 bands of 18 samples, a channel at a time.
    nop
    *CHANNEL = r0
channel:
    r1 = *JOB
    r2 = *GRANULE
    nop
    r2 = r2 << 3
    r1 = r1 + r2
    r2 = *CHANNEL
    nop
    r2 = r2 << 2
    r1 = r1 + r2
    r1 = r1 + J_BLOCKS
    r14 = *r1
    r3 = (ushort24) ENDS; r3 = r3 <<| MINE
    r3 = r3 + r2
    r1 = *r3
    r5 = 0                      // bands with anything in them
    r1 = r1 - 1
    if(mi) pcgoto counted
    nop
count:
    r1 = r1 - 72
    if(pl) pcgoto count
    r5 = r5 + 1
counted:
    r6 = r14 + 64
    r6 = *r6                    // edges
    r13 = *WORK
    r2 - 0
    if(eq) pcgoto left
    r13 = r13 + SPECTRUM        // its lines
    r13 = r13 + A_CHANNEL
left:
    r6 - r5
    if(gt) r6 = r5
    r6 = r6 - 1
    if(mi) pcgoto clean
    r5 = r5 + 1
    r6 = r6 - 1
    r2 = r13 + 72
    r1 = r13 + 68
    r3 = (ushort24) BUTTERFLIES; r3 = r3 <<| MINE
    r4 = r3 + 32
    r15 = 100                   // from eight below an edge to one below the next
    r16 = 44                    // and from seven above it to the next
    r17 = -28
edge:
    do 3, 6
    a0 = *r1 * *r3
    a1 = *r1 * *r4
    *r1-- = a0 = a0 - *r2 * *r4++
    *r2++ = a1 = a1 + *r2 * *r3++
    a0 = *r1 * *r3
    a1 = *r1 * *r4
    *r1++r15 = a0 = a0 - *r2 * *r4++r17
    if(r6-- >= 0) pcgoto edge
    *r2++r16 = a1 = a1 + *r2 * *r3++r17
clean:
    r8 = 32
    r5 - r8
    if(gt) r5 = r8
    *BANDS = r5

    r1 = r13                    // lines
    r5 = r13 + OVERLAP - SPECTRUM
    r6 = r5
    r8 = r13 + BANDED - SPECTRUM
    r15 = 128
    r16 = -68
    r13 = 0
band:
    r9 = *BANDS
    nop
    r13 - r9
    if(ge) pcgoto nothing
    r10 = r8
    r2 = (ushort24) LINES; r2 = r2 <<| MINE
    do 0, 17
    *r2++ = a0 = *r1++
    r7 = r14 + 52
    r13 - 2
    if(ge) pcgoto later
    r11 = *TABLES
    pcgoto sort
    r7 = *r7
later:
    r7 = r14 + 56
    r7 = *r7
sort:
    r2 = (ushort24) LINES; r2 = r2 <<| MINE
    r7 - 2
    if(eq) pcgoto three
    r9 = 16
    r3 = (ushort24) TURNED; r3 = r3 <<| MINE
    r4 = (ushort24) T_LONG
    r4 = r4 + r11
points:
    a0 = *r2++ * *r4++
    do 0, 15
    a0 = a0 + *r2++ * *r4++
    if(r9-- >= 0) pcgoto points
    *r3++ = a0 = a0 + *r2++r16 * *r4++
    r9 = r7
    r9 = r9 << 7
    r7 = r7 << 4
    r7 = r7 + r9                // 144 of each
    r9 = (ushort24) T_WINDOWS
    r7 = r7 + r9
    r7 = r7 + r11
    r3 = r3 - 72
    do 1, 8
    a0 = *r5++
    *r8++r15 = a0 = a0 + *r3++ * *r7++
    r3 = r3 - 4
    do 1, 8
    a0 = *r5++
    *r8++r15 = a0 = a0 + *r3-- * *r7++
    r3 = r3 + 40
    do 0, 8
    *r6++ = a0 = *r3++ * *r7++
    r3 = r3 - 4
    do 0, 8
    *r6++ = a0 = *r3-- * *r7++
    pcgoto banded
    nop
three:
    r4 = (ushort24) T_SHORT
    r4 = r4 + r11
earlier:
    a0 = *r5++
    do 0, 16
    a0 = a0 + *r2++ * *r4++
    if(r9-- >= 0) pcgoto earlier
    *r8++r15 = a0 = a0 + *r2++r16 * *r4++
    r9 = 16
latter:
    a0 = *r2++ * *r4++
    do 0, 15
    a0 = a0 + *r2++ * *r4++
    if(r9-- >= 0) pcgoto latter
    *r6++ = a0 = a0 + *r2++r16 * *r4++
    pcgoto banded
    nop
nothing:
    do 0, 17
    *r8++r15 = a0 = *r5++
    do 0, 17
    *r6++ = r0
banded:
    r13 = r13 + 1
    r13 - 32
    if(lt) pcgoto band
    r8 = r10 + 4

// From 32 bands to sound: 32 samples from each of 18 lots of them.
    r13 = r10 - 124             // the first band's first
    r1 = *JOB
    nop
    r3 = r1 + J_STEP
    r17 = *r3
    nop
    r16 = -r17
    r1 = r1 + J_OUT
    r12 = *r1
    r2 = *GRANULE
    nop
    r2 - 0
    if(eq) pcgoto earlier_half
    r1 = r17
    r1 = r1 << 9                // 576 of them
    r12 = r12 + r1
    r1 = r1 >> 3
    r12 = r12 + r1
earlier_half:
    r11 = (ushort24) HISTORY; r11 = r11 <<| MINE
    r2 = *CHANNEL
    nop
    r2 - 0
    if(eq) pcgoto its_history
    r10 = *SLOT
    r11 = r11 + EACH
    r1 = *JOB
    nop
    r1 = r1 + J_APART
    r1 = *r1
    nop
    r12 = r12 + r1
its_history:
    r15 = -60
    r18 = 68
    r19 = 128
    r14 = 0
sample:
    // Sums and differences of a band and its mirror image. Odd bands' odd samples have the other sign.
    r3 = (ushort24) SUMS; r3 = r3 <<| MINE
    r4 = r3 + 64
    r2 = r13 + 124
    r14 & 1
    if(ne) pcgoto odd
    r1 = r13
    do 1, 15
    *r3++ = a0 = *r1 + *r2
    *r4++ = a1 = *r1++ - *r2--
    pcgoto folded
    nop
odd:
    do 3, 7
    *r3++ = a0 = *r1 - *r2
    *r4++ = a1 = *r1++ + *r2--
    *r3++ = a0 = -*r1 + *r2
    *r4++ = a1 = -*r1++ - *r2--
folded:
    r13 = r13 + 128
    // Into the history, half of it where this time's taps are and half where the next one's will be.
    r1 = r10
    r1 = r1 & 1
    r1 = r1 << 6
    r9 = r11 + r1               // the rows this time
    r2 = r10
    r2 = r2 << 2
    r5 = r9 + r2
    r1 = r1 ^ 64
    r8 = r11 + r1
    r8 = r8 + r2
    r6 = r8 + 128
    r7 = r5
    r1 = (ushort24) SUMS; r1 = r1 <<| MINE
    r3 = r1 + 64
    r2 = *TABLES
    r4 = (ushort24) T_MATRIX
    r2 = r2 + r4
    r4 = 6
low:
    a0 = *r1++ * *r2++
    do 0, 13
    a0 = a0 + *r1++ * *r2++
    *r5++r19 = a0 = a0 + *r1++r15 * *r2++
    a0 = *r3++ * *r2++
    do 0, 13
    a0 = a0 + *r3++ * *r2++
    if(r4-- >= 0) pcgoto low
    *r5++r19 = a0 = a0 + *r3++r15 * *r2++
    r4 = 6
high:
    a0 = *r3++ * *r2++
    do 0, 13
    a0 = a0 + *r3++ * *r2++
    *r6++r19 = a0 = a0 + *r3++r15 * *r2++
    a0 = *r1++ * *r2++
    do 0, 13
    a0 = a0 + *r1++ * *r2++
    if(r4-- >= 0) pcgoto high
    *r6++r19 = a0 = a0 + *r1++r15 * *r2++
    *r8 = a0 = -*r7             // one's only the other's opposite
    // Sixteen taps for each sample, from the first up and from the last down.
    r1 = r9
    r2 = 15
    r2 = r2 - r10
    r2 = r2 << 2
    r4 = *TABLES
    nop
    r2 = r2 + r4
    r4 = (ushort24) T_TAPS
    r2 = r2 + r4
    r5 = r12
    r6 = r17
    r6 = r6 << 5
    r12 = r12 + r6
    r6 = r12 + r16
    r4 = 13
    a0 = *r1++ * *r2++
    do 0, 13
    a0 = a0 + *r1++ * *r2++
    a0 = a0 + *r1++r18 * *r2++r18
    *r5++r17 = a1 = int16(a0)
taps:
    a0 = *r1++ * *r2++
    do 0, 13
    a0 = a0 + *r1++ * *r2++
    a0 = a0 + *r1++r15 * *r2++r18
    *r5++r17 = a1 = int16(a0)
    a0 = *r1++ * *r2++
    do 0, 13
    a0 = a0 + *r1++ * *r2++
    a0 = a0 + *r1++r18 * *r2++r18
    if(r4-- >= 0) pcgoto taps
    *r6++r16 = a1 = int16(a0)
    a0 = *r1++ * *r2++
    do 0, 13
    a0 = a0 + *r1++ * *r2++
    a0 = a0 + *r1++ * *r2++
    *r5 = a1 = int16(a0)

    r10 = r10 + 1
    r10 = r10 & 15
    r14 = r14 + 1
    r14 - 18
    if(lt) pcgoto sample
    nop

// The next channel, granule or job.
    r1 = *JOB
    nop
    r2 = r1 + J_CHANNELS
    r2 = *r2
    r3 = *CHANNEL
    nop
    r3 = r3 + 1
    r3 - r2
    if(lt) pcgoto channel
    *CHANNEL = r3
    *SLOT = r10
    r2 = r1 + J_GRANULES
    r2 = *r2
    r3 = *GRANULE
    nop
    r3 = r3 + 1
    r3 - r2
    if(lt) pcgoto granules
    *GRANULE = r3
    r2 = *COUNTER
    r3 = *STARTED
    nop
    r3 = r3 - r2
    r2 = r1 + J_TOOK
    *r2 = r3
    r2 = 2
    *r1 = r2
    r1 = r1 + J_NEXT
    r1 = *r1
    pcgoto wait
    *JOB = r1

send:                           // r1, when there's room
    if(obf) pcgoto send
    nop
    *OBUF = r1
    return (r18)
    nop

// Between the parts of a job, the sound's started, stopped, or told which half is next. It has r1 to r5.
sounds:
    r3 = *SOUND
    nop
    r3 - 0
    if(eq) pcgoto sounded
    nop
    r1 = *r3
    r4 = r3 + S_STATE
    r2 = *r4
    nop
    r1 - r2
    if(eq) pcgoto same
    nop
    *r4 = r1
    r5 = 1
    r1 - 0
    if(eq) pcgoto sounded
    *DMAC = r5
    r4 = r3 + S_AT
    r1 = *r4++
    r2 = *r4
    *ODP = r1
    *OCNT = r2
    r5 = 7
    // From the beginning of one of the codec's frames.
in_frame:
    if(sys) pcgoto in_frame
    nop
between:
    if(syc) pcgoto between
    nop
    *DMAC = r5
    nop
    nop
    nop
    nop
same:
    r1 = *r3
    r4 = r3 + S_NOW
    r1 - 0
    if(eq) pcgoto sounded
    r2 = *ODP
    nop
    *r4 = r2
    r4 = r3 + S_OTHER
    r1 = *r4++
    r5 = *r4
    r2 - r1
    if(cs) pcgoto next          // it's in the first
    *OCNT = r5
    r4 = r3 + S_HALF
    r1 = *r4
next:
    nop
    *ODP = r1
sounded:
    return (r18)
    nop
finish:
