# Neon Glass demo and browser playground

The homepage leads with the synchronized Neon Glass comparison from the Linux launch review. It shows Simey’s original Pen in Chromium alongside the native GPUI build. [Original Pen](https://codepen.io/simeydotme/pen/PwwYZOe) · [Capture and provenance notes](../docs/launch/README.md)

The playground uses the Chroma Field fixture as editable input. Its WebAssembly worker calls the Rust compiler in strict mode at the same 1040 × 688 viewport used by the browser preview.

Build and serve the static demo from the repository root:

```sh
rustup target add wasm32-unknown-unknown
sh site/build.sh
python3 -m http.server 8000 --directory target/pages/public
```

Open [the local playground](http://localhost:8000). The contents of `target/pages/public` are the GitHub Pages deployment. The public site is configured to publish the root of the `gh-pages` branch.

[Live Neon Glass demo](https://junovhs.github.io/css-gpui/#neon-motion)
