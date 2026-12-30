/* Makes jobs of a file here, for `mp3jobs` (dsp3210/examples) to have the DSP do. Out: a line of numbers, the memory the
   DSP begins with, then for each frame the job as it is in memory. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "layer3.h"
#include "build/tables.h"
#include "build/decode.h"

#define BASE 0x100000
static u8 memory[0x100000] __attribute__((aligned(16)));
u32 tables_at;
static u32 address(const void *p) { return BASE + ((const u8 *)p - memory); }
static size_t load(const char *name, void *to, size_t most)
{
    FILE *f = fopen(name, "rb");
    size_t n = f ? fread(to, 1, most, f) : 0;
    if (!f) perror(name), exit(1);
    fclose(f);
    return n;
}
int main(int argc, char **argv)
{
    static u8 file[1 << 24];
    static struct decoder d;
    struct header h;
    size_t size = load(argv[1], file, sizeof file - 16), at = 0, code;
    u8 *program = memory, *tables = memory + 0x4000, *work = memory + 0x20000;
    struct job *job = (struct job *)(memory + 0x28000);
    u32 *given, most = argc > 2 ? atoi(argv[2]) : 100000, frames = 0;
    code = load("build/decode.bin", program, 0x4000);
    load("build/tables.bin", tables, 0x1C000);
    (void)code;
    tables_at = address(tables);
    given = (u32 *)(program + GIVEN);
    given[0] = __builtin_bswap32(tables_at);
    given[1] = __builtin_bswap32(address(work));
    given[2] = __builtin_bswap32(address(job));
    job->next = __builtin_bswap32(address(job));
    d.address = address;
    job->apart = __builtin_bswap32(2);
    if (!memcmp(file, "ID3", 3))
        at = 10 + (file[6] << 21 | file[7] << 14 | file[8] << 7 | file[9]);
    while (at < size && !read_header(file + at, &h)) at++;
    if (at >= size) return 1;
    printf("%u %u %zu %u %d %d %d\n", BASE, address(job), sizeof *job, BASE + 0x80000, h.samples, h.channels, h.rate);
    fwrite(memory, 1, 0x28000, stdout);
    while (at + 4 < size && frames < most && read_header(file + at, &h)) {
        make_job(&d, &h, file + at, job, BASE + 0x80000);
        job->step = __builtin_bswap32(h.channels * 2);
        job->state = __builtin_bswap32(1);
        fwrite(job, 1, sizeof *job, stdout);
        at += h.length;
        frames++;
    }
    fprintf(stderr, "%u frames\n", frames);
    return 0;
}
