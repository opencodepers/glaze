//! v2.8.0 core checks: row-streamed map output, on-disk image decode cache,
//! cross-platform peak RSS and streamed packed-map byte identity.

use glaze_core::channel_pack::encode_channel_pack_png;
use glaze_core::eval::{
    evaluate_streamed_maps, evaluate_with_threads, process_peak_rss_kb, CHANNEL_NAMES,
};
use glaze_core::export::{
    export_map_set, export_streamed_map_set, write_streamed_packed_png, NormalConvention,
};
use glaze_core::graph::load_validated;
use glaze_core::image_cache::{
    clear_image_cache_for, image_cache_info_for, load_cached_image, sha256_file_hex,
    store_cached_image, ImageCacheConfig, Sha256,
};
use glaze_core::image_input::{load_image_file, LoadedImage};
use glaze_core::presets::load_preset;
use std::path::{Path, PathBuf};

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

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "glaze-v280-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn sha256_matches_fips_vectors_and_file_hash() {
    let mut h = Sha256::new();
    h.update(b"abc");
    assert_eq!(
        h.finalize_hex(),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    let mut h = Sha256::new();
    h.update(b"a");
    h.update(b"bc");
    assert_eq!(
        h.finalize_hex(),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    let long = vec![b'x'; 1_000_000];
    let mut h = Sha256::new();
    h.update(&long);
    assert_eq!(
        h.finalize_hex(),
        "1b977e9f84f1b26b6ed7f68b0498faee2385ea4125bd29adce4a7d9106ba3134"
    );
    let file = temp_dir("sha").join("data.bin");
    std::fs::write(&file, b"abc").unwrap();
    assert_eq!(
        sha256_file_hex(&file).unwrap(),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn streamed_plan_matches_standard_bytes_for_presets_and_conventions() {
    let dir = temp_dir("bytes");
    for (id, bit_depth, convention) in [
        ("painted_metal", 8, NormalConvention::OpenGl),
        ("laminated_floor", 8, NormalConvention::OpenGl),
        ("brick_wall", 8, NormalConvention::OpenGl),
        ("brick_wall", 16, NormalConvention::DirectX),
    ] {
        let project = load_preset(id).unwrap();
        let full = evaluate_with_threads(&project, Some(256), 2).unwrap();
        let a_dir = dir.join(format!("{id}-{bit_depth}-{}-a", convention.as_str()));
        let b_dir = dir.join(format!("{id}-{bit_depth}-{}-b", convention.as_str()));
        export_map_set(
            &full.material,
            id,
            project.seed,
            &a_dir,
            bit_depth,
            convention,
        )
        .unwrap();
        let streamed = evaluate_streamed_maps(&project, Some(256)).unwrap();
        assert!(streamed.memory.streamed_maps);
        assert!(streamed.memory.streaming);
        assert!(streamed.memory.tiled_output);
        assert_eq!(streamed.memory.material_map_bytes, 0);
        assert_eq!(streamed.memory.outputs_retained, 0);
        assert_eq!(streamed.channels.len(), CHANNEL_NAMES.len());
        assert!(streamed.maps.is_row_streamed());
        export_streamed_map_set(
            &streamed.maps,
            id,
            project.seed,
            &b_dir,
            bit_depth,
            convention,
        )
        .unwrap();
        for name in MAP_FILES.iter().chain(["manifest.json"].iter()) {
            let a = std::fs::read(a_dir.join(name)).unwrap();
            let b = std::fs::read(b_dir.join(name)).unwrap();
            assert_eq!(a, b, "{id} {bit_depth}-bit {} {name} bytes differ", convention.as_str());
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn streamed_channel_pack_matches_legacy_png_bytes() {
    let dir = temp_dir("pack");
    let project_path = root().join("examples/materials/v250_channel_pack.glaze");
    for bit_depth in [8u8, 16u8] {
        let mut project = load_validated(&project_path).unwrap();
        let pack = project.channel_pack.as_mut().unwrap();
        pack.bit_depth = bit_depth;
        let full = evaluate_with_threads(&project, Some(96), 2).unwrap();
        let pack = project.channel_pack.as_ref().unwrap();
        let legacy = encode_channel_pack_png(full.material.packed.as_ref().unwrap(), pack.bit_depth)
            .unwrap();
        let streamed = evaluate_streamed_maps(&project, Some(96)).unwrap();
        let path = dir.join(format!("packed-{bit_depth}.png"));
        write_streamed_packed_png(&path, &streamed.maps).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(bytes, legacy, "packed {bit_depth}-bit PNG bytes differ");
        assert_eq!(glaze_core::export::encode_png(full.material.packed.as_ref().unwrap(), pack.bit_depth, false).unwrap().len() > 0, true);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn image_disk_cache_roundtrip_cap_corruption_and_clear() {
    let dir = temp_dir("cache");
    let source = root().join("examples/renders/brick_wall/metallic.png");
    let loaded = load_image_file(&source).unwrap();
    let config = ImageCacheConfig {
        dir: dir.join("image-cache"),
        max_bytes: 64 * 1024 * 1024,
    };
    let hash = sha256_file_hex(&source).unwrap();
    assert!(load_cached_image(&hash, &config).is_none());
    assert!(store_cached_image(&hash, &loaded, &config).unwrap());
    let cached = load_cached_image(&hash, &config).expect("cache hit");
    assert_eq!(cached.width, loaded.width);
    assert_eq!(cached.height, loaded.height);
    assert_eq!(cached.format, loaded.format);
    assert_eq!(cached.bit_depth, loaded.bit_depth);
    assert_eq!(cached.channels, loaded.channels);
    assert_eq!(cached.image.rgba_data(), loaded.image.rgba_data());
    let info = image_cache_info_for(&config);
    assert_eq!(info.files, 1);
    assert!(info.bytes > 0);
    assert_eq!(info.max_mb, 64);

    // Content-hash key: different content gets a different key and no hit.
    let other = root().join("examples/renders/brick_wall/height.png");
    let other_hash = sha256_file_hex(&other).unwrap();
    assert_ne!(hash, other_hash);
    assert!(load_cached_image(&other_hash, &config).is_none());

    // Corrupt entry is rejected and removed.
    let entry = config.dir.join(format!("{hash}.gzc"));
    let mut bytes = std::fs::read(&entry).unwrap();
    let mid = bytes.len() / 2;
    bytes[mid] ^= 0xff;
    std::fs::write(&entry, &bytes).unwrap();
    if load_cached_image(&hash, &config).is_some() {
        // A flip in the pixel payload might still be valid finite data; corrupt the magic or size.
        bytes[0] = b'X';
        std::fs::write(&entry, &bytes).unwrap();
        assert!(load_cached_image(&hash, &config).is_none());
    }
    assert!(!entry.exists(), "corrupt entry must be removed");

    // Size cap: storing a larger image evicts older entries so total bytes stay under the cap.
    let small = LoadedImage {
        image: glaze_core::image::Image::new_rgba(4, 4, [0.5, 0.25, 0.125, 1.0]),
        width: 4,
        height: 4,
        format: "png".to_string(),
        bit_depth: 8,
        sample_type: "uint".to_string(),
        channels: 3,
        has_alpha: false,
    };
    let cap_config = ImageCacheConfig {
        dir: dir.join("cap-cache"),
        max_bytes: 600,
    };
    let key_a = "a".repeat(64);
    let key_b = "b".repeat(64);
    let key_c = "c".repeat(64);
    assert!(store_cached_image(&key_a, &small, &cap_config).unwrap());
    std::thread::sleep(std::time::Duration::from_millis(15));
    assert!(store_cached_image(&key_b, &small, &cap_config).unwrap());
    std::thread::sleep(std::time::Duration::from_millis(15));
    assert!(store_cached_image(&key_c, &small, &cap_config).unwrap());
    let info = image_cache_info_for(&cap_config);
    assert!(info.bytes <= cap_config.max_bytes, "cache over cap: {info:?}");
    assert!(info.files < 3, "oldest entry should be evicted: {info:?}");
    assert!(load_cached_image(&key_c, &cap_config).is_some());

    // Disabled cache does no writes or reads.
    let off = ImageCacheConfig {
        dir: dir.join("off-cache"),
        max_bytes: 0,
    };
    assert!(!store_cached_image(&key_a, &small, &off).unwrap());
    assert!(load_cached_image(&key_a, &off).is_none());

    // Clear removes entries and reports the removed size.
    assert!(store_cached_image(&key_a, &small, &config).unwrap());
    let cleared = clear_image_cache_for(&config).unwrap();
    assert!(cleared.files_removed >= 1);
    assert!(cleared.bytes_removed > 0);
    let info = image_cache_info_for(&config);
    assert_eq!(info.files, 0);
    assert_eq!(info.bytes, 0);
    assert!(clear_image_cache_for(&config).unwrap().files_removed == 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn peak_rss_is_reported_on_supported_platforms() {
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    {
        let kb = process_peak_rss_kb().expect("peak RSS must be reported on Linux, macOS and Windows");
        assert!(kb > 0, "peak RSS must be a real high-water value");
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        let _ = process_peak_rss_kb();
    }
}
