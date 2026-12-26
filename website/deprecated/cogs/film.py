"""Turns the frames from cogs.py into the picture and the two films of the home page.

    python film.py FRAMES_DIR OUTPUT_DIR
"""
import subprocess
import sys
from pathlib import Path

import numpy as np
from PIL import Image

frames, out = Path(sys.argv[1]), Path(sys.argv[2])
# The page colors behind the cogs, from tokens.css.
PAGES = {"light": (255, 255, 255), "dark": (17, 36, 50)}
FADE = 40


def load(path):
    """A frame with lighter shadows that end before the edge of the picture."""
    picture = np.asarray(Image.open(path).convert("RGBA")).astype(np.float32)/255
    height, width = picture.shape[:2]
    row, column = (np.clip(np.minimum(np.arange(n), np.arange(n)[::-1])/FADE, 0, 1) for n in (height, width))
    edge = np.outer(row*row*(3-2*row), column*column*(3-2*column))[..., None]
    alpha = np.clip((picture[..., 3:]-.05)/.95, 0, 1)**1.2*edge
    return picture[..., :3], alpha


def whole(values):
    return (values*255).round().astype(np.uint8)


paths = sorted(frames.glob("[0-9]*.png"))
color, alpha = load(paths[0])
Image.fromarray(whole(np.concatenate([color, alpha], 2))).save(out/"cogs.webp", quality=84, method=6)
height, width = alpha.shape[:2]
encoders = {name: subprocess.Popen([
    "ffmpeg", "-hide_banner", "-loglevel", "error", "-y",
    "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", f"{width}x{height}", "-r", "30", "-i", "-",
    "-vf", "scale=out_color_matrix=bt709:out_range=tv,format=yuv420p,"
           "setparams=color_primaries=bt709:color_trc=iec61966-2-1:colorspace=bt709:range=tv",
    "-c:v", "libx264", "-preset", "veryslow", "-crf", "23", "-profile:v", "high", "-movflags", "+faststart",
    out/f"cogs-{name}.mp4"], stdin=subprocess.PIPE) for name in PAGES}
for path in paths:
    color, alpha = load(path)
    for name, page in PAGES.items():
        encoders[name].stdin.write(whole(color*alpha+(1-alpha)*np.array(page, np.float32)/255).tobytes())
for encoder in encoders.values():
    encoder.stdin.close()
    if encoder.wait():
        sys.exit("ffmpeg stopped")
