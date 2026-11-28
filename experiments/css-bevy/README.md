# CSS-Bevy (experimental)

Author a game world in ordinary HTML and CSS, approve it in the browser, and
walk through it natively in [Bevy](https://bevyengine.org/). The brief is
[CSS-BEVY-CONCEPT.md](../../CSS-BEVY-CONCEPT.md); the architecture boundary is
[DEC-07](../../docs/decisions/DEC-07.md) under [DEC-06](../../docs/decisions/DEC-06.md).
The GPUI path is unchanged.

Tracking: ishoo plan **CSS-Bevy playable world** (ISS-68 … ISS-76, B0–B8).

## Baseline (B0, ISS-68)

| Item | Value |
| --- | --- |
| Starting commit | `d64c9f2` (local main rebased onto `f3e032d`, which added the brief) |
| Compiler toolchain | Rust 1.90.0 / Cargo 1.90.0 (unchanged default) |
| Compiler + GPUI baseline | `cargo test --locked` → 201 passed, 0 failed (2026-11-28) |
| Bevy host toolchain | Rust 1.95.0, pinned by `experiments/css-bevy/rust-toolchain.toml` (already installed) |
| Bevy | 0.19.0 (0.20.1 needs Rust 1.97.1, not installed; see DEC-07) |
| Platform | Linux x86_64, X11 (`DISPLAY=:1`), Xvfb available for headless capture |
| Browser reference | `/usr/bin/google-chrome` headless; PIL for image comparison |

## Layout

```text
src/world/                  shared world compiler (HTML/CSS → css-world artifact)
experiments/css-bevy/       Bevy host crate, own Cargo.lock and toolchain pin
fixtures/worlds/<name>/     authored worlds: source.html, source.css, README.md
benchmarks/css-bevy/        Chromium vs native capture and comparison
```

## Commands

Filled in as slices land. See the per-fixture READMEs.

## Reference inventory (read-only, not copied)

### Cast n Chill layer extraction

- Location: `~/Documents/Codex/2026-10-02/in-x20/` (`outputs/parallax-viewer.html`,
  `outputs/viewer.js`, `outputs/scene-data.js`, `outputs/assets/<location>/*.png`;
  extraction scripts in `work/`).
- Structure: `window.CAST_SCENES` lists ~16 fishing locations (e.g. Picnic Point,
  2544×864 world). Each layer has a name prefixed with its depth (`-36_bush_1`,
  `-15_semi-detailed-foreground`, …), a pivot-based position with Y up, a `z`
  depth, a sort key, and per-time-of-day variants (dawn/day/dusk/night) pointing
  at individual transparent PNGs. The viewer renders a 384×216 camera and moves
  each layer by `camera_x × (1 − z/100)`: depth is the parallax factor, painted
  back to front by `z`, then sort key.
- What we borrow: the technique — many independently placed transparent cutouts,
  depth-derived parallax kept separate from paint order, a small fixed camera
  crop over a wider world, and time-of-day variants as alternative art per layer.
- Licensing: the PNGs are extracted from the commercial game *Cast n Chill*
  (Steam app 3483740). They are **not redistributable** and are never copied
  into this repository or used as game art.

### Jellyshot

- Location: `~/jellyshot` at `fc6d0b3` (matches the remote snapshot in the brief;
  one untracked `palmetto-point-scene.png`, not used).
- Art direction (DEC-09 / `docs/game-bible.md`): a sun-bleached coast at
  Palmetto Point — sand, surf, boardwalk planks, lagoons, palms, umbrellas,
  pool floats, dune grass, tiki torches — with glossy clay jellies (one dome
  body, arm nubs, bead eyes with painted pupils, candy palette, 2D cut-out
  accessories per DEC-07 there).
- Implementation references: `concepts/boardwalk.html` + `boardwalk-kit.js`,
  `concepts/palmetto-25d.js` (painted floor, standing cutouts, blob shadows),
  `concepts/sprites.js` (code-painted stand-ins a PNG can replace),
  `concepts/assets/2d/` (bow, lollipop, moustache cut-outs).
- Ownership: the user's own project. Its art direction is the seed for the
  boardwalk world; assets are only reused with explicit approval. Jellyshot
  itself is not modified.

## Known gaps

Everything beyond the slices that have landed. The capability registry lives
with the world compiler as it grows.
