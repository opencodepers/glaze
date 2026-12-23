//! 3D preview of an imported OBJ mesh with the Glaze PBR material and baked AO.
//!
//! The mesh is auto-framed to the preview camera, rotated to a three-quarter
//! view and shaded with the same metallic-roughness shader as the built-in
//! sphere, plane and cube preview. The AO texture comes from `maps.ao`, so a
//! mesh-AO bake is visible directly on the imported geometry.

use crate::p3d::{Vertex, SHADER};
use crate::RenderInfo;
use glaze_core::error::{GlazeError, Result};
use glaze_core::eval::MaterialMaps;
use glaze_core::export::NormalConvention;
use glaze_core::image::Image;
use glaze_core::mesh_bake::ImportedMesh;
use std::sync::mpsc;

#[repr(C)]
#[derive(Clone, Copy)]
struct Uniforms {
    view_proj: [[f32; 4]; 4],
    model: [[f32; 4]; 4],
    light_dir: [f32; 4],
    params: [f32; 4],
}

fn identity() -> [[f32; 4]; 4] {
    [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

fn mat4_mul(a: [[f32; 4]; 4], b: [[f32; 4]; 4]) -> [[f32; 4]; 4] {
    let mut out = [[0.0f32; 4]; 4];
    for col in 0..4 {
        for row in 0..4 {
            out[col][row] = (0..4).map(|k| a[k][row] * b[col][k]).sum();
        }
    }
    out
}

fn rot_y(angle: f32) -> [[f32; 4]; 4] {
    let (s, c) = angle.sin_cos();
    [
        [c, 0.0, -s, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [s, 0.0, c, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

fn rot_x(angle: f32) -> [[f32; 4]; 4] {
    let (s, c) = angle.sin_cos();
    [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, c, s, 0.0],
        [0.0, -s, c, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

fn view_proj(width: u32, height: u32) -> [[f32; 4]; 4] {
    let aspect = width as f32 / height.max(1) as f32;
    let fov = 34.0f32.to_radians();
    let f = 1.0 / (fov * 0.5).tan();
    let near = 0.1f32;
    let far = 30.0f32;
    let proj = [
        [f / aspect, 0.0, 0.0, 0.0],
        [0.0, f, 0.0, 0.0],
        [0.0, 0.0, far / (near - far), -1.0],
        [0.0, 0.0, far * near / (near - far), 0.0],
    ];
    let mut view = identity();
    view[3][2] = -3.2;
    mat4_mul(proj, view)
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len > 1e-20 {
        [v[0] / len, v[1] / len, v[2] / len]
    } else {
        [0.0, 0.0, 1.0]
    }
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn build_imported_vertices(mesh: &ImportedMesh) -> (Vec<Vertex>, Vec<u32>) {
    if mesh.positions.is_empty() || mesh.indices.len() < 3 {
        return (Vec::new(), Vec::new());
    }
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    let center = {
        for p in &mesh.positions {
            for k in 0..3 {
                min[k] = min[k].min(p[k]);
                max[k] = max[k].max(p[k]);
            }
        }
        [
            (min[0] + max[0]) * 0.5,
            (min[1] + max[1]) * 0.5,
            (min[2] + max[2]) * 0.5,
        ]
    };
    let extent = (max[0] - min[0])
        .max(max[1] - min[1])
        .max(max[2] - min[2])
        .max(1e-6);
    let scale = 1.65 / extent;
    let mut vertices = Vec::with_capacity(mesh.positions.len());
    for (i, p) in mesh.positions.iter().enumerate() {
        let normal = mesh
            .normals
            .get(i)
            .copied()
            .map(normalize)
            .unwrap_or([0.0, 0.0, 1.0]);
        // Pick a stable tangent perpendicular to the normal; tangent-space
        // normal mapping still works for imported meshes with arbitrary UVs.
        let helper = if normal[1].abs() < 0.99 {
            [0.0, 1.0, 0.0]
        } else {
            [1.0, 0.0, 0.0]
        };
        let tangent = normalize(cross(helper, normal));
        let uv = mesh.uvs.get(i).copied().unwrap_or([0.5, 0.5]);
        vertices.push(Vertex {
            pos: [
                (p[0] - center[0]) * scale,
                (p[1] - center[1]) * scale,
                (p[2] - center[2]) * scale,
            ],
            normal,
            tangent,
            uv,
        });
    }
    // Keep only complete triangles with valid vertex indices.
    let mut indices = Vec::with_capacity(mesh.indices.len());
    let n = mesh.positions.len() as u32;
    for tri in mesh.indices.as_chunks::<3>().0 {
        if tri[0] < n && tri[1] < n && tri[2] < n {
            indices.extend_from_slice(tri);
        }
    }
    (vertices, indices)
}

fn vertex_bytes(vertices: &[Vertex]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(std::mem::size_of_val(vertices));
    for v in vertices {
        for f in v
            .pos
            .iter()
            .chain(v.normal.iter())
            .chain(v.tangent.iter())
            .chain(v.uv.iter())
        {
            bytes.extend_from_slice(&f.to_le_bytes());
        }
    }
    bytes
}

fn index_bytes(indices: &[u32]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(indices.len() * 4);
    for i in indices {
        bytes.extend_from_slice(&i.to_le_bytes());
    }
    bytes
}

/// Render an imported OBJ mesh with the PBR material maps in a wgpu offscreen
/// pass. The mesh is auto-framed and rotated to a three-quarter view. Returns an
/// error when the mesh has no triangles or no wgpu adapter is available.
pub fn render_imported_mesh_preview(
    maps: &MaterialMaps,
    mesh: &ImportedMesh,
    convention: NormalConvention,
    width: u32,
    height: u32,
) -> Result<crate::Preview> {
    if width == 0 || height == 0 || width > 4096 || height > 4096 {
        return Err(GlazeError::render(format!(
            "imported mesh preview size {width}x{height} is outside the supported range 1..=4096"
        )));
    }
    let (vertices, indices) = build_imported_vertices(mesh);
    if vertices.is_empty() || indices.is_empty() {
        return Err(GlazeError::render(
            "imported mesh has no triangles to preview",
        ));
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
    .ok_or_else(|| GlazeError::render("no wgpu adapter found for the 3D preview"))?;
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
            label: Some("glaze-imported-preview-device"),
            required_features: wgpu::Features::empty(),
            required_limits: limits,
            memory_hints: Default::default(),
        },
        None,
    ))
    .map_err(|e| GlazeError::render(format!("cannot create wgpu device: {e}")))?;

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
            for c in px.iter().take(3) {
                bytes.push((c.clamp(0.0, 1.0) * 255.0 + 0.5).floor() as u8);
            }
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
    let base_tex = make_tex("glaze-imported-basecolor", &base, true);
    let normal_tex = make_tex("glaze-imported-normal", &normal, false);
    let rough_tex = make_tex("glaze-imported-roughness", &rough, false);
    let metal_tex = make_tex("glaze-imported-metallic", &metal, false);
    let ao_tex = make_tex("glaze-imported-ao", &ao, false);
    let views = [
        base_tex.create_view(&wgpu::TextureViewDescriptor::default()),
        normal_tex.create_view(&wgpu::TextureViewDescriptor::default()),
        rough_tex.create_view(&wgpu::TextureViewDescriptor::default()),
        metal_tex.create_view(&wgpu::TextureViewDescriptor::default()),
        ao_tex.create_view(&wgpu::TextureViewDescriptor::default()),
    ];
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("glaze-imported-sampler"),
        address_mode_u: wgpu::AddressMode::Repeat,
        address_mode_v: wgpu::AddressMode::Repeat,
        address_mode_w: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });

    let vbytes = vertex_bytes(&vertices);
    let vbuf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("glaze-imported-vertices"),
        size: vbytes.len() as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: true,
    });
    vbuf.slice(..)
        .get_mapped_range_mut()
        .copy_from_slice(&vbytes);
    vbuf.unmap();
    let ibytes = index_bytes(&indices);
    let ibuf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("glaze-imported-indices"),
        size: ibytes.len() as u64,
        usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: true,
    });
    ibuf.slice(..)
        .get_mapped_range_mut()
        .copy_from_slice(&ibytes);
    ibuf.unmap();

    let model = mat4_mul(rot_y(-0.55), rot_x(0.28));
    let uniforms = Uniforms {
        view_proj: view_proj(width, height),
        model,
        light_dir: [0.35, 0.62, 0.70, 0.0],
        params: [0.0, 0.0, 0.0, 0.0],
    };
    let ubytes: Vec<u8> = uniforms
        .view_proj
        .iter()
        .chain(uniforms.model.iter())
        .chain(std::iter::once(&uniforms.light_dir))
        .chain(std::iter::once(&uniforms.params))
        .flat_map(|row| row.iter())
        .flat_map(|f| f.to_le_bytes())
        .collect();
    let ubuf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("glaze-imported-uniforms"),
        size: ubytes.len() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: true,
    });
    ubuf.slice(..)
        .get_mapped_range_mut()
        .copy_from_slice(&ubytes);
    ubuf.unmap();

    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("glaze-imported-pbr-shader"),
        source: wgpu::ShaderSource::Wgsl(SHADER.into()),
    });
    let texture_entry = |binding: u32| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    let entries = [
        wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        },
        texture_entry(1),
        texture_entry(2),
        texture_entry(3),
        texture_entry(4),
        texture_entry(5),
        wgpu::BindGroupLayoutEntry {
            binding: 6,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        },
    ];
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("glaze-imported-bind-layout"),
        entries: &entries,
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("glaze-imported-pipeline-layout"),
        bind_group_layouts: &[&layout],
        push_constant_ranges: &[],
    });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("glaze-imported-pipeline"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: "vs_main",
            buffers: &[wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<Vertex>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &[
                    wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32x3,
                        offset: 0,
                        shader_location: 0,
                    },
                    wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32x3,
                        offset: 12,
                        shader_location: 1,
                    },
                    wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32x3,
                        offset: 24,
                        shader_location: 2,
                    },
                    wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32x2,
                        offset: 36,
                        shader_location: 3,
                    },
                ],
            }],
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
        primitive: wgpu::PrimitiveState {
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: true,
            depth_compare: wgpu::CompareFunction::Less,
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    });
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("glaze-imported-bind-group"),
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
            wgpu::BindGroupEntry {
                binding: 6,
                resource: ubuf.as_entire_binding(),
            },
        ],
    });

    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("glaze-imported-target"),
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
    let depth = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("glaze-imported-depth"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth32Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let depth_view = depth.create_view(&wgpu::TextureViewDescriptor::default());
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("glaze-imported-encoder"),
    });
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("glaze-imported-pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target_view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: 0.012,
                        g: 0.015,
                        b: 0.021,
                        a: 1.0,
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.set_vertex_buffer(0, vbuf.slice(..));
        pass.set_index_buffer(ibuf.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..indices.len() as u32, 0, 0..1);
    }
    let bytes_per_pixel = 4u32;
    let unpadded_bytes_per_row = width * bytes_per_pixel;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(align) * align;
    let output_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("glaze-imported-readback"),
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
        .map_err(|e| GlazeError::render(format!("imported preview readback channel failed: {e}")))?
        .map_err(|e| GlazeError::render(format!("imported preview readback failed: {e}")))?;
    let mapped = slice.get_mapped_range();
    let mut img = Image::new_rgba(width as usize, height as usize, [0.0, 0.0, 0.0, 1.0]);
    for y in 0..height as usize {
        let row = &mapped[y * padded_bytes_per_row as usize
            ..y * padded_bytes_per_row as usize + unpadded_bytes_per_row as usize];
        for x in 0..width as usize {
            let p = &row[x * 4..x * 4 + 4];
            img.rgba_data_mut()[y * width as usize + x] = [
                p[0] as f32 / 255.0,
                p[1] as f32 / 255.0,
                p[2] as f32 / 255.0,
                1.0,
            ];
        }
    }
    drop(mapped);
    output_buffer.unmap();
    Ok(crate::Preview { image: img, info })
}

/// Render an imported mesh preview and write it as an 8-bit RGB PNG.
pub fn write_imported_mesh_preview_png(
    path: &std::path::Path,
    maps: &MaterialMaps,
    mesh: &ImportedMesh,
    convention: NormalConvention,
    width: u32,
    height: u32,
) -> Result<crate::Preview> {
    let preview = render_imported_mesh_preview(maps, mesh, convention, width, height)?;
    let bytes = glaze_core::export::encode_png(&preview.image, 8, true)?;
    glaze_core::export::write_bytes(path, &bytes)?;
    Ok(preview)
}
