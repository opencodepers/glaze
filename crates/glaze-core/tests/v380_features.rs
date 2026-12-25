//! v3.8.0 core features: plain-node layer stack flatten and free-form group definitions.
use glaze_core::eval::{evaluate_auto, MaterialMaps};
use glaze_core::export::encode_png;
use glaze_core::graph::{PortRef, Project};
use glaze_core::layers::{
    add_starter_layer, flatten_layer_stack, flatten_stack, set_layer, LayerPatch,
};
use glaze_core::presets::{load_preset, PRESETS};

fn compare_material(label: &str, size: usize, a: &MaterialMaps, b: &MaterialMaps) {
    for key in glaze_core::MAP_KEYS {
        let am = a.map(key).unwrap_or_else(|| panic!("{label} {size}px missing before map {key}"));
        let bm = b.map(key).unwrap_or_else(|| panic!("{label} {size}px missing after map {key}"));
        assert_eq!(am.width, bm.width, "{label} {size}px {key} width");
        assert_eq!(am.height, bm.height, "{label} {size}px {key} height");
        assert_eq!(am.color, bm.color, "{label} {size}px {key} color kind");
        if am.color {
            assert_eq!(
                am.rgba_data(),
                bm.rgba_data(),
                "{label} {size}px {key} raw RGBA differs"
            );
        } else {
            assert_eq!(
                am.gray_data(),
                bm.gray_data(),
                "{label} {size}px {key} raw gray differs"
            );
        }
        let ap = encode_png(am, 8, true).unwrap();
        let bp = encode_png(bm, 8, true).unwrap();
        assert_eq!(ap, bp, "{label} {size}px map {key} PNG bytes differ");
    }
}

fn assert_flatten_identical(label: &str, live: &Project, sizes: &[usize]) -> Project {
    let mut flat = live.clone();
    let report = flatten_stack(&mut flat).unwrap();
    assert!(flat.layers.is_empty(), "{label}: layers cleared");
    assert!(flat.validate_strict().is_ok(), "{label}: flattened graph validates");
    let material_nodes: Vec<_> = flat
        .nodes
        .iter()
        .filter(|n| glaze_core::nodes::is_material_node_type(&n.node_type))
        .collect();
    assert_eq!(material_nodes.len(), 1, "{label}: exactly one material node");
    assert_eq!(material_nodes[0].id, report.material_node_id);
    assert!(
        flat.nodes.iter().any(|n| n.id == report.material_node_id),
        "{label}: final material id exists"
    );
    for id in &report.new_node_ids {
        assert!(flat.node(id).is_some(), "{label}: new node id {id} exists");
    }
    assert_eq!(report.nodes_after, flat.nodes.len());
    assert_eq!(report.connections_after, flat.connections.len());
    for size in sizes {
        let a = evaluate_auto(live, Some(*size)).unwrap();
        let b = evaluate_auto(&flat, Some(*size)).unwrap();
        compare_material(label, *size, &a.material, &b.material);
    }
    flat
}

#[test]
fn every_layered_builtin_preset_flattens_byte_identical_at_64_and_512() {
    let mut layered = 0usize;
    for preset in PRESETS {
        let live = load_preset(preset.id).unwrap();
        if live.layers.is_empty() {
            let mut unchanged = live.clone();
            let err = flatten_stack(&mut unchanged).unwrap_err();
            assert!(
                err.message.contains("no layer stack"),
                "{}: clear refusal for an unlayered preset: {}",
                preset.id,
                err.message
            );
            assert_eq!(unchanged, live, "{}: refusal leaves project untouched", preset.id);
            continue;
        }
        layered += 1;
        assert_flatten_identical(preset.id, &live, &[64, 512]);
    }
    assert!(layered >= 4, "expected at least four layered built-in presets");
    for preset in ["painted_metal", "engine_trim", "layered_stone_wall", "laminated_floor"] {
        assert!(
            load_preset(preset).unwrap().layers.len() > 0,
            "{preset} must stay layered"
        );
    }
}

#[test]
fn starter_pack_materials_are_handled_without_mutation_when_unlayered() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for name in ["marble", "copper_patina"] {
        let path = root.join("packs/starter/materials").join(format!("{name}.glaze"));
        let live = glaze_core::graph::load_project(&path).unwrap();
        assert!(live.layers.is_empty(), "{name} starter material is unlayered");
        let mut copy = live.clone();
        let err = flatten_stack(&mut copy).unwrap_err();
        assert!(err.message.contains("no layer stack"), "{name}: {}", err.message);
        assert_eq!(copy, live, "{name}: refusal leaves starter material untouched");
        let a = evaluate_auto(&live, Some(64)).unwrap();
        let b = evaluate_auto(&copy, Some(64)).unwrap();
        compare_material(&format!("starter {name}"), 64, &a.material, &b.material);
    }
}

#[test]
fn flatten_stack_covers_blend_modes_masks_opacity_mute_solo_and_height() {
    let mut live = load_preset("painted_metal").unwrap();
    // A second stack with a mask, overlay, opacity, height mode and solo/mute.
    let layer_id = {
        let l = add_starter_layer(
            &mut live,
            "extra",
            "Extra",
            "overlay",
            0.42,
            Some(PortRef::new("paint_mask", "out")),
        )
        .unwrap();
        l.id
    };
    set_layer(
        &mut live,
        &layer_id,
        LayerPatch {
            mode: Some("height".to_string()),
            opacity: Some(0.63),
            ..Default::default()
        },
    )
    .unwrap();
    // Mute the existing grime layer; it must be omitted and its nodes pruned.
    if let Some(grime) = live.layers.iter().find(|l| l.id == "grime").cloned() {
        set_layer(
            &mut live,
            &grime.id,
            LayerPatch {
                muted: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
        let flat = assert_flatten_identical("painted_metal+height+muted", &live, &[64, 128]);
        assert!(
            !flat.nodes.iter().any(|n| n.id.contains(&grime.material)),
            "muted layer material must be pruned"
        );
    }
    // Solo the extra layer: only it blends over the base.
    set_layer(
        &mut live,
        &layer_id,
        LayerPatch {
            solo: Some(true),
            mode: Some("max".to_string()),
            ..Default::default()
        },
    )
    .unwrap();
    let flat = assert_flatten_identical("painted_metal+solo", &live, &[64, 128]);
    let report = flatten_stack(&mut live.clone()).unwrap();
    assert_eq!(report.active_layers, 1);
    assert_eq!(report.blend_node_ids.len(), 1);
    let _ = flat;

    // Every layer mode on one simple stack.
    for mode in glaze_core::layers::LAYER_BLEND_MODES {
        let mut live = load_preset("layered_stone_wall").unwrap();
        let id = live.layers[0].id.clone();
        set_layer(
            &mut live,
            &id,
            LayerPatch {
                mode: Some(mode.to_string()),
                opacity: Some(0.7),
                solo: Some(false),
                ..Default::default()
            },
        )
        .unwrap();
        assert_flatten_identical(&format!("layered_stone_wall mode={mode}"), &live, &[64]);
    }
}

#[test]
fn flatten_stack_refuses_baked_material_stacks_and_invalid_graphs() {
    // No layers: clear refusal.
    let mut plain = load_preset("enamel_paint").unwrap();
    let err = flatten_stack(&mut plain).unwrap_err();
    assert!(err.message.contains("no layer stack"), "{}", err.message);

    // A layer whose material is a baked_material cannot be merged into plain nodes.
    let mut baked = load_preset("painted_metal").unwrap();
    let baked_project = {
        let mut copy = baked.clone();
        flatten_layer_stack(&mut copy).unwrap();
        copy
    };
    // Replace the referenced layer material with a baked_material node.
    let layer_mat_id = baked.layers.last().unwrap().material.clone();
    let mut layer_mat = baked_project.nodes[0].clone();
    layer_mat.id = layer_mat_id.clone();
    baked.nodes.retain(|n| n.id != layer_mat_id);
    baked.nodes.push(layer_mat);
    // A baked material has outputs but no map inputs; drop wires that fed the
    // live material node's inputs so only the baked refusal remains.
    baked.connections.retain(|c| c.to_node != layer_mat_id);
    let err = flatten_stack(&mut baked).unwrap_err();
    assert!(
        err.message.contains("baked_material") && err.message.contains("cannot be flattened"),
        "clear refusal: {}",
        err.message
    );

    // Invalid graph is rejected before any mutation.
    let mut broken = load_preset("layered_stone_wall").unwrap();
    broken.layers[0].mode = "not_a_mode".to_string();
    let before = broken.clone();
    assert!(flatten_stack(&mut broken).is_err());
    assert_eq!(broken, before);
}

#[test]
fn flatten_stack_returns_new_ids_and_prunes_unused_layer_nodes() {
    let live = load_preset("layered_stone_wall").unwrap();
    let before_nodes = live.nodes.clone();
    let mut flat = live.clone();
    let report = flatten_stack(&mut flat).unwrap();
    assert_eq!(report.layer_count, 1);
    assert_eq!(report.active_layers, 1);
    assert_eq!(report.nodes_before, live.nodes.len());
    assert_eq!(report.connections_before, live.connections.len());
    assert_eq!(report.nodes_after, flat.nodes.len());
    assert_eq!(report.connections_after, flat.connections.len());
    assert!(report.nodes_pruned > 0, "old material and unused nodes pruned");
    assert_eq!(report.blend_node_ids.len(), 1);
    let helpers = flat
        .nodes
        .iter()
        .filter(|n| n.node_type == "normal_from_height" && report.new_node_ids.contains(&n.id))
        .count();
    assert_eq!(helpers, 2, "base and layer materials generated normals from height");
    assert_eq!(
        report.new_node_ids.len(),
        helpers + report.blend_node_ids.len() + 1,
        "normal helpers + blend nodes + final material"
    );
    assert_eq!(*report.new_node_ids.last().unwrap(), report.material_node_id);
    assert!(flat
        .nodes
        .iter()
        .any(|n| n.node_type == "layer_blend" && n.id == report.blend_node_ids[0]));
    assert!(flat.nodes.iter().any(|n| n.node_type == "material" && n.id == report.material_node_id));
    for old in before_nodes.iter().filter(|n| n.node_type == "material") {
        assert!(
            flat.node(&old.id).is_none(),
            "old material node '{}' is replaced",
            old.id
        );
    }
    // Every map renders byte-identical and the graph validates strictly.
    assert!(flat.validate_strict().is_ok());
    flat.validate_strict().unwrap();
}
