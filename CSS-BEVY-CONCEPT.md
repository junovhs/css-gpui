# CSS-BEVY — Author the world, not just the menus

**Status:** Experimental concept and implementation brief for the local coding agent  
**Date:** 2026-11-28  
**Working name:** CSS-Bevy (not a repository rename or a commitment to a permanent project name)  
**Initial compiler baseline:** [ISS-58 / 72978e5](https://github.com/junovhs/css-gpui/commit/72978e549d1d64dfaef89d70cf4f0939400862ac)  
**Relationship to existing work:** Implements a concrete second-target experiment consistent with [DEC-06](docs/decisions/DEC-06.md). Preserve the GPUI implementation.

## 1. The proposition

AI is already unusually capable at describing polished visual experiences in HTML and CSS. We have been applying that capability to native desktop UI. Now test a substantially different application: using that same visual language to author the actual artwork, environment and presentation of a playable game, and compiling the result into a native game engine.

**The deliverable is a world the player can walk through, not a game menu, not a browser game wrapped in a native window, and not a static screenshot rendered as a background.**

The user should be able to ask an AI to create a beautiful layered beach, inspect it in a browser, change its composition and materials in CSS, compile it, and walk a character through that same world in Bevy. A platform placed in the authored scene should become a platform in the game when explicitly bound to physical geometry. A foreground tree should pass in front of the character; distant islands should move more slowly than the character; a bouncing buoy, swaying palm and rolling surf should retain their authored animation. The player should be able to move, jump, land, explore and see things respond.

The novel capability is not that games can already be made in Bevy. It is that a rich, editable, inspectable HTML/CSS artwork can become a structured game scene, with each relevant visual element preserved as a usable engine object. This is an experiment in reducing the gap between AI visual design and playable world production.

## 2. Why a game-engine target

CSS-GPUI established the compiler frontend, a typed scene boundary, deterministic generation, source diagnostics, reusable rendering mathematics and independent browser comparison. Backrooms and Carousel exercised spatial relationships, state, projection and animation; Neon Glass exercised layers and compositing. These demonstrations are useful starting assets for game rendering, not evidence that a complete game renderer exists.

A desktop WebView can already present sophisticated CSS, so visual fidelity alone offers limited differentiation in a conventional app. A native game target supplies capabilities that CSS does not: simulation, physics, cameras, real-time entity updates, animation state, audio, native assets, and engine rendering. The game engine should own these capabilities. The compiler should make the design available to them.

Bevy is the first experiment because the existing core is Rust and Bevy's entity/component model gives us a natural way to represent world objects. This choice is provisional; it is not a claim that Bevy is superior to Godot or Unity in every respect. Do not implement three backends simultaneously.

## 3. Creative north star: a living layered diorama

The user wants a fun cartoon world/platform walk with the compositional depth of a richly layered game scene. The visual references are the atmosphere, depth and walkable composition of INSIDE, and the layered diorama treatment of Cast n Chill. The user recalls a local experiment decomposing a scene from Cast n Chill into roughly thirty layers. Find that experiment locally if available, record its location and structure, and use the technique as a reference; its exact contents have not been inspected in this brief. Do not invent its path or assume its assets can be redistributed.

The goal is an original, charming, richly illustrated environment, not a clone of either game. Borrow qualities, not proprietary designs, characters, artwork, screenshots or assets. Favor the user's Jellyshot beach world as an art-direction seed: a sun-bleached coast, jelly/clay characters, boardwalk, palms, lagoons, colorful beach objects and tactile materials. Preserve the identity of existing user-owned artwork where applicable and permitted.

### Proposed first scene: Palmetto boardwalk walk

A short side-view beach walk at golden hour. A small original jelly character walks along a boardwalk, jumps between raised wooden platforms and low sandbanks, crosses a short pier, and discovers a little animated environmental interaction at the far end (for example a bell or buoy that responds when approached). No combat is needed for this experiment. Make walking and looking around enjoyable in their own right.

Art direction:
- Cartoon shapes with deliberately varied silhouettes, soft clay-like volume, a cohesive coastal palette, warm highlights and cool shadows.
- Broad readable ground silhouettes and playable ledges; do not sacrifice gameplay readability for texture.
- A deep horizon, water glints, distant islands, beach architecture, wind-driven foliage and occasional close foreground silhouettes.
- A small expressive character with idle, walk, jump and landing poses. Prefer original or user-owned art over temporary colored blocks once the first physics probe works.
- Compose several memorable vistas rather than repeating one procedural pattern. Keep a consistent direction of light, perspective, scale and texture density.
- Aim for polished game art, not a collection of UI cards or an assortment of generic CSS shapes.

Design a world spanning at least three viewport widths. A suggested starting artboard is 3840 x 720 CSS pixels with a 1280 x 720 reference camera. The actual dimensions may be adjusted after inspecting the local art experiment; record them. Make the scene rich enough that the camera reveals new compositions as it travels.

### Illustrative 30-layer art plan

Thirty is an art-direction target inspired by the user's experiment, not a demand for thirty GPU render passes, thirty full-size textures, or thirty arbitrary stacking contexts. Layer families should have meaningful independent placement, occlusion, animation or parallax. A family may contain many entities, and the implementation may batch compatible elements.

| # | Layer / object family | Role |
|---|---|---|
| 01 | Sky base | Broad gradient and palette foundation |
| 02 | Sun halo | Soft atmospheric illumination |
| 03 | High cloud bank | Distant silhouettes |
| 04 | Wispy clouds | Slow drift |
| 05 | Far island silhouettes | Horizon depth |
| 06 | Atmospheric haze | Distance and separation |
| 07 | Ocean base | Large color field |
| 08 | Distant wave bands | Repeated fine motion |
| 09 | Water glints | Localized sparkle |
| 10 | Far sailboats | Slow-moving landmarks |
| 11 | Seabirds | Independent animated actors |
| 12 | Distant resort roofs | Architectural silhouettes |
| 13 | Distant palm canopy | Establish coastal location |
| 14 | Beach umbrellas | Mid-distance color rhythm |
| 15 | Shore foam | Repeating shoreline movement |
| 16 | Lagoon | Reflective color and shape |
| 17 | Back dune silhouette | Rear terrain |
| 18 | Rear beach grasses | Small wind motion |
| 19 | Boardwalk rear supports | Structural depth |
| 20 | Boardwalk deck | Visible traversable surface |
| 21 | Raised ledges / pier | Explicit playable collision surfaces |
| 22 | Sandbanks | Walkable terrain silhouette |
| 23 | Beach props | Signs, crates, floats, shells |
| 24 | Contact shadows | Anchor objects to surfaces |
| 25 | Jelly player | Engine-driven actor with authored appearance |
| 26 | Animated near props | Buoy, flag, bell or similar |
| 27 | Foreground grasses | Strong parallax and occlusion |
| 28 | Near palm / railing silhouette | Cross in front of player |
| 29 | Airborne motes / spray | Sparse motion and atmosphere |
| 30 | Warm light / vignette treatment | Final controlled composition |

Do not equate layer count with quality. Capture an art-only reference and ask whether it actually looks like a game worth exploring. A visually compelling twenty-layer scene is preferable to a poor thirty-layer scene; record the difference explicitly.

## 4. Non-goals and hard constraints

- Do not turn this into another CSS styling system for Bevy's menus. World-space art is the experiment; HUD is optional and secondary.
- No WebView, embedded browser, DOM runtime or JavaScript engine in the shipped native prototype. Browser use is appropriate for design and independent verification.
- No full-frame browser screenshot used as the game world. No hidden hand-authored Bevy version of the approved art. No manual repositioning, recoloring or duplicate object list solely to match the reference.
- Ordinary HTML/CSS is the primary authoring input. Existing image assets, SVGs, sprite sheets and original painted textures are legitimate art. A declaration-driven raster cache for an individual layer or effect is also legitimate if it retains object identity and transformability, has source provenance and is reported as such. Do not pass off opaque screenshots as compilation.
- CSS is not expected to infer physics, collision, game AI, or arbitrary gameplay logic. Declare these explicitly in game metadata / Rust bindings.
- Do not implement arbitrary JavaScript translation, comprehensive browser CSS, a general-purpose level editor, network multiplayer, procedural game generation or a complete Jellyshot rewrite for the first experiment.
- Do not delete, rename, break or abandon the existing GPUI path. Put game work in an isolated target/host. Do not fork the compiler source into a second copy.
- No full CSS coverage initiative before the first vertical slice. Inventory the required capabilities and dependencies, then implement the bounded set necessary for the experiment with explicit conformance tests and losses. The longer-term frozen CSS target remains a separate planning decision.

## 5. Architecture: one compiler, multiple targets

```mermaid
flowchart TD
  A["AI-authored HTML/CSS + original assets"] --> B["Existing SourceGraph and cascade"]
  B --> C["Shared layout, paint, projection, timing semantics"]
  C --> D["Runtime-independent typed visual scene"]
  A --> E["Explicit game bindings / metadata"]
  D --> F["Bevy target lowering"]
  E --> F
  F --> G["Native world entities, materials and animation tracks"]
  E --> H["Rust gameplay, camera and physics systems"]
  H --> G
  G --> I["Bevy native renderer"]
  D --> J["Existing GPUI target"]
  A --> K["Chromium design reference"]
  K --> L["Differential visual and geometry tests"]
  I --> L
```

Keep [DEC-06](docs/decisions/DEC-06.md) authoritative: shared CSS semantics upstream, runtime types and scheduling downstream. The experiment should sharpen the scene contract through a concrete second consumer, not introduce speculative abstractions for hypothetical runtimes.

### Current assets to reuse

| Existing module | Relevance |
|---|---|
| src/source_graph.rs and src/source_graph/ | Parse HTML/CSS, stable node identity, source spans, viewport queries |
| src/resolver/ | Selector matching, cascade, custom properties, checked-state snapshots, computed values |
| src/layout/ | Explicit geometry, bounded used-box layout, aspect ratio and insets as supported |
| src/ir/ and src/extractor/ | Typed scene, provenance and existing serialization contract; latest schema v10 |
| src/paint/ | Colors, gradients, background assets, blur, shadows and compositing primitives |
| src/projection.rs | CSS transform chains, clipping, inverse sampling; now shared by Carousel and Backrooms |
| src/planar/ | Bounded material compilation, paint caching, projected geometry, overlay and transform transitions; selectively reuse/generalize, do not make its CPU framebuffer the game architecture |
| src/target/ and src/diagnostics/ | Emitter/capability contract and source/target loss distinction |
| benchmarks/ and tests/ | Browser references, native readback, deterministic source and test methodology |

The standard Scene IR is currently a bounded static UI representation, not a complete game scene. Do not claim it already carries all required transforms, stacking, animation or game metadata. Extend it where the semantics are shared, or introduce a versioned runtime-neutral visual-world artifact composed of the existing IR and explicit typed additions. If a transitional experimental artifact is necessary, document its relationship to Scene IR and a consolidation criterion. The Bevy adapter must not become a new CSS parser.

### Suggested repository placement (adapt after inspection)

```text
src/                          existing shared compiler; incremental extensions
src/target/                   runtime-neutral emission / Bevy adapter boundary
experiments/css-bevy/         separate native Bevy host crate + pinned lockfile
fixtures/worlds/geometry/     tiny, auditable visual/physical probe
fixtures/worlds/boardwalk/    approved original rich art scene
  source.html
  source.css
  world.bindings.toml
  assets/
  README.md
benchmarks/css-bevy/          browser/native capture, comparison, replay scripts
```

These names are proposed, not existing paths. Inspect the current crate/test layout and local project conventions before creating them. Prefer a separate host manifest so ordinary compiler and GPUI test runs do not pull in or build the Bevy dependency tree. Select and pin a concrete compatible Bevy release, toolchain and physics dependency (if used); record platform and renderer. Verify APIs from the pinned version, not snippets from another release. For first collision proof a small deterministic AABB controller may suffice; if the scene needs richer physics, evaluate a compatible 2D physics library instead of building a physics engine.

## 6. Authoring and binding contract

The design workflow should be browser-first and compiler-driven.

1. The AI creates a normal HTML document and stylesheet, with named world objects and local assets.
2. Chromium shows the scene using a fixed world artboard and a reproducible camera/reference crop. Iterate the design here until approved.
3. Compile the authored source into deterministic, versioned scene data or readable generated Bevy source.
4. Validate explicit game bindings against compiled object IDs and geometry.
5. Spawn the native entities from the generated artifact. Rust drives game simulation and presentation.
6. Change the CSS, rebuild or reload the scene, and see that the visual change carries through without touching engine art code.

Use ordinary CSS for presentation. Use stable HTML IDs, or a documented source identity mechanism, to attach behavior. Put game-specific parameters in a versioned sidecar or explicit data attributes interpreted by a game binding layer. Do not disguise invented game behavior as standards-compliant CSS properties.

Illustrative, not a prescribed final schema:

```html
<main id="beach-world">
  <div id="sky" class="sky"></div>
  <div id="far-islands" class="islands"></div>
  <div id="pier-a" class="walkable pier"></div>
  <div id="pier-b" class="walkable pier"></div>
  <div id="jelly" class="jelly"><i class="eye"></i><i class="eye"></i></div>
  <div id="buoy" class="buoy"></div>
  <div id="near-palm" class="palm"></div>
</main>
```

```css
#beach-world { position: relative; width: 3840px; height: 720px; }
.sky { position: absolute; inset: 0; background: linear-gradient(#6bc4e1, #ffe7b2); }
.pier { position: absolute; width: 320px; height: 24px; border-radius: 5px;
        background: repeating-linear-gradient(90deg, #b97f50 0 38px, #825233 38px 40px); }
#pier-a { left: 240px; top: 560px; }
#pier-b { left: 620px; top: 520px; }
#jelly { position: absolute; left: 280px; top: 488px; width: 56px; height: 72px;
         border-radius: 48% 48% 32% 32%; background: radial-gradient(at 30% 20%, #ffe5a8, #ef83aa); }
.buoy { position: absolute; animation: bob 2s ease-in-out infinite alternate; }
@keyframes bob { from { transform: translateY(0); } to { transform: translateY(-8px); } }
```

```toml
schema_version = 1
world_root = "beach-world"
reference_viewport = [1280, 720]
pixels_per_world_unit = 32

[[object]]
id = "pier-a"
role = "platform"
collider = "top_surface_from_border_box"

[[object]]
id = "pier-b"
role = "platform"
collider = "top_surface_from_border_box"

[[object]]
id = "jelly"
role = "player"
collider = "explicit"
collider_size_px = [40, 56]

[[object]]
id = "far-islands"
role = "decoration"
parallax = [0.2, 0.0]

[[object]]
id = "near-palm"
role = "foreground"
parallax = [1.2, 0.0]
```

This sample deliberately contains features that may not yet be supported. It is an authoring example, not a claim of a clean build. Fix the actual schema and semantics through a small documented probe.

Require unique IDs for bound elements. Unbound visual elements are decoration by default; never infer a collider from every visible rectangle or from a class name. Missing targets, duplicate IDs, unsupported transformed colliders, invalid numeric values and conflicting bindings must be errors. Explicit collider overrides may differ from the visible art when documented; the compiler must not silently substitute unrelated coordinates.

## 7. World semantics and rendering requirements

### Coordinate systems and cameras

CSS uses a top-left origin, x right and y down. Bevy world coordinates conventionally use y up. Choose a single world-origin and scale convention, convert exactly once at the adapter boundary, and test both positions and extents. For a box with left x, top y, width w, height h and scale S pixels per world unit, a center-based mapping with world origin at the CSS top-left is ((x+w/2)/S, -(y+h/2)/S). Use the same mapping for renderer bounds, colliders, anchors and camera. Define local transform origins and inherited transforms separately; do not flip twice in a parent/child hierarchy.

Keep world-artboard dimensions distinct from the display viewport. A camera at another position is a crop of the same world, not an instruction to reflow terrain. HUD layout, if present, may respond to display dimensions. Start with a fixed orthographic camera; then implement smooth horizontal following, bounded travel and parallax. State explicitly whether a resize reveals more world or changes zoom. Test the camera against the browser reference at several known poses using a simple development-only scroll or transform harness.

### Stacking, parallax and compositing

Preserve CSS paint order, relevant stacking contexts, group opacity, transforms, clipping and transparent layering within the declared subset. A numerical CSS z-index is not a global Bevy z coordinate. Resolve the applicable ordered display groups upstream and lower deterministically. Keep logical world depth and parallax separate from paint order; do not make distant objects collide or occlude merely because they move slowly.

Foreground occlusion must actually work while the player moves. Allow back/front halves of a prop where necessary, with explicit depth semantics. Test nested translucent groups, equal-order stability, clip edges and blending. Where unsupported, report the exact loss or use a declared isolated compositing strategy.

### Visual art and GPU path

Prefer native Bevy sprites, meshes, text, textures and GPU materials for frequent updates and transforms. Choose per-object or subtree rendering strategies based on actual supported semantics, not the identity of a fixture. Simple fills and images can be direct renderables; gradients, shadows, masks, rounded geometry and other effects can use shared paint semantics lowered to shader parameters, meshes, or declaration-driven texture caches.

CPU-generated local textures are a reasonable early implementation for static complex effects. Cache by semantic input and dimensions, retain transparency, asset identity and bounding geometry, and update only on relevant changes. Do not redraw the entire world via the Backrooms CPU rasterizer every frame. For unsupported blend or filter effects, declare gaps; avoid introducing a full render graph before a test demands it. Keep assets local and licensed. Resolve paths relative to the source package, prevent traversal outside its asset root, and support deterministic image/color handling.

Use original sprite sheets or transparent art to achieve visual richness. CSS is an assembly/material/layout language here; it does not magically replace an illustrator, image generator, skeletal rig or mesh modeler. A hybrid of CSS shapes, SVG, textures, images and engine-native animation is expected. Track which technique each visible object uses so the experiment answers what CSS contributes.

### Animation and runtime updates

Separate authored visual animation from simulation. The shared compiler owns supported CSS timing, interpolation and easing meanings; Bevy schedules and samples them. Implement a small, independently tested keyframe subset for ambient animation (translation, rotation, scale, opacity, explicit compatible units, duration, iteration and easing). Existing planar transition tracks are a starting point, not complete keyframe support. For sprites, support explicit frame timing when needed.

An entity walking across a level should update its engine Transform, not rerun the entire CSS cascade. Keep authored local transforms / animation offsets distinct from dynamic parent transform, physical pose and camera transform. Specify composition order and test that a bobbing child keeps moving relative to a moving parent. Game states may change an explicit visual variant or trigger an authored animation; define precedence and invalidation. Cache static resolution. Rendering should interpolate between fixed simulation steps where appropriate. Use deterministic time and random seeds in reference mode.

### Collision and gameplay

Start with one controller, gravity, horizontal movement, jump, floor and one-way platforms if supported. Physics uses explicit game bindings and resolved world geometry; decoration never acquires physical behavior by accident. Validate collisions independently of appearance. A CSS change to platform height or position must move its derived collider in the same build; the character should land on the new surface. Explicit collision shapes can support sloped or irregular terrain later. Include a debug overlay showing IDs, bounds, colliders, player position and camera; default off. Use reproducible controls, reset and scripted replay.

### Assets, reload and build

A build should work without an AI, API key or browser at runtime. Pin source, assets, compiler and engine version. Output an inspectable artifact with source IDs and geometry, an asset manifest with hashes, and diagnostics. Define whether generated source or serialized scene data is the first backend artifact; either is acceptable if deterministic and integrated with the existing target contract. Keep source editable. Hot reload is desirable after the first clean build, but a documented deterministic rebuild already demonstrates the core hypothesis. If reloading a live scene, define how stable IDs preserve or reset simulation state; do not let art reload silently invalidate collider state.

## 8. Jellyshot: real-world portability test

The existing [Jellyshot repository](https://github.com/junovhs/jellyshot) was inspected at [fc6d0b3](https://github.com/junovhs/jellyshot/tree/fc6d0b373db465d63c3a482ec5bc515cb095ace7). Its current project is TypeScript/Vite, with the classic 2D Palmetto Point beach map as the documented game contract. This is a valuable existing visual and gameplay reference, not a ready-made CSS world.

Observed division of responsibilities:
- [src/style.css](https://github.com/junovhs/jellyshot/blob/fc6d0b373db465d63c3a482ec5bc515cb095ace7/src/style.css) styles the HTML HUD and overlays; the main world is a canvas.
- [src/world.ts](https://github.com/junovhs/jellyshot/blob/fc6d0b373db465d63c3a482ec5bc515cb095ace7/src/world.ts) contains Canvas drawing for beach terrain, decor and overhead layers, plus map queries.
- [src/render.ts](https://github.com/junovhs/jellyshot/blob/fc6d0b373db465d63c3a482ec5bc515cb095ace7/src/render.ts) renders world passes, scope and survey presentation, blurred periphery and minimap.
- [concepts/beach.html](https://github.com/junovhs/jellyshot/blob/fc6d0b373db465d63c3a482ec5bc515cb095ace7/concepts/beach.html) uses Three.js for the 2.5D environment and CSS for overlays.
- [concepts/palmetto-25d.js](https://github.com/junovhs/jellyshot/blob/fc6d0b373db465d63c3a482ec5bc515cb095ace7/concepts/palmetto-25d.js) builds a painted flat floor, standing cutouts, world-scaled textures and layered props using Three.js and CanvasTexture.
- [concepts/diorama.html](https://github.com/junovhs/jellyshot/blob/fc6d0b373db465d63c3a482ec5bc515cb095ace7/concepts/diorama.html) is a separate 3D Three.js diorama concept.
- The README identifies existing gameplay/data modules (data.ts, rules.ts, npc.ts, props.ts, state.ts), tests and saves. Read the current game bible and accepted decisions before choosing art or changing behavior.

Consequently, **we cannot port the entire existing game by compiling its current CSS unchanged.** Reuse the existing CSS for UI where supported; translate or export appropriate world artwork and placement into the new HTML/CSS visual contract, and separately port gameplay logic when that becomes a concrete objective.

Recommended sequence:
1. Inspect the local Jellyshot checkout and local Cast n Chill layer experiment; reconcile newer local changes with the pinned remote snapshot. Record source ownership and licenses. Do not modify either source project or upload local reference assets without approval.
2. Choose a small original coastal subset: sand, sea, boardwalk, a few props, palms and one jelly. Inventory each asset, original coordinate convention, dynamic property and layering rule.
3. Produce a reusable layered visual scene using HTML/CSS plus existing authorized assets. Capture browser art. Compile the scene through the same Bevy adapter used for the independent platform-walk fixture.
4. Add a non-combat walk/survey demonstration in Bevy. Compare its visual world to the authored reference, not the original top-down game camera if the new composition intentionally changes.
5. If the prototype succeeds, evaluate a separate Jellyshot native-port milestone: same map data and art direction, port game logic deliberately, test game-state parity against existing tests, support camera/scope/survey and preserve save/progression semantics. Keep the original web game running. The first proof is the shared visual world, not a full game port.

The platform walk and a faithful Jellyshot port are different products. The first can borrow Jellyshot's art direction without changing the original game's gameplay contract. If the user elects to port Jellyshot, use a separate issue/milestone with explicit parity requirements.

## 9. Capability inventory — known targets before implementation

Build a small machine-readable registry for this experiment: capability ID, normative CSS reference or game contract, compiler stage, target support, test IDs, status and unsupported cases. Distinguish **parsed**, **resolved**, **represented**, **rendered**, **behavior tested** and **not applicable**. A feature that parses but disappears is not supported. Record the CSS specification versions used for new behavior and pin reference inputs.

| System | Initial bounded target | Later / explicitly deferred |
|---|---|---|
| Input and identity | HTML tree, classes/IDs, source spans, local assets | arbitrary DOM mutation, arbitrary HTML documents |
| Cascade | shared rules, specificity, variables and supported values | full cascade/origin/layer coverage |
| Geometry | explicit and percentage world boxes, inset positioning, aspect ratio, known reference viewport | full intrinsic layout, all writing modes, arbitrary responsive worlds |
| Paint order | deterministic nested ordering for scene layers | arbitrary CSS stacking-context interactions |
| Materials | solid fills, gradient layers, rounded shapes, local images, alpha | exhaustive CSS color/filter/mask/blend coverage |
| Art assets | transparent images, SVG subset or declared rasterization, sprite sheet metadata | arbitrary SVG filters, vector path animation |
| Transforms | local 2D translation/rotation/scale/origin, parent hierarchy | general perspective and 3D world rendering for this milestone |
| Animation | bounded CSS keyframes/transition timing, runtime transform ownership | full keyframe composition and complex CSS animation lifecycle |
| Game bindings | stable IDs, roles, derived box/surface collider, explicit overrides | inference of gameplay from styling |
| Camera | orthographic follow, bounds, parallax, viewport crop | arbitrary camera projection, multi-camera effects |
| Runtime | player movement/jump, native input, deterministic update/replay | full AI, networking, full Jellyshot mechanics |
| Output | standalone Bevy host + inspectable deterministic artifact | shipping across every platform, other engine backends |
| Verification | browser/native pixel, bounds, replay, visual edit and loss tests | blanket conformance claims |

The feature registry is an implementation planning tool; it is not permission to reduce the final vision to a toy demo. Use testable small probes to build toward the rich visual slice. Reuse existing CSS conformance infrastructure when possible.

## 10. Work packages and dependency order

The local coding agent is responsible for converting this brief into actionable tracked issues in the repository's existing issue system. These are proposed packages, not reserved ISS numbers. Start with the first unblocked item and keep the scope narrow; do not wait for a perfect architecture document before implementing the first probe.

| Package | Depends on | Deliverable / exit condition |
|---|---|---|
| B0: Baseline and evidence | none | Inspect local instructions and issue system, record current GPUI baseline/test commands, local art inventory, compatible pinned Bevy release, small design ADR if needed |
| B1: Tiny native geometry slice | B0 | Approved HTML/CSS with 3 distinct boxes and a parent transform; shared compiler artifact creates corresponding Bevy entities; compare bounds and pixels; no WebView |
| B2: Real world bindings | B1 | Stable ID mapping, coordinate tests, explicit collider and player spawn; walk/jump onto two CSS-derived platforms; CSS edit moves collision and visual together |
| B3: Layered art vocabulary | B1 | Shared bounded image/gradient/border/opacity/stacking/transform support; independent small tests and source diagnostics |
| B4: Camera and depth | B2, B3 | Scroll across at least three view widths; independent foreground and background parallax; correct occlusion; browser camera-pose comparisons |
| B5: Animation | B3 | Authored ambient keyframes sampled at fixed times; player transform independent of ambient animation; deterministic replay |
| B6: Rich cartoon boardwalk | B2–B5 | Original layered art matching the creative north star, walkable terrain, responsive prop interaction, high-quality stills and native gameplay recording |
| B7: Second independent input | B6 | Jellyshot coastal subset or a separate art scene through unchanged compiler/adapter contract; no fixture-named engine hacks |
| B8: Evaluation / go-no-go | B6, B7 | Reproducible builds, visual parity, performance and workflow comparison; recommendation about continuing CSS-Bevy, GPUI consolidation and a possible Jellyshot port |

B2 should precede expensive art polish. B3 and B5 can progress in parallel once the artifact contract is established. B6 is the flagship, not B1. Do not stop at proving that rectangles can be drawn.

## 11. Acceptance tests — demonstrate the capability, not just the concept

### Gate A: native translation
- Clean, deterministic artifact for identical source, assets, options and toolchain. Compare hashes or stable structural equality. Document one command to build/run.
- Approved source renders in Chromium; Bevy opens the compiled world with Chromium closed and network disabled. No browser rendering dependency in the runtime.
- Inspect entity IDs, parent relationships, transforms and renderable materials. Named platforms and art objects exist separately; no world-sized screenshot.
- Existing compiler/GPUI regression tests continue to pass. Report any environmental blockers, unrun tests or changes in previously recorded behavior.

### Gate B: geometry and gameplay
- Compare at least two differently sized platforms and one nested transformed element at a fixed camera. Target <= 1 CSS pixel error for supported simple boxes at 1x scale (proposed threshold; record the measured results and justify any change).
- Script horizontal travel, jump, landing on the raised platform, falling past a gap or resetting, and arriving at the far end. Repeat from a reset with a fixed simulation clock.
- A source-only edit of a platform's left/top/width updates its native visual and derived collision geometry. Test that the old surface no longer supports the character and the new one does. Explicit overrides should remain explicit.
- A decorative object remains non-colliding. Unsupported collider transforms produce a binding diagnostic, not a misleading box.
- Foreground art passes in front of the player; scenery travels at distinct, verified parallax factors. Camera position and bounds are testable.

### Gate C: visual fidelity
- Freeze the approved art reference before tuning native rendering. Record browser version, dimensions, scale, asset hashes, camera pose, animation time, seed, font and color assumptions.
- Capture real native output and Chromium references at three camera poses and at least three animation times; compare like-for-like visual state without debug overlays. Keep paired images, crops and difference heatmaps in an appropriate artifact location.
- Report mean absolute RGB channel error, fraction of materially differing pixels, geometry error and region-level errors for key art elements. Start with the existing compatibility benchmark's illustrative normalized MAE threshold of 0.03 and <=10% channels differing by more than 16/255 for equivalent simple frames; establish realistic, predeclared thresholds for richer effects. Do not silently lower the gate after seeing results. A frame that fails is a documented failure even if it looks good.
- Inspect actual scene quality, silhouettes, composition, depth, motion and readability separately from pixel parity. Pixel agreement with poor source art is not an art-quality success.
- Deliver a 15–30 second native gameplay clip showing movement, jumps, parallax, foreground occlusion and ambient animation, with stills of the best vistas. Retain reproducible capture commands.

### Gate D: authoring leverage
- Edit the approved source to change a gradient, a character/prop color, one platform position and an ambient animation duration. Recompile without handwritten Bevy visual changes; show corresponding native differences and updated collision.
- Compile the second independently authored scene without adding per-fixture special cases to the adapter. Legitimate generalized feature additions are permitted and should get isolated regression tests.
- Compare the AI authoring loop with a direct-Bevy baseline for a representative scene. Record design time/iterations, amount of handwritten visual code, source size, visual quality and what can be changed without modifying runtime code. Do not claim superiority just because the target is native.
- Measure release-mode frame time (median/p95/p99), input response, peak memory, startup, texture allocation and entity/render counts on the available hardware. Initial aspiration: stable 60 fps at 1280x720 in the walkable slice; record actual hardware and measurements rather than asserting universal performance. Use a native frame-time trace, not animation timer frequency as a proxy for displayed FPS.

## 12. Issue hygiene, evidence and agent marching orders

This repo already uses ISS-numbered commits and accepted DEC documents. Remote GitHub issue search did not expose a populated issue list during preparation of this brief; the user's local tracker (referred to as ishoo) may carry the authoritative records. Inspect its existing conventions, commands, records and lifecycle locally before creating new records. Do not invent ishoo CLI syntax, IDs, ownership or tracking locations. If unavailable, record the blocker and use an explicitly identified temporary work checklist rather than duplicating or overwriting a tracker.

At kickoff:
- Read README.md, docs/founding.md, docs/compiler.md, DEC-02, DEC-04, DEC-06, current tracker instructions and recent commits. Inspect git status and preserve uncommitted user work. Record the exact starting commit and local toolchain.
- Establish a milestone/epic for the playable CSS-Bevy experiment. Break B0–B8 into concrete, dependency-linked issues with measurable acceptance criteria, explicit non-goals, relevant source files and reproducible test commands. Deduplicate against existing work. Keep GPUI issues accurately parked, not falsely closed or silently renumbered.
- Select a small first executable slice and implement it. Add source fixture, artifact inspection, native run and independent test together. Commit with the actual assigned issue ID using repository conventions.
- Update issue status, decision records and evidence as changes land. Include the commit hash, test command, result, reference and native captures, remaining losses and next dependency. Never mark an issue complete on the basis of a proposed implementation or a screenshot alone.
- Use existing diagnostic distinction: source loss (CSS meaning not carried), target loss (Bevy cannot represent a compiled capability), binding loss (invalid or unsupported gameplay attachment), runtime verification failure. Do not silence diagnostics by pretending a discarded declaration is supported.
- Avoid broad architectural refactors without a demonstrable consumer. If a shared subsystem changes, run its existing GPUI/Carousel/Backrooms tests as applicable. If a change requires user art approval or access to a local reference, flag the exact decision, continue independent work and avoid copying unapproved assets.
- Keep a short living experiment README with the current build/play/capture commands and known gaps. Favor frequent, small, independently verifiable commits. Do not claim asynchronous work or results that were not executed.

## 13. Decision point after the vertical slice

The experiment succeeds if a genuinely rich game scene can be authored as normal HTML/CSS plus assets, compiled into independently manipulable native Bevy objects, walked through with real game physics, and edited at the source without reimplementing the art.

At review, ask:
1. Did the scene look as good in the native game as the approved browser art, within documented limits?
2. Did the compiler retain usable objects, layering, animation and collision bindings rather than flattening the result?
3. Did an independent visual input work without a new bespoke renderer?
4. Was the AI-assisted visual workflow materially easier, more flexible or more capable than direct engine authoring?
5. Is real-time performance sufficient for the intended class of 2D/2.5D games?
6. What common compiler and paint work is reusable by GPUI and other targets?

If yes, continue CSS-Bevy as a real second backend and consider a deliberately scoped Jellyshot port. If no, identify which hypothesis failed (art, representation, fidelity, performance or authoring leverage). Do not expand to Godot/Unity or undertake full CSS conformance merely to avoid confronting a failed experiment.

**First playable milestone: an original, layered cartoon coastal world, authored in HTML/CSS, running natively in Bevy, with a jelly character you can walk and jump through it.** It should feel like the beginning of a real game, not a demonstration of a UI toolkit.

## Source references and assumptions

- Existing compiler architectural decision: [DEC-06](docs/decisions/DEC-06.md); [compiler design](docs/compiler.md); [founding brief](docs/founding.md).
- Compiler code baseline: [72978e5](https://github.com/junovhs/css-gpui/tree/72978e549d1d64dfaef89d70cf4f0939400862ac).
- Existing visual/interaction evidence: [Backrooms](benchmarks/backrooms/README.md), [Carousel](fixtures/carousel-rotate/README.md), [independent compatibility benchmark](benchmarks/css-compat/README.md).
- Jellyshot source baseline and code links appear in section 8. Existing gameplay is not automatically portable via CSS.
- Cast n Chill layer experiment: user-described local reference, not inspected remotely. INSIDE and Cast n Chill are creative references only.
- Proposed scene dimensions, art layer plan, sidecar shape, directory layout, testing thresholds and work package order are design choices for this brief, not claims about existing code or binding requirements already approved. Refine them based on local evidence without losing the world-art objective.
