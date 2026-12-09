# ArtMapper

A desktop app for designing minimalist map posters from OpenStreetMap data.
See [docs/plan.md](docs/plan.md) for the design and milestones, and [docs/web-plan.md](docs/web-plan.md) for ideas on a hosted web version.

![ArtMapper previewing a 50 × 70 cm Minneapolis poster](docs/images/window.png)

## Running

Requires Rust (stable). With Homebrew's `rustup`, put its tools on your `PATH`:

```bash
echo 'export PATH="/opt/homebrew/opt/rustup/bin:$PATH"' >> ~/.zshrc
```

Then:

```bash
cargo run --release
```

## Installing on macOS

```bash
scripts/bundle-macos.sh --install
```

builds `dist/ArtMapper.app` (release build, icon, `.artmap` file type), signs it
for this Mac and copies it to `/Applications`. After that, double-clicking an
`.artmap` file opens it in ArtMapper. Project files can also be dropped on the
window, or given on the command line. Without `--install` it only builds the
app; `--dmg` also packs it into a disk image, and `--universal` makes one app for
both Apple Silicon and Intel Macs.

A ready-made `ArtMapper-….dmg` is on the
[Releases](https://github.com/hallonterror/artmapper/releases) page: open it and
drag ArtMapper to Applications. It is not signed by Apple, so the first time
macOS says it can't be opened. Go to **System Settings → Privacy & Security**
and click **Open Anyway** next to ArtMapper; after that it opens normally.

## Installing on Windows

Download `ArtMapper-Setup-….exe` from the
[Releases](https://github.com/hallonterror/artmapper/releases) page and run it.
It installs for your user only (no administrator rights needed), adds ArtMapper
to the Start menu and makes `.artmap` files open in it. The installer is not
signed, so Windows first shows "Windows protected your PC": choose **More info**,
then **Run anyway**. The zip next to it holds the bare `ArtMapper.exe` for those
who would rather not install anything.

Both are built on GitHub (`.github/workflows/installers.yml`), together with
the Mac disk image: pushing a tag such as `0.1.0` builds them and attaches them
to a release, and **Run workflow** on the Actions tab builds them without one.

To publish a version, set it in `Cargo.toml`, commit, then tag that commit
with exactly the same version (`0.1.0`, no `v` in front) and push the tag:

```bash
git tag 0.1.0 && git push origin 0.1.0
```

If the tag isn't exactly the version in `Cargo.toml`, the workflow stops before
building anything. Fix the version, then move the tag to the new commit:

```bash
git tag -f 0.1.0 && git push -f origin 0.1.0
```

The app icon is drawn in `packaging/icon.svg`; after changing it,
`cargo test -- --ignored app_icon` makes the Mac and Windows icons from it.

## Projects

**Open…**, **Save** and **Save as…** in the top-right corner keep a poster as a
`.artmap` file. **Save as…** writes a new file, named after the caption and next
to the current one, so one project can start the next poster. Shortcuts: ⌘O
opens, ⌘S saves, ⇧⌘S saves as (Ctrl on Windows and Linux). The file name and "edited" show under the app name and in the
window title. Closing the window or opening another project with unsaved
changes asks whether to save them first.

## Map data

The app uses two kinds of map data:

- **The background map** you pan and zoom to place the poster: ordinary map
  pictures from openstreetmap.org, fetched as you browse. They are only a guide
  and never end up on the poster.
- **The poster data**: OpenStreetMap roads, water, parks and land use, downloaded
  one region at a time from [Geofabrik](https://download.geofabrik.de) (Minnesota
  is about 290 MB). When the poster covers an area that isn't downloaded yet, a
  **Download …** button appears above **Preview poster**, which stays off until
  the data is there. Each region is downloaded once (a dropped download continues
  where it stopped), split into small tiles on disk and then drawn without the
  internet. A poster across a border (say Minnesota and Wisconsin) uses both
  regions. Under **Map data** you can also import any `.osm.pbf` file you
  downloaded yourself.

OpenStreetMap has no areas for the sea, only the coastline, drawn with the land on
its left. While importing, the app cuts the coastline into the tiles and closes
it along their edges into sea areas, coloured like lakes. Regions downloaded before
this (version 0.1.1 and earlier) still work without the sea; **Map data** offers
to download them again.

Both are kept in `~/Library/Caches/ArtMapper` on macOS.

## Styles

Under **Style**, pick a preset; hovering one shows what it is:

- **Classic**: black lines on white, like the Stockholm reference poster.
- **White on black**.
- **Classic, blue water**: Classic with lakes and rivers in one deep blue.
- **Nordic**: muted; soft grey streets, dusty blue water, sage-green parks.
- **Vintage**: brown ink on cream, like an old printed city plan.
- **Blueprint**: pale lines on deep blue.
- **Gold on green**: two colours only.
- **Figure-ground**: built-up land solid black with the streets as white gaps, after
  Nolli's 1748 map of Rome. Areas without land use in OpenStreetMap stay white.
- **Ink on cream** and **Built-up blocks**.

The presets on the same Minneapolis poster (50 × 70 cm, 1:28 000):

| Classic | White on black | Classic, blue water | Nordic | Vintage |
| :-: | :-: | :-: | :-: | :-: |
| <img src="docs/images/preset-classic.png" alt="Classic" width="150"> | <img src="docs/images/preset-night.png" alt="White on black" width="150"> | <img src="docs/images/preset-blue-water.png" alt="Classic, blue water" width="150"> | <img src="docs/images/preset-nordic.png" alt="Nordic" width="150"> | <img src="docs/images/preset-vintage.png" alt="Vintage" width="150"> |
| **Blueprint** | **Gold on green** | **Figure-ground** | **Ink on cream** | **Built-up blocks** |
| <img src="docs/images/preset-blueprint.png" alt="Blueprint" width="150"> | <img src="docs/images/preset-gold-on-green.png" alt="Gold on green" width="150"> | <img src="docs/images/preset-figure-ground.png" alt="Figure-ground" width="150"> | <img src="docs/images/preset-ink.png" alt="Ink on cream" width="150"> | <img src="docs/images/preset-blocks.png" alt="Built-up blocks" width="150"> |

Paper, text and per-layer colours and line widths are under **Colours and layers**,
folded away until wanted. Right-click the map or preview to show or hide layers.

## Export

Preview the poster, then use **Export** in the side panel:

- **PDF**: vectors at true paper size; what most print shops want.
- **SVG**: vectors in millimetres with one layer per feature type, for Inkscape or
  Illustrator.
- **PNG**: 150, 200, 300 or 600 DPI, with the DPI stored in the file. It is drawn in bands, so
  even a large poster at 600 DPI needs little memory.

## Caption, border and fade

Under **Caption**: where it goes (on the map, below or above), a title, a subtitle between two short rules and a
small bold detail line. Each line has an **Auto** toggle, on for new posters: the
title becomes the city at the poster's centre, the subtitle its coordinates and the
detail the state (in the US) or the country. The caption follows the map once it
stops moving; the city is looked up (on Nominatim, in English) only after the poster
has moved a fair way. Typing in a line turns its Auto off. A place picked in the
search becomes the title. Text uses any installed font (**Font**); the default
is the first of Futura, Avenir Next, Century Gothic or Gill Sans that is installed,
else the bundled Ubuntu Light. Text is turned into outlines, so exports need no fonts.
Each line has its own size, from 50 % to 250 %, and the panel shows how wide the
title prints, to match another poster hung beside it. A caption too tall for its
band grows towards the map rather than into the border.

Under **Border**: none, single, double, or thick and thin (as on the Stockholm
poster), with an adjustable white margin. **Credit** prints "© OpenStreetMap
contributors" small in a corner. It is off by default; turn it on for posters you
share (see [Data and services](#data-and-services)).

Under **Fade**, two fades, each with its own reach and curve:

- **Edges** (off by default): all four edges of the map fade to the paper.
- **Behind text**: *Band* fades across the full width, *Glow* fades in an oval
  around the text so the map stays visible beside it. *Strength* sets how much of the
  map it hides behind the text; below 100% the map shows through faintly. With the
  caption above or below the map, it fades the map edge next to the caption.

Saving and exporting suggest a file name: the project's name once it has been saved,
else the caption's title and detail, such as `minneapolis-minnesota.pdf`.

The frame on the map shows all of this live while you place the poster.

## Status

- [x] M0 – map you can pan and zoom, place search, coordinate entry
- [x] M1 – poster canvas
- [x] M2 – vector data and poster preview
- [x] M3 – styling, layer toggles and project files
- [x] M4 – export (SVG, PDF, PNG)
- [x] M5 – fade, borders, caption
- [ ] M6 – large areas: regional extracts and background loading done; merged
  building footprints still to do

## License

ArtMapper's code is licensed under the [MIT License](LICENSE).

### Data and services

The licence above covers the code only. The app uses these services, each under
its own terms:

- **Map data** © [OpenStreetMap](https://www.openstreetmap.org/copyright)
  contributors, under the [Open Database License (ODbL)](https://opendatacommons.org/licenses/odbl/).
  Posters made from it are "produced works": when you show, share or sell one,
  credit "© OpenStreetMap contributors" (turn on *Credit* under Border to print it
  on the poster). The downloaded regions stay on your computer; if you ever share
  that data itself, it must stay under the ODbL.
- **Poster data** downloads from [Geofabrik](https://download.geofabrik.de), which
  offers OpenStreetMap extracts for free download.
- **Background map** while placing the poster: map pictures from
  `tile.openstreetmap.org`, under its
  [tile usage policy](https://operations.osmfoundation.org/policies/tiles/). These
  are not the poster data and are not used for posters or exports.
- **Place search and caption lookup**:
  [Nominatim](https://nominatim.org), under its
  [usage policy](https://operations.osmfoundation.org/policies/nominatim/)
  (at most one request per second).
- **Fonts**: the panel uses the system font. Caption text uses installed fonts
  at run time; none are shipped, except egui's bundled Ubuntu font
  ([Ubuntu Font Licence](https://ubuntu.com/legal/font-licence)) as a fallback.
