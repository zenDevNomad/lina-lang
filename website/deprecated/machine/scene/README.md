# The machine

The pictures and films on the home page are rendered in Blender. The finished files are in [public/cogs](../public/cogs). You only need the commands below to change them.

Every data format has its own shape. A ball stands for JSON, a cube for CSV and a triangle for XML. Pieces ride in on the first cog, the open letter changes their shape, and the last cog carries them away in pockets that fit. The icon in [favicon.svg](../public/favicon.svg) shows the same letter.

- `toy.py` has the materials, the light and the parts that all pictures share.
- `cogs.py` draws the machine. One film shows one step, in which every piece takes the place of the one before it, so it can repeat without a visible seam.
- `pieces.py` draws one piece for each of the 15 formats, and the cube that does not fit into a round pocket.
- `film.py` turns the frames into the files for the page. `repeat.py` lets each film repeat its step 100 times without growing much, because browsers hold a frame for a moment whenever a film starts over.

Start in `website/deprecated/machine` with Python 3.13 and FFmpeg. Keep the frames outside the checkout.

```sh
work=$(mktemp -d)
python3.13 -m venv "$work/venv"
. "$work/venv/bin/activate"
python -m pip install -r scene/requirements.txt
mkdir "$work"/{json-csv,json-xml,csv-json,pieces}
python scene/cogs.py "$work/json-csv" json csv
python scene/cogs.py "$work/json-xml" json xml
python scene/cogs.py "$work/csv-json" csv json
python scene/pieces.py "$work/pieces"
python scene/film.py "$work" public/cogs
```

A Mac draws one frame in about 8 seconds, and each film has 40. `python scene/cogs.py "$work/json-csv" json csv 0 9` draws only the first 10, so several machines can share the work. `SCALE=0.4` draws small pictures for a quick look.
