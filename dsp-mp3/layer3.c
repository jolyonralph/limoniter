/* See layer3.h. Written from ISO/IEC 11172-3 and 13818-3. */
#include "layer3.h"
#include "build/bands.h"
#include "build/tables.h"

#ifdef __m68k__
#define PUT(place, value) ((place) = (value))
#else
#define PUT(place, value) ((place) = __builtin_bswap32(value))
#endif

/* tables.bin's place, and what's looked up in it. */
extern u32 tables_at;
static const u32 pairs_at[32] = {0, T_PAIRS_1, T_PAIRS_2, T_PAIRS_3, 0, T_PAIRS_5, T_PAIRS_6, T_PAIRS_7, T_PAIRS_8, T_PAIRS_9, T_PAIRS_10, T_PAIRS_11, T_PAIRS_12, T_PAIRS_13, 0, T_PAIRS_15,
    T_PAIRS_16, T_PAIRS_16, T_PAIRS_16, T_PAIRS_16, T_PAIRS_16, T_PAIRS_16, T_PAIRS_16, T_PAIRS_16, T_PAIRS_24, T_PAIRS_24, T_PAIRS_24, T_PAIRS_24, T_PAIRS_24, T_PAIRS_24, T_PAIRS_24, T_PAIRS_24};
static const u8 more_bits[32] = {0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 3, 4, 6, 8, 10, 13, 4, 5, 6, 7, 8, 9, 11, 13};
static const u8 emphasis[22] = {0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 3, 3, 3, 2, 0};

int read_header(const u8 *p, struct header *h)
{
    static const short rates[2][15] = {{0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320}, {0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160}};
    static const u16 hertz[3] = {44100, 48000, 32000};
    /* bands.h has them by rate, 44100, 48000, 32000, then their halves and quarters. */
    int version = p[1] >> 3 & 3, rate = p[2] >> 2 & 3, bits = p[2] >> 4, mode = p[3] >> 6, slower;
    if (p[0] != 0xFF || (p[1] & 0xE6) != 0xE2 || version == 1 || rate == 3 || bits == 0 || bits == 15)
        return 0;
    slower = version == 3 ? 0 : version == 2 ? 1 : 2;
    h->lsf = slower != 0;
    h->rate = hertz[rate] >> slower;
    h->row = rate + 3 * slower;
    h->channels = mode == 3 ? 1 : 2;
    h->mode = mode == 1 ? p[3] >> 4 & 3 : 0;
    h->kilobits = rates[h->lsf][bits];
    h->samples = h->lsf ? 576 : 1152;
    h->length = (h->lsf ? 72000 : 144000) * h->kilobits / h->rate + (p[2] >> 1 & 1);
    h->data = p[1] & 1 ? 4 : 6;
    return 1;
}

struct bits {
    const u8 *p;
    u32 at;
};
static u32 get(struct bits *b, int n)
{
    u32 value = 0;
    while (n-- > 0) {
        value = value << 1 | (b->p[b->at >> 3] >> (7 - (b->at & 7)) & 1);
        b->at++;
    }
    return value;
}

/* Two to the power of so many quarters, as the DSP has it. */
static u32 power(int n)
{
    int exponent = 128 + (n >> 2);
    return exponent < 1 ? 0 : quarters[n & 3] | (u32)(exponent > 255 ? 255 : exponent);
}

struct side {
    u32 length, big, gain, compress, sort, mixed, select[3], sub[3], region0, region1, pre, scale, one;
};

static void read_side(struct bits *b, struct side *s, int lsf)
{
    int i;
    s->length = get(b, 12);
    s->big = get(b, 9);
    s->gain = get(b, 8);
    s->compress = get(b, lsf ? 9 : 4);
    s->sort = s->mixed = 0;
    s->sub[0] = s->sub[1] = s->sub[2] = 0;
    s->region0 = 99;
    if (get(b, 1)) {
        s->sort = get(b, 2);
        s->mixed = get(b, 1);
        s->select[0] = get(b, 5);
        s->select[1] = get(b, 5);
        s->select[2] = 0;
        for (i = 0; i < 3; i++)
            s->sub[i] = get(b, 3);
    } else {
        for (i = 0; i < 3; i++)
            s->select[i] = get(b, 5);
        s->region0 = get(b, 4);
        s->region1 = get(b, 3);
    }
    s->pre = lsf ? 0 : get(b, 1);
    s->scale = get(b, 1);
    s->one = get(b, 1);
}

/* The scale factors, 0 to 21 for long blocks or three by 13 for short ones, or both. For the half rates, also the place
   that means a band isn't shared. */
static void read_factors(struct bits *b, struct side *s, int *f, int again, int second, int lsf, int shared, u8 *not_shared)
{
    static const u8 lengths[16] = {0x00, 0x01, 0x02, 0x03, 0x30, 0x11, 0x12, 0x13, 0x21, 0x22, 0x23, 0x31, 0x32, 0x33, 0x42, 0x43};
    static const u8 counts[6][3][4] = {
        {{6, 5, 5, 5}, {9, 9, 9, 9}, {6, 9, 9, 9}}, {{6, 5, 7, 3}, {9, 9, 12, 6}, {6, 9, 12, 6}}, {{11, 10, 0, 0}, {18, 18, 0, 0}, {15, 18, 0, 0}},
        {{7, 7, 7, 0}, {12, 12, 12, 0}, {6, 15, 12, 0}}, {{6, 6, 6, 3}, {12, 9, 9, 6}, {6, 12, 9, 6}}, {{8, 8, 5, 0}, {15, 12, 9, 0}, {6, 18, 9, 0}}};
    int blocks = s->sort == 2, i, n = 0, part, bits[4], row;
    if (!lsf) {
        int first = lengths[s->compress] >> 4, then = lengths[s->compress] & 15;
        if (blocks) {
            int slow = s->mixed ? 17 : 18;
            for (i = 0; i < 39; i++)
                f[i] = i < slow ? (int)get(b, first) : i < slow + 18 ? (int)get(b, then) : 0;
        } else {
            static const u8 ends[4] = {6, 11, 16, 21};
            for (part = 0; part < 4; part++)
                for (; n < ends[part]; n++)
                    if (!(second && again >> (3 - part) & 1))
                        f[n] = get(b, part < 2 ? first : then);
            f[21] = 0;
        }
        for (i = 0; i < 39; i++)
            not_shared[i] = 7;
        return;
    }
    {
        u32 c = s->compress;
        bits[2] = bits[3] = 0;
        if (shared) {
            c >>= 1;
            if (c < 180)
                row = 3, bits[0] = c / 36, bits[1] = c % 36 / 6, bits[2] = c % 6;
            else if (c < 244)
                row = 4, c -= 180, bits[0] = c >> 4, bits[1] = c >> 2 & 3, bits[2] = c & 3;
            else
                row = 5, c -= 244, bits[0] = c / 3, bits[1] = c % 3;
        } else if (c < 400)
            row = 0, bits[0] = (c >> 4) / 5, bits[1] = (c >> 4) % 5, bits[2] = c >> 2 & 3, bits[3] = c & 3;
        else if (c < 500)
            row = 1, c -= 400, bits[0] = (c >> 2) / 5, bits[1] = (c >> 2) % 5, bits[2] = c & 3;
        else
            row = 2, c -= 500, bits[0] = c / 3, bits[1] = c % 3, s->pre = 1;
    }
    for (part = 0; part < 4; part++)
        for (i = 0; i < counts[row][blocks ? s->mixed ? 2 : 1 : 0][part]; i++, n++) {
            f[n] = get(b, bits[part]);
            not_shared[n] = (1 << bits[part]) - 1;
        }
    for (; n < 39; n++)
        f[n] = 0, not_shared[n] = 0;
}

struct run {
    short first, lines, place, step, band;
};
/* The bands of a block, as runs of lines in the order they come. */
static int list_runs(const struct header *h, const struct side *s, struct run *r)
{
    const short *l = long_bands[h->row], *w = short_bands[h->row];
    int n = 0, i = 0, block;
    if (s->sort != 2 || s->mixed)
        for (; i < 22 && (s->sort != 2 || l[i] < 36); i++, n++)
            r[n].first = r[n].place = r[n].band = l[i], r[n].lines = l[i + 1] - l[i], r[n].step = 1;
    if (s->sort == 2)
        for (i = s->mixed ? 3 : 0; i < 13; i++)
            for (block = 0; block < 3; block++, n++) {
                int wide = w[i + 1] - w[i];
                r[n].first = 3 * w[i] + block * wide;
                r[n].band = 3 * w[i];
                r[n].place = 3 * w[i] + block;
                r[n].lines = wide;
                r[n].step = 3;
            }
    return n;
}

int make_job(struct decoder *d, const struct header *h, const u8 *p, struct job *job, u32 out)
{
    struct bits b = {p + h->data, 0}, m;
    struct side s[4];
    struct run runs[40];
    int granules = h->lsf ? 1 : 2, back, again[2] = {0, 0}, gr, ch, i, n, heard, length, side, bytes;
    back = get(&b, h->lsf ? 8 : 9);
    get(&b, h->lsf ? h->channels : h->channels == 2 ? 3 : 5);
    if (!h->lsf)
        for (ch = 0; ch < h->channels; ch++)
            again[ch] = get(&b, 4);
    for (i = 0; i < granules * h->channels; i++)
        read_side(&b, &s[i], h->lsf);
    side = h->data + (b.at + 7) / 8;
    length = h->length - side;
    if (length < 0)
        length = 0;
    /* The last frames' bytes, then this one's. */
    heard = back <= d->have;
    if (!heard)
        back = 0;
    for (i = 0; i < back; i++)
        job->bits[i] = d->kept[KEPT - back + i];
    for (i = 0; i < length; i++)
        job->bits[back + i] = p[side + i];
    bytes = back + length;
    for (i = 0; i < 8; i++)
        job->bits[bytes + i] = 0;
    if (bytes < KEPT) {
        /* This one's all used, and what it had of the last ones' and more is still wanted. */
        int old = KEPT - length;
        for (i = 0; i < old; i++)
            d->kept[i] = d->kept[i + length];
        for (i = 0; i < length; i++)
            d->kept[old + i] = p[side + i];
        d->have = d->have + length > KEPT ? KEPT : d->have + length;
    } else {
        for (i = 0; i < KEPT; i++)
            d->kept[i] = job->bits[bytes - KEPT + i];
        d->have = KEPT;
    }

    m.p = job->bits;
    m.at = 0;
    PUT(job->channels, h->channels);
    PUT(job->granules, granules);
    PUT(job->out, out);
    PUT(job->ms, h->mode >> 1);
    job->both[0] = job->both[1] = 0;
    for (gr = 0; gr < granules; gr++)
        for (ch = 0; ch < h->channels; ch++) {
            struct side *x = &s[gr * h->channels + ch];
            int which = gr * 2 + ch, *f = d->factors[ch], shared = ch == 1 && h->mode & 1;
            u32 *block = job->block[which], *r = job->runs[which], start = m.at, end = start + x->length;
            u8 not_shared[39];
            int edges[2], big = x->big > 288 ? 288 : x->big;
            if (!heard || end > (u32)bytes * 8 || (x->sort == 0 && x->region0 == 99))
                big = 0, end = start, x->length = 0;
            else
                read_factors(&m, x, f, again[ch], gr, h->lsf, shared, not_shared);
            if (m.at > end)
                big = 0, m.at = end;
            /* The regions' ends, in lines. */
            if (x->region0 == 99) {
                edges[0] = !h->lsf ? 36 : long_bands[h->row][x->sort == 2 ? 6 : 8];
                edges[1] = 576;
            } else {
                int second = x->region0 + x->region1 + 2;
                edges[0] = long_bands[h->row][x->region0 + 1];
                edges[1] = long_bands[h->row][second > 22 ? 22 : second];
            }
            for (i = 0; i < 2; i++)
                edges[i] = edges[i] / 2 > big ? big : edges[i] / 2;
            PUT(job->blocks[which], d->address(block));
            PUT(block[0], d->address(job->bits));
            PUT(block[1], m.at);
            PUT(block[2], end);
            PUT(block[3], edges[0]);
            PUT(block[4], edges[1] - edges[0]);
            PUT(block[5], big - edges[1]);
            for (i = 0; i < 3; i++) {
                u32 table = pairs_at[x->select[i]];
                PUT(block[6 + i], table ? tables_at + table : 0);
                PUT(block[9 + i], more_bits[x->select[i]]);
            }
            PUT(block[12], tables_at + (x->one ? T_QUADS_B : T_QUADS_A));
            PUT(block[13], x->mixed ? 0 : x->sort);
            PUT(block[14], x->sort);
            PUT(block[15], d->address(r));
            PUT(block[16], x->sort != 2 ? 31 : x->mixed ? 1 : 0);
            /* How loud each band is. A sum and difference are half the power each. */
            n = list_runs(h, x, runs);
            for (i = 0; i < n; i++, r += 4) {
                int loud = (int)x->gain - 210 - (h->mode & 2 ? 2 : 0), f_i = f[i];
                if (runs[i].step == 3)
                    loud -= 8 * x->sub[runs[i].place % 3];
                else if (x->pre)
                    f_i += emphasis[i];
                loud -= 2 * (1 + (int)x->scale) * f_i;
                PUT(r[0], runs[i].lines - 1);
                PUT(r[1], power(loud));
                PUT(r[2], runs[i].place * 4);
                PUT(r[3], runs[i].step * 4);
            }
            PUT(r[0], 0xFFFFFFFF);
            if (shared && x->length) {
                u32 *q = job->shared[gr];
                PUT(job->both[gr], d->address(q));
                for (i = 0; i < n; i++) {
                    /* The last band has none of its own, and goes by the one below. */
                    int from = i < n - runs[i].step ? i : i - runs[i].step, place = f[from], half = h->mode & 2;
                    u32 left, right;
                    if (place == not_shared[from])
                        continue;
                    if (!h->lsf) {
                        if (place > 6)
                            continue;
                        left = (half ? shared_half : shared_whole)[place];
                        right = (half ? shared_half : shared_whole)[6 - place];
                    } else {
                        int step = x->compress & 1 ? 2 : 1, less = -step * ((place + 1) / 2);
                        left = power((half ? 2 : 0) + (place & 1 ? less : 0));
                        right = power((half ? 2 : 0) + (place & 1 ? 0 : less));
                    }
                    PUT(q[0], runs[i].first * 4);
                    PUT(q[1], runs[i].lines - 1);
                    PUT(q[2], left);
                    PUT(q[3], right);
                    PUT(q[4], runs[i].place * 4);
                    PUT(q[5], runs[i].step * 4);
                    PUT(q[6], runs[i].band * 4);
                    q += 7;
                }
                PUT(q[0], 0xFFFFFFFF);
            }
            m.at = start + x->length;
        }
    return heard;
}
