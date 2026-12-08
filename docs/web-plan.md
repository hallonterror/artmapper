# Web app plan (not started)

Ideas for hosting ArtMapper as a web app, so people can make posters without
installing anything. The desktop app comes first; this is for later.

## Verdict

Feasible, and Rust is a good fit for it. Most of the app can run in the browser
unchanged. The real work is replacing the free OpenStreetMap services (which do not
allow app-scale use) and hosting map data for the whole world.

## The app in the browser

egui/eframe, walkers, the renderer (tiny-skia) and the exporters all compile to
WebAssembly. Changes needed:

- **Threads:** background work (preview rendering, export, data loading) moves to
  web workers, or to async tasks for network requests.
- **Files:** saving exports and projects becomes a browser download; opening a
  project becomes a file upload.
- **Fonts:** browsers cannot read installed fonts. Ship a few free fonts instead.
  Futura is not free; Jost or League Spartan are close free alternatives.
- **Region import:** reading a 300 MB `.osm.pbf` in the browser is impractical. Import
  runs on a server instead (see below); the browser only fetches ready tiles.

## Services to replace

The public OpenStreetMap services' usage policies forbid heavy use by apps:

| Used for | Desktop app today | Web app |
|---|---|---|
| Background map for placing the poster | tile.openstreetmap.org | Own vector tiles, or a paid provider (MapTiler, Stadia, …) |
| Place search and the caption's city | nominatim.openstreetmap.org | Paid geocoder, or a self-hosted Nominatim/Photon |
| Map data | Geofabrik extracts, imported on the user's machine | Our own tiles for the whole world, imported on a server |

## Hosting the map data

A scheduled server job (say monthly) downloads the Geofabrik extracts and imports
them with the existing importer into our tile format. The tiles go on object storage
behind a CDN, for example Cloudflare R2, which charges nothing for downloads. No
database or map server is needed: the browser fetches the 0.1° tiles a poster needs.

Measured on Minnesota:

| | Size |
|---|---|
| Geofabrik download (`.osm.pbf`, compressed) | 292 MB |
| Our tiles (only drawn features, not compressed) | 155 MB on disk |

Our format is about half the size and loads per area instead of as a whole.
Compressing the tiles (zstd) should shrink them a good deal more; not measured yet.

Rough estimates for the whole world, extrapolated from Minnesota and not measured:

- Planet `.osm.pbf` is about 80 GB, so our tiles would be about 40 GB, less once
  compressed.
- Storage: about a dollar a month.
- A city poster downloads roughly 20–60 MB of tiles.
- Importing per Geofabrik region keeps memory use manageable (Minnesota peaks at about
  1.7 GB).

## A shortcut to consider

[Protomaps](https://protomaps.com) publishes the whole world as one free vector-tile
file (PMTiles) that can be served from plain storage. We could read roads, water
and buildings from it instead of running our own import. The trade-off is less
control over detail: some small streets and paths are simplified away at the zoom
levels it ships.

## Licence

OpenStreetMap data is under the ODbL. A public app must credit it (the poster
already prints the credit), and our tile data counts as a derived database, so it
must be offered under the same licence.

## Rough effort

About one to two weeks to port the app to the browser, plus a small server job for
the data. Hosting costs stay low; the paid geocoder and background map are likely
the largest running costs.
