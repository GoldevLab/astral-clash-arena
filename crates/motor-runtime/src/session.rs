use std::sync::Arc;

use anyhow::Result;
use motor_core::{FrameView, Scene};
use motor_gpu::{request_device, wgpu, Engine, PostSettings, Swapchain};
use winit::event_loop::OwnedDisplayHandle;
use winit::window::Window;

/// GPU state for one window: device, swapchain, and the Motor renderer.
///
/// `max_dim` tracks the adapter's 2D texture limit so resizes never ask wgpu
/// for a surface larger than the device can allocate.
pub struct GpuSession {
    window: Arc<Window>,
    instance: wgpu::Instance,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    swapchain: Swapchain,
    pub engine: Engine,
    max_dim: u32,
    drawn: [u32; 2],
}

impl GpuSession {
    pub async fn open(
        display: OwnedDisplayHandle,
        window: Arc<Window>,
        scene: &Scene,
    ) -> Result<Self> {
        let instance = wgpu::Instance::new(
            wgpu::InstanceDescriptor::new_with_display_handle_from_env(Box::new(display)),
        );
        let surface = instance.create_surface(window.clone())?;
        let (adapter, device, queue) = request_device(&instance, Some(&surface)).await?;
        let max_dim = adapter.limits().max_texture_dimension_2d.max(512);
        let size = window.inner_size();
        let w = size.width.clamp(1, max_dim);
        let h = size.height.clamp(1, max_dim);
        let swapchain = Swapchain::new(surface, &adapter, &device, w, h)?;
        let engine = Engine::new(&device, w, h, swapchain.view_format(), scene).await?;
        Ok(Self {
            window,
            instance,
            device,
            queue,
            swapchain,
            engine,
            max_dim,
            drawn: [w, h],
        })
    }

    pub fn window(&self) -> &Arc<Window> {
        &self.window
    }

    pub fn max_dim(&self) -> u32 {
        self.max_dim
    }

    pub fn instance_count(&self) -> u32 {
        self.engine.instance_count()
    }

    pub fn particle_count(&self) -> u32 {
        self.engine.particle_count()
    }

    /// Exposure, bloom, grade, and FXAA. Changes apply from the next frame.
    pub fn post_mut(&mut self) -> &mut PostSettings {
        &mut self.engine.post
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        let w = width.clamp(1, self.max_dim);
        let h = height.clamp(1, self.max_dim);
        if self.drawn == [w, h] {
            return;
        }
        self.drawn = [w, h];
        self.swapchain.resize(&self.device, w, h);
        self.engine.resize(&self.device, w, h);
    }

    /// Draw and present one frame. A frame the surface cannot give is skipped, not an error.
    pub fn render(&mut self, frame: &FrameView) -> Result<()> {
        let size = self.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return Ok(());
        }
        let (texture, reconfigure) = match self.swapchain.acquire() {
            wgpu::CurrentSurfaceTexture::Success(texture) => (texture, false),
            wgpu::CurrentSurfaceTexture::Suboptimal(texture) => (texture, true),
            wgpu::CurrentSurfaceTexture::Outdated => {
                self.swapchain.reconfigure(&self.device);
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Lost => {
                let surface = self.instance.create_surface(self.window.clone())?;
                self.swapchain.replace(surface, &self.device);
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Validation => return Ok(()),
        };
        let target = self.swapchain.view(&texture);
        self.engine
            .render(&self.device, &self.queue, frame, &target);
        self.window.pre_present_notify();
        self.queue.present(texture);
        if reconfigure {
            self.swapchain.reconfigure(&self.device);
        }
        Ok(())
    }
}
