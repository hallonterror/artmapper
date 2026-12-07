# ArtMapper

A desktop app for designing minimalist map posters from OpenStreetMap data.
See [PLAN.md](PLAN.md) for the design and milestones.

## Running

Requires Rust (stable). With Homebrew's `rustup`, put its tools on your `PATH`:

```bash
echo 'export PATH="/opt/homebrew/opt/rustup/bin:$PATH"' >> ~/.zshrc
```

Then:

```bash
cargo run --release
```

## Map data

Posters are drawn from OpenStreetMap data. Under **Map data** the app offers to
download the region around the poster from [Geofabrik](https://download.geofabrik.de)
(Minnesota is about 290 MB). It is imported once and works offline after that. Areas
without a downloaded region are fetched from the Overpass API instead. You can also
import any `.osm.pbf` file you downloaded yourself.

Everything is cached in `~/Library/Caches/ArtMapper` on macOS.

## Export

Preview the poster, then use **Export** in the side panel:

- **PDF**: vectors at true paper size; what most print shops want.
- **SVG**: vectors in millimetres with one layer per feature type, for Inkscape or
  Illustrator.
- **PNG**: 150–600 DPI, with the DPI stored in the file. It is drawn in bands, so
  even a large poster at 600 DPI needs little memory.

## Caption, border and fade

Under **Caption and border**: a title, a subtitle between two short rules (the
**Coordinates** button fills in the poster's centre) and a small bold detail line.
Searching for a place fills in the title. Text uses any installed font; the default
is the first of Futura, Avenir Next, Century Gothic or Gill Sans that is installed,
else the bundled Ubuntu Light. Text is turned into outlines, so exports need no fonts.

Borders: none, single, double, or thick and thin (as on the Stockholm poster), with an
adjustable white margin. The "© OpenStreetMap contributors" credit is printed small in
a corner unless turned off.

There are two fades, each with its own reach and curve:

- **Fade the edges** (off by default): all four edges of the map fade to the paper.
- **Behind caption**: *Band* fades across the full width, *Glow* fades in an oval
  around the text so the map stays visible beside it. *Strength* sets how much of the
  map it hides behind the text; below 100% the map shows through faintly. With the
  caption above or below the map, it fades the map edge next to the caption.

Export suggests a file name from the caption's title and detail, such as
`minneapolis-minnesota.pdf`.

The frame on the map shows all of this live while you place the poster.

## Status

- [x] M0 – map you can pan and zoom, place search, coordinate entry
- [x] M1 – poster canvas
- [x] M2 – vector data and poster preview
- [x] M3 – styling, layer toggles and project files
- [x] M4 – export (SVG, PDF, PNG)
- [x] M5 – fade, borders, caption
- [ ] M6 – large areas (regional extracts done)

Map data © OpenStreetMap contributors.
