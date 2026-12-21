//! Displaced mesh export: OBJ + MTL and glTF 2.0 with the Glaze material maps.
//!
//! Geometry comes from the same tessellated and displaced mesh builder as the 3D
//! preview (`build_upright_mesh`), without the preview camera rotation, so the
//! exported mesh is upright and ready for another tool. The height channel is
//! sampled on the CPU, the vertices are displaced along their base normals and
//! normals are recomputed from the displaced triangles. OBJ/MTL and glTF both
//! reference PNG textures written next to the mesh: base colour (sRGB), tangent
//! normal map and packed ORM (R=AO, G=roughness, B=metallic).

use crate::p3d::{build_upright_mesh, Preview3dSettings};
use glaze_core::error::{GlazeError, Result};
use glaze_core::eval::MaterialMaps;
use glaze_core::export::{encode_png, write_bytes, NormalConvention};
use glaze_core::image::Image;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Heightfield mesh in model space.
#[derive(Debug, Clone, PartialEq)]
pub struct MeshData {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub tangents: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
}

/// Result of exporting a displaced mesh.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MeshExportReport {
    pub format: String,
    pub mesh: String,
    pub vertices: usize,
    pub triangles: usize,
    pub displaced: bool,
    pub files: Vec<String>,
    pub notes: String,
}

fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('_') {
            out.push('_');
        }
    }
    let out = out.trim_matches('_').to_string();
    if out.is_empty() {
        "Glaze_Mesh".to_string()
    } else {
        out
    }
}

fn clamp_settings(mut settings: Preview3dSettings) -> Preview3dSettings {
    settings.displacement_strength = settings.displacement_strength.clamp(0.0, 2.0);
    settings.displacement_midlevel = settings.displacement_midlevel.clamp(0.0, 1.0);
    settings.mesh_density = settings.mesh_density.clamp(8, 160);
    settings
}

/// Build the displaced mesh on the CPU for the chosen mesh, density, displacement
/// strength and midlevel. The plane lies in XY facing +Z, the sphere and cube are
/// centred at the origin. UVs cover 0..2 like the preview (wrapped repeat).
pub fn build_displaced_mesh(maps: &MaterialMaps, settings: Preview3dSettings) -> Result<MeshData> {
    let settings = clamp_settings(settings);
    if maps.height.width == 0 || maps.height.height == 0 {
        return Err(GlazeError::render(
            "height map is empty; cannot build a mesh",
        ));
    }
    let (vertices, indices) = build_upright_mesh(maps, settings);
    if vertices.is_empty() || indices.is_empty() {
        return Err(GlazeError::render("mesh builder produced no geometry"));
    }
    let mut data = MeshData {
        positions: Vec::with_capacity(vertices.len()),
        normals: Vec::with_capacity(vertices.len()),
        tangents: Vec::with_capacity(vertices.len()),
        uvs: Vec::with_capacity(vertices.len()),
        indices,
    };
    for v in vertices {
        data.positions.push(v.pos);
        data.normals.push(v.normal);
        data.tangents.push(v.tangent);
        data.uvs.push(v.uv);
    }
    Ok(data)
}

fn normal_image(maps: &MaterialMaps, convention: NormalConvention) -> Image {
    let mut img = maps.normal.to_rgba();
    if convention == NormalConvention::DirectX {
        for px in img.rgba_data_mut() {
            px[1] = 1.0 - px[1];
        }
    }
    img
}

fn write_textures(
    maps: &MaterialMaps,
    convention: NormalConvention,
    out_dir: &Path,
) -> Result<[String; 3]> {
    let base_name = "basecolor.png".to_string();
    let normal_name = "normal.png".to_string();
    let orm_name = "orm.png".to_string();
    let base = encode_png(&maps.base_color, 8, true)?;
    let normal = encode_png(&normal_image(maps, convention), 8, false)?;
    let orm = encode_png(&maps.orm, 8, false)?;
    write_bytes(&out_dir.join(&base_name), &base)?;
    write_bytes(&out_dir.join(&normal_name), &normal)?;
    write_bytes(&out_dir.join(&orm_name), &orm)?;
    Ok([base_name, normal_name, orm_name])
}

fn scene_bounds(positions: &[[f32; 3]]) -> ([f32; 3], [f32; 3]) {
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    for p in positions {
        for i in 0..3 {
            min[i] = min[i].min(p[i]);
            max[i] = max[i].max(p[i]);
        }
    }
    (min, max)
}

/// Export the displaced mesh as Wavefront OBJ with an MTL material and PNG maps.
pub fn export_mesh_obj(
    maps: &MaterialMaps,
    convention: NormalConvention,
    settings: Preview3dSettings,
    out_dir: &Path,
    name: &str,
) -> Result<MeshExportReport> {
    std::fs::create_dir_all(out_dir)
        .map_err(|e| GlazeError::io(format!("cannot create '{}': {e}", out_dir.display())))?;
    let settings = clamp_settings(settings);
    let data = build_displaced_mesh(maps, settings)?;
    let slug = slug(name);
    let obj_name = format!("{slug}.obj");
    let mtl_name = format!("{slug}.mtl");
    let [base_name, normal_name, orm_name] = write_textures(maps, convention, out_dir)?;

    let mut obj = String::new();
    obj.push_str("# Glaze v1.7.0 displaced mesh export\n");
    obj.push_str(&format!("mtllib {mtl_name}\n"));
    obj.push_str(&format!("o {slug}\n"));
    for p in &data.positions {
        obj.push_str(&format!("v {:.6} {:.6} {:.6}\n", p[0], p[1], p[2]));
    }
    for uv in &data.uvs {
        obj.push_str(&format!("vt {:.6} {:.6}\n", uv[0], uv[1]));
    }
    for n in &data.normals {
        obj.push_str(&format!("vn {:.6} {:.6} {:.6}\n", n[0], n[1], n[2]));
    }
    obj.push_str("s 1\n");
    obj.push_str("usemtl glaze_material\n");
    for tri in data.indices.as_chunks::<3>().0 {
        let a = tri[0] as usize + 1;
        let b = tri[1] as usize + 1;
        let c = tri[2] as usize + 1;
        obj.push_str(&format!("f {a}/{a}/{a} {b}/{b}/{b} {c}/{c}/{c}\n"));
    }
    write_bytes(&out_dir.join(&obj_name), obj.as_bytes())?;

    let mut mtl = String::new();
    mtl.push_str("# Glaze material for OBJ\n");
    mtl.push_str("newmtl glaze_material\n");
    mtl.push_str("Ka 0.000 0.000 0.000\n");
    mtl.push_str("Kd 1.000 1.000 1.000\n");
    mtl.push_str("Ks 0.500 0.500 0.500\n");
    mtl.push_str("Ns 96.0\n");
    mtl.push_str("d 1.0\n");
    mtl.push_str("illum 2\n");
    mtl.push_str(&format!("map_Kd {base_name}\n"));
    mtl.push_str(&format!("norm {normal_name}\n"));
    mtl.push_str(&format!("map_Bump -bm 1.0 {normal_name}\n"));
    mtl.push_str(&format!(
        "# Packed ORM (R=AO, G=roughness, B=metallic): {orm_name}\n"
    ));
    write_bytes(&out_dir.join(&mtl_name), mtl.as_bytes())?;

    let notes = format!(
        "OBJ/MTL with {} normal map; basecolor.png (sRGB), normal.png, orm.png (R=AO, G=roughness, B=metallic) written next to the mesh. Geometry is upright model space; plane lies in XY facing +Z. UVs cover 0..2 (repeat).",
        match convention {
            NormalConvention::OpenGl => "OpenGL",
            NormalConvention::DirectX => "DirectX",
        }
    );
    let files = vec![obj_name.clone(), mtl_name, base_name, normal_name, orm_name];
    Ok(MeshExportReport {
        format: "obj".to_string(),
        mesh: slug,
        vertices: data.positions.len(),
        triangles: data.indices.len() / 3,
        displaced: settings.displacement_strength > 0.0,
        files,
        notes,
    })
}

fn pad4(buf: &mut Vec<u8>) {
    while !buf.len().is_multiple_of(4) {
        buf.push(0);
    }
}

fn push_view(
    buf: &mut Vec<u8>,
    views: &mut Vec<serde_json::Value>,
    bytes: &[u8],
    target: Option<u32>,
) -> usize {
    pad4(buf);
    let offset = buf.len();
    buf.extend_from_slice(bytes);
    let mut view = serde_json::json!({
        "buffer": 0,
        "byteOffset": offset,
        "byteLength": bytes.len(),
    });
    if let Some(target) = target {
        view["target"] = serde_json::json!(target);
    }
    views.push(view);
    offset
}

/// Export the displaced mesh as glTF 2.0 (`.gltf` + `.bin` + PNG maps) with a
/// metallic-roughness material. glTF requires OpenGL normals, so a DirectX request
/// is converted to OpenGL for the image and noted in the report.
pub fn export_mesh_gltf(
    maps: &MaterialMaps,
    convention: NormalConvention,
    settings: Preview3dSettings,
    out_dir: &Path,
    name: &str,
) -> Result<MeshExportReport> {
    std::fs::create_dir_all(out_dir)
        .map_err(|e| GlazeError::io(format!("cannot create '{}': {e}", out_dir.display())))?;
    let settings = clamp_settings(settings);
    let data = build_displaced_mesh(maps, settings)?;
    let slug = slug(name);
    let gltf_name = format!("{slug}.gltf");
    let bin_name = format!("{slug}.bin");
    // glTF normal maps are OpenGL by specification; convert DirectX input.
    let gltf_convention = NormalConvention::OpenGl;
    let [base_name, normal_name, orm_name] = write_textures(maps, gltf_convention, out_dir)?;

    let mut bin: Vec<u8> = Vec::new();
    let mut views: Vec<serde_json::Value> = Vec::new();
    let mut index_bytes = Vec::with_capacity(data.indices.len() * 4);
    for i in &data.indices {
        index_bytes.extend_from_slice(&i.to_le_bytes());
    }
    let idx_view = views.len();
    let _ = push_view(&mut bin, &mut views, &index_bytes, Some(34963));
    let mut pos_bytes = Vec::with_capacity(data.positions.len() * 12);
    for p in &data.positions {
        for f in p {
            pos_bytes.extend_from_slice(&f.to_le_bytes());
        }
    }
    let pos_view = views.len();
    let _ = push_view(&mut bin, &mut views, &pos_bytes, Some(34962));
    let mut norm_bytes = Vec::with_capacity(data.normals.len() * 12);
    for n in &data.normals {
        for f in n {
            norm_bytes.extend_from_slice(&f.to_le_bytes());
        }
    }
    let norm_view = views.len();
    let _ = push_view(&mut bin, &mut views, &norm_bytes, Some(34962));
    let mut uv_bytes = Vec::with_capacity(data.uvs.len() * 8);
    for uv in &data.uvs {
        for f in uv {
            uv_bytes.extend_from_slice(&f.to_le_bytes());
        }
    }
    let uv_view = views.len();
    let _ = push_view(&mut bin, &mut views, &uv_bytes, Some(34962));
    pad4(&mut bin);
    write_bytes(&out_dir.join(&bin_name), &bin)?;

    let (min, max) = scene_bounds(&data.positions);
    let vertex_count = data.positions.len();
    let accessors = serde_json::json!([
        {
            "bufferView": idx_view,
            "componentType": 5125,
            "count": data.indices.len(),
            "type": "SCALAR"
        },
        {
            "bufferView": pos_view,
            "byteOffset": 0,
            "componentType": 5126,
            "count": vertex_count,
            "type": "VEC3",
            "min": min,
            "max": max
        },
        {
            "bufferView": norm_view,
            "byteOffset": 0,
            "componentType": 5126,
            "count": vertex_count,
            "type": "VEC3"
        },
        {
            "bufferView": uv_view,
            "byteOffset": 0,
            "componentType": 5126,
            "count": vertex_count,
            "type": "VEC2"
        }
    ]);
    let gltf = serde_json::json!({
        "asset": {
            "version": "2.0",
            "generator": format!("Glaze v{}", glaze_core::VERSION)
        },
        "scene": 0,
        "scenes": [{ "name": slug, "nodes": [0] }],
        "nodes": [{ "name": slug, "mesh": 0 }],
        "meshes": [{
            "name": slug,
            "primitives": [{
                "attributes": {
                    "POSITION": 1,
                    "NORMAL": 2,
                    "TEXCOORD_0": 3
                },
                "indices": 0,
                "material": 0,
                "mode": 4
            }]
        }],
        "materials": [{
            "name": "Glaze material",
            "pbrMetallicRoughness": {
                "baseColorTexture": { "index": 0 },
                "metallicRoughnessTexture": { "index": 2 },
                "metallicFactor": 1.0,
                "roughnessFactor": 1.0
            },
            "normalTexture": { "index": 1, "scale": 1.0 },
            "occlusionTexture": { "index": 2, "strength": 1.0 },
            "alphaMode": "OPAQUE",
            "doubleSided": true
        }],
        "textures": [
            { "source": 0, "sampler": 0 },
            { "source": 1, "sampler": 0 },
            { "source": 2, "sampler": 0 }
        ],
        "images": [
            { "uri": base_name, "mimeType": "image/png", "name": "basecolor" },
            { "uri": normal_name, "mimeType": "image/png", "name": "normal" },
            { "uri": orm_name, "mimeType": "image/png", "name": "orm" }
        ],
        "samplers": [{
            "magFilter": 9729,
            "minFilter": 9987,
            "wrapS": 10497,
            "wrapT": 10497
        }],
        "buffers": [{ "uri": bin_name, "byteLength": bin.len() }],
        "bufferViews": views,
        "accessors": accessors
    });
    let text = serde_json::to_string_pretty(&gltf)
        .map_err(|e| GlazeError::render(format!("cannot serialize glTF: {e}")))?;
    write_bytes(&out_dir.join(&gltf_name), format!("{text}\n").as_bytes())?;

    let mut notes = String::from(
        "glTF 2.0 with embedded PBR material: baseColorTexture (sRGB), normalTexture (OpenGL), metallicRoughnessTexture and occlusionTexture share orm.png (R=AO, G=roughness, B=metallic). Geometry is upright model space; plane lies in XY facing +Z. UVs cover 0..2 (repeat).",
    );
    if convention == NormalConvention::DirectX {
        notes.push_str(" DirectX normals were converted to OpenGL for glTF.");
    }
    let files = vec![gltf_name, bin_name, base_name, normal_name, orm_name];
    Ok(MeshExportReport {
        format: "gltf".to_string(),
        mesh: slug,
        vertices: data.positions.len(),
        triangles: data.indices.len() / 3,
        displaced: settings.displacement_strength > 0.0,
        files,
        notes,
    })
}
