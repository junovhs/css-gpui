# Code Sheet

This standalone GPUI sample adapts KeyHandoff’s [Use a key in code sheet](https://github.com/junovhs/keyhandoff/blob/c32c14ce6de42b3ae4695d2081127bde8a7d152f/src/Visual.tsx) by Spencer Nunamaker. [`component.html`](component.html) is a React static export of the original `CodeSheet` with the synthetic label `Example`. It contains the component’s existing truncated placeholder and the public example command. The host copies the command, shows the original Lucide checkmark, and closes the standalone window on **Done**.

After running `sh release/setup.sh` from the root, use `sh release/build.sh` or build just this sample:

```sh
python3 fixtures/keyhandoff/build.py target/release-tools
./target/keyhandoff/code-sheet
```

The strict compiler takes the exported component, [prepared CSS](source.css), and SVG art as inputs. Read the emitted Rust in `target/keyhandoff/generated/ready.rs` and `copied.rs` beside their final HTML inputs. Change `background-color: #d8d1ff14` in `.diff .add` to `background-color: #294b3b`, Build, and launch again. The new pointer row fill flows through CSS into the generated GPUI paint.

The viewport is fixed at 400×552, the content area of the original 400×600 desktop window below its 48px titlebar. The adapted stylesheet replaces flexible widths and the footer spacer using the authored sizes. The radial sheet wash and linear pearl fills are translated from the original stylesheet into [sheet](sheet-wash.svg) and [badge](pearl-wash.svg) SVGs at that size. The native window uses system chrome and a tinted focus border. It renders the settled sheet and uses square inner corners for the diff row fills. Chromium and GPUI produce different edge antialiasing and some different text metrics.

## Compare against the actual component

Point the export script at a KeyHandoff checkout at the revision above with its Node dependencies installed. It bundles the original React component and stylesheet into an isolated browser harness using synthetic data. The checked-in export allows the release build to run without the checkout, a browser, or access to KeyHandoff’s runtime.

```sh
node fixtures/keyhandoff/original.mjs /path/to/keyhandoff target/keyhandoff/original
cmp fixtures/keyhandoff/component.html target/keyhandoff/original/component.html
cmp fixtures/keyhandoff/copied-icon.svg target/keyhandoff/original/copied-icon.svg

node fixtures/keyhandoff/capture.mjs /path/to/playwright-installation \
  target/keyhandoff/original target/keyhandoff/proof

VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json \
  xvfb-run -a -s '-screen 0 800x700x24 -dpi 96' \
  python3 fixtures/keyhandoff/replay.py target/keyhandoff/code-sheet target/keyhandoff/proof
```

The comparison requires Playwright with Chromium, Pillow, Xvfb, Openbox, xdotool, xclip, xwininfo, xwd, and ImageMagick. The Xvfb run uses Mesa’s software Vulkan ICD for presentation and a private clipboard. Both replays verify hover, tab navigation, copying the exact command, the checkmark, and dismissal. The native replay also compares the captured card and control bounds and the color of the wash, badges and surfaces to the browser. See `target/keyhandoff/proof/comparison.png` and `comparison.json`.

## Credits

- The exported HTML and adapted CSS and SVGs derive from KeyHandoff’s Apache-2.0 source. [Apache License](LICENSE-APACHE) · [KeyHandoff NOTICE](NOTICE)
- Icon paths derive from Lucide 1.66.0. [Lucide license](LICENSE-LUCIDE)
- The embedded static font instances derive from Fontsource’s Geist 5.2.8 and Geist Mono 5.3.0 Latin variable fonts. [Geist license](fonts/LICENSE-GEIST) · [Geist Mono license](fonts/LICENSE-GEIST-MONO)

The fonts directory includes a regeneration script for FontTools 4.63.0 and Brotli 1.2.0. The release uses the bundled instances and its existing WOFF2 decoder.
