use super::*;

const HTML: &str = r#"<!doctype html><html><body>
<main id="world">
  <div id="ground"></div>
  <div id="ledge"></div>
  <div id="mobile"><div id="flag"></div></div>
  <div id="sun"></div>
</main>
</body></html>"#;

const CSS: &str = r#"
body { margin: 0; }
#world { position: absolute; left: 0; top: 0; width: 640px; height: 360px; background: #8fd3ff; }
#ground { position: absolute; left: 0; top: 300px; width: 640px; height: 60px; background-color: #d9b779; }
#ledge { position: absolute; left: 220px; top: 220px; width: 120px; height: 18px; background-color: #9a6a43; z-index: 2; }
#mobile { position: absolute; left: 420px; top: 120px; width: 80px; height: 40px;
          background-color: #ef83aa; transform: rotate(90deg); filter: blur(2px); }
#flag { position: absolute; left: 10px; top: 5px; width: 20px; height: 10px; background-color: #ffffff; }
#sun { position: absolute; left: 40px; top: 30px; width: 64px; height: 64px; border-radius: 32px;
       background: radial-gradient(#fff6c8, #ffc35a); opacity: 0.5; }
"#;

fn compile() -> (WorldArtifact, Vec<WorldTexture>) {
    let graph = SceneSourceGraph::from_strings("world", HTML, CSS).unwrap();
    compile_world(&graph, "world", [640.0, 360.0]).unwrap()
}

fn object<'a>(artifact: &'a WorldArtifact, id: &str) -> &'a WorldObject {
    artifact
        .objects
        .iter()
        .find(|object| object.id.as_deref() == Some(id))
        .unwrap()
}

#[test]
fn objects_keep_identity_geometry_hierarchy_and_paint_order() {
    let (artifact, _) = compile();
    assert_eq!(artifact.schema_version, 3);
    let ids: Vec<_> = artifact
        .objects
        .iter()
        .map(|o| o.id.as_deref().unwrap())
        .collect();
    // #ledge has z-index: 2, so it paints after the z-index: auto siblings.
    assert_eq!(ids, ["world", "ground", "mobile", "flag", "sun", "ledge"]);
    assert_eq!(artifact.artboard, [640.0, 360.0]);
    let ledge = object(&artifact, "ledge");
    assert_eq!(ledge.border_box.origin, [220.0, 220.0]);
    assert_eq!(ledge.border_box.size, [120.0, 18.0]);
    assert_eq!(ledge.z_index, Some(2));
    assert_eq!(ledge.technique, PaintTechnique::DirectSprite);
    assert_eq!(
        ledge.paint,
        ObjectPaint::Solid {
            rgba: [0x9a, 0x6a, 0x43, 255]
        }
    );
    let flag = object(&artifact, "flag");
    assert_eq!(flag.parent, Some(2));
    assert_eq!(flag.local_offset, [10.0, 5.0]);
    assert_eq!(flag.border_box.origin, [430.0, 125.0]);
}

#[test]
fn transforms_are_local_2d_affines_around_the_origin() {
    let (artifact, _) = compile();
    let [a, b, c, d, e, f] = object(&artifact, "mobile").transform;
    // rotate(90deg) around the 40x20 center of an 80x40 box.
    let close = |x: f64, y: f64| (x - y).abs() < 1e-9;
    assert!(close(a, 0.0) && close(b, 1.0) && close(c, -1.0) && close(d, 0.0));
    assert!(close(e, 60.0) && close(f, -20.0), "{e} {f}");
    assert_eq!(
        object(&artifact, "flag").transform,
        [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]
    );
}

#[test]
fn rounded_gradients_become_object_rasters_with_opacity() {
    let (artifact, textures) = compile();
    let sun = object(&artifact, "sun");
    assert_eq!(sun.opacity, 0.5);
    let ObjectPaint::Raster { texture, .. } = sun.paint else {
        panic!("{:?} {:?}", sun.paint, artifact.losses)
    };
    let texture = &textures[texture];
    assert_eq!((texture.width, texture.height), (64, 64));
    assert_eq!(texture.rgba[0][3], 0, "rounded corner is transparent");
    let center = texture.rgba[32 * 64 + 32];
    assert_eq!(center[3], 255);
    assert!(center[0] > 250 && center[2] > 150, "{center:?}");
}

#[test]
fn unsupported_declarations_are_reported_at_their_source() {
    let (artifact, _) = compile();
    let filter = artifact
        .losses
        .iter()
        .find(|loss| loss.property.as_deref() == Some("filter"))
        .unwrap();
    assert_eq!(filter.source.line, 7);
    assert!(
        !artifact
            .losses
            .iter()
            .any(|loss| loss.property.as_deref() == Some("z-index")),
        "z-index: 2 is carried in v2"
    );
}

#[test]
fn compilation_is_deterministic() {
    let first = serde_json::to_string(&compile().0).unwrap();
    let second = serde_json::to_string(&compile().0).unwrap();
    assert_eq!(first, second);
    assert_eq!(compile().1, compile().1);
}

#[test]
fn duplicate_ids_and_missing_roots_are_errors() {
    let graph = SceneSourceGraph::from_strings(
        "w",
        r#"<main id="a"><i id="b"></i><i id="b"></i></main>"#,
        "",
    )
    .unwrap();
    assert!(matches!(
        compile_world(&graph, "a", [10.0, 10.0]),
        Err(WorldError::DuplicateId(_))
    ));
    let graph = SceneSourceGraph::from_strings("w", r#"<main id="a"></main>"#, "").unwrap();
    assert!(matches!(
        compile_world(&graph, "nope", [10.0, 10.0]),
        Err(WorldError::MissingRoot(_))
    ));
}

#[test]
fn relative_world_root_with_explicit_size_compiles() {
    let html = r#"<main id="world"><div id="box"></div></main>"#;
    let css = r#"
        #world { position: relative; width: 320px; height: 180px; }
        #box { position: absolute; left: 20px; top: 10px; width: 40px; height: 30px; background: #123456; }
    "#;
    let graph = SceneSourceGraph::from_strings("world", html, css).unwrap();
    let (artifact, _) = compile_world(&graph, "world", [320.0, 180.0]).unwrap();
    assert_eq!(artifact.artboard, [320.0, 180.0]);
    assert_eq!(object(&artifact, "box").border_box.origin, [20.0, 10.0]);
}

#[test]
fn radial_circle_and_px_repeating_gradient_and_rgba_background_compile() {
    let html = r#"<main id="world"><div id="orb"></div><div id="plank"></div><div id="tint"></div></main>"#;
    let css = r#"
        #world { position: absolute; left: 0; top: 0; width: 200px; height: 200px; }
        #orb { position: absolute; left: 0; top: 0; width: 64px; height: 64px;
               background: radial-gradient(circle at 30% 20%, #fff0c0, #ef83aa); }
        #plank { position: absolute; left: 0; top: 80px; width: 100px; height: 20px;
                 background: repeating-linear-gradient(90deg, #b97f50 0 38px, #825233 38px 40px); }
        #tint { position: absolute; left: 0; top: 120px; width: 40px; height: 40px;
                background-color: rgba(255, 128, 0, 0.5); }
    "#;
    let graph = SceneSourceGraph::from_strings("world", html, css).unwrap();
    let (artifact, textures) = compile_world(&graph, "world", [200.0, 200.0]).unwrap();
    assert!(artifact.losses.is_empty(), "{:?}", artifact.losses);
    assert!(matches!(object(&artifact, "orb").paint, ObjectPaint::Raster { .. }));
    let ObjectPaint::Raster { texture, .. } = object(&artifact, "plank").paint else {
        panic!("expected raster for repeating plank");
    };
    let tex = &textures[texture];
    // At x=10 (inside 0..38px), lighter plank #b97f50; at x=39 (inside 38..40px), darker seam #825233.
    assert!(tex.rgba[10][0] > tex.rgba[39][0], "{:?} vs {:?}", tex.rgba[10], tex.rgba[39]);
    assert_eq!(
        object(&artifact, "tint").paint,
        ObjectPaint::Solid { rgba: [255, 128, 0, 128] }
    );
}

#[test]
fn percentage_and_per_corner_border_radius_clip_corners() {
    let html = r#"<main id="world"><div id="pill"></div><div id="asym"></div></main>"#;
    let css = r#"
        #world { position: absolute; left: 0; top: 0; width: 200px; height: 200px; }
        #pill { position: absolute; left: 0; top: 0; width: 64px; height: 64px;
                background: #ff0000; border-radius: 50%; }
        #asym { position: absolute; left: 80px; top: 0; width: 60px; height: 40px;
                background: #00ff00; border-radius: 20px 0 20px 0; }
    "#;
    let graph = SceneSourceGraph::from_strings("world", html, css).unwrap();
    let (artifact, textures) = compile_world(&graph, "world", [200.0, 200.0]).unwrap();
    assert!(artifact.losses.is_empty(), "{:?}", artifact.losses);
    let ObjectPaint::Raster { texture: pill_tex, .. } = object(&artifact, "pill").paint else {
        panic!("50% border-radius should rasterize");
    };
    assert_eq!(textures[pill_tex].rgba[0][3], 0, "top-left corner of 50% circle must be transparent");
    let ObjectPaint::Raster { texture: asym_tex, .. } = object(&artifact, "asym").paint else {
        panic!("per-corner border-radius should rasterize");
    };
    // Top-left (0, 0) is rounded (alpha 0), top-right (59, 0) is sharp (alpha 255).
    assert_eq!(textures[asym_tex].rgba[0][3], 0);
    assert_eq!(textures[asym_tex].rgba[59][3], 255);
}

#[test]
fn z_index_orders_elements_within_and_across_stacking_contexts() {
    let html = r#"<main id="world">
        <div id="front"></div>
        <div id="unstacked-parent"><div id="lifted-child"></div></div>
        <div id="mid-a"></div>
        <div id="mid-b"></div>
        <div id="stacked-parent"><div id="trapped-child"></div></div>
        <div id="back"></div>
    </main>"#;
    let css = r#"
        #world { position: absolute; left: 0; top: 0; width: 200px; height: 200px; }
        #front { position: absolute; left: 0; top: 0; width: 40px; height: 40px; background: #111; z-index: 10; }
        #unstacked-parent { position: absolute; left: 0; top: 0; width: 40px; height: 40px; background: #222; }
        #lifted-child { position: absolute; left: 0; top: 0; width: 20px; height: 20px; background: #333; z-index: 5; }
        #mid-a { position: absolute; left: 0; top: 0; width: 40px; height: 40px; background: #444; z-index: 2; }
        #mid-b { position: absolute; left: 0; top: 0; width: 40px; height: 40px; background: #555; z-index: 2; }
        #stacked-parent { position: absolute; left: 0; top: 0; width: 40px; height: 40px; background: #666; z-index: 1; }
        #trapped-child { position: absolute; left: 0; top: 0; width: 20px; height: 20px; background: #777; z-index: 99; }
        #back { position: absolute; left: 0; top: 0; width: 40px; height: 40px; background: #888; z-index: -1; }
    "#;
    let graph = SceneSourceGraph::from_strings("world", html, css).unwrap();
    let (artifact, _) = compile_world(&graph, "world", [200.0, 200.0]).unwrap();
    assert!(artifact.losses.is_empty(), "{:?}", artifact.losses);
    let ids: Vec<_> = artifact.objects.iter().map(|o| o.id.as_deref().unwrap()).collect();
    assert_eq!(
        ids,
        [
            "world",
            "back",
            "unstacked-parent",
            "stacked-parent",
            "trapped-child",
            "mid-a",
            "mid-b",
            "lifted-child",
            "front"
        ]
    );
}

#[test]
fn skew_3d_filter_and_blend_modes_report_losses_at_css_spans() {
    let html = r#"<main id="world">
        <div id="a"></div>
        <div id="b"></div>
        <div id="c"></div>
        <div id="d"></div>
        <div id="e"></div>
    </main>"#;
    let css = concat!(
        "#world { position: absolute; left: 0; top: 0; width: 200px; height: 200px; }\n",
        "#a { position: absolute; left: 0; top: 0; width: 40px; height: 40px; filter: blur(3px); }\n",
        "#b { position: absolute; left: 0; top: 0; width: 40px; height: 40px; mix-blend-mode: multiply; }\n",
        "#c { position: absolute; left: 0; top: 0; width: 40px; height: 40px; transform: skew(15deg); }\n",
        "#d { position: absolute; left: 0; top: 0; width: 40px; height: 40px; transform: rotateX(30deg); }\n",
        "#e { position: absolute; left: 0; top: 0; width: 40px; height: 40px; transform: scaleZ(2); }\n",
    );
    let graph = SceneSourceGraph::from_strings("world", html, css).unwrap();
    let (artifact, _) = compile_world(&graph, "world", [200.0, 200.0]).unwrap();
    let has = |prop: &str, line: usize| {
        artifact.losses.iter().any(|l| {
            l.property.as_deref() == Some(prop) && l.source.file == "<css>" && l.source.line == line
        })
    };
    assert!(has("filter", 2), "{:?}", artifact.losses);
    assert!(has("mix-blend-mode", 3), "{:?}", artifact.losses);
    assert!(has("transform", 4), "{:?}", artifact.losses);
    assert!(has("transform", 5), "{:?}", artifact.losses);
    assert!(has("transform", 6), "{:?}", artifact.losses);
}

#[test]
fn asset_confinement_images_and_technique_recording() {
    assert_eq!(
        confine_asset_path("./assets/props/crab.png", "assets").unwrap(),
        "assets/props/crab.png"
    );
    assert!(confine_asset_path("../secret.png", "assets").is_err());
    assert!(confine_asset_path("assets/../secret.png", "assets").is_err());
    assert!(confine_asset_path("/etc/passwd", "assets").is_err());
    assert!(confine_asset_path("https://example.com/a.png", "assets").is_err());
    assert!(confine_asset_path("other/a.png", "assets").is_err());

    struct StubLoader;
    impl WorldAssetLoader for StubLoader {
        fn load_image(&mut self, path: &str) -> Result<WorldImageData, String> {
            match path {
                "assets/crab.png" => Ok(WorldImageData {
                    width: 2,
                    height: 2,
                    rgba: vec![
                        [255, 0, 0, 255],
                        [0, 255, 0, 128],
                        [0, 0, 255, 255],
                        [0, 0, 0, 0],
                    ],
                    sha256: "deadbeef".into(),
                }),
                other => Err(format!("missing {other}")),
            }
        }
    }

    let html = r#"<main id="world">
        <img id="crab" src="assets/crab.png">
        <img id="crab-rounded" src="assets/crab.png">
        <div id="bg-sprite"></div>
        <div id="bg-layered"></div>
        <img id="escaped" src="../secret.png">
    </main>"#;
    let css = r#"
        #world { position: absolute; left: 0; top: 0; width: 200px; height: 200px; }
        #crab { position: absolute; left: 10px; top: 10px; }
        #crab-rounded { position: absolute; left: 20px; top: 10px; width: 16px; height: 16px; border-radius: 8px; }
        #bg-sprite { position: absolute; left: 50px; top: 10px; width: 20px; height: 20px;
                     background: url("assets/crab.png") 0 0 / 100% 100% no-repeat; }
        #bg-layered { position: absolute; left: 80px; top: 10px; width: 20px; height: 20px;
                      background: url("assets/crab.png") center / contain no-repeat, linear-gradient(#112233, #445566); }
        #escaped { position: absolute; left: 0; top: 0; width: 10px; height: 10px; }
    "#;
    let graph = SceneSourceGraph::from_strings("world", html, css).unwrap();
    let mut loader = StubLoader;
    let (artifact, textures) =
        compile_world_with_assets(&graph, "world", [200.0, 200.0], "assets", &mut loader).unwrap();

    // Escaped image produces a loss at its HTML span and is not loaded.
    assert_eq!(artifact.losses.len(), 1, "{:?}", artifact.losses);
    assert_eq!(artifact.losses[0].property.as_deref(), Some("src"));
    assert_eq!(artifact.assets.len(), 1);
    assert_eq!(artifact.assets[0].sha256, "deadbeef");

    let crab = object(&artifact, "crab");
    assert_eq!(crab.border_box.size, [2.0, 2.0]); // intrinsic img dimensions
    assert_eq!(crab.technique, PaintTechnique::DirectSprite);
    assert_eq!(crab.paint, ObjectPaint::Sprite { asset: 0 });

    let bg_sprite = object(&artifact, "bg-sprite");
    assert_eq!(bg_sprite.technique, PaintTechnique::DirectSprite);
    assert_eq!(bg_sprite.paint, ObjectPaint::Sprite { asset: 0 });

    let crab_rounded = object(&artifact, "crab-rounded");
    assert_eq!(crab_rounded.technique, PaintTechnique::DeclarationRaster);
    assert!(matches!(crab_rounded.paint, ObjectPaint::Raster { .. }));

    let bg_layered = object(&artifact, "bg-layered");
    assert_eq!(bg_layered.technique, PaintTechnique::DeclarationRaster);
    let ObjectPaint::Raster { texture } = bg_layered.paint else {
        panic!();
    };
    assert_eq!(textures[texture].width, 20);
    assert_eq!(textures[texture].height, 20);
}

#[test]
fn matrix_2d_and_layered_background_size_position_repeat_compile() {
    struct TileLoader;
    impl WorldAssetLoader for TileLoader {
        fn load_image(&mut self, path: &str) -> Result<WorldImageData, String> {
            assert_eq!(path, "assets/dot.png");
            Ok(WorldImageData {
                width: 2,
                height: 2,
                rgba: vec![
                    [255, 0, 0, 255],
                    [255, 0, 0, 255],
                    [255, 0, 0, 255],
                    [0, 0, 0, 0],
                ],
                sha256: "abc".into(),
            })
        }
    }

    let html = r#"<main id="world"><div id="mat"></div><div id="tiled"></div></main>"#;
    let css = r#"
        #world { position: relative; width: 100px; height: 100px; }
        #mat { position: absolute; left: 10px; top: 10px; width: 20px; height: 10px;
               transform-origin: 0 0; transform: matrix(0, 1, -1, 0, 5, 6); }
        #tiled { position: absolute; left: 0; top: 0; width: 20px; height: 20px;
                 background-image: url("assets/dot.png"); background-size: 4px 4px;
                 background-position: 2px 2px; background-repeat: no-repeat; }
    "#;
    let graph = SceneSourceGraph::from_strings("world", html, css).unwrap();
    let mut loader = TileLoader;
    let (artifact, textures) =
        compile_world_with_assets(&graph, "world", [100.0, 100.0], "assets", &mut loader).unwrap();
    assert!(artifact.losses.is_empty(), "{:?}", artifact.losses);
    assert_eq!(
        object(&artifact, "mat").transform,
        [0.0, 1.0, -1.0, 0.0, 5.0, 6.0]
    );
    let tiled = object(&artifact, "tiled");
    assert_eq!(tiled.technique, PaintTechnique::DeclarationRaster);
    let ObjectPaint::Raster { texture } = tiled.paint else {
        panic!();
    };
    let tex = &textures[texture];
    // Outside [2..6, 2..6] is transparent; inside [2..4, 2..4] is red.
    assert_eq!(tex.rgba[0][3], 0);
    assert_eq!(tex.rgba[2 * 20 + 2], [255, 0, 0, 255]);
    assert_eq!(tex.rgba[10 * 20 + 10][3], 0);
}

#[test]
fn keyframes_animation_compiles_typed_tracks_and_reuses_transition_timing() {
    let html = r#"<main id="world">
        <div id="buoy"></div>
        <div id="beacon"></div>
        <div id="partial"></div>
    </main>"#;
    let css = r#"
        @keyframes bob {
            from { transform: translateY(0px) rotate(0deg) scale(1); opacity: 0.4; }
            50% { transform: translateY(-12px) rotate(15deg) scale(1.2); }
            to { transform: translateY(0px) rotate(-15deg) scale(1); opacity: 1.0; }
        }
        @keyframes spin-glow {
            0% { rotate: 0deg; scale: 1; }
            100% { rotate: 1turn; scale: 1.5 0.75; }
        }
        @keyframes pulse-to {
            to { transform: translateX(40px); opacity: 0.25; }
        }
        #world { position: absolute; left: 0; top: 0; width: 320px; height: 240px; }
        #buoy {
            position: absolute; left: 40px; top: 80px; width: 40px; height: 20px;
            background: #ff8800;
            transform-origin: left center;
            animation: bob 2s cubic-bezier(0.2, 0.8, 0.3, 1.0) 500ms infinite alternate;
            animation-duration: 4s;
        }
        #beacon {
            position: absolute; left: 120px; top: 60px; width: 30px; height: 30px;
            background: #22ccff;
            animation: spin-glow 1.5s linear 2 alternate-reverse, pulse-to 2s ease-in;
        }
        #partial {
            position: absolute; left: 200px; top: 100px; width: 20px; height: 20px;
            background: #abcdef; opacity: 0.8;
            transform: translateX(10px);
            animation: pulse-to 2s ease-out forwards;
        }
    "#;
    let graph = SceneSourceGraph::from_strings("world", html, css).unwrap();
    let (artifact, _) = compile_world(&graph, "world", [320.0, 240.0]).unwrap();
    assert_eq!(artifact.schema_version, 3);
    assert!(artifact.losses.is_empty(), "{:?}", artifact.losses);

    let buoy = object(&artifact, "buoy");
    assert_eq!(buoy.transform_origin, [0.0, 10.0]);
    assert_eq!(buoy.animations.len(), 1);
    let anim = &buoy.animations[0];
    assert_eq!(anim.name, "bob");
    assert_eq!(anim.duration_s, 4.0);
    assert_eq!(anim.delay_s, 0.5);
    assert_eq!(anim.iteration_count, AnimationIterationCount::Infinite);
    assert_eq!(anim.direction, AnimationDirection::Alternate);
    assert_eq!(anim.default_timing, [0.2, 0.8, 0.3, 1.0]);

    let tf_track = anim.transform.as_ref().unwrap();
    assert_eq!(tf_track.len(), 3);
    assert_eq!(tf_track[0].offset, 0.0);
    assert_eq!(
        tf_track[1],
        TransformKeyframe {
            offset: 0.5,
            easing: [0.2, 0.8, 0.3, 1.0],
            ops: vec![
                TransformOp::Translate { value: [0.0, -12.0] },
                TransformOp::Rotate {
                    angle_rad: 15.0f64.to_radians()
                },
                TransformOp::Scale { value: [1.2, 1.2] },
            ],
        }
    );
    let op_track = anim.opacity.as_ref().unwrap();
    assert_eq!(op_track.len(), 2);
    assert_eq!(op_track[0].value, 0.4);
    assert_eq!(op_track[1].value, 1.0);

    let beacon = object(&artifact, "beacon");
    assert_eq!(beacon.animations.len(), 2);
    assert_eq!(
        beacon.animations[0].iteration_count,
        AnimationIterationCount::Finite { count: 2.0 }
    );
    assert_eq!(
        beacon.animations[0].direction,
        AnimationDirection::AlternateReverse
    );
    assert_eq!(
        beacon.animations[0].rotate.as_ref().unwrap()[1].value,
        std::f64::consts::TAU
    );
    assert_eq!(
        beacon.animations[0].scale.as_ref().unwrap()[1].value,
        [1.5, 0.75]
    );

    // #partial omits 0%: synthesized from element's static transform and opacity.
    let partial = object(&artifact, "partial");
    assert_eq!(partial.animations[0].fill_mode, AnimationFillMode::Forwards);
    let partial_tf = partial.animations[0].transform.as_ref().unwrap();
    assert_eq!(
        partial_tf[0].ops,
        vec![TransformOp::Translate { value: [10.0, 0.0] }]
    );
    assert_eq!(
        partial_tf[1].ops,
        vec![TransformOp::Translate { value: [40.0, 0.0] }]
    );
    let partial_op = partial.animations[0].opacity.as_ref().unwrap();
    assert_eq!(partial_op[0].value, 0.8);
    assert_eq!(partial_op[1].value, 0.25);
}

#[test]
fn keyframes_unsupported_features_report_losses_at_source_spans() {
    let html = r#"<main id="world"><div id="a"></div><div id="b"></div></main>"#;
    let css = concat!(
        "@keyframes bad {\n",
        "  150% { opacity: 0; }\n",
        "  from { transform: skewX(15deg); background-color: #f00; }\n",
        "  to { transform: rotateX(30deg); animation-timing-function: steps(4); }\n",
        "}\n",
        "#world { position: absolute; left: 0; top: 0; width: 200px; height: 200px; }\n",
        "#a { position: absolute; left: 0; top: 0; width: 20px; height: 20px; animation: bad -1s steps(2); }\n",
        "#b { position: absolute; left: 30px; top: 0; width: 20px; height: 20px; animation: missing-anim 1s; }\n",
    );
    let graph = SceneSourceGraph::from_strings("world", html, css).unwrap();
    let (artifact, _) = compile_world(&graph, "world", [200.0, 200.0]).unwrap();
    let has = |line: usize, prop: Option<&str>| {
        artifact.losses.iter().any(|l| {
            l.source.file == "<css>"
                && l.source.line == line
                && prop.is_none_or(|p| l.property.as_deref() == Some(p))
        })
    };
    assert!(has(2, None), "{:?}", artifact.losses);
    assert!(has(3, Some("transform")), "{:?}", artifact.losses);
    assert!(has(3, Some("background-color")), "{:?}", artifact.losses);
    assert!(has(4, Some("transform")), "{:?}", artifact.losses);
    assert!(
        has(4, Some("animation-timing-function")),
        "{:?}",
        artifact.losses
    );
    assert!(has(7, Some("animation")), "{:?}", artifact.losses);
    assert!(has(8, Some("animation")), "{:?}", artifact.losses);
}
