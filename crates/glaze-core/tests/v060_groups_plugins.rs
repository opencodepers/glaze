use glaze_core::graph::{Node, Project};
use glaze_core::groups::{
    create_group, expand_groups, set_exposed_ports, ungroup, Group, GroupParam, GroupPort,
};
use glaze_core::plugins::{
    expand_plugins, set_active_registry, validate_plugin_file, PluginRegistry,
};
use glaze_core::{evaluate, load_project, parse_project_str, save_project};

fn simple_project() -> Project {
    let mut p = Project::empty("Group Test");
    p.resolution = 64;
    p.seed = 7;
    p.add_node(Node::new("noise", "fbm").with_position(10.0, 20.0));
    p.add_node(Node::new("bricks", "bricks").with_param("rows", 6));
    p.add_node(
        Node::new("mix", "blend_gray")
            .with_param("mode", "overlay")
            .with_param("opacity", 0.4),
    );
    p.add_node(Node::new("ramp", "color_ramp"));
    p.add_node(Node::new("rough", "uniform").with_param("value", 0.6));
    p.add_node(Node::new("metal", "uniform").with_param("value", 0.0));
    p.add_node(Node::new("ao", "uniform").with_param("value", 1.0));
    p.add_node(Node::new("material", "material"));
    p.connect("noise", "out", "mix", "a");
    p.connect("bricks", "out", "mix", "b");
    p.connect("mix", "out", "ramp", "in");
    p.connect("ramp", "out", "material", "base_color");
    p.connect("mix", "out", "material", "height");
    p.connect("rough", "out", "material", "roughness");
    p.connect("metal", "out", "material", "metallic");
    p.connect("ao", "out", "material", "ao");
    p
}

#[test]
fn group_round_trip_is_lossless_and_evaluates_identically() {
    let original = simple_project();
    let before = evaluate(&original, Some(64)).unwrap();
    let mut p = original.clone();
    let created = create_group(
        &mut p,
        &["noise".into(), "bricks".into(), "mix".into()],
        "Height Mix",
    )
    .unwrap();
    assert_eq!(created.group_id, "height_mix");
    assert!(p.node("noise").is_none());
    let gnode = p.node(&created.node_id).unwrap();
    assert_eq!(gnode.node_type, "group");
    let def = p.groups.iter().find(|g| g.id == created.group_id).unwrap();
    assert!(def.outputs.iter().any(|o| o.port == "out"));
    let grouped = evaluate(&p, Some(64)).unwrap();
    let flat = expand_groups(&p).unwrap();
    assert!(flat.groups.is_empty());
    assert!(flat.nodes.iter().all(|n| n.node_type != "group"));
    let from_flat = evaluate(&flat, Some(64)).unwrap();
    for key in [
        "basecolor",
        "height",
        "normal",
        "roughness",
        "metallic",
        "ao",
        "orm",
    ] {
        if before.material.map(key).unwrap().to_rgba()
            != grouped.material.map(key).unwrap().to_rgba()
        {
            eprintln!("DIFF {key}");
        }
        assert_eq!(
            before.material.map(key).unwrap().to_rgba(),
            grouped.material.map(key).unwrap().to_rgba(),
            "grouped {key}"
        );
        assert_eq!(
            before.material.map(key).unwrap().to_rgba(),
            from_flat.material.map(key).unwrap().to_rgba(),
            "flat {key}"
        );
    }
    // Save and reload v3 keeps the group definition and group reference.
    let dir = std::env::temp_dir().join(format!("glaze-v060-group-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("group.glaze");
    save_project(&path, &p).unwrap();
    let reloaded = load_project(&path).unwrap();
    assert_eq!(reloaded.version, 3);
    assert_eq!(reloaded.groups, p.groups);
    assert_eq!(
        reloaded
            .nodes
            .iter()
            .find(|n| n.id == created.node_id)
            .unwrap()
            .group
            .as_deref(),
        Some("height_mix")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ungroup_restores_flat_equivalent_graph() {
    let original = simple_project();
    let before = evaluate(&original, Some(64)).unwrap();
    let mut p = original.clone();
    let created = create_group(
        &mut p,
        &["noise".into(), "bricks".into(), "mix".into()],
        "Height Mix",
    )
    .unwrap();
    let added = ungroup(&mut p, &created.node_id).unwrap();
    assert_eq!(added.len(), 3);
    assert!(p.node(&created.node_id).is_none());
    assert!(p.groups.is_empty());
    p.validate_strict().unwrap();
    let after = evaluate(&p, Some(64)).unwrap();
    for key in [
        "basecolor",
        "height",
        "normal",
        "roughness",
        "metallic",
        "ao",
        "orm",
    ] {
        assert_eq!(
            before.material.map(key).unwrap().to_rgba(),
            after.material.map(key).unwrap().to_rgba(),
            "ungrouped {key}"
        );
    }
}

#[test]
fn nested_groups_evaluate_and_expand() {
    let mut p = simple_project();
    let inner = create_group(&mut p, &["noise".into(), "bricks".into()], "Sources").unwrap();
    // Expose both outputs as one mix group needs an input, so create outer with mix + inner group.
    let outer = create_group(&mut p, &[inner.node_id.clone(), "mix".into()], "Outer Mix").unwrap();
    assert!(p.groups.iter().any(|g| g.id == inner.group_id));
    let def = p.groups.iter().find(|g| g.id == outer.group_id).unwrap();
    assert!(def
        .nodes
        .iter()
        .any(|n| n.node_type == "group" && n.group.as_deref() == Some("sources")));
    assert!(p
        .groups
        .iter()
        .find(|g| g.id == outer.group_id)
        .unwrap()
        .inputs
        .is_empty());
    let flat = expand_groups(&p).unwrap();
    assert!(flat.nodes.iter().all(|n| n.node_type != "group"));
    assert!(flat.groups.is_empty());
    let eval = evaluate(&flat, Some(64)).unwrap();
    // Compare directly evaluating p against the flat one.
    let eval_p = evaluate(&p, Some(64)).unwrap();
    assert_eq!(
        eval.material.base_color.to_rgba(),
        eval_p.material.base_color.to_rgba()
    );
    // JSON round trip of nested groups.
    let text = serde_json::to_string_pretty(&p).unwrap();
    let parsed = parse_project_str(&text).unwrap();
    assert_eq!(parsed.groups, p.groups);
    assert!(parsed.validate().is_empty());
}

#[test]
fn v2_project_migrates_losslessly_to_v3() {
    let text = r#"{
      "format":"glaze","version":2,"name":"Old v2","resolution":64,"seed":3,
      "nodes":[
        {"id":"h","type":"uniform","params":{"value":0.4}},
        {"id":"m","type":"material"}
      ],
      "connections":[
        {"from_node":"h","from_port":"out","to_node":"m","to_port":"height"},
        {"from_node":"h","from_port":"out","to_node":"m","to_port":"base_color"},
        {"from_node":"h","from_port":"out","to_node":"m","to_port":"roughness"},
        {"from_node":"h","from_port":"out","to_node":"m","to_port":"metallic"},
        {"from_node":"h","from_port":"out","to_node":"m","to_port":"ao"}
      ],
      "layers":[]
    }"#;
    let p = parse_project_str(text).unwrap();
    assert_eq!(p.version, 3);
    assert!(p.groups.is_empty());
    assert_eq!(p.nodes.len(), 2);
    assert!(p.validate().is_empty(), "{:?}", p.validate());
    // Round trip through v3 serialization and load.
    let saved = serde_json::to_string_pretty(&p).unwrap();
    assert!(saved.contains("\"version\": 3"));
    let again = parse_project_str(&saved).unwrap();
    assert_eq!(again, p);
    // Every v2 example test project loads.
    for name in [
        "brick_wall",
        "painted_metal",
        "engine_trim",
        "layered_stone_wall",
    ] {
        let path = format!("../../examples/materials/{name}.glaze");
        let proj = load_project(&path).unwrap();
        assert_eq!(proj.version, 3, "{name}");
        assert!(proj.validate().is_empty(), "{name}: {:?}", proj.validate());
    }
}

#[test]
fn exposed_ports_can_be_edited() {
    let mut p = simple_project();
    let created = create_group(
        &mut p,
        &["noise".into(), "bricks".into(), "mix".into()],
        "Height Mix",
    )
    .unwrap();
    // Expose the height input of mix as a new group input and rename output.
    let old_outputs = p
        .groups
        .iter()
        .find(|g| g.id == created.group_id)
        .unwrap()
        .outputs
        .clone();
    let mut outputs = old_outputs.clone();
    outputs[0].name = "height_out".into();
    let inputs = vec![GroupPort::new("fallback_height", "mix", "a")];
    set_exposed_ports(&mut p, &created.group_id, inputs, outputs).unwrap();
    let def = p.groups.iter().find(|g| g.id == created.group_id).unwrap();
    assert_eq!(def.inputs.len(), 1);
    assert_eq!(def.outputs[0].name, "height_out");
    // The external connection to old output name is now invalid until fixed; validate port API catches bad names.
    let err = set_exposed_ports(
        &mut p,
        &created.group_id,
        vec![GroupPort::new("bad", "mix", "nope")],
        vec![],
    )
    .unwrap_err();
    assert!(
        err.message.contains("no input")
            || err.message.contains("no output")
            || err.message.contains("has no input"),
        "{}",
        err.message
    );
}

#[test]
fn valueless_group_and_group_param_roundtrip() {
    let mut p = simple_project();
    let created = create_group(&mut p, &["noise".into(), "bricks".into()], "Sources").unwrap();
    let mut outp = p
        .groups
        .iter()
        .find(|g| g.id == created.group_id)
        .unwrap()
        .outputs
        .clone();
    if outp.is_empty() {
        outp.push(GroupPort::new("height", "bricks", "out"));
    }
    let inputs = p
        .groups
        .iter()
        .find(|g| g.id == created.group_id)
        .unwrap()
        .inputs
        .clone();
    set_exposed_ports(&mut p, &created.group_id, inputs, outp).unwrap();
    let mut def: Group = p
        .groups
        .iter()
        .find(|g| g.id == created.group_id)
        .unwrap()
        .clone();
    def.params.push(GroupParam::new("rows", "bricks", "rows"));
    let g = p
        .groups
        .iter_mut()
        .find(|g| g.id == created.group_id)
        .unwrap();
    *g = def;
    // Add a group instance manually with a parameter override, and validate.
    let mut p2 = simple_project();
    let created2 = create_group(
        &mut p2,
        &["noise".into(), "bricks".into(), "mix".into()],
        "Height Mix",
    )
    .unwrap();
    p2.groups
        .iter_mut()
        .find(|g| g.id == created2.group_id)
        .unwrap()
        .params
        .push(GroupParam::new("rows", "bricks", "rows"));
    p2.nodes
        .iter_mut()
        .find(|n| n.id == created2.node_id)
        .unwrap()
        .params
        .insert("rows".into(), serde_json::json!(9));
    assert!(p2.validate().is_empty(), "{:?}", p2.validate());
    let ev = evaluate(&p2, Some(64));
    assert!(ev.is_ok(), "{:?}", ev.err());
    p2.nodes
        .iter_mut()
        .find(|n| n.id == created2.node_id)
        .unwrap()
        .params
        .insert("rows".into(), serde_json::json!(999));
    assert!(p2
        .validate()
        .iter()
        .any(|e| e.message.contains("outside the allowed range")));
}

#[test]
fn plugin_spec_validation_accepts_example_and_rejects_bad_specs() {
    let path = std::path::Path::new("../../plugins/plugin_checker_tile.json");
    let spec = validate_plugin_file(path).unwrap();
    assert_eq!(spec.nodes.len(), 1);
    assert_eq!(spec.nodes[0].id, "plugin_checker_tile");
    assert_eq!(spec.nodes[0].params.len(), 4);
    let reg = PluginRegistry::load_dir(path.parent().unwrap());
    assert!(reg.issues.is_empty(), "{:?}", reg.issues);
    assert!(reg.node("plugin_checker_tile").is_some());

    let dir = std::env::temp_dir().join(format!("glaze-v060-plugin-bad-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // Normalise line endings so the string edits below also work on CRLF checkouts.
    let source_text = std::fs::read_to_string(path)
        .unwrap()
        .replace("\r\n", "\n");
    // Unknown field at top level.
    let bad_field = dir.join("a_unknown.json");
    std::fs::write(
        &bad_field,
        r#"{"format":"glaze-plugin","version":1,"id":"bad.one","bogus":true,"nodes":[]}"#,
    )
    .unwrap();
    let err = validate_plugin_file(&bad_field).unwrap_err();
    assert!(err.contains("unknown spec field 'bogus'"), "{err}");
    // Trying to shadow a built-in node id.
    let text = source_text.replace("plugin_checker_tile", "bricks");
    let shadow = dir.join("b_shadow.json");
    std::fs::write(&shadow, &text).unwrap();
    let err = validate_plugin_file(&shadow).unwrap_err();
    assert!(
        err.contains("cannot shadow built-in node id 'bricks'"),
        "{err}"
    );
    // Malformed expression.
    let bad_expr_text = source_text.replace("\"cells\" }", "\"cells + nope\" }");
    let bad_expr = dir.join("c_expr.json");
    std::fs::write(&bad_expr, bad_expr_text).unwrap();
    let err = validate_plugin_file(&bad_expr).unwrap_err();
    assert!(err.contains("unknown parameter 'nope'"), "{err}");
    // Out-of-range default.
    let bad_range_text = source_text.replace(
        "\"max\": 16,\n          \"default\": 6",
        "\"max\": 16,\n          \"default\": 99",
    );
    let bad_range = dir.join("d_range.json");
    std::fs::write(&bad_range, bad_range_text).unwrap();
    let err = validate_plugin_file(&bad_range).unwrap_err();
    assert!(err.contains("outside"), "{err}");
    // Loading a directory with bad files reports them and keeps the good plugin.
    let reg = PluginRegistry::load_dir(&dir);
    assert!(reg.issues.len() >= 3, "{:?}", reg.issues);
    assert!(reg.plugins.is_empty());
    // Copy good file into the bad dir: bad files are skipped and good plugin still loads.
    std::fs::copy(path, dir.join("z_good.json")).unwrap();
    let reg = PluginRegistry::load_dir(&dir);
    assert_eq!(reg.plugins.len(), 1);
    assert_eq!(reg.issues.len(), 4);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn plugin_node_renders_same_map_twice_byte_identically() {
    let plugin_path = std::path::Path::new("../../plugins");
    let reg = set_active_registry(PluginRegistry::load_dir(plugin_path));
    let mut p = Project::empty("Plugin Checker");
    p.resolution = 64;
    p.seed = 12;
    p.add_node(
        Node::new("checker", "plugin_checker_tile")
            .with_param("cells", 5)
            .with_param("gap", 0.08),
    );
    p.add_node(Node::new("rough", "uniform").with_param("value", 0.65));
    p.add_node(Node::new("metal", "uniform").with_param("value", 0.0));
    p.add_node(Node::new("ao", "uniform").with_param("value", 1.0));
    p.add_node(Node::new("material", "material"));
    p.connect("checker", "height", "material", "height");
    p.connect("checker", "height", "material", "base_color");
    p.connect("rough", "out", "material", "roughness");
    p.connect("metal", "out", "material", "metallic");
    p.connect("ao", "out", "material", "ao");
    p.validate_strict().unwrap();
    let expanded = expand_plugins(&p, &reg).unwrap();
    assert!(expanded
        .nodes
        .iter()
        .all(|n| n.node_type != "plugin_checker_tile"));
    let a = evaluate(&p, Some(64)).unwrap();
    let b = evaluate(&p, Some(64)).unwrap();
    for key in [
        "basecolor",
        "height",
        "normal",
        "roughness",
        "metallic",
        "ao",
        "orm",
    ] {
        assert_eq!(
            a.material.map(key).unwrap().to_rgba(),
            b.material.map(key).unwrap().to_rgba(),
            "plugin render {key}"
        );
    }
    // Changing a plugin parameter changes the output, proving the expression is wired to params.
    let mut p2 = p.clone();
    p2.nodes
        .iter_mut()
        .find(|n| n.id == "checker")
        .unwrap()
        .params
        .insert("cells".into(), serde_json::json!(9));
    let c = evaluate(&p2, Some(64)).unwrap();
    assert_ne!(a.material.height.to_rgba(), c.material.height.to_rgba());
    // Unknown plugin parameter is rejected.
    let mut bad = p.clone();
    bad.nodes
        .iter_mut()
        .find(|n| n.id == "checker")
        .unwrap()
        .params
        .insert("nope".into(), serde_json::json!(1));
    assert!(bad
        .validate()
        .iter()
        .any(|e| e.message.contains("unknown parameter 'nope'")));
    let _ = reg;
}

#[test]
fn terrain_preset_uses_group_twice_and_evaluates() {
    let p = glaze_core::presets::load_preset("terrain_material").unwrap();
    assert_eq!(p.version, 3);
    let group_nodes: Vec<_> = p.nodes.iter().filter(|n| n.node_type == "group").collect();
    assert_eq!(group_nodes.len(), 2);
    assert!(p.groups.iter().any(|g| g.id == "stone_base"));
    assert!(p.validate().is_empty(), "{:?}", p.validate());
    let ev = evaluate(&p, Some(64)).unwrap();
    assert_eq!(ev.material.height.width, 64);
    let flat = expand_groups(&p).unwrap();
    assert!(flat.nodes.iter().all(|n| n.node_type != "group"));
    let ev2 = evaluate(&flat, Some(64)).unwrap();
    assert_eq!(
        ev.material.base_color.to_rgba(),
        ev2.material.base_color.to_rgba()
    );
    assert_eq!(glaze_core::presets::PRESETS.len(), 26);
}

#[test]
fn v050_render_and_export_hashes_are_unchanged() {
    use glaze_core::export::{export_map_set, fnv1a64, NormalConvention};
    use glaze_core::interchange::{
        export_target, ColorSpaceMode, ExportRequest, ExportTarget, ImageFormat,
    };
    use glaze_core::presets::load_preset;

    // Render hashes recorded from the v0.5.0 binary (and identical to v0.4.0):
    // glaze render <preset> --size 64 --no-previews -> concatenated 8-bit PNG maps.
    let render_cases: [(&str, &str); 2] = [
        ("brick_wall", "b5f8dba36f0c5a04"),
        ("painted_metal", "ff2b714032fb6cdc"),
    ];
    for (preset, expected) in render_cases {
        let project = load_preset(preset).unwrap();
        let ev = evaluate(&project, Some(64)).unwrap();
        let dir = std::env::temp_dir().join(format!(
            "glaze-v060-stable-render-{}-{}",
            preset,
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        export_map_set(
            &ev.material,
            preset,
            project.seed,
            &dir,
            8,
            NormalConvention::OpenGl,
        )
        .unwrap();
        let mut all = Vec::new();
        for name in [
            "basecolor",
            "height",
            "normal",
            "roughness",
            "metallic",
            "ao",
            "orm",
        ] {
            all.extend(std::fs::read(dir.join(format!("{name}.png"))).unwrap());
        }
        let got = format!("{:016x}", fnv1a64(&all));
        assert_eq!(got, expected, "v0.5.0 render output changed for {preset}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    // Export hashes recorded from the v0.5.0 binary:
    // glaze export engine_trim --size 64 --target gltf --format png16 --material
    // Every PNG map is byte-identical; the glTF/manifest text differs only in the
    // generator version string. Normalise the current generator string back to the
    // v0.6.0 baseline ("glaze 0.6.0") before hashing.
    let project = load_preset("engine_trim").unwrap();
    let ev = evaluate(&project, Some(64)).unwrap();
    let dir = std::env::temp_dir().join(format!("glaze-v060-stable-export-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let keys = [
        "basecolor",
        "height",
        "normal",
        "roughness",
        "metallic",
        "ao",
        "orm",
    ];
    let req = ExportRequest {
        target: ExportTarget::Gltf,
        format: ImageFormat::Png16,
        color_space: ColorSpaceMode::Auto,
        normal_convention: NormalConvention::OpenGl,
        selected: &keys,
        material: true,
        glb: false,
    };
    export_target(&ev.material, &project.name, project.seed, &dir, &req).unwrap();
    let mut pngs: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("png"))
        .collect();
    pngs.sort();
    assert_eq!(pngs.len(), 7);
    let mut all = Vec::new();
    for p in &pngs {
        all.extend(std::fs::read(p).unwrap());
    }
    assert_eq!(
        format!("{:016x}", fnv1a64(&all)),
        "4a9d14cd90635fd2",
        "v0.5.0 engine_trim glTF png16 map images changed"
    );
    let mut text = Vec::new();
    for name in ["Engine_Trim.gltf", "manifest.json"] {
        text.extend(std::fs::read(dir.join(name)).unwrap());
    }
    let normalized = String::from_utf8(text).unwrap().replace(
        &format!("glaze {}", env!("CARGO_PKG_VERSION")),
        "glaze 0.6.0",
    );
    assert_eq!(
        format!("{:016x}", fnv1a64(normalized.as_bytes())),
        "5f62929031274ddb",
        "v0.5.0 engine_trim glTF/manifest text changed beyond the generator version"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ungroup_terrain_group_avoids_top_level_id_collisions() {
    let mut p = glaze_core::presets::load_preset("terrain_material").unwrap();
    let added = ungroup(&mut p, "lower_stone").unwrap();
    assert!(added.len() >= 6);
    assert!(p.node("lower_stone").is_none());
    assert!(p.node("upper_stone").is_some());
    assert!(p.groups.iter().any(|g| g.id == "stone_base"));
    assert!(p.validate().is_empty(), "{:?}", p.validate());
    let ev = evaluate(&p, Some(64));
    assert!(ev.is_ok(), "{:?}", ev.err());
}
