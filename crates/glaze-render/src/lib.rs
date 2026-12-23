#![allow(clippy::result_large_err)]
//! # glaze-render
//!
//! Offscreen wgpu renderer for Glaze lit previews and thumbnails.
//!
//! The preview shader is a compact metallic-roughness PBR shader: GGX specular, a
//! diffuse Lambert term, three directional lights (key, fill, rim) and a procedural
//! studio environment reflection for metals. It samples the same map set that export
//! writes: base colour (sRGB), OpenGL-convention normal (green is flipped when the
//! DirectX convention is requested), roughness, metallic and ambient occlusion.
//! No window or surface is needed; rendering goes to an offscreen texture and is read
//! back as 8-bit sRGB RGBA.
//!
//! On Linux the renderer uses Vulkan. It works on Mesa llvmpipe (software Vulkan) and
//! on hardware Vulkan drivers. macOS uses Metal and Windows uses DX12.

use glaze_core::error::{GlazeError, Result};
use glaze_core::eval::MaterialMaps;
use glaze_core::export::NormalConvention;
use glaze_core::image::Image;
use std::sync::mpsc;

pub mod compute;
pub mod imported;
pub mod mesh;
pub mod p3d;
pub use compute::{
    evaluate_project, gpu_unsupported_reason, shader_source, DeviceEvaluation, EvaluationBackend,
    GPU_MAX_RESOLUTION, GPU_NODE_TYPES,
};
pub use imported::{render_imported_mesh_preview, write_imported_mesh_preview_png};
pub use mesh::{
    build_displaced_mesh, export_mesh_gltf, export_mesh_obj, MeshData, MeshExportReport,
};
pub use p3d::{
    render_mesh_preview, write_mesh_preview_png, Preview3dSettings, PreviewEnvironment, PreviewMesh,
};

const SHADER: &str = r#"
struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> VsOut {
    var positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0)
    );
    let p = positions[idx];
    var out: VsOut;
    out.pos = vec4<f32>(p, 0.0, 1.0);
    // Clip space y points up, texture v points down: flip v so the map is upright.
    out.uv = vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
    return out;
}

@group(0) @binding(0) var samp: sampler;
@group(0) @binding(1) var base_tex: texture_2d<f32>;
@group(0) @binding(2) var normal_tex: texture_2d<f32>;
@group(0) @binding(3) var rough_tex: texture_2d<f32>;
@group(0) @binding(4) var metal_tex: texture_2d<f32>;
@group(0) @binding(5) var ao_tex: texture_2d<f32>;

const PI: f32 = 3.14159265359;
const TILES: f32 = 2.0;

fn distribution_ggx(n_dot_h: f32, roughness: f32) -> f32 {
    let a = roughness * roughness;
    let a2 = a * a;
    let d = n_dot_h * n_dot_h * (a2 - 1.0) + 1.0;
    return a2 / max(PI * d * d, 1e-5);
}

fn geometry_schlick_ggx(n_dot_v: f32, roughness: f32) -> f32 {
    let r = roughness + 1.0;
    let k = (r * r) / 8.0;
    return n_dot_v / max(n_dot_v * (1.0 - k) + k, 1e-5);
}

fn geometry_smith(n_dot_v: f32, n_dot_l: f32, roughness: f32) -> f32 {
    return geometry_schlick_ggx(n_dot_v, roughness) * geometry_schlick_ggx(n_dot_l, roughness);
}

fn fresnel_schlick(cos_theta: f32, f0: vec3<f32>) -> vec3<f32> {
    return f0 + (vec3<f32>(1.0) - f0) * pow(clamp(1.0 - cos_theta, 0.0, 1.0), 5.0);
}

fn direct_light(n: vec3<f32>, v: vec3<f32>, l_in: vec3<f32>, radiance: vec3<f32>, albedo: vec3<f32>, f0: vec3<f32>, roughness: f32, metallic: f32) -> vec3<f32> {
    let l = normalize(l_in);
    let n_dot_l = max(dot(n, l), 0.0);
    if (n_dot_l <= 0.0) {
        return vec3<f32>(0.0);
    }
    let h = normalize(v + l);
    let n_dot_v = max(dot(n, v), 1e-4);
    let n_dot_h = max(dot(n, h), 0.0);
    let h_dot_v = max(dot(h, v), 0.0);
    let ndf = distribution_ggx(n_dot_h, roughness);
    let g = geometry_smith(n_dot_v, n_dot_l, roughness);
    let f = fresnel_schlick(h_dot_v, f0);
    let specular = (ndf * g * f) / max(4.0 * n_dot_v * n_dot_l, 1e-4);
    let kd = (vec3<f32>(1.0) - f) * (1.0 - metallic);
    let diffuse = kd * albedo / PI;
    return (diffuse + specular) * radiance * n_dot_l;
}

fn environment(r: vec3<f32>, roughness: f32) -> vec3<f32> {
    // Simple studio: dark floor, cool softbox sky, warm key highlight and a side strip.
    let horizon = smoothstep(-0.25, 0.65, r.y);
    var env = mix(vec3<f32>(0.035, 0.039, 0.046), vec3<f32>(0.38, 0.40, 0.43), horizon);
    let key = normalize(vec3<f32>(-0.45, 0.70, 0.55));
    env += vec3<f32>(1.45, 1.25, 1.0) * pow(max(dot(r, key), 0.0), 12.0);
    let strip = normalize(vec3<f32>(0.80, 0.15, 0.50));
    env += vec3<f32>(0.56, 0.62, 0.72) * pow(max(dot(r, strip), 0.0), 6.0) * 0.5;
    let sharp = 1.0 - roughness * 0.72;
    return env * mix(0.35, 1.0, sharp);
}

fn aces(x: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let uv = fract(in.uv * TILES);
    let base = textureSample(base_tex, samp, uv).rgb;
    let n_encoded = textureSample(normal_tex, samp, uv).rgb;
    let n = normalize(n_encoded * 2.0 - 1.0);
    let roughness = clamp(textureSample(rough_tex, samp, uv).r, 0.05, 1.0);
    let metallic = clamp(textureSample(metal_tex, samp, uv).r, 0.0, 1.0);
    let ao = clamp(textureSample(ao_tex, samp, uv).r, 0.0, 1.0);

    let albedo = base;
    let f0 = mix(vec3<f32>(0.04), albedo, metallic);
    let v = vec3<f32>(0.0, 0.0, 1.0);

    var color = vec3<f32>(0.0);
    // Key light from the upper left, fill from the lower right, cool rim from the top.
    color += direct_light(n, v, vec3<f32>(-0.55, 0.60, 0.58), vec3<f32>(2.35, 2.15, 1.92), albedo, f0, roughness, metallic);
    color += direct_light(n, v, vec3<f32>(0.65, -0.25, 0.72), vec3<f32>(0.40, 0.50, 0.68), albedo, f0, roughness, metallic);
    color += direct_light(n, v, vec3<f32>(0.15, 0.85, 0.50), vec3<f32>(0.55, 0.58, 0.65), albedo, f0, roughness, metallic);

    // Ambient diffuse (hemisphere) and glossy environment reflection.
    let sky = vec3<f32>(0.13, 0.16, 0.22);
    let ground = vec3<f32>(0.075, 0.068, 0.062);
    let irradiance = mix(ground, sky, n.y * 0.5 + 0.5);
    let r = reflect(-v, n);
    let f_env = fresnel_schlick(max(dot(n, v), 0.0), f0);
    let env = environment(r, roughness);
    let ambient_diffuse = irradiance * albedo * (1.0 - metallic) * 0.9;
    let ambient_specular = env * f_env * mix(0.32, 1.0, metallic) * (1.0 - roughness * 0.35);
    color += (ambient_diffuse + ambient_specular) * ao;

    // Gentle cavity contact shading and a subtle vignette to frame the swatch.
    color *= mix(1.0, ao, 0.30);
    let d = distance(in.uv, vec2<f32>(0.5, 0.5));
    color *= 1.0 - 0.16 * smoothstep(0.35, 0.78, d);

    color = aces(color * 0.95);
    return vec4<f32>(color, 1.0);
}
"#;

/// Information about the wgpu adapter used for a preview.
#[derive(Debug, Clone)]
pub struct RenderInfo {
    pub adapter: String,
    pub backend: String,
    pub device_type: String,
    pub driver: String,
    pub driver_info: String,
}

impl RenderInfo {
    /// Short description for CLI output and performance notes.
    pub fn summary(&self) -> String {
        format!("{} ({}, {})", self.adapter, self.backend, self.device_type)
    }

    /// True when the adapter reports a software rasteriser or CPU device.
    pub fn is_software(&self) -> bool {
        let s = format!(
            "{} {} {} {}",
            self.adapter, self.device_type, self.driver, self.driver_info
        )
        .to_ascii_lowercase();
        s.contains("llvmpipe")
            || s.contains("lavapipe")
            || s.contains("swiftshader")
            || s.contains("software")
            || s.contains("cpu")
            || s.contains("warp")
    }
}

/// Rendered preview pixels plus adapter details.
#[derive(Debug, Clone)]
pub struct Preview {
    /// RGBA image in sRGB-encoded 0..1 floats (alpha 1). `image.color == true`.
    pub image: Image,
    pub info: RenderInfo,
}

/// Render a lit PBR preview from the material maps. `width` and `height` are the output
/// pixel size; the material is shown tiled 2x2 across the frame.
pub fn render_lit_preview(
    maps: &MaterialMaps,
    convention: NormalConvention,
    width: u32,
    height: u32,
) -> Result<Preview> {
    if width == 0 || height == 0 || width > 4096 || height > 4096 {
        return Err(GlazeError::render(format!(
            "preview size {width}x{height} is outside the supported range 1..=4096"
        )));
    }
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::all(),
        ..Default::default()
    });
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: None,
        force_fallback_adapter: false,
    }))
    .ok_or_else(|| {
        GlazeError::render(
            "no wgpu adapter found. On Linux install Vulkan and Mesa (libvulkan1, mesa-vulkan-drivers); on Windows DX12 is required; on macOS Metal is required",
        )
    })?;
    let info_raw = adapter.get_info();
    let info = RenderInfo {
        adapter: info_raw.name.clone(),
        backend: format!("{:?}", info_raw.backend),
        device_type: format!("{:?}", info_raw.device_type),
        driver: info_raw.driver.clone(),
        driver_info: info_raw.driver_info.clone(),
    };
    let limits = wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits());
    let (device, queue) = pollster::block_on(adapter.request_device(
        &wgpu::DeviceDescriptor {
            label: Some("glaze-preview-device"),
            required_features: wgpu::Features::empty(),
            required_limits: limits,
            memory_hints: Default::default(),
        },
        None,
    ))
    .map_err(|e| GlazeError::render(format!("cannot create wgpu device: {e}")))?;

    // Upload the map set. Base colour is sRGB; everything else is linear RGBA8.
    let base = maps.base_color.to_rgba();
    let mut normal = maps.normal.to_rgba();
    if convention == NormalConvention::DirectX {
        for px in normal.rgba_data_mut() {
            px[1] = 1.0 - px[1];
        }
    }
    let rough = maps.roughness.to_rgba();
    let metal = maps.metallic.to_rgba();
    let ao = maps.ao.to_rgba();

    let make_tex = |label: &str, img: &Image, srgb: bool| -> wgpu::Texture {
        let format = if srgb {
            wgpu::TextureFormat::Rgba8UnormSrgb
        } else {
            wgpu::TextureFormat::Rgba8Unorm
        };
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: img.width as u32,
                height: img.height as u32,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let mut bytes = Vec::with_capacity(img.width * img.height * 4);
        for px in img.rgba_data() {
            bytes.push((px[0].clamp(0.0, 1.0) * 255.0 + 0.5).floor() as u8);
            bytes.push((px[1].clamp(0.0, 1.0) * 255.0 + 0.5).floor() as u8);
            bytes.push((px[2].clamp(0.0, 1.0) * 255.0 + 0.5).floor() as u8);
            bytes.push(255);
        }
        queue.write_texture(
            wgpu::ImageCopyTexture {
                texture: &tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &bytes,
            wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(img.width as u32 * 4),
                rows_per_image: Some(img.height as u32),
            },
            wgpu::Extent3d {
                width: img.width as u32,
                height: img.height as u32,
                depth_or_array_layers: 1,
            },
        );
        tex
    };
    let base_tex = make_tex("glaze-basecolor", &base, true);
    let normal_tex = make_tex("glaze-normal", &normal, false);
    let rough_tex = make_tex("glaze-roughness", &rough, false);
    let metal_tex = make_tex("glaze-metallic", &metal, false);
    let ao_tex = make_tex("glaze-ao", &ao, false);
    let views = [
        base_tex.create_view(&wgpu::TextureViewDescriptor::default()),
        normal_tex.create_view(&wgpu::TextureViewDescriptor::default()),
        rough_tex.create_view(&wgpu::TextureViewDescriptor::default()),
        metal_tex.create_view(&wgpu::TextureViewDescriptor::default()),
        ao_tex.create_view(&wgpu::TextureViewDescriptor::default()),
    ];
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("glaze-wrap-sampler"),
        address_mode_u: wgpu::AddressMode::Repeat,
        address_mode_v: wgpu::AddressMode::Repeat,
        address_mode_w: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::FilterMode::Nearest,
        ..Default::default()
    });

    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("glaze-pbr-preview"),
        source: wgpu::ShaderSource::Wgsl(SHADER.into()),
    });
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("glaze-preview-bind-layout"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 4,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 5,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
        ],
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("glaze-preview-pipeline-layout"),
        bind_group_layouts: &[&layout],
        push_constant_ranges: &[],
    });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("glaze-preview-pipeline"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: "vs_main",
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: "fs_main",
            targets: &[Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                blend: Some(wgpu::BlendState::REPLACE),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    });

    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("glaze-preview-target"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let target_view = target.create_view(&wgpu::TextureViewDescriptor::default());
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("glaze-preview-bind-group"),
        layout: &layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Sampler(&sampler),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&views[0]),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(&views[1]),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::TextureView(&views[2]),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: wgpu::BindingResource::TextureView(&views[3]),
            },
            wgpu::BindGroupEntry {
                binding: 5,
                resource: wgpu::BindingResource::TextureView(&views[4]),
            },
        ],
    });

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("glaze-preview-encoder"),
    });
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("glaze-preview-pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target_view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: 0.015,
                        g: 0.018,
                        b: 0.024,
                        a: 1.0,
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.draw(0..3, 0..1);
    }

    let bytes_per_pixel = 4u32;
    let unpadded_bytes_per_row = width * bytes_per_pixel;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(align) * align;
    let output_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("glaze-preview-readback"),
        size: (padded_bytes_per_row * height) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        wgpu::ImageCopyTexture {
            texture: &target,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::ImageCopyBuffer {
            buffer: &output_buffer,
            layout: wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(padded_bytes_per_row),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    queue.submit(Some(encoder.finish()));

    let slice = output_buffer.slice(..);
    let (tx, rx) = mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |res| {
        let _ = tx.send(res);
    });
    let _ = device.poll(wgpu::Maintain::Wait);
    rx.recv()
        .map_err(|e| GlazeError::render(format!("preview readback channel failed: {e}")))?
        .map_err(|e| GlazeError::render(format!("preview readback failed: {e}")))?;
    let mapped = slice.get_mapped_range();
    let mut img = Image::new_rgba(width as usize, height as usize, [0.0, 0.0, 0.0, 1.0]);
    let mut out = Vec::with_capacity((width * height) as usize);
    for y in 0..height as usize {
        let row = &mapped[y * padded_bytes_per_row as usize
            ..y * padded_bytes_per_row as usize + unpadded_bytes_per_row as usize];
        for x in 0..width as usize {
            let p = &row[x * 4..x * 4 + 4];
            out.push([
                p[0] as f32 / 255.0,
                p[1] as f32 / 255.0,
                p[2] as f32 / 255.0,
                1.0,
            ]);
        }
    }
    drop(mapped);
    output_buffer.unmap();
    for (dst, src) in img.rgba_data_mut().iter_mut().zip(out.iter()) {
        *dst = *src;
    }
    Ok(Preview { image: img, info })
}

/// Write a lit preview PNG. Returns the image and adapter details.
pub fn write_preview_png(
    path: &std::path::Path,
    maps: &MaterialMaps,
    convention: NormalConvention,
    width: u32,
    height: u32,
) -> Result<Preview> {
    let preview = render_lit_preview(maps, convention, width, height)?;
    let bytes = glaze_core::export::encode_png(&preview.image, 8, true)?;
    glaze_core::export::write_bytes(path, &bytes)?;
    Ok(preview)
}

/// Render a square thumbnail with the lit preview shader.
pub fn render_thumbnail(
    maps: &MaterialMaps,
    convention: NormalConvention,
    size: u32,
) -> Result<Preview> {
    render_lit_preview(maps, convention, size, size)
}

/// Render a lit preview to PNG bytes without touching the filesystem.
pub fn preview_png_bytes(
    maps: &MaterialMaps,
    convention: NormalConvention,
    width: u32,
    height: u32,
) -> Result<(Vec<u8>, RenderInfo)> {
    let preview = render_lit_preview(maps, convention, width, height)?;
    let bytes = glaze_core::export::encode_png(&preview.image, 8, true)?;
    Ok((bytes, preview.info))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shader_is_wgsl_with_named_entries() {
        assert!(SHADER.contains("fn vs_main"));
        assert!(SHADER.contains("fn fs_main"));
        assert!(SHADER.contains("distribution_ggx"));
    }

    #[test]
    fn mesh_shader_is_wgsl_with_named_entries() {
        assert!(p3d::SHADER.contains("fn vs_main"));
        assert!(p3d::SHADER.contains("fn fs_main"));
        assert!(p3d::SHADER.contains("environment"));
    }
}
