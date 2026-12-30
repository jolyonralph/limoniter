/* The computer's part of decoding MPEG audio layer III: what's in the file, made into jobs for the DSP (see decode.dsp). */
typedef unsigned char u8;
typedef unsigned short u16;
typedef unsigned int u32;

struct header {
    int length;             /* of the frame, in bytes */
    int rate, channels, samples;    /* a second; and of each channel in the frame */
    int kilobits;
    int lsf;                /* half the sampling rate, or a quarter: one granule */
    int row;                /* of bands.h */
    int mode;               /* bit 1 joint stereo's sums and differences, bit 0 its shared bands */
    int joint;
    int data;               /* where the side information begins */
};

/* 0 if there isn't a frame's header at `p`. */
int read_header(const u8 *p, struct header *h);

#define KEPT 511
struct job {
    u32 state, channels, granules, out, ms, both[2], blocks[4], next, step, apart, took;
    u32 block[4][17];
    u32 runs[4][40 * 4 + 1];
    u32 shared[2][40 * 7 + 1];
    u8 bits[KEPT + 1500 + 9];
    u8 apart_from_the_next[32];         /* never written, so no cache has both one's end and the next's `state` */
};

struct decoder {
    u8 kept[KEPT];
    int have;               /* bytes at the end of `kept` that are the last frames' */
    int factors[2][39];     /* the first granule's, which the second may use again */
    u32 (*address)(const void *);
};

/* Makes a job of the frame at `p`, but for its `state`, `next`, `step` and `apart`. Whether it can be heard: what comes before it
   may be missing. */
int make_job(struct decoder *d, const struct header *h, const u8 *p, struct job *job, u32 out);
