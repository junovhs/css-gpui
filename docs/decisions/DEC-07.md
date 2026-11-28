+++
becomes = "history"
date = "2026-11-28"
evidence = ["CSS-BEVY-CONCEPT.md", "DEC-06", "ISS-68", "base:d64c9f2", "base:d64c9f2d187d2b1fe08db4f4c0b66aecb8e7a58c"]
id = "DEC-07"
revised_at = "2026-11-28T19:11:56.281415028Z"
scope = ["src/world/", "experiments/css-bevy/", "fixtures/worlds/", "benchmarks/css-bevy/"]
status = "accepted"
superseded_by = []
supersedes = []
title = "Compile HTML/CSS worlds into a versioned runtime-neutral world artifact consumed by an isolated Bevy host"

[author]
agent = "agent-2607029"
person = "junovhs"
+++

# DEC-07: Compile HTML/CSS worlds into a versioned runtime-neutral world artifact consumed by an isolated Bevy host

## Context

CSS-BEVY-CONCEPT.md asks for a second, experimental target: playable game worlds authored in HTML/CSS and run natively in Bevy, without breaking the GPUI path or forking the compiler. Scene IR v10 is a static UI contract that does not carry used boxes, 2D transforms, stacking or game metadata. Bevy 0.20.1 requires Rust 1.97.1, which is not installed; Rust 1.95.0 is installed and Bevy 0.19.0 requires 1.95.0.

## Decision

Add a shared `world` module in the css-gpui crate that turns the existing SourceGraph, cascade, used-box layout, paint and transform parsing into a deterministic, versioned world artifact (schema css-world v1): one object per element under a declared world root, with source span, parent, CSS-pixel border box, a 2D affine in CSS y-down coordinates around the resolved transform-origin, paint order, opacity, and either a direct solid fill or a per-object declaration-driven raster texture with a content hash. Losses are reported, never dropped. Game behavior comes only from an explicit versioned bindings sidecar keyed by HTML id. A separate Bevy host crate in experiments/css-bevy (its own Cargo.lock, rust-toolchain.toml pinned to 1.95.0, Bevy 0.19.0) reads only the artifact, converts CSS y-down to Bevy y-up exactly once, and owns simulation, camera, input and presentation. The host never parses CSS. Scene IR stays unchanged; consolidate the world artifact into Scene IR when a second consumer (GPUI) needs the same transform/stacking data.

## Why

A concrete second consumer sharpens the DEC-06 boundary without speculative abstraction. Keeping CSS meaning in the shared crate keeps fidelity work reusable by GPUI. A separate manifest keeps ordinary compiler and GPUI test runs free of the Bevy dependency tree. Pinning to installed toolchains keeps builds reproducible without network toolchain installs.

## Alternatives rejected

Extending Scene IR v10 in place now (would churn the GPUI contract before GPUI needs the fields). Generating Bevy Rust source per scene (harder to diff and reload than data; can be added later over the same artifact). Bevy 0.20.1 (needs a toolchain not installed; revisit when Rust 1.97 is pinned). Bevy 0.18.1 on the default 1.90 toolchain (older API with no benefit over 0.19). Parsing CSS in the Bevy host (violates DEC-06). Rendering the world through the Backrooms CPU rasterizer every frame (not a game architecture).

## Consequences

Every world feature lands as a shared compiler change with a probe and a loss path, plus a host lowering. The host is rebuilt against a fixed artifact schema version; schema changes bump the version. A future Bevy upgrade is a single pinned change to the host crate.
