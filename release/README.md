# CSS to GPUI on Linux

[Neon Glass Context Menu by Simey (@simeydotme)](https://codepen.io/simeydotme/pen/PwwYZOe) leads this source release candidate. See [Simey’s profile](https://codepen.io/simeydotme) and the [Pen’s source notice and asset provenance](../fixtures/neon-glass/README.md). Code Sheet adapts one real KeyHandoff screen into a standalone sample. Chroma Field is an original color palette study with a CSS-controlled preview surround. The toolbar is a compact example of the strict generator flow.

## Set up once

Use an x86-64 Linux desktop with X11 or XWayland and a working Vulkan driver. Install Python 3, Node.js 24 with npm, rustup, a C/C++ toolchain and pkg-config. On Debian or Ubuntu, the build and display libraries are available with:

```sh
sudo apt install build-essential pkg-config libxcb1-dev libxkbcommon-dev \
  libxkbcommon-x11-dev libfontconfig1-dev libfreetype-dev libvulkan1 mesa-vulkan-drivers \
  fonts-liberation2
```

From the extracted archive or repository root, install Rust 1.95.0 and the locked WOFF2 decoder.

```sh
sh release/setup.sh
```

## Edit, build and run

Change `color: #737985;` in the `#menu` rule in [Neon Glass’s source](../fixtures/neon-glass/source.html) to `color: #ff6bd6;`. Then run Build once:

```sh
sh release/build.sh
```

| Sample | Readable generated Rust | Launch from the package root |
| --- | --- | --- |
| [Neon Glass Context Menu by Simey (@simeydotme)](https://codepen.io/simeydotme/pen/PwwYZOe) | `target/neon-glass/generated/` has stage and overlay modules at 390 and 1100 logical pixels | `./target/neon-glass/neon-glass` |
| [Code Sheet, adapted from KeyHandoff](../fixtures/keyhandoff/README.md) | `target/keyhandoff/generated/ready.rs` and `copied.rs` | `./target/keyhandoff/code-sheet` |
| [Chroma Field](../fixtures/chroma-field/source.css) | `target/chroma-field/generated.rs` | `./target/chroma-field/chroma-field` |
| [Toolbar](../fixtures/toolbar/source.css) | `target/toolbar/generated.rs` | `./target/toolbar/debug/css-gpui-toolbar-host` |

Build fetches Neon Glass’s linked stylesheets, images and font subsets and verifies their pinned SHA-256 hashes. It compiles the local Pen and linked CSS into readable Rust at the two listed sizes using layout derived from the source. Setup and Build run without a browser. The fixture’s GPUI host wires context-menu positioning, row hover and selection, outside-click dismissal and the glass and glow effects. Both footer sliders and Randomize recolor the backdrop, glass and glow through the authored CSS hue variables. The search field is a static preview. [Pinned asset manifest](../fixtures/neon-glass/assets.json)

Chroma Field and the toolbar go through the strict generator, which reports unsupported CSS at its source location. In [Chroma Field’s CSS](../fixtures/chroma-field/source.css), change `background-color: #414943;` in the `.preview:has(#after-dark:checked)` rule to `background-color: #384c60;`. Run Build, launch Chroma Field and select **After dark** to see the new surround. Click either option or use Tab and the arrow keys. The option state and background change are generated from the HTML radio group and CSS.

Code Sheet also goes through the strict generator. The build uses an HTML export of the original React component with synthetic data and a prepared stylesheet for its fixed desktop viewport. Click the command or press Tab then Enter to copy it. The host shows the checkmark and closes the sample on **Done**. [Source, credits, and independent browser comparison](../fixtures/keyhandoff/README.md)

On a Wayland desktop, use `env -u WAYLAND_DISPLAY ./target/neon-glass/neon-glass` to select XWayland for Neon Glass.

You can run the executables offline from another directory by passing their absolute paths. They use the local display, system libraries and Vulkan driver. Neon Glass embeds its compiled scene inputs and verified assets. The apps launch without a browser, model credentials or build environment variables.

Build also leaves the compiler at `target/toolbar/compiler/debug/examples/generate_gpui`. To run the strict converter directly:

```sh
target/toolbar/compiler/debug/examples/generate_gpui \
  --viewport 1040x688 fixtures/chroma-field/source.html fixtures/chroma-field/source.css
```

## Recreate this source archive

From a Git checkout, pass the release candidate’s full commit ID. Git archives the committed tree at that revision. The commit ID is also stored in the tar header.

```sh
sh release/package.sh "$(git rev-parse HEAD)" > css-gpui-linux-rc.tar.gz
tar -xzf css-gpui-linux-rc.tar.gz
```

The archive carries the compiler and host sources, Cargo and Node lockfiles, sample sources, and verified fetch recipe. Setup and Build need internet access for dependencies.

Project-owned code is available under the [MIT license](../LICENSE). The Pen and third-party inputs retain their own terms. Preserve the Pen’s embedded links and source notice. Keep the locally built Neon Glass executable and its embedded third-party assets for local use while redistribution rights remain unverified. [Dependency inventory](../fixtures/neon-glass/README.md)
