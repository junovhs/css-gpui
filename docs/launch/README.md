# Linux launch review

The local gallery leads with Neon Glass Context Menu by Simey (@simeydotme), built into native GPUI from the editable Pen with fixture-specific Rust bindings and a native glass compositor. Chroma Field shows the strict HTML and CSS compiler on an original palette study. Code Sheet uses the same strict path on an adapted export of one KeyHandoff component. [Original Neon Glass Pen](https://codepen.io/simeydotme/pen/PwwYZOe) · [Simey on CodePen](https://codepen.io/simeydotme) · [Code Sheet provenance](../../fixtures/keyhandoff/README.md)

Open `target/iss24-launch/index.html` from the release checkout. The gallery contains actual native captures, a time-aligned Neon Glass replay against the pinned original, editable inputs, generated Rust and the local review evidence. The source candidate is `target/iss24-launch/css-gpui-linux-rc.tar.gz`. Verify its revision and checksum with `SHA256SUMS` beside it. [Launch drafts](announcement.md) · [Linux Setup and Build](../../release/README.md) · [Archive packaging](../../release/README.md#recreate-this-source-archive)

## Opt-in browser comparisons

Setup and Build do not install or invoke Chromium. To reproduce the comparisons, use a full checkout and install Playwright 1.60.0 and its Chromium separately. The Neon Glass comparison fetches and verifies the pinned original assets. Code Sheet needs a checkout of the pinned original component with its dependencies installed.

```sh
npm install --prefix target/launch-oracle --no-audit --no-fund --save-exact playwright@1.60.0
target/launch-oracle/node_modules/.bin/playwright install chromium
node fixtures/neon-glass/capture.mjs target/launch-oracle/node_modules/playwright \
  target/launch-oracle/neon-reference --effects
```

See `target/iss24-launch/evidence/NEON-MOTION.md` for the recorded pointer replay and its decoded verification. For the Code Sheet comparison, follow the export and replay commands in the fixture guide. [Neon source and asset provenance](../../fixtures/neon-glass/README.md) · [Code Sheet comparison commands](../../fixtures/keyhandoff/README.md#compare-against-the-actual-component)
