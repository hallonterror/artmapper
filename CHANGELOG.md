# Changelog

All notable changes to ArtMapper are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.2.1] - 2026-12-12

### Changed

- The README now starts with downloading and using the app; building from
  source and releases moved to `docs/development.md`.
- Release notes on GitHub are taken from this changelog.

### Fixed

- Resizing or maximizing the window, or dragging the side panel wider, no
  longer changes the area and scale of the poster.
- The window's minimize and maximize buttons are asked for explicitly, as
  they showed up greyed out on Windows.

## [0.2.0] - 2026-12-11

### Added

- A **Units** switch under **Poster** shows every length in metric or
  imperial: paper presets (US frame sizes, Letter and Tabloid in imperial),
  size fields, scale and ground size, frame label, margin, line widths (in
  points) and caption sizes. The choice is remembered between runs; project
  files are the same either way.
- Each caption line shows how wide it prints and how tall its capitals are,
  not just the title's width.

## [0.1.2] - 2026-12-09

### Added

- The sea is drawn. OpenStreetMap has no sea areas, only the coastline, so
  the sea is now built from the coastline while importing a region, and the
  coastline is drawn like a lake shore. Regions downloaded with earlier
  versions keep working without the sea; **Map data** offers to download
  them again.
- A **Save as…** button. Its dialog suggests a file named after the caption,
  in the current project's folder.
- Separate sizes for the subtitle and the detail line, and the panel shows
  how wide the title prints.

### Changed

- The title can be made larger, up to 250 % (was 150 %).
- The space below a large title no longer grows with it, and a caption too
  tall for its band grows towards the map instead of into the border.
- The side panel is at least 300 px wide (was 280 px), to fit the three
  project buttons.

## [0.1.1] - 2026-12-09

### Fixed

- Place search and region downloads failed behind company proxies that
  inspect HTTPS ("invalid peer certificate: UnknownIssuer"). They now trust
  the operating system's certificates and, on Windows, use the system proxy.

## [0.1.0] - 2026-12-08

First release.

### Added

- A map to pan and zoom, with place search and coordinate entry.
- A poster frame fixed on the map: paper size, orientation and scale, with
  the caption area shown on it.
- Poster data drawn from OpenStreetMap regions downloaded from Geofabrik, or
  imported from any `.osm.pbf` file, stored as compact tiles and drawn
  offline. Interrupted downloads continue where they stopped.
- Ten style presets, from Classic black on white to Figure-ground, with
  colours and line widths per layer, and layers shown or hidden from a
  right-click menu.
- A caption with title, subtitle and detail line, filled in from the map,
  in any installed font.
- Borders, an adjustable margin, an optional OpenStreetMap credit, and fades
  at the edges and behind the caption.
- Export as PDF, SVG or PNG (150 to 600 DPI).
- Project files (`.artmap`) with Open, Save and ⇧⌘S to save as, and a
  prompt to save unsaved changes.
- A macOS app (a universal disk image for Apple Silicon and Intel) and a
  Windows installer, built on GitHub.

[Unreleased]: https://github.com/hallonterror/artmapper/compare/0.2.1...HEAD
[0.2.1]: https://github.com/hallonterror/artmapper/compare/0.2.0...0.2.1
[0.2.0]: https://github.com/hallonterror/artmapper/compare/0.1.2...0.2.0
[0.1.2]: https://github.com/hallonterror/artmapper/compare/0.1.1...0.1.2
[0.1.1]: https://github.com/hallonterror/artmapper/compare/0.1.0...0.1.1
[0.1.0]: https://github.com/hallonterror/artmapper/releases/tag/0.1.0
