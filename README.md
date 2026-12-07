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

## Status

- [x] M0 – map you can pan and zoom, place search, coordinate entry
- [x] M1 – poster canvas
- [x] M2 – vector data and poster preview
- [x] M3 – styling, layer toggles and project files
- [x] M4 – export (SVG, PDF, PNG)
- [ ] M5 – fade, borders, caption
- [ ] M6 – large areas (regional extracts done)

Map data © OpenStreetMap contributors.
