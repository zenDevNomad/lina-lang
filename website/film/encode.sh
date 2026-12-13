#!/usr/bin/env bash
# From website/, with the renders and score in the directory given as $1.
set -euo pipefail

node --expose-gc film/movie.mjs "$1" | \
  ffmpeg -loglevel warning -y \
    -f rawvideo -pix_fmt rgba -framerate 24 -s:v 1920x1080 -i - -i "$1/score.wav" \
    -vf "scale=out_color_matrix=bt709,format=yuv420p" \
    -c:v libx264 -preset slow -crf 21 -g 48 \
    -colorspace bt709 -color_trc bt709 -color_primaries bt709 \
    -af "volume=-2.6dB" -c:a aac -b:a 160k -movflags +faststart \
    -metadata title="Special Delivery" -metadata artist="Lina" \
    "$1/special-delivery.mp4"

cp "$1/special-delivery.mp4" public/film/
