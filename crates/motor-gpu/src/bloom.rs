//! Bloom: the resolved HDR image blurred through a chain of half-size mips.
//!
//! Down: HDR → mip 0 → mip 1 → … (each half the size of the one before).
//! Up:   the smallest mip is blended into the next larger one, and so on back to mip 0.
//! Mip 0 is the result, at half the display resolution. The tonemap pass blends it in.

use crate::helpers::{
    color_attachment, extent, sampler_bind, sampler_entry, shader, texture_entry, view_entry,
    HDR_FORMAT,
};

const MAX_MIPS: u32 = 6;
/// How much of the wider blur each level takes when going back up. The rest is its own.
const SPREAD: f64 = 0.65;

pub struct Bloom {
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    first_pipe: wgpu::RenderPipeline,
    down_pipe: wgpu::RenderPipeline,
    up_pipe: wgpu::RenderPipeline,
    chain: Chain,
}

/// The size-dependent part.
struct Chain {
    /// One view per mip, largest first.
    mips: Vec<wgpu::TextureView>,
    /// Reads the HDR image.
    from_hdr: wgpu::BindGroup,
    /// `from_mip[k]` reads mip `k`.
    from_mip: Vec<wgpu::BindGroup>,
}

impl Bloom {
    pub fn new(device: &wgpu::Device, hdr: &wgpu::TextureView, width: u32, height: u32) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bloom"),
            entries: &[
                texture_entry(
                    0,
                    wgpu::TextureSampleType::Float { filterable: true },
                    false,
                ),
                sampler_entry(1, wgpu::SamplerBindingType::Filtering),
            ],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("bloom"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let module = shader(device, "bloom", &[include_str!("shaders/bloom.wgsl")]);
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("bloom"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipe = |label, fragment, blend| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs_fullscreen"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fragment),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: HDR_FORMAT,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        // result = upsampled * SPREAD + what the mip already holds * (1 - SPREAD).
        // The weights of all levels add up to 1, so the bloom image has the same
        // total light as the scene whatever the number of mips.
        let mix_by_constant = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::Constant,
            dst_factor: wgpu::BlendFactor::OneMinusConstant,
            operation: wgpu::BlendOperation::Add,
        };
        Self {
            first_pipe: pipe("bloom first downsample", "fs_downsample_first", None),
            down_pipe: pipe("bloom downsample", "fs_downsample", None),
            up_pipe: pipe(
                "bloom upsample",
                "fs_upsample",
                Some(wgpu::BlendState {
                    color: mix_by_constant,
                    alpha: mix_by_constant,
                }),
            ),
            chain: Chain::new(device, &layout, &sampler, hdr, width, height),
            layout,
            sampler,
        }
    }

    /// Call when the HDR image is recreated.
    pub fn resize(&mut self, device: &wgpu::Device, hdr: &wgpu::TextureView, w: u32, h: u32) {
        self.chain = Chain::new(device, &self.layout, &self.sampler, hdr, w, h);
    }

    /// The blurred image, half the display size.
    pub fn output(&self) -> &wgpu::TextureView {
        &self.chain.mips[0]
    }

    /// Bilinear sampler for stretching `output` over the display.
    pub fn sampler(&self) -> &wgpu::Sampler {
        &self.sampler
    }

    pub fn record(&self, encoder: &mut wgpu::CommandEncoder) {
        let chain = &self.chain;
        let mut blit = |label, target, pipeline, source, blend: Option<f64>| {
            let load = match blend {
                // Blending needs what the mip already holds.
                Some(_) => wgpu::LoadOp::Load,
                // Every pixel is overwritten.
                None => wgpu::LoadOp::Clear(wgpu::Color::BLACK),
            };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some(label),
                color_attachments: &[Some(color_attachment(target, load))],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, source, &[]);
            if let Some(amount) = blend {
                pass.set_blend_constant(wgpu::Color {
                    r: amount,
                    g: amount,
                    b: amount,
                    a: amount,
                });
            }
            pass.draw(0..3, 0..1);
        };

        blit(
            "bloom down",
            &chain.mips[0],
            &self.first_pipe,
            &chain.from_hdr,
            None,
        );
        for i in 1..chain.mips.len() {
            blit(
                "bloom down",
                &chain.mips[i],
                &self.down_pipe,
                &chain.from_mip[i - 1],
                None,
            );
        }
        for i in (0..chain.mips.len() - 1).rev() {
            blit(
                "bloom up",
                &chain.mips[i],
                &self.up_pipe,
                &chain.from_mip[i + 1],
                Some(SPREAD),
            );
        }
    }
}

impl Chain {
    fn new(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        hdr: &wgpu::TextureView,
        width: u32,
        height: u32,
    ) -> Self {
        let (width, height) = ((width / 2).max(1), (height / 2).max(1));
        let mip_count = mip_count(width, height);
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("bloom"),
            size: extent(width, height),
            mip_level_count: mip_count,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: HDR_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let mips: Vec<wgpu::TextureView> = (0..mip_count)
            .map(|level| {
                texture.create_view(&wgpu::TextureViewDescriptor {
                    label: Some("bloom mip"),
                    base_mip_level: level,
                    mip_level_count: Some(1),
                    ..Default::default()
                })
            })
            .collect();
        let read = |view| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("bloom"),
                layout,
                entries: &[view_entry(0, view), sampler_bind(1, sampler)],
            })
        };
        Self {
            from_hdr: read(hdr),
            from_mip: mips.iter().map(read).collect(),
            mips,
        }
    }
}

/// Halve until the short side would drop under 4 pixels, at most `MAX_MIPS` levels.
/// `width` and `height` are the size of mip 0.
fn mip_count(width: u32, height: u32) -> u32 {
    let short_side = width.min(height).max(1);
    // Levels whose short side is still at least 4: floor(log2(short_side)) - 1.
    (short_side.ilog2()).saturating_sub(1).clamp(1, MAX_MIPS)
}

#[cfg(test)]
mod tests {
    use super::mip_count;

    #[test]
    fn mip_chain_stops_before_the_short_side_gets_tiny() {
        assert_eq!(mip_count(960, 540), 6);
        assert_eq!(mip_count(640, 360), 6);
        // 64 → 32 → 16 → 8 → 4.
        assert_eq!(mip_count(64, 300), 5);
        assert_eq!(mip_count(8, 8), 2);
        assert_eq!(mip_count(1, 1), 1);
        for (w, h) in [(960u32, 540u32), (64, 300), (8, 8), (5, 1000), (1, 1)] {
            let levels = mip_count(w, h);
            // A texture cannot have more mips than its long side allows.
            assert!(levels <= w.max(h).ilog2() + 1);
            if levels > 1 {
                assert!(w.min(h) >> (levels - 1) >= 4, "{w}x{h} → {levels}");
            }
        }
    }
}
