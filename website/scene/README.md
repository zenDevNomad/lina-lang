# The plane and the valley

The flight on the home page draws a model of a biplane over a real valley.
The finished files are in [src/assets](../src/assets). The commands below
are only for making new ones.

Start in `website` with Node and a Python 3.13 environment. Keep
intermediate files outside the checkout.

```sh
npm ci
work=$(mktemp -d)
python3.13 -m venv "$work/venv"
. "$work/venv/bin/activate"
python -m pip install -r scene/requirements.txt
```

## Build the plane

`biplane.py` builds the plane in Blender and measures its surface, and
`paint.py` paints the textures.

```sh
python -B scene/font.py "$work/display.ttf"
python -B scene/biplane.py "$work"
python -B scene/paint.py "$work" src/assets "$work/display.ttf"
npx @gltf-transform/cli optimize "$work/biplane.glb" src/assets/biplane.glb --compress meshopt \
  --join false --flatten false --simplify false --instance false --palette false --prune-attributes false
```

## Build the valley

`valley.py` downloads the aerial images, the elevation and the building
positions, about 1 GB in memory, and cuts them to the area of the flight.

```sh
python -B scene/valley.py "$work" src/assets/valley
```

The data is from swisstopo, OpenStreetMap and Terrain Tiles on AWS. The
[licenses page](../src/pages/licenses.astro) has the required credits.
