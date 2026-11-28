#![cfg(target_arch = "wasm32")]

use std::cell::RefCell;

use css_gpui::{
    SceneSourceGraph, diagnostics, extractor, layout, resolver,
    target::{TargetEmitter, gpui::GpuiTarget},
};

thread_local! {
    static INPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static OUTPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

// JavaScript writes exactly len bytes to this buffer in exported Wasm memory.
#[unsafe(no_mangle)]
pub extern "C" fn prepare_input(len: usize) -> *mut u8 {
    INPUT.with_borrow_mut(|input| {
        input.resize(len, 0);
        input.as_mut_ptr()
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn compile_input() -> *const u8 {
    let input = INPUT.with_borrow_mut(std::mem::take);
    let reply = serde_json::from_slice::<(String, String)>(&input)
        .map_err(|error| error.to_string())
        .and_then(|(html, css)| compile(&html, &css));
    OUTPUT.with_borrow_mut(|output| {
        *output = serde_json::to_vec(&reply).expect("string result is serializable");
        output.as_ptr()
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn output_len() -> usize {
    OUTPUT.with_borrow(Vec::len)
}

fn compile(html: &str, css: &str) -> Result<String, String> {
    let graph =
        SceneSourceGraph::from_strings_at_viewport_size("component", html, css, 1040.0, 688.0)
            .map_err(|error| format!("Could not parse source: {error}"))?;
    let resolved = resolver::resolve_scene_at_viewport(&graph, 1040.0, 688.0)
        .map_err(|error| error.to_string())?;

    let mut losses = Vec::new();
    for loss in diagnostics::analyze_resolved(&graph, &resolved) {
        let rule = &graph.css_rules[loss.rule_id];
        let span = rule
            .declarations
            .iter()
            .find(|declaration| {
                Some(declaration.property.as_str()) == loss.property.as_deref()
                    && Some(declaration.value.as_str()) == loss.value.as_deref()
            })
            .map_or(&rule.span, |declaration| &declaration.span);
        let file = if rule.document_id == graph.html.id {
            "source.html"
        } else {
            "source.css"
        };
        losses.push(format!(
            "{file}:{}:{}: {}",
            span.line, span.column, loss.message
        ));
    }
    for loss in diagnostics::form_control_losses(&graph) {
        losses.push(format!(
            "source.html:{}:{}: unsupported form control {}",
            loss.span.line, loss.span.column, loss.element
        ));
    }
    if !losses.is_empty() {
        return Err(losses.join("\n"));
    }

    let scene = extractor::extract_ir(&layout::compute_layout(&resolved), &graph)
        .map_err(|error| error.to_string())?;
    let emission = GpuiTarget.emit(&scene);
    for gap in emission.declared_loss {
        let source = scene
            .nodes
            .iter()
            .find(|node| node.id == gap.node_id)
            .map_or(gap.node_id.as_str(), |node| node.source.dom_path.as_str());
        losses.push(format!("{source}: {:?}", gap.capability));
    }
    if !losses.is_empty() {
        return Err(losses.join("\n"));
    }
    Ok(emission.artifact)
}
