use anyhow::{Context, Result};

/// Window swapchain. `view_format` is what the last pass must target.
///
/// The surface is stored in a linear format with an sRGB view when the backend allows it,
/// so the hardware encodes on store. Otherwise it falls back to an sRGB surface, and last
/// to a linear one (the tonemap pass then encodes in the shader).
pub struct Swapchain {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    view_format: wgpu::TextureFormat,
}

impl Swapchain {
    pub fn new(
        surface: wgpu::Surface<'static>,
        adapter: &wgpu::Adapter,
        device: &wgpu::Device,
        width: u32,
        height: u32,
    ) -> Result<Self> {
        let mut config = surface
            .get_default_config(adapter, width.max(1), height.max(1))
            .context("this adapter cannot present to the window")?;
        let caps = surface.get_capabilities(adapter);
        let linear = config.format.remove_srgb_suffix();
        let srgb = linear.add_srgb_suffix();
        let view_formats_ok = adapter
            .get_downlevel_capabilities()
            .flags
            .contains(wgpu::DownlevelFlags::SURFACE_VIEW_FORMATS);

        let view_format = if srgb != linear && view_formats_ok {
            config.format = linear;
            config.view_formats = vec![srgb];
            srgb
        } else if caps.formats.contains(&srgb) {
            config.format = srgb;
            srgb
        } else {
            config.format = linear;
            linear
        };
        // Fifo is vsync and exists on every backend.
        config.present_mode = wgpu::PresentMode::Fifo;
        if caps.alpha_modes.contains(&wgpu::CompositeAlphaMode::Opaque) {
            config.alpha_mode = wgpu::CompositeAlphaMode::Opaque;
        }
        config.desired_maximum_frame_latency = 2;
        surface.configure(device, &config);
        log::info!(
            "surface: {:?} viewed as {:?}, {}x{}",
            config.format,
            view_format,
            config.width,
            config.height
        );
        Ok(Self {
            surface,
            config,
            view_format,
        })
    }

    pub fn view_format(&self) -> wgpu::TextureFormat {
        self.view_format
    }

    /// A minimized window reports 0x0. That size is ignored and the old one is kept.
    pub fn resize(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(device, &self.config);
    }

    pub fn reconfigure(&self, device: &wgpu::Device) {
        self.surface.configure(device, &self.config);
    }

    /// After `CurrentSurfaceTexture::Lost`: swap in a new surface for the same window.
    pub fn replace(&mut self, surface: wgpu::Surface<'static>, device: &wgpu::Device) {
        self.surface = surface;
        self.surface.configure(device, &self.config);
    }

    pub fn acquire(&self) -> wgpu::CurrentSurfaceTexture {
        self.surface.get_current_texture()
    }

    pub fn view(&self, frame: &wgpu::SurfaceTexture) -> wgpu::TextureView {
        frame.texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(self.view_format),
            ..Default::default()
        })
    }
}
