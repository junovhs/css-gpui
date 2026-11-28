# CSS to GPUI launch drafts

## Show HN

**Title**  
Show HN: CSS to GPUI, a compiler from HTML and CSS to native Rust UI

**Submission URL**  
https://github.com/junovhs/css-gpui

**Starter comment**

```text
I’m building CSS to GPUI so I can design a component in HTML and CSS and end up with readable Rust I can build on. The design I want people to see first is Neon Glass Context Menu by Simey (@simeydotme). The glass, the light, and the way the menu moves across the scene are Simey’s work. CSS to GPUI supplies the native port and build tooling.

Original Pen: https://codepen.io/simeydotme/pen/PwwYZOe
Simey on CodePen: https://codepen.io/simeydotme

In the native window, right-click to move the menu, glide across the rows, or drag either hue slider while the menu is open. Build derives the layout and styling from the editable Pen and verifies its linked stylesheet, image, and font inputs. Rust bindings handle menu input and the glass and glow compositor. The hover uses the CSS easing, and the sliders and Randomize use the authored CSS hue variables. The search field is a static preview.

If you want to try the strict compiler path, start with Chroma Field. Change the After dark surround in its CSS from #414943 to #384c60, run sh release/build.sh, and open the native app. Selecting After dark shows the new color, and you can read the result in target/chroma-field/generated.rs. The radio-driven color comes from the source HTML and CSS. Strict mode accepts a bounded subset and reports unsupported CSS at the source.

Code Sheet adapts KeyHandoff’s original Use a key in code component with synthetic data and a fixed viewport. Its styling goes through the same strict compiler, and the standalone host wires copy and Done. The release also includes a small toolbar sample.

The source candidate targets x86-64 Linux with X11 or XWayland and Vulkan. Setup and Build fetch dependencies and run without a browser or model credentials. The built GPUI apps run offline. Chromium is used for independent comparisons. The project code is MIT-licensed.

Linux build guide: https://github.com/junovhs/css-gpui/blob/main/release/README.md

If you build it, I’d like to hear which part of the generated Rust you’d want to keep and which CSS feature you miss first.
```

## Product Hunt

**Name**  
CSS to GPUI

**Tagline**  
Turn HTML and CSS into readable native Rust UI

**Description**

```text
Neon Glass Context Menu by Simey (@simeydotme) leads the first CSS to GPUI Linux release candidate. Simey designed the original Pen, and CSS to GPUI supplies the native port. Edit Chroma Field’s CSS, inspect the generated GPUI Rust, or try copy and Done in a standalone adaptation of KeyHandoff’s Code Sheet. Build runs without a browser and the native apps run offline.
```

**Maker comment**

```text
Neon Glass Context Menu by Simey (@simeydotme) is the design I wanted to lead with. The glass and light are Simey’s work. I built the CSS to GPUI tooling to turn HTML and CSS into Rust I can keep working on, and this is our native port of Simey’s design.

Original Pen: https://codepen.io/simeydotme/pen/PwwYZOe
Simey on CodePen: https://codepen.io/simeydotme

If you’re here for the compiler, try Chroma Field. It’s a small palette study you can change in CSS and rebuild as a native app. I’d love to know what you would design with this workflow and what you’d want from the generated Rust.
```

## Founder review

These drafts are staged for local review. The gallery records the pinned original and standalone native Neon Glass with matched mouse input. Hover and both hue drags are visible. The software-rendered native run shows fewer distinct hue updates than Chromium. The Pen’s code notice ships with the source archive. Its image, font and shared stylesheet dependencies are fetched and verified at build time. Review the rights to distribute Neon’s embedded assets and captures before using them publicly. [Asset provenance](../../fixtures/neon-glass/README.md) · [Show HN guidelines](https://news.ycombinator.com/showhn.html) · [Product Hunt launch fields](https://help.producthunt.com/en/articles/17834537-4-build-your-product-page)
