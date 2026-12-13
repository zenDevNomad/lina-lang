"""Make static faces for the compositor from the website's bundled web fonts."""
import sys
from pathlib import Path

from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont

out = Path(sys.argv[1])
packages = Path(__file__).resolve().parents[1] / "node_modules"
for file, family, weight in [
    ("Display", "bricolage-grotesque", 790),
    ("Body", "dm-sans", 640),
    ("Mono", "jetbrains-mono", 550),
    ("Italic", "instrument-serif", 400),
]:
    variable = file != "Italic"
    package = "@fontsource-variable" if variable else "@fontsource"
    variant = "wght-normal" if file == "Mono" else ("standard-normal" if variable else "400-italic")
    filename = f"{family}-latin-{variant}.woff2"
    font = TTFont(packages / package / family / "files" / filename)
    if variable:
        settings = {"wght": weight, "wdth": 100, "opsz": 32}
        axes = {a.axisTag: min(a.maxValue, settings.get(a.axisTag, a.defaultValue))
                for a in font["fvar"].axes}
        instantiateVariableFont(font, axes, inplace=True)
    font.flavor = None
    font.save(out / f"{file}.ttf")
