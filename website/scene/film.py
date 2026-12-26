"""Turns the frames from cogs.py and pieces.py into the pictures and films of the home page.

    python film.py FRAMES_DIR OUTPUT_DIR

FRAMES_DIR has the folders json-csv, json-xml, csv-json and pieces.
"""
import subprocess
import sys
from pathlib import Path

import numpy as np
from PIL import Image

from repeat import repeat

frames, out = Path(sys.argv[1]), Path(sys.argv[2])
# The page colors behind the machine, from tokens.css.
PAGES = {"light": (255, 255, 255), "dark": (17, 36, 50)}
FORMATS = ["json", "xml", "csv", "yaml", "ndjson", "excel", "avro", "protobuf", "flatfile", "text", "properties",
           "urlencoded", "multipart", "binary", "lina"]


def load(path, fade, haze=.05):
    """A frame with lighter shadows that end before the edge of the picture."""
    picture = np.asarray(Image.open(path).convert("RGBA")).astype(np.float32)/255
    height, width = picture.shape[:2]
    row, column = (np.clip(np.minimum(np.arange(n), np.arange(n)[::-1])/fade, 0, 1) for n in (height, width))
    edge = np.outer(row*row*(3-2*row), column*column*(3-2*column))[..., None]
    alpha = np.clip((picture[..., 3:]-haze)/(1-haze), 0, 1)**1.2*edge
    return picture[..., :3], alpha


def whole(values):
    return (values*255).round().astype(np.uint8)


def picture(path, *options):
    return Image.fromarray(whole(np.concatenate(load(path, *options), 2)))


for name in ("json-csv", "json-xml", "csv-json"):
    paths = sorted((frames/name).glob("[0-9]*.png"))
    first = picture(paths[0], 70)
    first.save(out/f"{name}.webp", quality=84, method=6)
    encoders = {theme: subprocess.Popen([
        "ffmpeg", "-hide_banner", "-loglevel", "error", "-y",
        "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", f"{first.width}x{first.height}", "-r", "30", "-i", "-",
        "-vf", "scale=out_color_matrix=bt709:out_range=tv,format=yuv420p,"
               "setparams=color_primaries=bt709:color_trc=iec61966-2-1:colorspace=bt709:range=tv",
        "-c:v", "libx264", "-preset", "veryslow", "-crf", "23", "-bf", "0", "-g", "999", "-profile:v", "high",
        out/f"{name}-{theme}.mp4"], stdin=subprocess.PIPE) for theme in PAGES}
    for path in paths:
        color, alpha = load(path, 70)
        for theme, page in PAGES.items():
            encoders[theme].stdin.write(whole(color*alpha+(1-alpha)*np.array(page, np.float32)/255).tobytes())
    for encoder in encoders.values():
        encoder.stdin.close()
        if encoder.wait():
            sys.exit("ffmpeg stopped")
    for theme in PAGES:
        film = out/f"{name}-{theme}.mp4"
        film.write_bytes(repeat(film.read_bytes(), 100))

small = [picture(frames/"pieces"/f"{name}-small.png", 2) for name in FORMATS]
strip = Image.new("RGBA", (sum(piece.width for piece in small), small[0].height))
for i, piece in enumerate(small):
    strip.paste(piece, (i*piece.width, 0))
strip.save(out/"pieces.webp", quality=88, method=6)
for name in [*FORMATS, "misfit"]:
    picture(frames/"pieces"/f"{name}.png", 60, .1).save(out/f"{name}.webp", quality=84, method=6)
