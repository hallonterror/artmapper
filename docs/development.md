# Developing ArtMapper

How to build ArtMapper from source, publish a release, and how the map data
works inside. For the design decisions and milestones see [plan.md](plan.md);
ideas for a hosted web version are in [web-plan.md](web-plan.md).

## Building and running

ArtMapper is written in Rust with [egui](https://github.com/emilk/egui) and
[walkers](https://github.com/podusowski/walkers). It needs Rust stable. With
Homebrew's `rustup`, put its tools on your `PATH`:

```bash
echo 'export PATH="/opt/homebrew/opt/rustup/bin:$PATH"' >> ~/.zshrc
```

Then run it:

```bash
cargo run --release
```

Tests, and the lints the project keeps at zero warnings:

```bash
cargo test
```

```bash
cargo clippy --all-targets
```

Some tests are ignored by default because they download data or write files:

- `cargo test --release -- --ignored imports_minnesota --nocapture` downloads
  and imports Minnesota (about 300 MB) into the app's real cache.
- `cargo test --release -- --ignored imports_sweden --nocapture` does the same
  for Sweden (about 1.1 GB) and checks the sea around Stockholm. With
  `ARTMAPPER_PNG_DIR` set it draws central Stockholm there.
- `cargo test --release -- --ignored preset_gallery readme_screenshot` redraws
  the pictures in `docs/images` (Minnesota must be downloaded first).
- `cargo test -- --ignored app_icon` makes the Mac and Windows icons from
  `packaging/icon.svg`.

## The macOS app

```bash
scripts/bundle-macos.sh --install
```

builds `dist/ArtMapper.app` (release build, icon, `.artmap` file type), signs it
for this Mac and copies it to `/Applications`. Without `--install` it only
builds the app; `--dmg` also packs it into a disk image, and `--universal`
makes one app for both Apple Silicon and Intel Macs.

## Windows

`build.rs` gives the Windows executable its icon and file details, and
`packaging/windows/artmapper.iss` is the [Inno Setup](https://jrsoftware.org/isinfo.php)
script for the installer. It asks whether to install for the current user
(no administrator rights needed) or for everyone, and makes `.artmap` files
open in ArtMapper.

## Releases

The installers are built on GitHub by `.github/workflows/installers.yml`:
the Windows installer and zip, and the universal Mac disk image. Pushing a tag
makes a release of that name and attaches them; **Run workflow** on the
Actions tab builds them without one.

Versions follow [semantic versioning](https://semver.org): before 1.0, new
features raise the minor version (0.1.3 → 0.2.0) and fixes the patch version
(0.2.0 → 0.2.1).

### The changelog

[CHANGELOG.md](../CHANGELOG.md) follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/). With every change
people using the app would notice, add a line under **Unreleased**, in one of
the groups **Added**, **Changed**, **Deprecated**, **Removed**, **Fixed** or
**Security**. Write for people using the app, not for developers.

The release notes on GitHub are that version's section of the changelog
(`scripts/release-notes.sh` prints it). To see them before tagging:

```bash
scripts/release-notes.sh 0.2.0
```

### Publishing a version

1. In `CHANGELOG.md`, rename **Unreleased** to the version and date, such as
   `## [0.2.0] - 2026-12-11`, start a new empty **Unreleased** above it, and
   update the comparison links at the bottom.
2. Set the same version in `Cargo.toml`, and commit both.
3. Tag that commit with exactly the same version (`0.2.0`, no `v` in front)
   and push the tag:

   ```bash
   git tag 0.2.0 && git push origin 0.2.0
   ```

If the tag isn't exactly the version in `Cargo.toml`
(`scripts/check-version.sh`), or the changelog has no section for it, the
workflow stops before building anything. Fix it, then move the tag to the
new commit:

```bash
git tag -f 0.2.0 && git push -f origin 0.2.0
```

After a release, raise the patch version in `Cargo.toml` for the next one;
raise the minor version instead when the next release gets new features.

## Map data inside

- **Regions.** A region is a Geofabrik extract (`.osm.pbf`), read in three
  parallel passes (`src/osm/pbf.rs`): multipolygon relations, then ways, then
  only the nodes those ways use. The features are cut into a global grid of
  0.1° tiles (`src/osm/tile.rs`) and stored delta-encoded and zstd-compressed
  (`src/osm/tilefile.rs`). Features spanning many tiles go in `shared.bin`. The
  extract is deleted after import.
- **The sea.** OpenStreetMap has no sea areas, only `natural=coastline` ways
  with the land on their left. `src/osm/coast.rs` cuts the coastline at each
  tile, closes it clockwise along the tile's edges, and decides tiles the
  coastline doesn't cross by the side of the nearest coastline. Each tile's sea
  overlaps its neighbours slightly and is filled but never outlined, so no tile
  edges show. Regions imported before this have manifest version 1 and load
  without the sea.
- **Drawing.** `src/scene.rs` projects features onto the poster in millimetres,
  clipped and simplified. `src/render.rs` draws it with tiny-skia, in bands so
  large PNGs need little memory, and `src/export` writes SVG and PDF from the
  same scene.
- **Network.** All requests other than the background map go through
  `src/net.rs`, which trusts the operating system's certificates (for
  company proxies that inspect HTTPS) and on Windows uses the system proxy.

## Status

- [x] M0 – map you can pan and zoom, place search, coordinate entry
- [x] M1 – poster canvas
- [x] M2 – vector data and poster preview
- [x] M3 – styling, layer toggles and project files
- [x] M4 – export (SVG, PDF, PNG)
- [x] M5 – fade, borders, caption
- [ ] M6 – large areas: regional extracts, background loading and the sea
  done; merged building footprints still to do
