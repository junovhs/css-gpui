# Neon Glass native layout proof

The Cargo build compiles the checked-out `source.html` and linked authored CSS at
1100 × 760 and 390 × 844. Set `NEON_GLASS_ASSETS` to the directory of verified
assets. It contains `linked.css`, `abstract-light.jpg`, `noise-base.png`, and the
decompressed `fonts/*.ttf`. The compiler writes its own
`source-bounds-1100.json` and `source-bounds-390.json` into Cargo's `OUT_DIR`.
[Pinned asset manifest](../assets.json)

```sh
sh release/setup.sh
export NEON_GLASS_ASSETS="$PWD/target/neon-glass/verified-assets"
node fixtures/neon-glass/assets.mjs target/release-tools "$NEON_GLASS_ASSETS"
cargo +1.95.0 build --locked --features interactive --example menu \
  --manifest-path fixtures/neon-glass/native/Cargo.toml \
  --target-dir target/neon-glass/cargo
target/neon-glass/cargo/debug/examples/menu
target/neon-glass/cargo/debug/examples/menu 0 --narrow
```

The fixture uses the same source graph, cascade, scene extraction and GPUI
emitter as strict generation. Shared flow layout uses authored sizes, insets,
flex and grid tracks, and inline baselines to derive the boxes. The build uses
the pinned font files for whole-pixel intrinsic inline advances. The app binds
the resulting boxes to context-menu placement, hover, slider input, palette and
glass updates. Browser screenshots and DOM bounds are comparison artifacts
read by tests only.

## Compare a source change

In a full repository checkout, capture the browser oracle separately for the same source, then run the
native GPUI test. The test checks panel, search, separator, all menu rows, the
footer, its heading and Randomize button, and both ranges against Chromium
within 1 CSS pixel. [Optional browser comparison setup](../README.md#reproduce-the-chromium-comparison-frames)

```sh
node fixtures/neon-glass/capture.mjs "$PLAYWRIGHT_ROOT" "$BROWSER_ORACLE" --geometry-only
NEON_GLASS_BROWSER_GEOMETRY="$BROWSER_ORACLE/geometry.json" \
  cargo +1.95.0 test --locked --features interactive --lib \
  --manifest-path fixtures/neon-glass/native/Cargo.toml \
  --target-dir target/neon-glass/cargo native_startup_bounds -- --nocapture
```

Repeat in a scratch copy. Add these rules at the end of the source’s style
block.

```css
#menu { left: 4svw; padding: 1.25em; }
#menu .inner { gap: 0.75em; }
#menu li { height: 34px; }
#app > footer { gap: 1.25em; max-width: calc(94svw - 180px); }
```

In the original and edited source comparison, the widest absolute difference
was 0.422 CSS px at 1100 × 760 and 0.438 CSS px at 390 × 844. The edit moved the
panel right 22 px on desktop and about 7.8 px on narrow, moved the first row
down 7.5 px at both widths, and moved the footer up 12 px and 8 px respectively.

The shared measurement pass targets horizontal left-to-right block, flex, and
simple grid layout. It supports normal collapsed spaces and inline flex labels
with one text child. The proof covers the two compiled viewports and the
fixture's bundled font subsets. The footer host binds native range widgets, and
the glass compositor handles effects reported by strict diagnostics, including
`backdrop-filter`. General inline formatting and arbitrary responsive
viewports are outside this proof.
