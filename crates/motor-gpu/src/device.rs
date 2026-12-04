use std::sync::Arc;

use anyhow::{bail, Context, Result};

/// Core WebGPU device on the fastest adapter. No optional features: everything this
/// renderer uses (compute, storage buffers, indirect draw) is in the core set.
///
/// Pass the surface when there is one so the adapter is one that can present to it.
pub async fn request_device(
    instance: &wgpu::Instance,
    compatible: Option<&wgpu::Surface<'_>>,
) -> Result<(wgpu::Adapter, wgpu::Device, wgpu::Queue)> {
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: compatible,
            force_fallback_adapter: false,
            ..Default::default()
        })
        .await
        .context("no WebGPU/GPU adapter available")?;

    let info = adapter.get_info();
    let downlevel = adapter.get_downlevel_capabilities().flags;
    let needed = wgpu::DownlevelFlags::COMPUTE_SHADERS | wgpu::DownlevelFlags::INDIRECT_EXECUTION;
    if !downlevel.contains(needed) {
        bail!(
            "{} ({:?}) cannot run compute or indirect draws",
            info.name,
            info.backend
        );
    }

    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor {
            label: Some("motor"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::default().using_resolution(adapter.limits()),
            experimental_features: Default::default(),
            memory_hints: wgpu::MemoryHints::Performance,
            trace: wgpu::Trace::Off,
        })
        .await
        .context("request device")?;

    // Installed before any shader or pipeline exists. On native, panic so validation
    // issues fail loudly; on wasm, log clearly rather than silently tearing down the tab.
    device.on_uncaptured_error(Arc::new(|error| {
        log::error!("wgpu: {error}");
        #[cfg(not(target_arch = "wasm32"))]
        panic!("uncaptured wgpu error: {error}");
    }));

    device.set_device_lost_callback(|reason, message| {
        log::error!("wgpu device lost ({reason:?}): {message}");
    });

    log::info!(
        "gpu: {} ({:?}, {:?})",
        info.name,
        info.backend,
        info.device_type
    );
    Ok((adapter, device, queue))
}
