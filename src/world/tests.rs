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
    let ids: Vec<_> = artifact
        .objects
        .iter()
        .map(|o| o.id.as_deref().unwrap())
        .collect();
    assert_eq!(ids, ["world", "ground", "ledge", "mobile", "flag", "sun"]);
    assert_eq!(artifact.artboard, [640.0, 360.0]);
    let ledge = object(&artifact, "ledge");
    assert_eq!(ledge.border_box.origin, [220.0, 220.0]);
    assert_eq!(ledge.border_box.size, [120.0, 18.0]);
    assert_eq!(
        ledge.paint,
        ObjectPaint::Solid {
            rgba: [0x9a, 0x6a, 0x43, 255]
        }
    );
    let flag = object(&artifact, "flag");
    assert_eq!(flag.parent, Some(3));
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
    let z = artifact
        .losses
        .iter()
        .find(|loss| loss.property.as_deref() == Some("z-index") && loss.source.file == "<html>")
        .unwrap();
    assert!(z.message.contains("document order"));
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
