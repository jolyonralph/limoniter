/* K33Test: asks a Kickstart 3.3 everything the specification (SPEC.md) says, by public calls and public structures alone.
   Each answer is a line, "section.name=value", on the first serial port at 115,200 baud, and a file K33Test.out if it can be
   written. Two ROMs agree if their lines are the same. A line that begins with ~ is a picture that may differ in its edges:
   it's to be looked at, not failed. The last line is "end=0". CC0, by Limoniter. */
typedef unsigned char UB; typedef unsigned short UW; typedef unsigned long UL; typedef short W;
#define P(a) ((long)(a))
extern long call(void *base, long offset, long *registers);
#define EXEC (*(void **)4)
static void *gfx, *intui, *dos, *util; static long file;

/* ---- calls: by name, with registers as they're written in the autodocs */
#define D(n) r[n]
#define A(n) r[8+(n)]
#define CALL(base, off, set) ({ long r[13] = {0}; set; call(base, off, r); })

/* ---- saying */
static void serial(char c) { volatile UW *custom = (UW *)0xDFF000; while (!(custom[0x18 / 2] & 0x2000)) {} custom[0x30 / 2] = 0x100 | (UB)c; }
static char line[200]; static int len;
static void put(char c) { line[len++] = c; }
static void text(const char *s) { while (*s) put(*s++); }
static void hex(UL v) { int i, on = 0; for (i = 28; i >= 0; i -= 4) { int d = v >> i & 15; if (d || on || !i) { on = 1; put("0123456789ABCDEF"[d]); } } }
static void done(void) { int i; put('\n'); for (i = 0; i < len; i++) serial(line[i]); if (file) CALL(dos, -48, (D(1) = file, D(2) = P(line), D(3) = len)); len = 0; }
static void say(const char *name, UL v) { text(name); put('='); hex(v); done(); }
static const char *where; static void sayin(const char *name, UL v) { text(where); put('.'); say(name, v); }
static void words(const char *name, const void *from, int count) { const UW *w = from; int i; text(where); put('.'); text(name); put('='); for (i = 0; i < count; i++) { if (i) put(' '); hex(w[i]); } done(); }
static UL crc, table[256]; static void sum(const void *from, long bytes) { const UB *b = from; if (!table[1]) { int i, k; for (i = 0; i < 256; i++) { UL c = i; for (k = 0; k < 8; k++) c = c & 1 ? c >> 1 ^ 0xEDB88320 : c >> 1; table[i] = c; } } while (bytes--) crc = crc >> 8 ^ table[(crc ^ *b++) & 255]; }
static UL sumof(const void *from, long bytes) { crc = 0xFFFFFFFF; sum(from, bytes); return ~crc; }
static void clear(void *p, long n) { UB *b = p; while (n--) *b++ = 0; }

/* ---- memory */
static void *alloc(long size, long flags) { return (void *)CALL(EXEC, -198, (D(0) = size, D(1) = flags)); }
static void unalloc(void *p, long size) { CALL(EXEC, -210, (A(1) = P(p), D(0) = size)); }

static const UL modes[7] = {0x00AA9000, 0x00AB9000, 0x00AC9000, 0x00AD9000, 0x00AE9000, 0x00BA1000, 0x00BB1000};
static const char *names[7] = {"640x480", "640x480x15", "800x560", "800x560x15", "1024x768", "320x240", "320x240x15"};

/* Whether the system has the fast memory at an address, if there's any there. It's only written to if the system hasn't. */
static int given(UL at) {
    volatile UL *there = (volatile UL *)at, *other = (volatile UL *)(at + 0x100); UL was, first, second;
    if (CALL(EXEC, -534, (A(1) = at))) return 1;
    was = *there; *there = 0x5AA5C33C; *other = 0xA55A3CC3; first = *there; second = *other; *there = was;
    return !(first == 0x5AA5C33C && second == 0xA55A3CC3);
}

/* 1: what there is */
static void versions(void) {
    where = "1"; sayin("exec.version", *(UW *)((UB *)EXEC + 20)); sayin("graphics.version", *(UW *)((UB *)gfx + 20));
    sayin("intuition.at.least.40", *(UW *)((UB *)intui + 20) >= 40);
    sayin("mem.chip.low", CALL(EXEC, -534, (A(1) = 0x100000)) & 6); sayin("mem.chip.high", CALL(EXEC, -534, (A(1) = 0x300000)) & 6);
    sayin("mem.fast.first", CALL(EXEC, -534, (A(1) = 0x07C10000)) & 6); sayin("mem.fast.last", CALL(EXEC, -534, (A(1) = 0x07FF0000)) & 6);
    sayin("mem.chip.over.3.5MB", (UL)CALL(EXEC, -216, (D(1) = 0x80002)) > 0x380000); sayin("mem.fast.over.3.8MB", (UL)CALL(EXEC, -216, (D(1) = 0x80004)) > 0x3CC000);
    sayin("mem.fast.all", given(0x07010000) && given(0x07410000) && given(0x07810000));
}

/* 2: the display database */
static void database(void) {
    static UL buffer[64]; UL id = 0xFFFFFFFF; int n = 0, found = 0, i; UW *w = (UW *)buffer;
    while ((id = CALL(gfx, -732, (D(0) = id))) != 0xFFFFFFFF && n++ < 500) for (i = 0; i < 7; i++) if (id == modes[i]) { where = "2.order"; text(where); put('.'); hex(found++); put('='); hex(id); done(); }
    where = "2"; sayin("found", found);
    for (i = 0; i < 7; i++) {
        static char at[40]; char *t = at; const char *s = "2."; long handle; while (*s) *t++ = *s++; s = names[i]; while (*s) *t++ = *s++; *t = 0; where = at;
        handle = CALL(gfx, -726, (D(0) = modes[i])); sayin("handle", handle != 0); sayin("not.available", CALL(gfx, -798, (D(0) = modes[i])));
        clear(buffer, 256); sayin("display.bytes", CALL(gfx, -756, (A(0) = handle, A(1) = P(buffer), D(0) = 48, D(1) = 0x80000000, D(2) = 0xFFFFFFFF)));
        words("display.not.available", w + 8, 1); words("display.flags", w + 9, 2); words("display.resolution", w + 11, 2); words("display.speed", w + 13, 1); words("display.sprites.planes", w + 14, 4); words("display.bits", w + 20, 2);
        clear(buffer, 256); sayin("size.bytes", CALL(gfx, -756, (A(1) = P(buffer), D(0) = 88, D(1) = 0x80001000, D(2) = modes[i])));
        words("size.depth", w + 8, 1); words("size.smallest.largest", w + 9, 4); words("size.nominal", w + 13, 4); words("size.max.overscan", w + 17, 4);
        clear(buffer, 256); sayin("monitor.bytes", CALL(gfx, -756, (A(1) = P(buffer), D(0) = 88, D(1) = 0x80002000, D(2) = modes[i])));
        sayin("monitor.spec", buffer[4] != 0); words("monitor.rows.clocks", w + 18, 2); words("monitor.min.row", w + 20, 1); words("monitor.compatible", w + 21, 1); words("monitor.default.id", w + 42, 2);
        if (buffer[4]) { const char *name = *(char **)(buffer[4] + 10); text(where); text(".monitor.name="); while (*name) put(*name++); done(); }
        clear(buffer, 256); sayin("name.bytes", CALL(gfx, -756, (A(1) = P(buffer), D(0) = 56, D(1) = 0x80003000, D(2) = modes[i])));
        text(where); text(".name="); { const char *name = (char *)(w + 8); while (*name) put(*name++); } done();
        sayin("short.answer", CALL(gfx, -756, (A(1) = P(buffer), D(0) = 24, D(1) = 0x80000000, D(2) = modes[i])));
    }
}

/* ---- a screen, and what's on it */
static UB *screen; static void *rp, *vp; static UB *temp; enum { WIDE = 200, HIGH = 120 };
static int opened(UL mode, long depth) {
    static UL tags[13]; UL *t = tags; *t++ = 0x80000032; *t++ = mode; *t++ = 0x80000025; *t++ = depth; *t++ = 0x80000038; *t++ = 1; *t++ = 0x8000002D; *t++ = 0x000F; *t++ = 0;
    screen = (UB *)CALL(intui, -612, (A(0) = 0, A(1) = P(tags))); if (!screen) return 0; vp = screen + 44; rp = screen + 84;
    { /* every pen a colour of its own, even in fifteen bits */ static UL load[1 + 256 * 3 + 1]; UL *c = load; int i; *c++ = 256L << 16; for (i = 0; i < 256; i++) { *c++ = (i & 7) * 0x24242424; *c++ = (i >> 3 & 7) * 0x24242424; *c++ = (i >> 6) * 0x55555555; } *c = 0; if (depth >= 8) CALL(gfx, -882, (A(0) = P(vp), A(1) = P(load))); }
    return 1;
}
static void shut(void) { if (screen) CALL(intui, -66, (A(0) = P(screen))); screen = 0; }
static void pen(int a) { CALL(gfx, -342, (A(1) = P(rp), D(0) = a)); }
static void back(int b) { CALL(gfx, -348, (A(1) = P(rp), D(0) = b)); }
static void drawmode(int m) { CALL(gfx, -354, (A(1) = P(rp), D(0) = m)); }
static void fill(int x, int y, int x1, int y1) { CALL(gfx, -306, (A(1) = P(rp), D(0) = x, D(1) = y, D(2) = x1, D(3) = y1)); }
static void to(int x, int y) { CALL(gfx, -240, (A(1) = P(rp), D(0) = x, D(1) = y)); }
static void lineto(int x, int y) { CALL(gfx, -246, (A(1) = P(rp), D(0) = x, D(1) = y)); }
/* The corner of the picture as pens, by ReadPixel's fast friend: the sum of WIDE by HIGH. */
static void picture(const char *name) {
    clear(temp, WIDE * HIGH); CALL(gfx, -1080, (A(0) = P(rp), D(0) = 0, D(1) = 0, D(2) = WIDE - 1, D(3) = HIGH - 1, A(2) = P(temp), D(4) = WIDE)); if (name[0] == '~') { put('~'); name++; } sayin(name, sumof(temp, WIDE * HIGH));
}
static void wipe(void) { CALL(gfx, -234, (A(1) = P(rp), D(0) = 0)); drawmode(1); pen(1); back(0); *(UW *)((UB *)rp + 34) = 0xFFFF; }

static const UW pattern[4] = {0xF00F, 0x3C3C, 0x8001, 0xAAAA}; static const UW shape[8] = {0x1818, 0x3C3C, 0x7E7E, 0xFF81, 0x18FF, 0x1818, 0x9999, 0x0FF0};

static void drawing(void) {
    int m; static UW mask[8] __attribute__((aligned(4)));
    void *chip = alloc(64, 0x10002); if (!chip) return; for (m = 0; m < 8; m++) ((UW *)chip)[m] = shape[m]; for (m = 0; m < 4; m++) ((UW *)chip)[16 + m] = pattern[m]; (void)mask;
    wipe(); sayin("read.empty", CALL(gfx, -318, (A(1) = P(rp), D(0) = 5, D(1) = 5)));
    pen(7); sayin("write.pixel", CALL(gfx, -324, (A(1) = P(rp), D(0) = 5, D(1) = 5))); sayin("read.pixel", CALL(gfx, -318, (A(1) = P(rp), D(0) = 5, D(1) = 5)));
    sayin("write.outside", CALL(gfx, -324, (A(1) = P(rp), D(0) = -5, D(1) = 5))); sayin("read.outside", CALL(gfx, -318, (A(1) = P(rp), D(0) = -5, D(1) = 5)));
    wipe(); for (m = 0; m < 16; m++) { pen(m * 13 + 3); fill(m * 7, m * 5, m * 7 + 30 + m, m * 5 + 9); } picture("fill");
    wipe(); pen(5); fill(10, 10, 150, 100); drawmode(2); fill(60, 40, 190, 110); picture("fill.complement");
    for (m = 0; m < 8; m++) { /* a pattern, and a shape, in each drawing mode */
        static char n[] = "pattern.0"; static char s[] = "template.0"; wipe(); pen(9); fill(0, 0, 90, 90); pen(200); back(33); drawmode(m); n[8] = s[9] = '0' + m;
        *(void **)((UB *)rp + 8) = (UW *)chip + 16; *((UB *)rp + 29) = 2; fill(13, 7, 141, 99); *(void **)((UB *)rp + 8) = 0; *((UB *)rp + 29) = 0; picture(n);
        wipe(); pen(9); fill(0, 0, 90, 90); pen(200); back(33); drawmode(m); { int i; for (i = 0; i < 6; i++) CALL(gfx, -36, (A(0) = P(chip), D(0) = i, D(1) = 2, A(1) = P(rp), D(2) = 3 + i * 19, D(3) = 5 + i * 11, D(4) = 13 - i, D(5) = 8)); } picture(s);
    }
    wipe(); pen(3); back(8); to(4, 4); lineto(180, 4); lineto(180, 100); lineto(4, 100); lineto(4, 4); picture("lines.straight");
    wipe(); *(UW *)((UB *)rp + 34) = 0xF0CC; drawmode(0); to(4, 9); lineto(180, 9); to(20, 10); lineto(20, 110); drawmode(1); back(8); to(30, 10); lineto(30, 110); picture("lines.patterned"); *(UW *)((UB *)rp + 34) = 0xFFFF;
    wipe(); pen(6); for (m = 0; m < 12; m++) { to(5, 5 + m); lineto(20 + m * 14, 110 - m * 3); } picture("~lines.sloped");
    wipe(); pen(6); to(10, 10); lineto(80, 80); to(80, 90); lineto(100, 70); picture("lines.45.degrees");
    wipe(); pen(4); CALL(gfx, -180, (A(1) = P(rp), D(0) = 90, D(1) = 60, D(2) = 60, D(3) = 40)); picture("~ellipse");
    wipe(); for (m = 0; m < 10; m++) { pen(m * 25 + 1); fill(m * 15, m * 9, m * 15 + 20, m * 9 + 20); } back(17); CALL(gfx, -396, (A(1) = P(rp), D(0) = 13, D(1) = -7, D(2) = 10, D(3) = 10, D(4) = 150, D(5) = 100)); picture("scroll");
    *((UB *)rp + 24) = 0x0F; pen(0xF7); drawmode(0); fill(20, 20, 120, 80); picture("mask"); *((UB *)rp + 24) = 0xFF;
    { static const UB terms[8] = {0xC0, 0x30, 0x50, 0x60, 0x80, 0xE0, 0x00, 0xF0}; for (m = 0; m < 8; m++) { static char n[] = "blit.00"; n[5] = "0123456789ABCDEF"[terms[m] >> 4]; wipe(); { int i; for (i = 0; i < 12; i++) { pen(i * 21 + 2); fill(i * 8, i * 4, i * 8 + 25, i * 4 + 30); } }
        void *bm = *(void **)((UB *)rp + 4); CALL(gfx, -30, (A(0) = P(bm), D(0) = 3, D(1) = 5, A(1) = P(bm), D(2) = 57, D(3) = 31, D(4) = 101, D(5) = 61, D(6) = terms[m], D(7) = 0xFF)); picture(n); } }
    { void *bm = *(void **)((UB *)rp + 4); wipe(); for (m = 0; m < 12; m++) { pen(m * 21 + 2); fill(m * 8, m * 4, m * 8 + 25, m * 4 + 30); } CALL(gfx, -30, (A(0) = P(bm), D(0) = 3, D(1) = 5, A(1) = P(bm), D(2) = 9, D(3) = 9, D(4) = 101, D(5) = 61, D(6) = 0xC0, D(7) = 0xFF)); picture("blit.overlapping"); }
    unalloc(chip, 64);
}

static void arrays(int bytes) {
    static UB row[3 * 64 * 20]; static UL lock[5]; int i; long k; void *bm = *(void **)((UB *)rp + 4);
    wipe(); for (i = 0; i < 64 * 20; i++) row[i] = i * 7 + i / 64;
    sayin("write.chunky", CALL(gfx, -1056, (A(0) = P(rp), D(0) = 9, D(1) = 11, D(2) = 58, D(3) = 28, A(2) = P(row), D(4) = 64)) != 0x12345678); picture("write.chunky.picture");
    clear(temp, 64 * 20); sayin("read.chunky", CALL(gfx, -1080, (A(0) = P(rp), D(0) = 9, D(1) = 11, D(2) = 58, D(3) = 28, A(2) = P(temp), D(4) = 60)) != 0); sayin("read.chunky.array", sumof(temp, 60 * 18));
    wipe(); CALL(gfx, -786, (A(0) = P(rp), D(0) = 5, D(1) = 5, D(2) = 41, D(3) = 20, A(2) = P(row), A(1) = 0)); picture("write.array8");
    /* colours: red, green and blue bars, in each form */
    for (k = 0; k < 3; k++) { static char w[] = "write.rgb.0", r2[] = "read.rgb.0"; UB *p = row; w[10] = r2[9] = '0' + k;
        for (i = 0; i < 40 * 16; i++) { int red = i % 40 * 6, green = i / 40 * 16, blue = 255 - red; if (k == 1) *p++ = 0; if (k == 2) { UW v = red >> 3 << 10 | green >> 3 << 5 | blue >> 3; *p++ = v >> 8; *p++ = v; } else { *p++ = red; *p++ = green; *p++ = blue; } }
        wipe(); sayin(w, CALL(gfx, -1086, (A(0) = P(rp), D(0) = 12, D(1) = 9, D(2) = 51, D(3) = 24, A(2) = P(row), D(4) = 40 * (k == 0 ? 3 : k == 1 ? 4 : 2), D(5) = k)));
        clear(temp, 40 * 16 * 4); sayin(r2, CALL(gfx, -1092, (A(0) = P(rp), D(0) = 12, D(1) = 9, D(2) = 51, D(3) = 24, A(2) = P(temp), D(4) = 160, D(5) = k)));
        if (bytes == 2) { text(where); put('.'); text(r2); text(".array="); hex(sumof(temp, 40 * 16 * 4)); done(); } }
    sayin("write.rgb.unknown.form", CALL(gfx, -1086, (A(0) = P(rp), D(0) = 12, D(1) = 9, D(2) = 51, D(3) = 24, A(2) = P(row), D(4) = 160, D(5) = 7)));
    wipe(); sayin("fill.rgb", CALL(gfx, -1098, (A(0) = P(rp), D(0) = 3, D(1) = 3, D(2) = 40, D(3) = 40, D(4) = 0x00FF8040)) != 0);
    clear(temp, 8); CALL(gfx, -1092, (A(0) = P(rp), D(0) = 10, D(1) = 10, D(2) = 10, D(3) = 10, A(2) = P(temp), D(4) = 4, D(5) = 0)); if (bytes == 2) sayin("fill.rgb.is", *(UL *)temp >> 8);
    clear(lock, 20); k = CALL(gfx, -1104, (A(0) = P(bm), A(1) = P(lock))); sayin("lock", k != 0 && (UL)k == lock[0]);
    if (k) { sayin("lock.row", lock[1]); sayin("lock.width", lock[2]); sayin("lock.height", lock[3]); sayin("lock.bytes", lock[4]); if (lock[4] == 2) { sayin("lock.pixel", ((UW *)(k + lock[1] * 10))[10]); ((UW *)(k + lock[1] * 60))[60] = 0x1234; } else ((UB *)(k + lock[1] * 60))[60] = 0xA5; CALL(gfx, -1110, (A(0) = P(bm))); }
    clear(temp, 8); CALL(gfx, -1092, (A(0) = P(rp), D(0) = 60, D(1) = 60, D(2) = 60, D(3) = 60, A(2) = P(temp), D(4) = 4, D(5) = 2)); if (bytes == 2) sayin("lock.written", *(UW *)temp); else sayin("lock.written", CALL(gfx, -318, (A(1) = P(rp), D(0) = 60, D(1) = 60)));
}

static void colours(int bytes) {
    static UL three[6]; void *cm = *(void **)((UB *)vp + 4); static UL lock[5]; void *bm = *(void **)((UB *)rp + 4);
    sayin("colours", *(UW *)((UB *)cm + 2));
    CALL(gfx, -852, (A(0) = P(vp), D(0) = 200, D(1) = 0xFFFFFFFF, D(2) = 0x80808080, D(3) = 0x40404040)); CALL(gfx, -288, (A(0) = P(vp), D(0) = 201, D(1) = 15, D(2) = 8, D(3) = 1));
    CALL(gfx, -900, (A(0) = P(cm), D(0) = 200, D(1) = 2, A(1) = P(three))); { int i; static UW seen[6]; for (i = 0; i < 6; i++) seen[i] = three[i] >> 24; words("set.and.get", seen, 6); }
    if (bytes == 2) { long k; wipe(); pen(200); fill(0, 0, 9, 9); pen(201); fill(10, 0, 19, 9); k = CALL(gfx, -1104, (A(0) = P(bm), A(1) = P(lock))); if (k) { sayin("pen.200.pixel", ((UW *)k)[3]); sayin("pen.201.pixel", ((UW *)k)[13]); CALL(gfx, -1110, (A(0) = P(bm))); }
        CALL(gfx, -852, (A(0) = P(vp), D(0) = 200, D(1) = 0, D(2) = 0, D(3) = 0xFFFFFFFF)); k = CALL(gfx, -1104, (A(0) = P(bm), A(1) = P(lock))); if (k) { sayin("pixel.stays.when.pen.changes", ((UW *)k)[3]); CALL(gfx, -1110, (A(0) = P(bm))); } }
}

/* 3 and 4: screens and drawing in each mode, eight deep, and fifteen where there are the bytes for it */
static void screens(void) {
    int i, again; for (i = 0; i < 7; i++) for (again = 0; again <= (i == 1 || i == 6); again++) {
        static char at[40]; char *t = at; const char *s = "3."; void *bm; int bytes = i == 1 || i == 3 || i == 6 ? 2 : 1; while (*s) *t++ = *s++; s = names[i]; while (*s) *t++ = *s++; if (again) { *t++ = '.'; *t++ = 'd'; *t++ = '1'; *t++ = '5'; } *t = 0; where = at;
        if (!opened(modes[i], again ? 15 : 8)) { sayin("open", 0); continue; } sayin("open", 1); bm = *(void **)((UB *)rp + 4);
        sayin("width.height", *(UL *)(screen + 12)); sayin("mode", CALL(gfx, -792, (A(0) = P(vp)))); sayin("bitmap.width", CALL(gfx, -960, (A(0) = P(bm), D(1) = 8))); sayin("bitmap.height", CALL(gfx, -960, (A(0) = P(bm), D(1) = 0))); sayin("bitmap.depth", CALL(gfx, -960, (A(0) = P(bm), D(1) = 4))); sayin("bitmap.standard", CALL(gfx, -960, (A(0) = P(bm), D(1) = 12)) >> 3 & 1);
        colours(bytes); drawing(); arrays(bytes);
        { int k; for (k = 0; k < 7; k++) { static char n[] = "coerce.0"; n[7] = '0' + k; sayin(n, CALL(gfx, -936, (A(0) = P(vp), D(0) = modes[k], D(1) = 0))); } }
        { void *friend = (void *)CALL(gfx, -918, (D(0) = 100, D(1) = 50, D(2) = 8, D(3) = 1, A(0) = P(bm))); if (friend) { static UL lock[5]; sayin("friend.locks", CALL(gfx, -1104, (A(0) = P(friend), A(1) = P(lock))) != 0); if (lock[0]) { sayin("friend.bytes", lock[4]); sayin("friend.width", lock[2]); sayin("friend.is.clear", sumof((void *)lock[0], lock[1] * lock[3])); CALL(gfx, -1110, (A(0) = P(friend))); } CALL(gfx, -924, (A(0) = P(friend))); } else sayin("friend", 0); }
        shut();
    }
}

/* 5: the new calls on a screen of bitplanes, which has none of this */
static void planes(void) {
    static UL lock[5]; static UB row[64]; where = "5"; if (!opened(0x00029000, 4) && !opened(0x00008000, 4)) { sayin("open", 0); return; } wipe(); pen(6); fill(10, 10, 60, 60);
    sayin("write.rgb", CALL(gfx, -1086, (A(0) = P(rp), D(2) = 5, D(3) = 1, A(2) = P(row), D(4) = 18))); sayin("read.rgb", CALL(gfx, -1092, (A(0) = P(rp), D(2) = 5, D(3) = 1, A(2) = P(row), D(4) = 18))); sayin("fill.rgb", CALL(gfx, -1098, (A(0) = P(rp), D(2) = 5, D(3) = 1, D(4) = 0xFF0000)));
    sayin("lock", CALL(gfx, -1104, (A(0) = *(long *)((UB *)rp + 4), A(1) = P(lock)))); sayin("read.chunky", CALL(gfx, -1080, (A(0) = P(rp), D(0) = 8, D(1) = 12, D(2) = 23, D(3) = 14, A(2) = P(row), D(4) = 16)) != 0); sayin("read.chunky.array", sumof(row, 48)); shut();
}

/* 6: two buffers, and screens in front of screens */
static void views(void) {
    where = "6"; if (opened(modes[0], 8)) { UB *first = screen; void *bm = *(void **)((UB *)rp + 4), *other = (void *)CALL(gfx, -918, (D(0) = 640, D(1) = 480, D(2) = 8, D(3) = 3, A(0) = P(bm)));
        sayin("buffer", other != 0); if (other) { UL *db = (UL *)CALL(gfx, -966, (A(0) = P(vp))); sayin("dbufinfo", db != 0); if (db) { CALL(gfx, -942, (A(0) = P(vp), A(1) = P(other), A(2) = P(db))); CALL(gfx, -270, ); sayin("changed", *(void **)(*(UL *)((UB *)vp + 36) + 4) == other); CALL(gfx, -942, (A(0) = P(vp), A(1) = P(bm), A(2) = P(db))); CALL(gfx, -270, ); CALL(gfx, -270, ); CALL(gfx, -972, (A(1) = P(db))); } CALL(gfx, -228, ); CALL(gfx, -924, (A(0) = P(other))); }
        if (opened(modes[1], 8)) { CALL(intui, -162, (A(0) = P(screen), D(0) = 0, D(1) = 100)); sayin("dragged.top", *(UW *)(screen + 10)); CALL(gfx, -270, ); CALL(gfx, -270, ); shut(); } screen = first; shut(); }
}

/* 7: the CD-ROM drive, with no disc in */
static void discs(void) {
    static UB sector[2052]; static const UW asks[] = {2, 3, 11, 13, 14, 15, 22, 99, 0}; static const char *said[] = {"read", "write", "format", "changes", "state", "protected", "geometry", "unknown"};
    long port = CALL(EXEC, -666, ), io = CALL(EXEC, -654, (A(0) = port, D(0) = 48)), i, lock; UL *shape = (UL *)((P(sector) + 3) & ~3);
    where = "7"; sayin("port", *(volatile UL *)0xD80100); { volatile UL *link = (volatile UL *)0xD80144; sayin("digital", *link); *link = 1; sayin("digital.on", *link); *link = 0; sayin("digital.off", *link); } sayin("open", CALL(EXEC, -444, (A(0) = P("cd.device"), D(0) = 0, A(1) = io, D(1) = 0)));
    if (!*(UB *)(io + 31)) for (i = 0; asks[i]; i++) {
        *(UW *)(io + 28) = asks[i]; *(UL *)(io + 32) = 0; *(UL *)(io + 36) = asks[i] == 22 ? 32 : 2048; *(UL **)(io + 40) = shape; *(UL *)(io + 44) = 0;
        CALL(EXEC, -456, (A(1) = io)); text("7."); text(said[i]); put('='); hex(*(UB *)(io + 31)); put(' '); hex(asks[i] == 2 || *(UB *)(io + 31) ? 0 : *(UL *)(io + 32)); done();
        if (asks[i] == 22) { sayin("sector", shape[0]); sayin("sectors", shape[1]); sayin("kind", shape[7] >> 16); }
    }
    lock = CALL(dos, -84, (D(1) = P("CD0:"), D(2) = -2)); sayin("lock", lock != 0); sayin("why", CALL(dos, -132, ));
    CALL(EXEC, -450, (A(1) = io)); CALL(EXEC, -660, (A(0) = io)); CALL(EXEC, -672, (A(0) = port));
}

long test(void) {
    dos = (void *)CALL(EXEC, -552, (A(1) = P("dos.library"), D(0) = 36)); gfx = (void *)CALL(EXEC, -552, (A(1) = P("graphics.library"), D(0) = 39)); intui = (void *)CALL(EXEC, -552, (A(1) = P("intuition.library"), D(0) = 39));
    *(volatile UW *)0xDFF032 = 30; if (!dos || !gfx || !intui) { say("libraries", 0); say("end", 1); return 20; }
    { long *windows = (long *)(CALL(EXEC, -294, (A(1) = 0)) + 184), was = *windows; *windows = -1; /* no requesters */
    file = CALL(dos, -30, (D(1) = P("K33Test.out"), D(2) = 1006)); *windows = was; } say("specification", 1); versions(); database();
    if (*(UW *)((UB *)gfx + 20) >= 43 && (temp = alloc(WIDE * HIGH, 0x10001))) { screens(); planes(); views(); unalloc(temp, WIDE * HIGH); }
    { long *windows = (long *)(CALL(EXEC, -294, (A(1) = 0)) + 184), was = *windows; *windows = -1; discs(); *windows = was; }
    if (file) CALL(dos, -36, (D(1) = file)); file = 0; say("end", 0);
    CALL(EXEC, -414, (A(1) = P(intui))); CALL(EXEC, -414, (A(1) = P(gfx))); CALL(EXEC, -414, (A(1) = P(dos))); return 0;
}
