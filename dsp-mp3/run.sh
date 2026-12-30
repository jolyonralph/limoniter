#!/bin/bash
# run.sh FILE [FRAMES]: a file through the DSP and through ffmpeg, and how far apart they are.
export BIN=${BIN:-/root/lwt/target-amiga/release/examples}; cd "$(dirname "$0")"; T=${T:-build}
[ $T/test -nt layer3.c ] && [ $T/test -nt test.c ] && [ $T/test -nt build/bands.h ] || gcc -O2 -Wall -Wextra -o $T/test test.c layer3.c || exit
$T/test "$1" ${2:-300} | $BIN/mp3jobs $T/ours.raw
ffmpeg -v error -y -flags2 +skip_manual -i "$1" -map 0:a -c:a pcm_f32le -f f32le $T/theirs.raw
python3 compare.py $T/ours.raw $T/theirs.raw
