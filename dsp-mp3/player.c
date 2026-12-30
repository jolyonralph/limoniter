/* DSPlayer: plays MP3s on an Amiga with a DSP3210. The DSP decodes them, and this only has the files, the window and the
   clock to look after. With AAA's chips Mary's fifth and sixth channels play them from video RAM by themselves; on an
   Amiga 3000+ the DSP's serial port does, from the memory it shares, to the sixteen-bit converters on it.

   Files are its arguments, or icons selected with its own, or are asked for. */
#include "layer3.h"
#include "build/tables.h"
#include "build/decode.h"

typedef volatile u32 port;
struct registers { long d0, d1, d2, d3, d4, d5, d6, d7, a0, a1, a2, a3, a4; };
long call(void *base, long offset, const struct registers *);
#define CALL(base, offset, ...) call(base, offset, &(struct registers){__VA_ARGS__})
#define A(x) ((long)(x))
#define LONG(p, o) (*(long *)((char *)(p) + (o)))
#define WORD(p, o) (*(short *)((char *)(p) + (o)))
#define BYTE(p, o) (*(u8 *)((char *)(p) + (o)))
#define EXEC (*(void **)4)
static void *dos, *graphics, *intuition, *timer;

/* exec */
#define AllocMem(n, kind) (void *)CALL(EXEC, -198, .d0 = (n), .d1 = (kind))
#define FreeMem(p, n) CALL(EXEC, -210, .a1 = A(p), .d0 = (n))
#define CacheClearU() CALL(EXEC, -636, .d0 = 0)
#define OpenLibrary(name, version) (void *)CALL(EXEC, -552, .a1 = A(name), .d0 = (version))
#define CloseLibrary(base) CALL(EXEC, -414, .a1 = A(base))
#define GetMsg(port) (void *)CALL(EXEC, -372, .a0 = A(port))
#define ReplyMsg(message) CALL(EXEC, -378, .a1 = A(message))
#define CHIP 0x10002
#define ANY 0x10001

extern u8 decoder[], tables[];
u32 tables_at;

/* ---- The DSP. */
#define DSP_STATUS (*(port *)0xDD005C)
#define DSP_CONTROL (*(volatile u8 *)0xDD0080)
static int have_dsp(void)
{
    if (DSP_STATUS == 0xFFFFFFFF)
        return 0;
    DSP_CONTROL = 0;
    return (DSP_STATUS & 0xF0) == 0;
}
/* The Amiga 3000+'s sound, which the DSP looks at between the parts of a job (see decode.dsp). The ring's two halves are of
   seven frames each: what the port's DMA can count. */
#define HALF 7
static int codec;
static struct {
    u32 ask, state, at, last, half, other, whole, control, now;
} codec_sound __attribute__((aligned(16)));

static void start_dsp(u32 work, u32 job)
{
    u32 *given = (u32 *)(decoder + GIVEN);
    DSP_CONTROL = 0;
    given[0] = A(tables);
    given[1] = work;
    given[2] = job;
    given[3] = codec ? A(&codec_sound) : 0;
    CacheClearU();
    /* It begins at what's in address 0, and puts 0 back there. */
    *(port *)0 = A(decoder);
    DSP_CONTROL = 0x81;
}

/* ---- The sound. */
#define SLOTS 16
#define SLOT 1152
#define DMACONX (*(port *)0xDFF290)
#define CHANNEL(n) ((port *)(0xDFF4A0 + (n) * 24))
#define BOTH 0x30000
#define SIXTEEN 0x10
#define FINE 0x20
static short *sound;                    /* SLOTS of SLOT for the left, and as many for the right */
static struct job *jobs;
static u8 *work;
static struct decoder d;
static u8 bars[SLOTS][32];
static u32 took[SLOTS];
static int slots = SLOTS;               /* as many as are used */
static struct header kind;              /* what the file's frames are all like */
static int made, done, playing, first;  /* frames: given to the DSP, had from it; the one the sound began with */
static u32 began, colour, period;
static long volume = 0x7FF;

static u32 now(void)                    /* in the system's E clock */
{
    static u32 clock[2];
    CALL(timer, -60, .a0 = A(clock));
    return clock[1];
}
static u32 address(const void *p) { return A(p); }
/* Where a frame's sound goes. */
static short *place(int frame)
{
    return sound + frame % slots * kind.samples * (codec ? 4 : 1);
}

/* Which frame's being heard. */
static int heard(void)
{
    /* Colour clocks and 64ths of them, a long time of which wouldn't fit 32 bits. */
    u32 samples;
    unsigned long long clocks;
    if (!playing)
        return first;
    clocks = (unsigned long long)(now() - began) * 5 * 64;
    samples = clocks / period;
    /* The clock's too short for hours, so its beginning is moved on. */
    while (samples >= (u32)kind.samples * 64) {
        u32 on = (u32)kind.samples * 64;
        u32 e = (u32)((unsigned long long)on * period / 320);
        began += e;
        first += 64;
        samples -= on;
    }
    return first + samples / kind.samples;
}
/* Has the DSP start or stop the sound, and waits till it has, which is a part of a job at most. */
static void ask_codec(int on)
{
    u32 t = now();
    codec_sound.ask = on;
    do
        CacheClearU();
    while (*(volatile u32 *)&codec_sound.state != on && now() - t < 40000);
}
static void stop_sound(void)
{
    first = heard();
    playing = 0;
    if (codec)
        ask_codec(0);
    else
        DMACONX = BOTH;
}
static void set_volume(void)
{
    if (codec) {
        /* In steps of a decibel and a half: how many it takes to be no louder than this. The second half of each of its
           frames has that, for both sides, and that its line outputs are on. */
        int down = 0, i;
        long louder = 0x7FF;
        while (down < 63 && louder > volume)
            louder = louder * 215 / 256, down++;
        for (i = 0; i < 2 * HALF * SLOT; i++)
            ((u32 *)sound)[i * 2 + 1] = 0x80000000 | down << 24 | down << 16;
        CacheClearU();
        return;
    }
    CHANNEL(0)[3] = CHANNEL(1)[3] = volume << 20;
}
/* From a frame on, round and round the slots. */
static void start_sound(int frame)
{
    int n, slot = frame % slots, left = slots - slot;
    u32 t;
    if (playing)
        return;
    if (codec) {
        u32 half = HALF * kind.samples * 8;
        codec_sound.half = A(sound);
        codec_sound.other = codec_sound.half + half;
        codec_sound.whole = half - 4;
        codec_sound.now = codec_sound.at = A(place(frame));
        codec_sound.last = (HALF - slot % HALF) * kind.samples * 8 - 4;
        ask_codec(1);
        began = now();
        first = frame;
        playing = 1;
        return;
    }
    DMACONX = BOTH;
    t = now();
    while (now() - t < 200)
        ;
    for (n = 0; n < 2; n++) {
        port *c = CHANNEL(n);
        /* One channel's for both ears. */
        c[0] = A(sound + (kind.channels == 2 ? n * SLOTS * SLOT : 0) + slot * kind.samples);
        c[1] = left * kind.samples;
        c[2] = period << 16;
        c[5] = SIXTEEN | FINE | (n ? 1 : 2);
    }
    set_volume();
    DMACONX = 0x80000200 | BOTH;
    began = now();
    first = frame;
    playing = 1;
    /* And what's after that: read when the last of it has gone. */
    while (now() - began < 1500)
        ;
    for (n = 0; n < 2; n++) {
        port *c = CHANNEL(n);
        c[0] = A(sound + (kind.channels == 2 ? n * SLOTS * SLOT : 0));
        c[1] = SLOTS * kind.samples;
    }
}
/* The converters have a crystal of their own, so what's heard is put right by the ring's halves as each begins. */
static void keep_time(void)
{
    static u32 last;
    u32 at = *(volatile u32 *)&codec_sound.now;
    int frame, off;
    if (!codec || !playing || at == last)
        return;
    last = at;
    if (at != codec_sound.half && at != codec_sound.other)
        return;
    frame = heard();
    /* The nearest that's where it is. */
    off = (frame + HALF - (at == codec_sound.other ? HALF : 0)) % (2 * HALF);
    if (frame < off - HALF)
        return;
    first = frame - off + HALF;
    began = now();
}
/* What the codec's told: its rate and stereo, and the crystal for that. 0 if it hasn't got the rate. */
static u32 codec_control(int rate, int channels)
{
    static const struct { u16 rate, says; } rates[] = {{44100, 0x282}, {48000, 0x301}, {32000, 0x181}, {22050, 0x182}, {16000, 0x081}, {11025, 0x082}, {8000, 0x001}};
    int i;
    for (i = 0; i < 7; i++)
        if (rates[i].rate == rate)
            return (u32)(rates[i].says >> 4) << 16 | (channels == 2 ? 0x40000 : 0) | (rates[i].says & 15) << 12 | 0x200;
    return 0;
}

/* ---- The file. */
#define BUFFER 131072
static u8 *file;
static long handle, size, at, have, start;      /* `at` and `have` in the buffer, whose first byte is `from` */
static long from, frames;
static int ended, more_silence;
static u8 title[64], artist[64];
static u8 name[256];

static void fill_file(void)
{
    long i, n;
    if (ended || have - at > BUFFER / 2)
        return;
    if (have) {
        for (i = 0; i < have - at; i += 4)
            *(long *)(file + i) = *(long *)(file + (at & ~3) + i);
        i = at & ~3;
        from += i, have -= i, at -= i;
    }
    n = CALL(dos, -42, .d1 = handle, .d2 = A(file + have), .d3 = (BUFFER - have) & ~511);
    if (n <= 0)
        ended = 1;
    else
        have += n;
}
/* Whole blocks from where one begins, as a filing system copies any others a block at a time. */
static void go_to(long place)
{
    from = place & ~511, at = place & 511, have = 0, ended = 0;
    CALL(dos, -66, .d1 = handle, .d2 = from, .d3 = -1);
    fill_file();
}
/* To the next frame, if there is one: a header, with another where it says the next will be. */
static int find_frame(struct header *h, int same)
{
    struct header next;
    for (;;) {
        fill_file();
        if (have - at < 4)
            return 0;
        if (read_header(file + at, h) && (!same || (h->rate == kind.rate && h->channels == kind.channels && h->samples == kind.samples))) {
            if (at + h->length + 4 > have) {
                if (ended)
                    return at + h->length <= have;
            } else if (read_header(file + at + h->length, &next) && next.rate == h->rate && next.lsf == h->lsf)
                return 1;
            else if (same && ended && at + h->length + 128 >= have)
                return 1;
        }
        at++;
    }
}
static u32 four(const u8 *p) { return (u32)p[0] << 24 | p[1] << 16 | p[2] << 8 | p[3]; }
static void copy_text(u8 *to, const u8 *p, int n, int wide)
{
    int i = 0, big = 1;
    if (wide && n >= 2 && (p[0] == 0xFF || p[0] == 0xFE))
        big = p[0] == 0xFE, p += 2, n -= 2;
    while (n > 0 && i < 63) {
        int c = wide ? (big ? p[0] << 8 | p[1] : p[1] << 8 | p[0]) : p[0];
        p += 1 + wide, n -= 1 + wide;
        if (!c)
            break;
        to[i++] = c < 256 ? c : '?';
    }
    while (i && to[i - 1] == ' ')
        i--;
    to[i] = 0;
}
/* The title and artist of ID3's second kind, at the file's beginning. What's after it is where the sound is. */
static void read_names(void)
{
    title[0] = artist[0] = 0;
    start = 0;
    if (have > 10 && file[0] == 'I' && file[1] == 'D' && file[2] == '3') {
        int old = file[3] < 3, head = old ? 6 : 10;
        long end, p = 10;
        start = 10 + ((file[6] & 127) << 21 | (file[7] & 127) << 14 | (file[8] & 127) << 7 | (file[9] & 127));
        end = start < have ? start : have;
        while (p + head < end && file[p]) {
            const u8 *f = file + p;
            long n = old ? f[3] << 16 | f[4] << 8 | f[5] : file[3] > 3 ? (f[4] & 127) << 21 | (f[5] & 127) << 14 | (f[6] & 127) << 7 | (f[7] & 127) : (long)four(f + 4);
            u8 *to = 0;
            if (n <= 0 || p + head + n > end)
                break;
            if (f[0] == 'T' && (old ? f[1] == 'T' && f[2] == '2' : f[1] == 'I' && f[2] == 'T' && f[3] == '2'))
                to = title;
            if (f[0] == 'T' && f[1] == 'P' && (old ? f[2] == '1' : f[2] == 'E' && f[3] == '1'))
                to = artist;
            if (to && f[head] != 3)
                copy_text(to, f + head + 1, n - 1, f[head] == 1 || f[head] == 2);
            else if (to)
                copy_text(to, f + head + 1, n - 1, 0);
            p += head + n;
        }
        go_to(start);
    }
}

/* ---- One file, from its beginning. */
static void begin_at(long frame)
{
    int i;
    stop_sound();
    DSP_CONTROL = 0;
    for (i = 0; i < SLOTS; i++) {
        jobs[i].state = 0;
        jobs[i].next = A(&jobs[(i + 1) % slots]);
        jobs[i].step = codec ? 8 : 2;
        jobs[i].apart = codec ? 2 : SLOTS * SLOT * 2;
    }
    d.have = 0;
    more_silence = 1;
    first = made = done = frame;
    codec_sound.ask = codec_sound.state = 0;
    start_dsp(A(work), A(&jobs[frame % slots]));
}
static void shut_file(void)
{
    if (playing)
        stop_sound();
    DSP_CONTROL = 0;
    if (handle)
        CALL(dos, -36, .d1 = handle);
    handle = 0;
}
static int open_file(void)
{
    struct header h;
    const u8 *p;
    shut_file();
    if (!(handle = CALL(dos, -30, .d1 = A(name), .d2 = 1005)))
        return 0;
    CALL(dos, -66, .d1 = handle, .d2 = 0, .d3 = 1);
    size = CALL(dos, -66, .d1 = handle, .d2 = 0, .d3 = -1);
    go_to(0);
    read_names();
    if (!find_frame(&h, 0))
        return 0;
    kind = h;
    start = from + at;
    if (codec && !(codec_sound.control = codec_control(h.rate, h.channels)))
        return 0;
    /* How long it is: what its first frame says, if that has no sound but a list of facts, or by its first's length. */
    p = file + at + h.data + (h.lsf ? h.channels == 2 ? 17 : 9 : h.channels == 2 ? 32 : 17);
    if ((four(p) == 0x58696E67 || four(p) == 0x496E666F) && p[7] & 1) {
        frames = four(p + 8);
        at += h.length;
        start += h.length;
    } else
        frames = (size - start) / h.length;
    if (frames < 1)
        frames = 1;
    /* On average, as its frames may not all be alike. */
    kind.kilobits = (int)((unsigned long long)(size - start) * kind.rate / (125ull * frames * kind.samples));
    period = (u32)(((unsigned long long)colour * 64 + h.rate / 2) / h.rate);
    set_volume();
    begin_at(0);
    return 1;
}
static void seek(long frame)
{
    if (frame < 0)
        frame = 0;
    if (frame >= frames)
        frame = frames - 1;
    go_to(start + (long)((unsigned long long)(size - start) * frame / frames));
    begin_at(frame);
}

/* Gives the DSP what there's room for, and starts the sound when there's enough of it. Whether there's more to come. */
static int feed(int paused)
{
    int hears, more = 1, i, ready;
    CacheClearU();
    keep_time();
    hears = heard();
    while (done < made && jobs[done % slots].state == 2) {
        /* How loud each band was, by the exponents of a few samples of it. */
        u8 *b = bars[done % slots];
        const u32 *left = (u32 *)(work + 0x3600);
        for (i = 0; i < 32; i++) {
            int t, most = 0;
            for (t = 1; t < 18; t += 4) {
                int e = left[t * 32 + i] & 255;
                if (e > most)
                    most = e;
            }
            b[i] = most;
        }
        took[done % slots] = jobs[done % slots].took;
        done++;
    }
    if (playing && hears >= done) {
        /* It's come to the end, or the file or the DSP hasn't kept up. */
        stop_sound();
        if (hears > done)
            hears = first = done;
    }
    while (made - hears < slots - 1) {
        struct header h;
        struct job *job = &jobs[made % slots];
        if (!find_frame(&h, 1)) {
            /* Silence after the last, for what's played before it's stopped. */
            for (i = 0; more_silence && codec && i < SLOT; i++)
                ((u32 *)sound)[(made % slots * kind.samples + i) % (slots * kind.samples) * 2] = 0;
            for (i = 0; more_silence && !codec && i < SLOT; i++) {
                int slot = made % SLOTS * kind.samples + i;
                if (slot >= SLOTS * kind.samples)
                    slot -= SLOTS * kind.samples;
                sound[slot] = sound[slot + SLOTS * SLOT] = 0;
            }
            more = more_silence = 0;
            break;
        }
        make_job(&d, &h, file + at, job, A(place(made)));
        at += h.length;
        CacheClearU();
        job->state = 1;
        CacheClearU();
        made++;
    }
    ready = done - hears;
    if (!playing && !paused && ready && (ready >= slots / 2 || !more))
        start_sound(hears);
    return more || hears < done || done < made;
}

/* ---- The window. */
static char *window, *rastport;
static int left_edge, top_edge, wide, line;
#define BARS 48
static u8 shown[32];
static long shown_second, shown_load, load_sum, load_count;

static void pen(int n) { CALL(graphics, -342, .a1 = A(rastport), .d0 = n); }
static void box(int x, int y, int x2, int y2)
{
    if (x2 >= x && y2 >= y)
        CALL(graphics, -306, .a1 = A(rastport), .d0 = left_edge + x, .d1 = top_edge + y, .d2 = left_edge + x2, .d3 = top_edge + y2);
}
static int length_of(const char *s)
{
    int n = 0;
    while (s[n]) n++;
    return n;
}
static int fits(const char *s, int room)
{
    int n = length_of(s);
    while (n && CALL(graphics, -54, .a1 = A(rastport), .a0 = A(s), .d0 = n) > room)
        n--;
    return n;
}
static void text(int x, int y, const char *s, int room)
{
    CALL(graphics, -240, .a1 = A(rastport), .d0 = left_edge + x, .d1 = top_edge + y + WORD(rastport, 62));
    CALL(graphics, -60, .a1 = A(rastport), .a0 = A(s), .d0 = fits(s, room));
}
static char *add(char *to, const char *s)
{
    while (*s) *to++ = *s++;
    *to = 0;
    return to;
}
static char *number(char *to, long n, int digits)
{
    char b[12];
    int i = 0;
    do b[i++] = '0' + n % 10, n /= 10; while (n || i < digits);
    while (i) *to++ = b[--i];
    *to = 0;
    return to;
}
static char *minutes(char *to, long seconds)
{
    return number(add(number(to, seconds / 60, 1), ":"), seconds % 60, 2);
}
static const char *short_name(void)
{
    const char *s = (char *)name, *last = s;
    for (; *s; s++)
        if (*s == '/' || *s == ':') last = s + 1;
    return last;
}
static void draw_names(void)
{
    static char about[128];
    char *p = about;
    pen(0);
    box(0, 0, wide - 1, line * 2 - 1);
    pen(1);
    text(0, 0, title[0] ? (char *)title : short_name(), wide);
    if (artist[0])
        p = add(add(p, (char *)artist), "   ");
    p = add(number(p, kind.rate, 1), " Hz, ");
    p = add(number(p, kind.kilobits, 1), kind.channels == 2 ? " kbit/s, stereo" : " kbit/s, mono");
    text(0, line, about, wide);
    pen(0);
    box(0, line * 2, wide - 1, line * 2 + BARS + 3);
    for (p = (char *)shown; p < (char *)shown + 32; p++)
        *p = 0;
    shown_second = shown_load = -1;
}
static void draw(int frame, int paused)
{
    static char about[64];
    int i, each = wide / 32, bottom = line * 2 + BARS + 1;
    long second = (long)((unsigned long long)frame * kind.samples / kind.rate), whole = (long)((unsigned long long)frames * kind.samples / kind.rate), load, along;
    const u8 *b = bars[frame % slots];
    for (i = 0; i < 32; i++) {
        /* 12 dB is two of an exponent: 14 of them from bottom to top. */
        int high = paused || frame >= done ? 0 : (b[i] - 113) * BARS / 15;
        if (high < 0) high = 0;
        if (high > BARS) high = BARS;
        if (high < shown[i] - 4) high = shown[i] - 4;
        if (high > shown[i])
            pen(3), box(i * each, bottom - high, i * each + each - 3, bottom - shown[i] - 1);
        else if (high < shown[i])
            pen(0), box(i * each, bottom - shown[i], i * each + each - 3, bottom - high - 1);
        shown[i] = high;
    }
    /* The DSP's time out of the sound's, over a second. */
    load_sum += took[frame % slots] >> 8;
    load_count++;
    if (second == shown_second)
        return;
    load = (long)((unsigned long long)(load_sum << 8) * kind.rate / (125000ull * kind.samples * load_count));
    load_sum = load_count = 0;
    shown_second = second;
    pen(1);
    i = 0;
    {
        char *p = minutes(about, second);
        p = minutes(add(p, " of "), whole);
        p = add(p, "   DSP3210 ");
        p = number(p, load, 1);
        p = add(p, paused ? "%  paused   " : "%           ");
    }
    CALL(graphics, -354, .a1 = A(rastport), .d0 = 1);
    text(0, bottom + 4, about, wide);
    along = (long)((unsigned long long)wide * frame / frames);
    if (along > wide) along = wide;
    pen(3);
    box(0, bottom + line + 6, along - 1, bottom + line + 11);
    pen(2);
    box(along, bottom + line + 6, wide - 1, bottom + line + 11);
}
static int open_window(void)
{
    static const char keys[] = "Space pause   Arrows move, volume   N next";
    static long tags[] = {0x80000064, 20, 0x80000065, 30, 0x80000076, 0, 0x80000077, 0, 0x8000006A, 0x200 | 0x8 | 0x400, 0x8000006B, 0x2 | 0x4 | 0x8 | 0x1000 | 0x20000,
        0x8000006E, 0, 0, 0};
    char *screen = (char *)CALL(intuition, -510, .a0 = 0), *font;
    if (!screen)
        return 0;
    font = (char *)LONG(screen, 40);        /* sc_Font: ta_Name, ta_YSize */
    line = WORD(font, 4) + 2;
    wide = 32 * 11;
    tags[5] = wide + 12;
    tags[7] = line * 4 + BARS + 24;
    tags[13] = A("DSPlayer");
    window = (char *)CALL(intuition, -606, .a0 = 0, .a1 = A(tags));
    CALL(intuition, -516, .a0 = 0, .a1 = A(screen));
    if (!window)
        return 0;
    rastport = (char *)LONG(window, 50);
    left_edge = BYTE(window, 54) + 6;
    top_edge = BYTE(window, 55) + 3;
    pen(1);
    text(0, line * 3 + BARS + 14, keys, wide);
    return 1;
}
static void say(const char *what)
{
    /* EasyStruct: to a window, or to where it was started if there's no screen for one. */
    static long easy[5];
    easy[0] = 20;
    easy[2] = A("DSPlayer");
    easy[3] = A(what);
    easy[4] = A("OK");
    if (intuition)
        CALL(intuition, -588, .a0 = A(window), .a1 = A(easy), .a2 = 0, .a3 = 0);
}

/* ---- What to play. */
static u8 *arguments[64];
static long locks[64], old_lock;
static int files;
static int ask_file(void)
{
    static long tags[] = {0x80080001, 0, 0x8008000A, 0, 0, 0};
    void *asl = OpenLibrary("asl.library", 36);
    long *r;
    int chosen = 0;
    if (!asl)
        return 0;
    tags[1] = A("Play an MP3");
    tags[2] = 0x80080002;
    tags[3] = A(window);
    r = (long *)CALL(asl, -48, .d0 = 0, .a0 = A(tags));
    if (r) {
        if (CALL(asl, -60, .a0 = A(r), .a1 = 0)) {
            const u8 *drawer = (u8 *)LONG(r, 8), *f = (u8 *)LONG(r, 4);
            int n = 0;
            while (drawer && *drawer && n < 200) name[n++] = *drawer++;
            if (n && name[n - 1] != ':' && name[n - 1] != '/') name[n++] = '/';
            while (f && *f && n < 255) name[n++] = *f++;
            name[n] = 0;
            chosen = f && n;
        }
        CALL(asl, -54, .a0 = A(r));
    }
    CloseLibrary(asl);
    return chosen;
}

static void play(void)
{
    int n = 0, paused = 0, over = 0, i;
    for (;;) {
        int more, asked = 0;
        void *message;
        if (over || !handle) {
            /* The next that can be. */
            for (;;) {
                if (n < files) {
                    if (locks[n]) {
                        long was = CALL(dos, -126, .d1 = locks[n]);
                        if (!n)
                            old_lock = was;
                    }
                    for (i = 0; i < 255 && arguments[n][i]; i++)
                        name[i] = arguments[n][i];
                    name[i] = 0;
                    n++;
                } else if (asked || files) {
                    shut_file();
                    return;
                } else {
                    asked = 1;
                    shut_file();
                    if (!ask_file())
                        return;
                }
                if (open_file())
                    break;
                shut_file();
                say("That isn't an MP3 this can play.");
                asked = 0;
            }
            over = paused = 0;
            draw_names();
        }
        fill_file();
        more = feed(paused);
        if (!more)
            over = 1;
        draw(heard(), paused);
        while ((message = GetMsg(LONG(window, 86)))) {
            long class = LONG(message, 20);
            int code = (u16)WORD(message, 24), x = WORD(message, 32) - left_edge, y = WORD(message, 34) - top_edge;
            long second = kind.rate / kind.samples, frame = heard();
            ReplyMsg(message);
            if (class == 0x200)
                return;
            if (class == 0x8 && code == 0x68 && y >= line * 3 + BARS + 6 && y <= line * 3 + BARS + 14)
                seek((long)((unsigned long long)frames * (x < 0 ? 0 : x) / wide));
            if (class != 0x400 || code & 0x80)
                continue;
            switch (code) {
            case 0x45: return;                  /* Esc */
            case 0x40:                          /* space */
                paused = !paused;
                if (paused)
                    stop_sound();
                shown_second = -1;
                break;
            case 0x36: over = 1; break;         /* N */
            case 0x4F: seek(frame - 10 * second); break;
            case 0x4E: seek(frame + 10 * second); break;
            case 0x4C: volume = volume > 0x7FF - 128 ? 0x7FF : volume + 128; set_volume(); break;
            case 0x4D: volume = volume < 128 ? 0 : volume - 128; set_volume(); break;
            }
        }
        CALL(graphics, -270, );                 /* a frame of the picture at a time */
    }
}

int player(void)
{
    static long request[16];
    char *task = (char *)CALL(EXEC, -294, .a1 = 0), *startup = 0;
    long args = 0;
    static long list[1];
    int i;
    u32 bytes = SLOTS * sizeof(struct job), sound_bytes;
    dos = OpenLibrary("dos.library", 37);
    graphics = OpenLibrary("graphics.library", 37);
    if (!LONG(task, 172)) {
        CALL(EXEC, -384, .a0 = A(task + 92));
        startup = (char *)GetMsg(task + 92);
    }
    if (!dos || !graphics)
        return 20;
    intuition = OpenLibrary("intuition.library", 37);
    if (startup) {
        long *arg = (long *)LONG(startup, 36);
        for (i = 1; i < LONG(startup, 28) && files < 64; i++) {
            locks[files] = arg[i * 2];
            arguments[files++] = (u8 *)arg[i * 2 + 1];
        }
    } else if ((args = CALL(dos, -798, .d1 = A("FILES/M"), .d2 = A(list), .d3 = 0)) && list[0])
        for (; ((u8 **)list[0])[files] && files < 63; files++)
            arguments[files] = ((u8 **)list[0])[files];
    request[8] = 0;
    BYTE(request, 8) = 5;
    if (!CALL(EXEC, -444, .a0 = A("timer.device"), .d0 = 2, .a1 = A(request), .d1 = 0))
        timer = (void *)LONG(request, 20);
    colour = LONG(EXEC, 568) * 5;
    tables_at = A(tables);
    d.address = address;
    /* Lisa instead of AAA's chips. */
    codec = (*(volatile u16 *)0xDFF07C & 0xFF) == 0xF8;
    if (codec)
        slots = 2 * HALF;
    sound_bytes = codec ? 2 * HALF * SLOT * 8 : SLOTS * SLOT * 4;
    sound = AllocMem(sound_bytes, codec ? ANY : CHIP);
    jobs = AllocMem(bytes, ANY);
    work = AllocMem(0x4800, ANY);
    file = AllocMem(BUFFER, ANY);
    if (!intuition || !timer || !sound || !jobs || !work || !file)
        say("There isn't enough memory.");
    else if (!have_dsp())
        say("This needs an Amiga with a DSP3210, as the\nAAA Amiga 5000 and the Amiga 3000+ have.");
    else if (open_window()) {
        play();
        shut_file();
        if (locks[0])
            CALL(dos, -126, .d1 = old_lock);
        CALL(intuition, -72, .a0 = A(window));
    }
    if (file) FreeMem(file, BUFFER);
    if (work) FreeMem(work, 0x4800);
    if (jobs) FreeMem(jobs, bytes);
    if (sound) FreeMem(sound, sound_bytes);
    if (timer) CALL(EXEC, -450, .a1 = A(request));
    if (args) CALL(dos, -858, .d1 = args);
    if (intuition) CloseLibrary(intuition);
    CloseLibrary(graphics);
    CloseLibrary(dos);
    if (startup) {
        CALL(EXEC, -132, );
        ReplyMsg(startup);
    }
    return 0;
}

void *memcpy(void *to, const void *what, unsigned long n) { u8 *t = to; const u8 *f = what; while (n--) *t++ = *f++; return to; }
void *memset(void *to, int what, unsigned long n) { u8 *t = to; while (n--) *t++ = what; return to; }
