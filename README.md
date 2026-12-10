# ArtMapper

Make minimalist map posters for your wall from OpenStreetMap data. Pick a place,
choose the paper size and scale, style the map, add a caption, and export a
print-ready PDF, SVG or PNG. The posters are drawn from real map data on your
own computer; nothing is generated.

![ArtMapper previewing a 50 × 70 cm Minneapolis poster](docs/images/window.png)

## Download

Get the latest version from the
[Releases](https://github.com/hallonterror/artmapper/releases) page.

### macOS

Download `ArtMapper-….dmg`, open it and drag ArtMapper to Applications. It runs
on both Apple Silicon and Intel Macs.

The app isn't signed by Apple, so the first time you open it macOS says it
can't check it for malware. Click **Done**, then go to **System Settings →
Privacy & Security** and click **Open Anyway** next to ArtMapper. After that it
opens normally.

If macOS instead says ArtMapper "is damaged and can't be opened", it was
quarantined on download. This clears it:

```bash
xattr -dr com.apple.quarantine /Applications/ArtMapper.app
```

### Windows

Download `ArtMapper-Setup-….exe` and run it. It first asks whether to install
for you only or for everyone on the computer; installing for you only needs no
administrator rights. It adds ArtMapper to the Start menu and makes `.artmap`
files open in it.

The installer isn't signed. Depending on your settings, Windows may stop it
with "Windows protected your PC"; if so, choose **More info**, then **Run
anyway**. If you'd rather not install anything, the zip next to it holds the
bare `ArtMapper.exe`.

### Linux and others

There is no ready-made package yet; see [building from source](#licence-and-credits) at
the end.

## Making a poster

1. **Find the place.** Type a city or address under **Place** and press
   **Search**, or enter coordinates such as `59.3293, 18.0686`. You can also
   just pan and zoom the map.
2. **Set up the poster.** Under **Poster**, choose metric or imperial units,
   pick a paper size (or type your own), portrait or landscape, and the
   scale. The frame on the map shows what
   the poster will cover; pan and zoom the map underneath it.
3. **Download the map data.** The first poster in a new area shows a
   **Download …** button for its region, such as Minnesota (about 290 MB) or
   Sweden (about 1.1 GB). Each region is downloaded once; after that every
   poster there is drawn offline. A dropped download continues where it
   stopped.
4. **Preview.** Click **Preview poster** to see it drawn from the map data.
   **Back to map** returns to placing it.
5. **Style it.** Choose a preset under **Style**, and adjust the caption,
   border and fade.
6. **Export** a PDF, SVG or PNG from the **Export** section.

**Open…**, **Save** and **Save as…** in the top-right corner keep a poster as
an `.artmap` project file. **Save as…** names the new file after the caption,
next to the current one, so one poster can start the next. Shortcuts: ⌘O, ⌘S
and ⇧⌘S (Ctrl on Windows and Linux).

## Styles

Pick a preset under **Style**; hovering one describes it. Here they are on the
same Minneapolis poster (50 × 70 cm, 1:28 000):

| Classic | White on black | Classic, blue water | Nordic | Vintage |
| :-: | :-: | :-: | :-: | :-: |
| <img src="docs/images/preset-classic.png" alt="Classic" width="150"> | <img src="docs/images/preset-night.png" alt="White on black" width="150"> | <img src="docs/images/preset-blue-water.png" alt="Classic, blue water" width="150"> | <img src="docs/images/preset-nordic.png" alt="Nordic" width="150"> | <img src="docs/images/preset-vintage.png" alt="Vintage" width="150"> |
| **Blueprint** | **Gold on green** | **Figure-ground** | **Ink on cream** | **Built-up blocks** |
| <img src="docs/images/preset-blueprint.png" alt="Blueprint" width="150"> | <img src="docs/images/preset-gold-on-green.png" alt="Gold on green" width="150"> | <img src="docs/images/preset-figure-ground.png" alt="Figure-ground" width="150"> | <img src="docs/images/preset-ink.png" alt="Ink on cream" width="150"> | <img src="docs/images/preset-blocks.png" alt="Built-up blocks" width="150"> |

- **Classic**: black lines on white, after a classic Stockholm city poster.
- **Classic, blue water**: Classic with lakes, rivers and the sea in one deep blue.
- **Nordic**: soft grey streets, dusty blue water, sage-green parks.
- **Vintage**: brown ink on cream, like an old printed city plan.
- **Figure-ground**: built-up land solid black with the streets as white gaps,
  after Nolli's 1748 map of Rome. Areas without land use in OpenStreetMap stay
  white.

Every colour and line width can be changed under **Colours and layers**.
Right-click the map or the preview to show or hide layers.

## Caption, border and fade

- **Caption**: a title, a subtitle between two short rules and a small bold
  detail line, below the map, above it or on it. With **Auto** on, they fill in
  as the city, its coordinates and the state or country. Each line has its own
  size, and the panel shows how wide each line prints and how tall its
  capitals are, handy for matching a poster that will hang beside it. Any installed font works; Futura, Avenir
  Next, Century Gothic or Gill Sans is used when there.
- **Border**: none, single, double, or thick and thin, with an adjustable white
  margin. **Credit** prints "© OpenStreetMap contributors" small in a corner.
- **Fade**: the map can fade to the paper at its edges, and behind the caption
  as a band or a soft glow.

The frame on the map shows all of this live while you place the poster.

## Units

**Units** under **Poster** switches everything between metric and imperial: the
paper sizes on offer (50 × 70 cm and A3, or 18 × 24 in and Letter), the size
fields, the scale, the margin, line widths (millimetres or points) and the
caption sizes. ArtMapper remembers the choice. Project files are the same
either way, so a poster made in one opens fine in the other.

## Export

- **PDF**: vectors at true paper size; what most print shops want.
- **SVG**: vectors in millimetres, one layer per feature type, for Inkscape or
  Illustrator.
- **PNG**: 150, 200, 300 or 600 DPI. Even a large poster at 600 DPI needs little
  memory.

Text is turned into outlines, so the files print the same without the fonts.

## Good to know

- **Two maps.** The map you pan and zoom is ordinary map pictures from
  openstreetmap.org, only a guide for placing the poster. The poster itself is
  drawn from the downloaded regions.
- **Where data is kept.** Downloaded regions take a few hundred MB each, in
  `~/Library/Caches/ArtMapper` on macOS and `%LOCALAPPDATA%\ArtMapper\cache` on
  Windows. You can also import any `.osm.pbf` extract under **Map data**.
- **The sea.** Regions downloaded with version 0.1.1 or earlier have no sea, so
  coastal water stays the paper colour. **Map data** offers to download them
  again.
- **Behind a company proxy.** ArtMapper uses your computer's certificates and,
  on Windows, its proxy settings, so it works where your browser does.

## Licence and credits

ArtMapper is free and open source under the [MIT License](LICENSE). Building it
from source, releases and how it works inside are in
[docs/development.md](docs/development.md).

The licence covers the code only. The app uses these services, each under its
own terms:

- **Map data** © [OpenStreetMap](https://www.openstreetmap.org/copyright)
  contributors, under the [Open Database License (ODbL)](https://opendatacommons.org/licenses/odbl/).
  Posters made from it are "produced works": when you show, share or sell one,
  credit "© OpenStreetMap contributors" (turn on **Credit** under **Border** to
  print it on the poster). If you ever share the downloaded data itself, it must
  stay under the ODbL.
- **Region downloads** from [Geofabrik](https://download.geofabrik.de), which
  offers OpenStreetMap extracts for free.
- **Background map** pictures from `tile.openstreetmap.org`, under its
  [tile usage policy](https://operations.osmfoundation.org/policies/tiles/).
  They are never used on posters or in exports.
- **Place search and caption lookup** by [Nominatim](https://nominatim.org),
  under its [usage policy](https://operations.osmfoundation.org/policies/nominatim/).
- **Fonts**: caption text uses fonts installed on your computer. None are
  shipped, except egui's bundled Ubuntu font
  ([Ubuntu Font Licence](https://ubuntu.com/legal/font-licence)) as a fallback.
