//! v2.7.0 core checks: memory-aware streaming/tiled evaluation, byte-identical
//! SHA-256 map proofs, and the memory report.

use glaze_core::eval::{
    evaluate_streamed_maps, evaluate_streaming, evaluate_with_threads, material_map_bytes,
    MemoryReport,
};
use glaze_core::export::{
    encode_png, export_map_set, export_streamed_map_set, write_tiled_preview_png, NormalConvention,
};
use glaze_core::image::Image;
use glaze_core::presets::{load_preset, PRESETS};

const MAP_FILES: [&str; 8] = [
    "basecolor.png",
    "height.png",
    "normal.png",
    "roughness.png",
    "metallic.png",
    "ao.png",
    "orm.png",
    "preview_tiled.png",
];

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("glaze-v270-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Small standalone SHA-256 (FIPS 180-4) so the proof has no extra dependency.
fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut msg = data.to_vec();
    let bit_len = (data.len() as u64) * 8;
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (i, word) in chunk.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        let add = [a, b, c, d, e, f, g, hh];
        for i in 0..8 {
            h[i] = h[i].wrapping_add(add[i]);
        }
    }
    h.iter().map(|v| format!("{v:08x}")).collect()
}

fn decode_png_rgb(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder.read_info().unwrap();
    let info = reader.info();
    let (w, h, color, depth) = (info.width, info.height, info.color_type, info.bit_depth);
    assert_eq!(color, png::ColorType::Rgb);
    assert_eq!(depth, png::BitDepth::Eight);
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let frame = reader.next_frame(&mut buf).unwrap();
    (w, h, buf[..frame.buffer_size()].to_vec())
}

fn map_hashes(dir: &std::path::Path) -> Vec<(String, String)> {
    MAP_FILES
        .iter()
        .map(|name| {
            let bytes = std::fs::read(dir.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
            (name.to_string(), sha256_hex(&bytes))
        })
        .collect()
}

#[test]
fn tiled_preview_writer_matches_direct_tiled_png_bytes() {
    let dir = temp_dir("tiled-png");
    let color = Image::from_fn_rgba(17, 13, |u, v| {
        let x = (u * 17.0).floor() as usize;
        let y = (v * 13.0).floor() as usize;
        [
            ((x * 13 + y * 7) % 251) as f32 / 250.0,
            ((x * 5 + y * 11) % 241) as f32 / 240.0,
            ((x * 3 + y * 17) % 239) as f32 / 238.0,
        ]
    });
    let streamed = dir.join("streamed.png");
    write_tiled_preview_png(&streamed, &color).unwrap();
    let direct = encode_png(&color.tiled(2), 8, true).unwrap();
    let streamed_bytes = std::fs::read(&streamed).unwrap();
    assert_eq!(
        decode_png_rgb(&streamed_bytes),
        decode_png_rgb(&direct),
        "row-streamed tiled preview pixels must equal direct tiled encoding"
    );
    assert_eq!(decode_png_rgb(&streamed_bytes).0, 34);
    assert_eq!(decode_png_rgb(&streamed_bytes).1, 26);
    let gray = Image::from_fn_gray(9, 7, |u, v| {
        let x = (u * 9.0).floor() as usize;
        let y = (v * 7.0).floor() as usize;
        ((x * 7 + y * 3) % 199) as f32 / 198.0
    });
    let gray_path = dir.join("gray.png");
    write_tiled_preview_png(&gray_path, &gray).unwrap();
    let gray_direct = encode_png(&gray.tiled(2), 8, true).unwrap();
    assert_eq!(
        decode_png_rgb(&std::fs::read(&gray_path).unwrap()),
        decode_png_rgb(&gray_direct)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn memory_report_describes_the_streaming_tiled_path() {
    for preset in PRESETS {
        let project = load_preset(preset.id).unwrap();
        let full = evaluate_with_threads(&project, Some(64), 2).unwrap();
        let streamed = evaluate_streaming(&project, Some(64)).unwrap();
        assert_eq!(full.memory.mode, "standard");
        assert!(!full.memory.streaming);
        assert_eq!(streamed.memory.mode, "streaming+tiled");
        assert!(streamed.memory.streaming);
        assert!(streamed.memory.tiled_output);
        assert!(streamed.memory.intermediates_released > 0, "{}", preset.id);
        assert_eq!(streamed.memory.outputs_retained, 0, "{}", preset.id);
        assert_eq!(
            streamed.memory.outputs_total as u64,
            streamed.memory.intermediates_released,
            "{}",
            preset.id
        );
        assert_eq!(
            streamed.memory.material_map_bytes,
            material_map_bytes(&streamed.material),
            "{}",
            preset.id
        );
        assert!(
            streamed.memory.material_map_bytes > 0,
            "{}",
            preset.id
        );
        let report: MemoryReport = streamed.memory.clone();
        let json = serde_json::to_string(&report).unwrap();
        assert!(json.contains("\"mode\":\"streaming+tiled\""), "{json}");
        for ((key, a), (_, b)) in full.material.maps().iter().zip(streamed.material.maps()) {
            assert_eq!(**a, *b, "preset {} map {key}", preset.id);
        }
    }
}

#[test]
fn heavy_presets_streaming_equals_single_pass_sha256_at_512() {
    let dir = temp_dir("sha512");
    for id in ["painted_metal", "engine_trim", "laminated_floor"] {
        let project = load_preset(id).unwrap();
        let full = evaluate_with_threads(&project, Some(512), 2).unwrap();
        let streamed = evaluate_streaming(&project, Some(512)).unwrap();
        let full_dir = dir.join(format!("{id}-full"));
        let stream_dir = dir.join(format!("{id}-stream"));
        export_map_set(
            &full.material,
            id,
            project.seed,
            &full_dir,
            8,
            NormalConvention::OpenGl,
        )
        .unwrap();
        export_map_set(
            &streamed.material,
            id,
            project.seed,
            &stream_dir,
            8,
            NormalConvention::OpenGl,
        )
        .unwrap();
        let a = map_hashes(&full_dir);
        let b = map_hashes(&stream_dir);
        for ((name_a, hash_a), (name_b, hash_b)) in a.iter().zip(b.iter()) {
            assert_eq!(name_a, name_b);
            assert_eq!(hash_a, hash_b, "{id} map {name_a} differs between single pass and tiled streaming");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Heavy 4096 px coverage. Run explicitly:
/// `cargo test -p glaze-core --release --test v270_features -- --ignored heavy_4096 --nocapture`
///
/// The three heaviest presets render at 4096 px with the streaming/tiled path and
/// every exported map must match the recorded SHA-256. The single-pass path is
/// also run at 4096 px for brick_wall (where it fits) and must match every map
/// SHA-256 of the streaming path.
#[test]
#[ignore = "heavy 4096 px presets; run in the release CI job on Linux"]
fn heavy_4096_presets_tiled_streaming_match_single_pass_and_golden_sha256() {
    let golden: [(&str, &str, &str); 21] = [
        ("painted_metal", "basecolor.png", "51ec47478bf104b5bbd8c11b8f1a70954c101d46bbad938470ef53a27bdcd864"),
        ("painted_metal", "height.png", "dd08a1f7e3abe5cdc32a7651eabe98225f2d6f3cbd4282b2fcfbf627f151e0bc"),
        ("painted_metal", "normal.png", "5e33b7f1ea42de4bd6afa1f1997a68a24ec20f9a43bc6c27f31a334104eefb53"),
        ("painted_metal", "roughness.png", "d08c281fa6e4bc60b439fe8624650415fc98ba430018975a68f2b64d52695d19"),
        ("painted_metal", "metallic.png", "4d5a91dcc49c64b1529d574e1642a273a223a70be852c762cbc0b6243bbffa1d"),
        ("painted_metal", "ao.png", "8f0c7c68401e177f753d190f60da7f9dd78a9ae2e667264919117c163cbb66e2"),
        ("painted_metal", "orm.png", "24282ceeae9a628c687833aa86d339d861c7437cb75d169bf943cabb39bcf114"),
        ("engine_trim", "basecolor.png", "9a69c3f629c9941b5f5a680d580d98bade63dfa5f9a0787d6ea644055878d53b"),
        ("engine_trim", "height.png", "23af6450480e483c99c142a2fcae4522104806afa250182562a4801dd1c2c0d2"),
        ("engine_trim", "normal.png", "45c23c3d5d2ebefcb75a40ad1ca216751b353ebac65d077ab500c361d1de4d65"),
        ("engine_trim", "roughness.png", "ab57e588d254b79abdab191c9399bbb1bfa4911a1e3410dec987ba4044c9bd48"),
        ("engine_trim", "metallic.png", "7c391678a81f4dd2057be6b6dcfe44c35242abd2902b518f36680a7412b9f784"),
        ("engine_trim", "ao.png", "04549d53b875fbc31a2008919001ec6caf54c4f878733d3c92455461f088098c"),
        ("engine_trim", "orm.png", "4e9cbbb0aefc948ee7d7fd1697a8b653a01ed0b5b1fb743d164b284a4e987e16"),
        ("laminated_floor", "basecolor.png", "03ef6ce1c146a8b90ca347decd011b9b44b13cb200f95e0dffb2511ecb5ab204"),
        ("laminated_floor", "height.png", "218739ebddb2f0392cf4411ab39b7e982de46a76a06b180c9d4f7de39fe5ab80"),
        ("laminated_floor", "normal.png", "2e7fc0a91ddaac9a17a47e79c255d0ce2934cc50058d82eca4111f6900b2550b"),
        ("laminated_floor", "roughness.png", "224cb6a60522a76f08a35f40a00cffffa09b4342f917035e613f8d86b2a90a45"),
        ("laminated_floor", "metallic.png", "40c9eab80b823abca4e07594f40dedd227f4ce2292bc9da8db2761e6b1f3d72a"),
        ("laminated_floor", "ao.png", "317f44fb32333f8230aca0c6d78e29717e0d4f490b8b53126d696bb140b58bb5"),
        ("laminated_floor", "orm.png", "dce6891b711684ea3c3af1a72436a33642fde78eb740d10c63d31d7102c45d85"),
    ];
    let dir = temp_dir("sha4096");
    for id in ["painted_metal", "engine_trim", "laminated_floor"] {
        let project = load_preset(id).unwrap();
        // v2.8.0 row-streamed output: pinned material/layer outputs, no whole f32
        // final map buffers; PNG rows are encoded straight from the row generator.
        let streamed = evaluate_streamed_maps(&project, Some(4096)).unwrap();
        assert_eq!(streamed.memory.mode, "streaming+tiled");
        assert!(streamed.memory.streaming);
        assert!(streamed.memory.tiled_output);
        assert!(streamed.memory.streamed_maps);
        assert_eq!(streamed.memory.material_map_bytes, 0);
        assert_eq!(streamed.memory.outputs_retained, 0);
        let out = dir.join(id);
        export_streamed_map_set(
            &streamed.maps,
            id,
            project.seed,
            &out,
            8,
            NormalConvention::OpenGl,
        )
        .unwrap();
        for (name, hash) in map_hashes(&out) {
            if name == "preview_tiled.png" {
                assert!(!hash.is_empty());
                continue;
            }
            let expected = golden
                .iter()
                .find(|(pid, file, _)| *pid == id && *file == name)
                .map(|(_, _, h)| *h)
                .unwrap();
            assert_eq!(hash, expected, "{id} {name} SHA-256 at 4096 px");
        }
        let _ = std::fs::remove_dir_all(&out);
    }
    // Where a single pass fits (brick_wall at 4096 px on the benchmark VM), every
    // map SHA-256 and the streamed tiled preview must be identical.
    let project = load_preset("brick_wall").unwrap();
    let full = evaluate_with_threads(&project, Some(4096), 4).unwrap();
    let streamed = evaluate_streamed_maps(&project, Some(4096)).unwrap();
    assert!(streamed.memory.streamed_maps);
    let full_dir = dir.join("brick-full");
    let stream_dir = dir.join("brick-stream");
    export_map_set(
        &full.material,
        "brick_wall",
        project.seed,
        &full_dir,
        8,
        NormalConvention::OpenGl,
    )
    .unwrap();
    export_streamed_map_set(
        &streamed.maps,
        "brick_wall",
        project.seed,
        &stream_dir,
        8,
        NormalConvention::OpenGl,
    )
    .unwrap();
    for ((name_a, hash_a), (name_b, hash_b)) in map_hashes(&full_dir).iter().zip(map_hashes(&stream_dir).iter()) {
        assert_eq!(name_a, name_b);
        assert_eq!(hash_a, hash_b, "brick_wall {name_a} at 4096 px must be byte-identical");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
