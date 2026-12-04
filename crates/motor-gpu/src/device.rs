use std::sync::Arc;

use anyhow::{Context, Result};

/// Core WebGPU device on the fastest compatible adapter. No optional features:
/// everything this renderer uses (compute, storage buffers, indirect draw) is in
/// the core set.
///
/// Pass the surface when there is one so the adapter is one that can present to it.
pub async fn request_device(
    instance: &wgpu::Instance,
    compatible: Option<&wgpu::Surface<'_>>,
) -> Result<(wgpu::Adapter, wgpu::Device, wgpu::Queue)> {
    let needed = wgpu::DownlevelFlags::COMPUTE_SHADERS | wgpu::DownlevelFlags::INDIRECT_EXECUTION;
    let attempts = [
        (
            "high-performance",
            wgpu::PowerPreference::HighPerformance,
            false,
        ),
        ("default", wgpu::PowerPreference::None, false),
        ("low-power", wgpu::PowerPreference::LowPower, false),
        ("fallback", wgpu::PowerPreference::None, true),
    ];

    let mut selected: Option<(wgpu::Adapter, wgpu::AdapterInfo)> = None;
    let mut last_err: Option<String> = None;

    for (label, power_preference, force_fallback_adapter) in attempts {
        match instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference,
                compatible_surface: compatible,
                force_fallback_adapter,
                ..Default::default()
            })
            .await
        {
            Ok(adapter) => {
                let info = adapter.get_info();
                let downlevel = adapter.get_downlevel_capabilities().flags;
                if downlevel.contains(needed) {
                    selected = Some((adapter, info));
                    break;
                }
                let reason = format!(
                    "{label}: {} ({:?}) lacks compute or indirect draw support",
                    info.name, info.backend
                );
                log::warn!("{reason}");
                last_err = Some(reason);
            }
            Err(err) => {
                let reason = format!("{label}: {err}");
                log::debug!("adapter probe failed ({reason})");
                last_err = Some(reason);
            }
        }
    }

    let (adapter, info) = selected.ok_or_else(|| {
        anyhow::anyhow!(
            "no compatible WebGPU/GPU adapter available ({})",
            last_err.as_deref().unwrap_or("none found")
        )
    })?;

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
