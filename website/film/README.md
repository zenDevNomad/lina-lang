# Special Delivery

The finished trailer, illustrations, captions and transcript live in
[public](../public). The website serves those files directly. The commands
below are only for making new artwork.

The airplane, pilot, scarves, propeller, parcel and camera paths are built
in Blender using its Python API. The compositor paints the landscape in
four layers, animates type, and reads the `mail` example from
[the playground library](../src/lib/samples.mjs). The score synthesizes
instruments, a propeller, wind, typing and stamp sounds at 48 kHz. All
scenes are timed in seconds at 24 frames per second.

## Refresh the link preview

The link preview uses the homepage headline from `src/site.mjs` and the plane from
`public/film/`. To refresh `public/og.png`, run the font and `og` steps below.
They only require the website dependencies, fonttools and brotli.

## Render from source

Start in `website` with Node, a Python 3.13 environment and FFmpeg with
libx264 and AAC. Keep intermediate files outside the checkout.

```sh
npm ci
work=$(mktemp -d)
python3.13 -m venv "$work/venv"
. "$work/venv/bin/activate"
python -m pip install -r film/requirements.txt
python -B film/render.py "$work" still
python -B film/parcel.py "$work"
node film/poster.mjs "$work"
python film/fonts.py "$work"
node film/movie.mjs "$work" og
python film/score.py "$work"
python -B film/render.py "$work" film
node --expose-gc film/movie.mjs "$work" 0 4 9 16.8 19.8 22 29 35
bash film/encode.sh "$work"
```

`render.py` resumes an interrupted sequence by skipping existing frames.
Pass `--first 0 --last 168` to render just the first camera move. Set
`CPU=1` for software rendering. For quick camera tests choose `proof` in
place of `film`. The numbered arguments to `movie.mjs` are timestamps for
PNG proofs made with the full renders. With no timestamps the script sends
raw video to the encoder.

If the story changes, update the English caption timings and transcript
next to the movie. Check the CLI command against the JSON and script from
`mail`, then test the trailer link and the example on the home page.
