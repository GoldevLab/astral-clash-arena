use std::sync::Arc;

use anyhow::Result;
use motor_core::{FrameView, Scene};
use motor_gpu::{request_device, wgpu, Engine, PostSettings, Swapchain};
use winit::event_loop::OwnedDisplayHandle;
use winit::window::Window;

/// GPU state for one window: device, swapchain, and the renderer.
pub struct Session {
    window: Arc<Window>,
    instance: wgpu::Instance,
    device: wgpu::Device,
    queue: wgpu::Queue,
    swapchain: Swapchain,
    engine: Engine,
}

impl Session {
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
        let size = window.inner_size();
        let swapchain = Swapchain::new(surface, &adapter, &device, size.width, size.height)?;
        let engine = Engine::new(
            &device,
            size.width,
            size.height,
            swapchain.view_format(),
            scene,
        )
        .await?;
        Ok(Self {
            window,
            instance,
            device,
            queue,
            swapchain,
            engine,
        })
    }

    pub fn window(&self) -> &Window {
        &self.window
    }

    pub fn instance_count(&self) -> u32 {
        self.engine.instance_count()
    }

    pub fn particle_count(&self) -> u32 {
        self.engine.particle_count()
    }

    /// Exposure and bloom. Changes apply from the next frame.
    pub fn post_mut(&mut self) -> &mut PostSettings {
        &mut self.engine.post
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.swapchain.resize(&self.device, width, height);
        self.engine.resize(&self.device, width, height);
    }

    /// Draw and present one frame. A frame the surface cannot give is skipped, not an error.
    pub fn render(&mut self, frame: &FrameView) -> Result<()> {
        let size = self.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return Ok(());
        }
        let (texture, reconfigure) = match self.swapchain.acquire() {
            wgpu::CurrentSurfaceTexture::Success(texture) => (texture, false),
            // Still usable this frame; the surface wants new settings for the next one.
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
            // Already reported through the device's error handler.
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
