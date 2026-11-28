#!/bin/sh
set -eu

cd "$(dirname "$0")/.."
target_dir=$(pwd)/target/pages
dist=$target_dir/public

cargo build --locked --release --target wasm32-unknown-unknown \
  --target-dir "$target_dir" --example browser_compiler
mkdir -p "$dist"
mkdir -p "$dist/media"
cp site/index.html site/style.css site/demo.js site/compiler-worker.js "$dist/"
cp site/media/neon-motion.mp4 site/media/neon-motion-poster.jpg "$dist/media/"
cp fixtures/chroma-field/source.html fixtures/chroma-field/source.css "$dist/"
cp "$target_dir/wasm32-unknown-unknown/release/examples/browser_compiler.wasm" "$dist/compiler.wasm"
cp LICENSE "$dist/LICENSE"
touch "$dist/.nojekyll"
