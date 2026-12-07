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

## Status

- [x] M0 – map you can pan and zoom, place search, coordinate entry
- [x] M1 – poster canvas
- [x] M2 – vector data and poster preview
- [x] M3 – styling, layer toggles and project files
- [ ] M4 – export (SVG, PDF, PNG)
- [ ] M5 – fade, borders, caption
- [ ] M6 – large areas

Map data © OpenStreetMap contributors.
