# ArtMapper – Plan

A desktop app for making minimalist map posters (mainly black and white) from
OpenStreetMap data. The first target is the Twin Cities (Minneapolis–St. Paul, MN).

## Decisions

- **Language/GUI:** Rust + `eframe`/`egui`.
- **Units:** the poster scene is defined in **millimetres**. SVG and PDF export are
  vector files sized in mm, so DPI does not apply to them. DPI is chosen only for
  PNG export (and for any raster effects, if those are ever needed).
- **No canvas rotation.** The canvas is always north-up.
- **The frame is fixed in the window.** It sits centered in the map view with a margin
  around it. You pan and zoom the map underneath it; zoom sets the poster scale.
  (Dragging the frame itself felt unsteady.)
- **The caption area is shown on the frame** as a paper-white band with placeholder
  lines, so you can see how much of the poster the text will cover.
- **No map text** (street or place labels). The caption is the only text on the poster.
- **Export formats:** SVG, PDF and PNG are all wanted.
- **Buildings:** at city scale, show *built-up areas* instead of individual building
  outlines. Detail is reduced on purpose so the poster is pleasant to look at.
- **Every feature type can be toggled** (roads, water, buildings, …), from the
  layer panel and from a right-click menu on the preview.
- **Two separate fades:** around the edges (off by default) and behind the caption
  (a band by default, or a glow around the text, or off). Each has its own reach and
  curve; the caption fade also has a strength, so the map can show through the text.
- **Caption** is on the map by default, or below, or above.
- **Caption text is drawn as outlines** from any installed font (Futura first, as on
  the reference poster; bundled Ubuntu Light as the fallback), so SVG, PDF and PNG
  look identical and need no font embedding.
- **The fade is a real gradient** in every format: tiny-skia gradients, SVG
  `linearGradient`/`radialGradient`, and a PDF soft mask (pieces combined with the
  screen blend, so overlaps add up as they do in the other formats). All-edges fades
  use mitred pieces so each point fades by its nearest edge without seams.

## Reference poster (Stockholm)

The photos are kept locally (`docs/reference/`, not in the repository, as the
poster design is not ours to publish). What the poster does:

- **Lines only, no fills.** White paper with black lines. Nothing is filled in: no water
  fill, no parks, no buildings.
- **Water shows up as empty space.** Lakes and the sea are blank areas with a thin
  shoreline outline. The coast is readable because the roads stop there.
- **Dense streets, varied line widths.** Every residential street and many paths are
  drawn. Motorways and main roads are clearly heavier, residential streets are thin,
  and paths and tracks are the thinnest (close to hairlines, slightly grey).
  The "less detail" goal means simpler shapes and no buildings, not fewer streets.
- **Double-line border:** a heavy outer line and a thin inner line with a small gap,
  inset from the paper edge with a white margin.
- **Caption sits on top of the map,** inside the border near the bottom. The map fades
  to white behind the text so it stays readable. Caption parts:
  - a large title in a geometric sans-serif (Futura-like), all caps, wide letter spacing
  - a smaller subtitle with short horizontal rules on both sides
  - a small bold third line (the country)

This becomes the **"Classic"** preset and the default style. Consequences for the plan:

- Water areas can be drawn as *outline only*, *fill only*, or both.
- Fades: around *all edges*, and *behind the caption* (a band, or a glow around the
  text as on the reference poster), set separately.
- Caption placement: *on top of the map* (default, as on the reference poster),
  *below the map*, or *above the map*.

## Architecture

```
┌ Browse ─────────────┐   ┌ Data ──────────────┐   ┌ Compose ─────────────┐
│ Map you can pan and │ → │ Download OSM data  │ → │ Style + toggle layers│
│ zoom, place search, │   │ for the canvas,    │   │ Fade, border, caption│
│ canvas frame (mm)   │   │ cache it, sort it  │   │ Preview + export     │
└─────────────────────┘   │ into layers,       │   └──────────────────────┘
                          │ simplify           │
                          └────────────────────┘
```

### 1. Browse
- Map background made of standard raster tiles (`walkers` crate), used only for
  navigation. It is never part of the poster.
- Place search with Nominatim. It searches when you press Enter, at most one request
  per second, and sends an identifying User-Agent. Coordinates can also be typed in.
- Canvas: a frame on the map with a paper size (50×70 cm, 30×40 cm, A-sizes,
  custom), portrait or landscape. The frame stays fixed in the window and the map moves
  under it. Map scale is shown as "1 cm = X m".

### 2. Data
- OpenStreetMap vector data for the canvas area, from downloaded regional extracts
  (see below). The Overpass API was used at first and has been removed.
- Layers:
  - water areas (lakes, river polygons such as the Mississippi)
  - waterways (streams, canals as lines)
  - parks / green areas
  - built-up areas (see below)
  - roads in classes: motorway, primary, secondary, tertiary, residential, path
  - railways
- Water areas are stored in OSM as multipolygon relations, so the pieces must be
  joined into rings.
- **Built-up areas.** Instead of drawing every building:
  - *Blocks* (default): `landuse=residential|commercial|industrial|retail` polygons.
  - *Merged footprints* (optional): buildings grown by a few metres, merged, then
    shrunk back (a morphological close) to form solid block shapes.
- **Detail reduction:** shapes are simplified (Douglas–Peucker) with a tolerance tied
  to the poster scale, tiny polygons are dropped, and minor road classes are hidden
  automatically when the scale is very small.
- Data is stored and loaded in 0.1° tiles on a global grid (about 11 × 8 km at the
  Twin Cities), so nearby posters share tiles.
- **Regional extracts.** Above the Preview button the app offers the Geofabrik
  region(s) the poster still needs, e.g. Minnesota (about 290 MB) or Sweden (about
  1.1 GB); Preview stays off until they are downloaded. The `.osm.pbf` file is
  downloaded once (continuing where it stopped if the connection drops), imported
  with `osmpbf` into the 0.1° tiles (zstd-compressed), and then deleted. Any
  `.osm.pbf` file (BBBike, etc.) can be imported too. A tile is read from every
  downloaded region that reaches into it, so a poster across a border (Minnesota
  and Wisconsin) combines both; ways crossing the border are kept once.
  - Why not Overpass: it is a shared, rate-limited service; it was slow (over a
    minute per city tile), refused connections at times and rate-limited us.
    Geofabrik is made for large one-off downloads, and the extract draws the same
    features.

### 3. Compose and render
- One scene model in mm on paper, rendered by:
  - `tiny-skia` for the on-screen preview and PNG export (at a chosen DPI)
  - an SVG writer for vector export (`width="500mm"` and so on)
  - `pdf-writer` for PDF, drawing the same paths directly (no SVG round trip)
  - PNG export rendered in bands of rows and streamed to the file, with the DPI
    recorded in the PNG
- Per layer: visible on/off, fill colour, stroke colour, line width (per road class).
- Style presets: Classic, White on black, Classic with blue water, Nordic, Vintage,
  Blueprint, Gold on green, Figure-ground, Ink on cream, Built-up blocks. Styles are
  saved in the project file.
- Optional fade: a background-colour gradient from transparent to opaque at the
  edges, with adjustable width and curve.
- Borders: none, thin line, double line, thick + thin inset, wide margin.
- Caption: title and subtitle (for example "44.98° N · 93.27° W"), font, placed
  below (default) or above.
- Optional small "© OpenStreetMap contributors" note (required by the ODbL licence).

### Crates
`eframe`, `walkers`, `ureq`, `serde`/`serde_json`, `geo`, `tiny-skia`, `svg`,
`pdf-writer`, `png`, `osmpbf`, `rfd`, `directories`.

## Milestones

1. **M0 – Skeleton:** egui window, background map you can pan and zoom, place search,
   coordinate entry.
2. **M1 – Canvas:** paper size presets, fixed frame over the map, scale readout,
   caption area.
3. **M2 – Vector data:** download and cache (Overpass at first, now regional extracts), sorting into layers, joining
   multipolygons, clipping to the canvas, simplification, plain preview.
4. **M3 – Styling:** layer panel with toggles and colours, right-click toggles,
   presets, save and load project files.
5. **M4 – Export:** SVG, PDF, PNG (DPI chosen for PNG).
6. **M5 – Poster finishing:** optional fade, borders, caption.
7. **M6 – Scale:** `.osm.pbf` import (done early, see Data), merged-footprint
   built-up areas, background processing so the UI stays responsive.

## Conventions

- Conventional Commits (`feat:`, `fix:`, `docs:`, `chore:`, `refactor:`, …).
- Small, incremental commits with a tidy history.
