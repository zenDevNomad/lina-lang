"""Make the static face of the lettering on the plane from the website's display font.

    python font.py OUTPUT.ttf
"""
import sys
from pathlib import Path

from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont

files = Path(__file__).resolve().parents[1] / "node_modules/@fontsource-variable/bricolage-grotesque/files"
font = TTFont(files / "bricolage-grotesque-latin-standard-normal.woff2")
settings = {"wght": 790, "wdth": 100, "opsz": 32}
axes = {a.axisTag: min(a.maxValue, settings.get(a.axisTag, a.defaultValue)) for a in font["fvar"].axes}
instantiateVariableFont(font, axes, inplace=True)
font.flavor = None
font.save(sys.argv[1])
