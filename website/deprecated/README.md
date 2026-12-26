# Pages that are no longer on the website

The website has the quickstart, the tutorial, Studio, the function reference, and one page each for the command line, the connector, Quarkus and Apache Camel. The other pages are kept here. Nothing in this folder is built, checked or published.

- `content/` has the same layout as `src/content/docs/`. To bring a page back, move it to the same place there and add it to `src/sidebar.mjs`. Links to pages that are still here will fail the build.
- `scripts/gen-spec.mjs` copied the language specification from `docs/spec/`. The specification itself is still maintained there.
- `flight/` is the former home page: a flight in a red biplane over Lake Brienz, with its scene, films, scripts and tests. The files are sorted into the same folders as in the website. It needs the packages `three`, `@types/three` and `@fontsource/instrument-serif`, and its landscape is made from data by swisstopo, Mapzen's Terrain Tiles and OpenStreetMap contributors, which a page that shows it must credit. `src/lib/home.mjs` replaces its `lib/voyage.mjs`.
- `cogs/` has the first film of three cogs with its scripts, before the machine with the pieces replaced it.
- [machine/](machine/scene/README.md) contains the Blender scripts, rendered pieces, videos and blue box mark from the next home page.
