#![forbid(unsafe_code)]

use crate::faces::build_vector_tunnel_segments;
use crate::shaders::{
    GpuDiskBlob, GpuDiskUniforms, GpuNexusGlassUniforms, GpuTunnelUniforms, SHADER_DISK_SPACE_WGSL,
    SHADER_NEXUSGLASS_WGSL, SHADER_VECTOR_TUNNEL_WGSL,
};
use egui::Vec2;
use egui_wgpu::{Callback, CallbackResources, CallbackTrait, ScreenDescriptor};
use std::sync::Arc;

/// Custom `wgpu` pipeline resources stored inside `egui_wgpu::Renderer::callback_resources`.
pub(crate) struct CustomGpuPipelines {
    pub(crate) format: wgpu::TextureFormat,
    pub(crate) disk_pipeline: wgpu::RenderPipeline,
    pub(crate) disk_bind_group: wgpu::BindGroup,
    pub(crate) disk_blob_buf: wgpu::Buffer,
    pub(crate) disk_uniform_buf: wgpu::Buffer,
    pub(crate) tunnel_pipeline: wgpu::RenderPipeline,
    pub(crate) tunnel_bind_group: wgpu::BindGroup,
    pub(crate) tunnel_seg_buf: wgpu::Buffer,
    pub(crate) tunnel_uniform_buf: wgpu::Buffer,
    pub(crate) tunnel_seg_count: u32,
    pub(crate) nexusglass_bind_layout: wgpu::BindGroupLayout,
    pub(crate) nexusglass_pipeline: wgpu::RenderPipeline,
    pub(crate) nexusglass_down_pipeline: wgpu::RenderPipeline,
    pub(crate) nexusglass_bind_group: wgpu::BindGroup,
    pub(crate) nexusglass_uniform_buf: wgpu::Buffer,
    pub(crate) nexusglass_backdrop_tex: wgpu::Texture,
    pub(crate) nexusglass_sampler: wgpu::Sampler,
    pub(crate) nexusglass_tex_size: (u32, u32),
    pub(crate) nexusglass_mip_count: u32,
    pub(crate) nexusglass_down_uniform_bufs: Vec<wgpu::Buffer>,
    pub(crate) nexusglass_mip_views: Vec<wgpu::TextureView>,
    pub(crate) nexusglass_down_bind_groups: Vec<wgpu::BindGroup>,
    pub(crate) nexusglass_uploaded_rev: u64,
}

impl CustomGpuPipelines {
    pub(crate) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let disk_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("nexus_disk_space_wgsl"),
            source: wgpu::ShaderSource::Wgsl(SHADER_DISK_SPACE_WGSL.into()),
        });
        let disk_bind_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("nexus_disk_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let disk_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("nexus_disk_pl"),
            bind_group_layouts: &[Some(&disk_bind_layout)],
            immediate_size: 0,
        });
        let disk_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("nexus_disk_rp"),
            layout: Some(&disk_layout),
            vertex: wgpu::VertexState {
                module: &disk_shader,
                entry_point: Some("diskVertex"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &disk_shader,
                entry_point: Some("diskFragment"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let disk_blob_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("nexus_disk_blobs"),
            size: (48 * 16) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let disk_uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("nexus_disk_uniforms"),
            size: 80,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let disk_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("nexus_disk_bg"),
            layout: &disk_bind_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: disk_blob_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: disk_uniform_buf.as_entire_binding(),
                },
            ],
        });

        let tunnel_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("nexus_vector_tunnel_wgsl"),
            source: wgpu::ShaderSource::Wgsl(SHADER_VECTOR_TUNNEL_WGSL.into()),
        });
        let tunnel_bind_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("nexus_tunnel_bgl"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::VERTEX,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: true },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::VERTEX,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            });
        let tunnel_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("nexus_tunnel_pl"),
            bind_group_layouts: &[Some(&tunnel_bind_layout)],
            immediate_size: 0,
        });
        let tunnel_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("nexus_tunnel_rp"),
            layout: Some(&tunnel_layout),
            vertex: wgpu::VertexState {
                module: &tunnel_shader,
                entry_point: Some("tunnelVertex"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &tunnel_shader,
                entry_point: Some("tunnelFragment"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let tunnel_seg_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("nexus_tunnel_segs"),
            size: (48 * 256) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let tunnel_uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("nexus_tunnel_uniforms"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let tunnel_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("nexus_tunnel_bg"),
            layout: &tunnel_bind_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: tunnel_seg_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: tunnel_uniform_buf.as_entire_binding(),
                },
            ],
        });

        let nexusglass_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("nexus_nexusglass_wgsl"),
            source: wgpu::ShaderSource::Wgsl(SHADER_NEXUSGLASS_WGSL.into()),
        });
        let nexusglass_bind_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("nexus_nexusglass_bgl"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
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
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            });
        let nexusglass_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("nexus_nexusglass_pl"),
            bind_group_layouts: &[Some(&nexusglass_bind_layout)],
            immediate_size: 0,
        });
        let nexusglass_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("nexus_nexusglass_rp"),
            layout: Some(&nexusglass_layout),
            vertex: wgpu::VertexState {
                module: &nexusglass_shader,
                entry_point: Some("nexusglassVertex"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &nexusglass_shader,
                entry_point: Some("nexusglassFragment"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let nexusglass_down_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("nexus_nexusglass_down_pl"),
                bind_group_layouts: &[Some(&nexusglass_bind_layout)],
                immediate_size: 0,
            });
        let nexusglass_down_pipeline =
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("nexus_nexusglass_down_rp"),
                layout: Some(&nexusglass_down_layout),
                vertex: wgpu::VertexState {
                    module: &nexusglass_shader,
                    entry_point: Some("nexusglassVertex"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &nexusglass_shader,
                    entry_point: Some("nexusglassDown"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Bgra8Unorm,
                        blend: Some(wgpu::BlendState::REPLACE),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            });
        let nexusglass_uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("nexus_nexusglass_uniforms"),
            size: 112,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let nexusglass_backdrop_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("nexus_nexusglass_backdrop_dummy"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Bgra8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let nexusglass_backdrop_view =
            nexusglass_backdrop_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let nexusglass_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("nexus_nexusglass_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let nexusglass_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("nexus_nexusglass_bg"),
            layout: &nexusglass_bind_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: nexusglass_uniform_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&nexusglass_backdrop_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&nexusglass_sampler),
                },
            ],
        });

        Self {
            format,
            disk_pipeline,
            disk_bind_group,
            disk_blob_buf,
            disk_uniform_buf,
            tunnel_pipeline,
            tunnel_bind_group,
            tunnel_seg_buf,
            tunnel_uniform_buf,
            tunnel_seg_count: 144,
            nexusglass_bind_layout,
            nexusglass_pipeline,
            nexusglass_down_pipeline,
            nexusglass_bind_group,
            nexusglass_uniform_buf,
            nexusglass_backdrop_tex,
            nexusglass_sampler,
            nexusglass_tex_size: (0, 0),
            nexusglass_mip_count: 1,
            nexusglass_down_uniform_bufs: Vec::new(),
            nexusglass_mip_views: Vec::new(),
            nexusglass_down_bind_groups: Vec::new(),
            nexusglass_uploaded_rev: 0,
        }
    }
}

#[derive(Clone)]
pub(crate) enum ShaderPassKind {
    DiskSpace {
        blobs: Vec<GpuDiskBlob>,
        uniforms: GpuDiskUniforms,
    },
    VectorTunnel {
        time_sec: f32,
        viewport: [f32; 2],
        edr_headroom: f32,
    },
}

pub(crate) struct WgslPaintCallback {
    pub(crate) format: wgpu::TextureFormat,
    pub(crate) pass: ShaderPassKind,
}

impl CallbackTrait for WgslPaintCallback {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen_descriptor: &ScreenDescriptor,
        _egui_encoder: &mut wgpu::CommandEncoder,
        resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let needs_init = match resources.get::<CustomGpuPipelines>() {
            Some(p) => p.format != self.format,
            None => true,
        };
        if needs_init {
            resources.insert(CustomGpuPipelines::new(device, self.format));
        }
        let Some(pipes) = resources.get_mut::<CustomGpuPipelines>() else {
            return Vec::new();
        };

        match &self.pass {
            ShaderPassKind::DiskSpace { blobs, uniforms } => {
                let mut raw_blobs = Vec::with_capacity(blobs.len() * 48);
                for b in blobs.iter().take(16) {
                    raw_blobs.extend_from_slice(&b.to_le_bytes());
                }
                if !raw_blobs.is_empty() {
                    queue.write_buffer(&pipes.disk_blob_buf, 0, &raw_blobs);
                }
                queue.write_buffer(&pipes.disk_uniform_buf, 0, &uniforms.to_le_bytes());
            }
            ShaderPassKind::VectorTunnel {
                time_sec,
                viewport,
                edr_headroom,
            } => {
                let segs = build_vector_tunnel_segments(viewport[0], viewport[1], *time_sec, 12);
                pipes.tunnel_seg_count = (segs.len().min(256)) as u32;
                let mut raw_segs = Vec::with_capacity(segs.len() * 48);
                for s in segs.iter().take(256) {
                    raw_segs.extend_from_slice(&s.to_le_bytes());
                }
                if !raw_segs.is_empty() {
                    queue.write_buffer(&pipes.tunnel_seg_buf, 0, &raw_segs);
                }
                let u = GpuTunnelUniforms {
                    viewport: *viewport,
                    dynamic_range: [*edr_headroom, if *edr_headroom > 1.0 { 1.0 } else { 0.0 }],
                };
                queue.write_buffer(&pipes.tunnel_uniform_buf, 0, &u.to_le_bytes());
            }
        }
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        render_pass: &mut wgpu::RenderPass<'static>,
        callback_resources: &CallbackResources,
    ) {
        let Some(pipes) = callback_resources.get::<CustomGpuPipelines>() else {
            return;
        };
        match &self.pass {
            ShaderPassKind::DiskSpace { .. } => {
                render_pass.set_pipeline(&pipes.disk_pipeline);
                render_pass.set_bind_group(0, &pipes.disk_bind_group, &[]);
                render_pass.draw(0..3, 0..1);
            }
            ShaderPassKind::VectorTunnel { .. } => {
                render_pass.set_pipeline(&pipes.tunnel_pipeline);
                render_pass.set_bind_group(0, &pipes.tunnel_bind_group, &[]);
                render_pass.draw(0..6, 0..pipes.tunnel_seg_count);
            }
        }
    }
}

pub(crate) struct NexusGlassPaintCallback {
    pub(crate) format: wgpu::TextureFormat,
    pub(crate) uniforms: GpuNexusGlassUniforms,
    pub(crate) backdrop: Option<Arc<nexus_glass::BackdropFrame>>,
}

impl CallbackTrait for NexusGlassPaintCallback {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen_descriptor: &ScreenDescriptor,
        egui_encoder: &mut wgpu::CommandEncoder,
        resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let needs_init = match resources.get::<CustomGpuPipelines>() {
            Some(p) => p.format != self.format,
            None => true,
        };
        if needs_init {
            resources.insert(CustomGpuPipelines::new(device, self.format));
        }
        let Some(pipes) = resources.get_mut::<CustomGpuPipelines>() else {
            return Vec::new();
        };

        let mut u = self.uniforms;
        if let Some(frame) = &self.backdrop
            && frame.width > 0
            && frame.height > 0
            && frame.bgra.len() == (frame.width as usize) * (frame.height as usize) * 4
        {
            if frame.revision != pipes.nexusglass_uploaded_rev
                || pipes.nexusglass_tex_size != (frame.width, frame.height)
            {
                if pipes.nexusglass_tex_size != (frame.width, frame.height) {
                    let max_mips =
                        32u32.saturating_sub(frame.width.max(frame.height).leading_zeros());
                    let mip_count = 7u32.min(max_mips).max(1);
                    let tex = device.create_texture(&wgpu::TextureDescriptor {
                        label: Some("nexus_nexusglass_backdrop_capture"),
                        size: wgpu::Extent3d {
                            width: frame.width,
                            height: frame.height,
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: mip_count,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: wgpu::TextureFormat::Bgra8Unorm,
                        usage: wgpu::TextureUsages::TEXTURE_BINDING
                            | wgpu::TextureUsages::COPY_DST
                            | wgpu::TextureUsages::RENDER_ATTACHMENT,
                        view_formats: &[],
                    });
                    let full_view = tex.create_view(&wgpu::TextureViewDescriptor::default());
                    pipes.nexusglass_bind_group =
                        device.create_bind_group(&wgpu::BindGroupDescriptor {
                            label: Some("nexus_nexusglass_bg"),
                            layout: &pipes.nexusglass_bind_layout,
                            entries: &[
                                wgpu::BindGroupEntry {
                                    binding: 0,
                                    resource: pipes.nexusglass_uniform_buf.as_entire_binding(),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 1,
                                    resource: wgpu::BindingResource::TextureView(&full_view),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 2,
                                    resource: wgpu::BindingResource::Sampler(
                                        &pipes.nexusglass_sampler,
                                    ),
                                },
                            ],
                        });

                    let mut mip_views = Vec::with_capacity(mip_count as usize);
                    for level in 0..mip_count {
                        mip_views.push(tex.create_view(&wgpu::TextureViewDescriptor {
                            label: Some("nexus_nexusglass_mip_view"),
                            base_mip_level: level,
                            mip_level_count: Some(1),
                            ..Default::default()
                        }));
                    }

                    let mut down_uniform_bufs =
                        Vec::with_capacity(mip_count.saturating_sub(1) as usize);
                    let mut down_bind_groups =
                        Vec::with_capacity(mip_count.saturating_sub(1) as usize);
                    for level in 1..mip_count {
                        let src_w = (frame.width >> (level - 1)).max(1);
                        let src_h = (frame.height >> (level - 1)).max(1);
                        let dst_w = (frame.width >> level).max(1);
                        let dst_h = (frame.height >> level).max(1);
                        let down_u =
                            GpuNexusGlassUniforms::for_downsample(src_w, src_h, dst_w, dst_h);
                        let buf = device.create_buffer(&wgpu::BufferDescriptor {
                            label: Some("nexus_nexusglass_down_uniforms"),
                            size: 112,
                            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                            mapped_at_creation: false,
                        });
                        queue.write_buffer(&buf, 0, &down_u.to_le_bytes());
                        let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                            label: Some("nexus_nexusglass_down_bg"),
                            layout: &pipes.nexusglass_bind_layout,
                            entries: &[
                                wgpu::BindGroupEntry {
                                    binding: 0,
                                    resource: buf.as_entire_binding(),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 1,
                                    resource: wgpu::BindingResource::TextureView(
                                        &mip_views[(level - 1) as usize],
                                    ),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 2,
                                    resource: wgpu::BindingResource::Sampler(
                                        &pipes.nexusglass_sampler,
                                    ),
                                },
                            ],
                        });
                        down_uniform_bufs.push(buf);
                        down_bind_groups.push(bg);
                    }

                    pipes.nexusglass_backdrop_tex = tex;
                    pipes.nexusglass_tex_size = (frame.width, frame.height);
                    pipes.nexusglass_mip_count = mip_count;
                    pipes.nexusglass_mip_views = mip_views;
                    pipes.nexusglass_down_uniform_bufs = down_uniform_bufs;
                    pipes.nexusglass_down_bind_groups = down_bind_groups;
                }

                queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &pipes.nexusglass_backdrop_tex,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    &frame.bgra,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(4 * frame.width),
                        rows_per_image: Some(frame.height),
                    },
                    wgpu::Extent3d {
                        width: frame.width,
                        height: frame.height,
                        depth_or_array_layers: 1,
                    },
                );

                for level in 1..(pipes.nexusglass_mip_count as usize) {
                    let mut rpass = egui_encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("nexus_nexusglass_down_pass"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &pipes.nexusglass_mip_views[level],
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                        multiview_mask: None,
                    });
                    rpass.set_pipeline(&pipes.nexusglass_down_pipeline);
                    rpass.set_bind_group(0, &pipes.nexusglass_down_bind_groups[level - 1], &[]);
                    rpass.draw(0..3, 0..1);
                }

                pipes.nexusglass_uploaded_rev = frame.revision;
            }
            u.flags[2] = 1.0;
            u.uv_rect = frame.uv_rect;
        } else {
            u.flags[2] = 0.0;
            u.uv_rect = [0.0, 0.0, 1.0, 1.0];
        }

        queue.write_buffer(&pipes.nexusglass_uniform_buf, 0, &u.to_le_bytes());
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        render_pass: &mut wgpu::RenderPass<'static>,
        callback_resources: &CallbackResources,
    ) {
        let Some(pipes) = callback_resources.get::<CustomGpuPipelines>() else {
            return;
        };
        render_pass.set_pipeline(&pipes.nexusglass_pipeline);
        render_pass.set_bind_group(0, &pipes.nexusglass_bind_group, &[]);
        render_pass.draw(0..3, 0..1);
    }
}

pub(crate) fn embed_wgsl_pass(
    ui: &mut egui::Ui,
    target_format: wgpu::TextureFormat,
    size: Vec2,
    pass: ShaderPassKind,
) -> egui::Response {
    let (rect, resp) =
        ui.allocate_exact_size(size, egui::Sense::click().union(egui::Sense::hover()));
    let cb = Callback::new_paint_callback(
        rect,
        WgslPaintCallback {
            format: target_format,
            pass,
        },
    );
    ui.painter().add(cb);
    resp
}
