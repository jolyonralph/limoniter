#!/bin/bash
# all.sh DIR: every MP3 there, at once.
cd "$(dirname "$0")"; bash build.sh || exit; gcc -O2 -Wall -Wextra -o $1/test test.c layer3.c || exit
for f in $1/*.mp3; do n=$(basename $f .mp3); ( mkdir -p $1/$n; cp $1/test $1/$n/test; r=$(T=$1/$n bash run.sh $f ${2:-340} 2>&1 | grep -v "^[0-9]* frames$"); echo "$n: $r" ) & done; wait
