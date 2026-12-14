//! Renders the demo city off-screen on the real GPU and checks the result.
//!
//! No window is needed. Without a usable adapter the tests print a notice and return;
//! set `MOTOR_REQUIRE_GPU=1` to make that a failure instead.

use std::time::Instant;

use glam::{Mat4, Vec3};
use motor_core::{
    demo_city, flat_stage, frustum_planes, mesh_instance, perspective_webgpu, prism_mesh,
    sphere_in_frustum, AlphaMode, Avatar, Burst, FlyCamera, FrameView, HumanBone, Image, MeshBatch,
    Scene, Skeleton, SkinMaterial, SkinPart, SkinVertex, Transform,
};
use motor_gpu::{request_device, wgpu, Align, Engine, UiList};

const TARGET_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    name: String,
}

fn gpu() -> Option<Gpu> {
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    match pollster::block_on(request_device(&instance, None)) {
        Ok((adapter, device, queue)) => Some(Gpu {
            device,
            queue,
            name: adapter.get_info().name,
        }),
        Err(error) => {
            if std::env::var_os("MOTOR_REQUIRE_GPU").is_some() {
                panic!("no usable GPU: {error:#}");
            }
            eprintln!("skipped, no usable GPU: {error:#}");
            None
        }
    }
}

fn frame_view(eye: Vec3, target: Vec3, width: u32, height: u32) -> FrameView {
    let camera = FlyCamera::looking_at(eye, target);
    FrameView {
        view: camera.view(),
        proj: perspective_webgpu(60f32.to_radians(), width as f32 / height as f32, 0.1, 600.0),
        eye,
        time: 0.0,
        dt: 0.0,
    }
}

const STEP: f32 = 1.0 / 60.0;
/// Seven seconds: longer than the longest particle lifetime in the demo, so every
/// emitter has reached its steady flow.
const WARM_UP_FRAMES: u32 = 420;

/// Run the particle simulation for `WARM_UP_FRAMES` steps. Returns the time reached.
fn warm_up(gpu: &Gpu, engine: &Engine, view: &FrameView, target: &wgpu::TextureView) -> f32 {
    for i in 0..WARM_UP_FRAMES {
        let frame = FrameView {
            time: i as f32 * STEP,
            dt: STEP,
            ..*view
        };
        engine.render(&gpu.device, &gpu.queue, &frame, target);
    }
    WARM_UP_FRAMES as f32 * STEP
}

/// Copy a GPU buffer out to the CPU.
fn copy_out(gpu: &Gpu, buffer: &wgpu::Buffer) -> Vec<u8> {
    let staging = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: buffer.size(),
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    encoder.copy_buffer_to_buffer(buffer, 0, &staging, 0, buffer.size());
    gpu.queue.submit([encoder.finish()]);
    read_buffer(&gpu.device, &staging)
}

fn luma(pixel: &[u8]) -> f32 {
    (pixel[0] as f32 * 0.2126 + pixel[1] as f32 * 0.7152 + pixel[2] as f32 * 0.0722) / 255.0
}

fn color_target(device: &wgpu::Device, width: u32, height: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("test target"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: TARGET_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

fn read_buffer(device: &wgpu::Device, buffer: &wgpu::Buffer) -> Vec<u8> {
    let slice = buffer.slice(..);
    slice.map_async(wgpu::MapMode::Read, |result| result.expect("map"));
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("poll");
    let bytes = slice.get_mapped_range().expect("mapped range").to_vec();
    buffer.unmap();
    bytes
}

/// Survivor counts the cull shader wrote: (camera list, shadow list).
fn read_draw_counts(gpu: &Gpu, engine: &Engine) -> (u32, u32) {
    let bytes = copy_out(gpu, engine.draw_args());
    let args: &[u32] = bytemuck::cast_slice(&bytes);
    // Five u32 per draw; instance_count is the second.
    (args[1], args[6])
}

fn read_pixels(gpu: &Gpu, texture: &wgpu::Texture) -> Vec<u8> {
    let (width, height) = (texture.width(), texture.height());
    // 4 bytes per pixel. The test sizes keep `width * 4` a multiple of 256, the row alignment.
    assert_eq!(width * 4 % 256, 0);
    let staging = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("pixel readback"),
        size: (width * height * 4) as u64,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &staging,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
        },
        texture.size(),
    );
    gpu.queue.submit([encoder.finish()]);
    read_buffer(&gpu.device, &staging)
}

fn save_png(name: &str, width: u32, height: u32, rgba: &[u8]) -> std::path::PathBuf {
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let file = std::io::BufWriter::new(std::fs::File::create(&path).expect("create png"));
    let mut encoder = png::Encoder::new(file, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().expect("png header");
    writer.write_image_data(rgba).expect("png data");
    path
}

fn cpu_visible(scene: &Scene, planes: &[[f32; 4]; 6]) -> u32 {
    scene
        .instances
        .iter()
        .filter(|i| sphere_in_frustum(planes, i.sphere.truncate(), i.sphere.w))
        .count() as u32
}

/// A sphere exactly on a plane can round differently on the GPU than on the CPU.
fn assert_close(what: &str, gpu: u32, cpu: u32) {
    assert!(
        gpu.abs_diff(cpu) <= 2,
        "{what}: GPU kept {gpu}, CPU reference keeps {cpu}"
    );
}

#[test]
fn renders_the_city_and_culls_on_the_gpu() {
    let Some(gpu) = gpu() else { return };
    let (width, height) = (1280, 720);
    let scene = demo_city();
    let engine = pollster::block_on(Engine::new(
        &gpu.device,
        width,
        height,
        TARGET_FORMAT,
        &scene,
    ))
    .expect("engine");
    let target = color_target(&gpu.device, width, height);
    let target_view = target.create_view(&Default::default());

    // Camera inside the city, so part of it is behind and beside the frustum.
    let view = frame_view(
        Vec3::new(30.0, 13.0, 34.0),
        Vec3::new(-8.0, 3.0, -10.0),
        width,
        height,
    );
    // Let the fires and the smoke build up so the saved picture shows them.
    let time = warm_up(&gpu, &engine, &view, &target_view);
    let frame = FrameView { time, ..view };
    engine.render(&gpu.device, &gpu.queue, &frame, &target_view);

    let (in_view, in_shadow) = read_draw_counts(&gpu, &engine);
    let total = engine.instance_count();
    let cpu_in_view = cpu_visible(&scene, &frustum_planes(frame.proj * frame.view));
    let cpu_in_shadow = cpu_visible(&scene, &frustum_planes(engine.light_matrix()));
    println!(
        "{}: {total} instances, {in_view} in view (cpu {cpu_in_view}), {in_shadow} in shadow (cpu {cpu_in_shadow})",
        gpu.name
    );
    assert_close("camera list", in_view, cpu_in_view);
    assert_close("shadow list", in_shadow, cpu_in_shadow);
    assert!(
        in_view > 0 && in_view < total,
        "cull kept {in_view} of {total}"
    );
    assert_eq!(
        in_shadow, total,
        "every instance must be able to cast a shadow"
    );

    let pixels = read_pixels(&gpu, &target);
    let path = save_png("city.png", width, height, &pixels);
    println!("wrote {}", path.display());

    let mean = pixels.chunks_exact(4).map(luma).sum::<f32>() / (width * height) as f32;
    assert!((0.08..0.9).contains(&mean), "mean luminance {mean}");
    let distinct: std::collections::HashSet<[u8; 3]> =
        pixels.chunks_exact(4).map(|p| [p[0], p[1], p[2]]).collect();
    assert!(
        distinct.len() > 2000,
        "only {} distinct colors",
        distinct.len()
    );

    // The same camera pointed at empty sky draws no instance at all.
    let up = frame_view(
        Vec3::new(30.0, 13.0, 34.0),
        Vec3::new(30.0, 200.0, 34.5),
        width,
        height,
    );
    engine.render(&gpu.device, &gpu.queue, &up, &target_view);
    let (looking_up, _) = read_draw_counts(&gpu, &engine);
    assert_eq!(looking_up, 0, "instances drawn while looking at the sky");
}

/// The particles are simulated and drawn entirely on the GPU. This reads them back and
/// checks them, then checks what they and the bloom do to the picture.
#[test]
fn particles_live_on_the_gpu_and_light_the_picture() {
    let Some(gpu) = gpu() else { return };
    let (width, height) = (1280u32, 720u32);
    let scene = demo_city();
    let fire = scene.emitters[0];
    assert!(fire.emissive > 0.0, "the first demo emitter is a fire");

    let new_engine = |scene: &Scene| {
        pollster::block_on(Engine::new(
            &gpu.device,
            width,
            height,
            TARGET_FORMAT,
            scene,
        ))
        .expect("engine")
    };
    let mut engine = new_engine(&scene);
    let expected: u32 = scene.emitters.iter().map(|e| e.count).sum();
    assert_eq!(engine.particle_count(), expected);

    let target = color_target(&gpu.device, width, height);
    let target_view = target.create_view(&Default::default());
    // Close to one rooftop fire, which lands in the middle of the picture.
    let view = frame_view(
        fire.origin + Vec3::new(7.0, 3.5, 9.0),
        fire.origin + Vec3::Y * 1.2,
        width,
        height,
    );
    let time = warm_up(&gpu, &engine, &view, &target_view);

    // Twelve f32 per particle: position, age, velocity, lifetime, seed, emitter, 2 unused.
    let bytes = copy_out(&gpu, engine.particle_buffer());
    let floats: &[f32] = bytemuck::cast_slice(&bytes);
    let mut highest = f32::MIN;
    for (index, p) in floats
        .chunks_exact(12)
        .take(engine.particle_count() as usize)
        .enumerate()
    {
        let (position, age, life) = (Vec3::new(p[0], p[1], p[2]), p[3], p[7]);
        assert!(
            p.iter().all(|v| v.is_finite()),
            "particle {index} is not finite: {p:?}"
        );
        assert!(
            (0.0..life).contains(&age),
            "particle {index} has age {age} of {life}"
        );
        // Sparks bounce on the ground and nothing may fall through it.
        assert!(position.y >= -0.05, "particle {index} is at {position}");
        let emitter = p[9] as usize;
        assert!(emitter < scene.emitters.len(), "particle {index}: {p:?}");
        highest = highest.max(position.y);
    }
    assert!(
        highest > fire.origin.y + 2.0,
        "nothing rose above the roofs"
    );

    // The picture, with the simulation frozen so every render shows the same particles.
    let still = FrameView { time, ..view };
    let shoot = |engine: &Engine| {
        engine.render(&gpu.device, &gpu.queue, &still, &target_view);
        read_pixels(&gpu, &target)
    };
    let with_vfx = shoot(&engine);
    let path = save_png("vfx.png", width, height, &with_vfx);
    println!("wrote {}", path.display());

    // The middle of the picture, where the fire is, against the same city without emitters.
    let mut bare = scene.clone();
    bare.emitters.clear();
    let bare_engine = new_engine(&bare);
    assert_eq!(bare_engine.particle_count(), 0);
    let without_vfx = shoot(&bare_engine);
    let middle = |pixels: &[u8]| {
        let (mut sum, mut count) = (0.0, 0);
        for y in height / 2 - 90..height / 2 + 90 {
            for x in width / 2 - 90..width / 2 + 90 {
                let at = ((y * width + x) * 4) as usize;
                sum += luma(&pixels[at..at + 4]);
                count += 1;
            }
        }
        sum / count as f32
    };
    let (lit, unlit) = (middle(&with_vfx), middle(&without_vfx));
    println!("{expected} particles; fire region luminance {lit:.3} with, {unlit:.3} without");
    assert!(
        lit > unlit + 0.03,
        "the fire did not light its region: {lit} vs {unlit}"
    );

    // Bloom carries light from bright areas onto the darker pixels around them.
    engine.post.bloom = 0.0;
    let no_bloom = shoot(&engine);
    let glowing = with_vfx
        .chunks_exact(4)
        .zip(no_bloom.chunks_exact(4))
        .filter(|(on, off)| luma(on) > luma(off) + 0.02)
        .count();
    println!("{glowing} pixels are brighter with bloom");
    assert!(glowing > 500, "bloom brightened only {glowing} pixels");

    // A resize rebuilds the targets the particles and the bloom read from. A stale
    // binding would be a validation error, which `request_device` turns into a panic.
    let (small_w, small_h) = (640, 360);
    engine.post.bloom = 0.1;
    engine.resize(&gpu.device, small_w, small_h);
    let small = color_target(&gpu.device, small_w, small_h);
    let small_view = small.create_view(&Default::default());
    let frame = FrameView {
        dt: STEP,
        ..frame_view(still.eye, fire.origin, small_w, small_h)
    };
    engine.render(&gpu.device, &gpu.queue, &frame, &small_view);
    let resized = read_pixels(&gpu, &small);
    let mean = resized.chunks_exact(4).map(luma).sum::<f32>() / (small_w * small_h) as f32;
    assert!(
        (0.08..0.9).contains(&mean),
        "mean luminance after resize {mean}"
    );
}

/// Prints frame cost; asserts nothing about speed, which depends on the machine.
/// `cargo test --release -p motor-gpu -- --nocapture frame_cost`
#[test]
fn frame_cost() {
    let Some(gpu) = gpu() else { return };
    let (width, height) = (1920, 1088);
    let scene = demo_city();
    let engine = pollster::block_on(Engine::new(
        &gpu.device,
        width,
        height,
        TARGET_FORMAT,
        &scene,
    ))
    .expect("engine");
    let target = color_target(&gpu.device, width, height);
    let target_view = target.create_view(&Default::default());

    let frames = 300;
    let render = |i: u32| {
        let angle = i as f32 * 0.02;
        let eye = Vec3::new(angle.cos() * 60.0, 22.0, angle.sin() * 60.0);
        let frame = FrameView {
            time: i as f32 * STEP,
            dt: STEP,
            ..frame_view(eye, Vec3::new(0.0, 4.0, 0.0), width, height)
        };
        engine.render(&gpu.device, &gpu.queue, &frame, &target_view);
        // Wait for the GPU so each frame is paid for before the next starts.
        gpu.device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("poll");
    };
    for i in 0..30 {
        render(i);
    }
    let start = Instant::now();
    for i in 0..frames {
        render(i);
    }
    let ms = start.elapsed().as_secs_f64() * 1000.0 / frames as f64;
    println!(
        "{}: {width}x{height}, {} instances, {} particles, {ms:.3} ms per frame (submit + GPU complete)",
        gpu.name,
        engine.instance_count(),
        engine.particle_count()
    );
}

/// A red triangle skinned to one joint. Catches a broken palette, a bad winding, or a
/// shader that fails to compile: the center of the picture would not come out red.
fn red_card() -> Avatar {
    let vertex = |position: [f32; 3], uv: [f32; 2]| SkinVertex {
        position,
        normal: [0.0, 0.0, 1.0],
        uv,
        joints: [0, 0, 0, 0],
        weights: [1.0, 0.0, 0.0, 0.0],
    };
    let skeleton = Skeleton::new(vec!["hips".into()], vec![None], vec![Transform::IDENTITY])
        .expect("skeleton");
    let mut humanoid = [None; HumanBone::COUNT];
    humanoid[HumanBone::Hips.index()] = Some(0);
    Avatar {
        name: "card".into(),
        skeleton,
        humanoid,
        faces_negative_z: false,
        joints: vec![0],
        inverse_bind: vec![Mat4::IDENTITY],
        vertices: vec![
            vertex([-0.55, 0.15, 0.0], [0.0, 1.0]),
            vertex([0.55, 0.15, 0.0], [1.0, 1.0]),
            vertex([0.0, 1.25, 0.0], [0.5, 0.0]),
        ],
        indices: vec![0, 2, 1],
        parts: vec![SkinPart {
            first_index: 0,
            index_count: 3,
            material: 0,
        }],
        materials: vec![SkinMaterial {
            name: "red".into(),
            base_color: [0.85, 0.05, 0.04, 1.0],
            shade_color: [0.45, 0.12, 0.10],
            texture: None,
            alpha: AlphaMode::Opaque,
            double_sided: true,
            order: 0,
            shade_shift: 0.0,
            outline_width: 0.012,
            outline_color: [0.02, 0.02, 0.04],
        }],
        images: Vec::<Image>::new(),
        bounds_min: Vec3::new(-0.55, 0.15, 0.0),
        bounds_max: Vec3::new(0.55, 1.25, 0.0),
        springs: Vec::new(),
        collider_groups: Vec::new(),
        blink: Vec::new(),
        mouth: Vec::new(),
    }
}

#[test]
fn a_skinned_character_shows_up_in_the_picture() {
    let Some(gpu) = gpu() else { return };
    let (width, height) = (1280, 720);
    let mut engine = pollster::block_on(Engine::new(
        &gpu.device,
        width,
        height,
        TARGET_FORMAT,
        &flat_stage(),
    ))
    .expect("engine");
    engine
        .add_character(&gpu.device, &gpu.queue, &red_card())
        .expect("character");
    engine.set_shadow_focus(Vec3::new(0.0, 0.7, 0.0), 4.0);
    let target = color_target(&gpu.device, width, height);
    let target_view = target.create_view(&Default::default());
    let frame = frame_view(
        Vec3::new(0.0, 0.7, 4.0),
        Vec3::new(0.0, 0.7, 0.0),
        width,
        height,
    );
    engine.render(&gpu.device, &gpu.queue, &frame, &target_view);
    let pixels = read_pixels(&gpu, &target);
    let path = save_png("card.png", width, height, &pixels);
    println!("wrote {}", path.display());
    let center = ((height / 2 * width + width / 2) * 4) as usize;
    let pixel = &pixels[center..center + 3];
    println!("center pixel {pixel:?}");
    assert!(
        pixel[0] > pixel[1] + 30 && pixel[0] > pixel[2] + 30 && pixel[0] > 80,
        "the skinned card is not red: {pixel:?}"
    );
}

#[test]
fn strict_webgpu_burst_batch_and_ui_render() {
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle_from_env();
    desc.flags |= wgpu::InstanceFlags::STRICT_WEBGPU_COMPLIANCE;
    let instance = wgpu::Instance::new(desc);
    let Ok((_adapter, device, queue)) = pollster::block_on(request_device(&instance, None)) else {
        if std::env::var_os("MOTOR_REQUIRE_GPU").is_some() {
            panic!("no usable WebGPU-compliant adapter");
        }
        return;
    };
    let (width, height) = (640, 360);
    let mut scene = flat_stage();
    let mesh = prism_mesh(6, 0.8);
    let inst = mesh_instance(
        &mesh,
        Mat4::from_translation(Vec3::new(0.0, 0.5, 0.0)),
        glam::Vec4::new(0.2, 0.6, 0.9, 1.0),
    );
    scene.batches.push(MeshBatch {
        mesh,
        instances: vec![inst],
    });

    let mut engine = pollster::block_on(Engine::new(&device, width, height, TARGET_FORMAT, &scene))
        .expect("strict webgpu engine");
    engine
        .add_character(&device, &queue, &red_card())
        .expect("character");
    engine.spawn_burst(
        &queue,
        &Burst::hit_sparks(
            Vec3::new(0.0, 0.8, 0.0),
            Vec3::X,
            1.0,
            Vec3::new(1.0, 0.5, 0.1),
        ),
    );

    let mut ui = UiList::new();
    ui.rounded_rect(
        20.0,
        20.0,
        180.0,
        48.0,
        10.0,
        [0.1, 0.12, 0.18, 0.9],
        2.0,
        [0.2, 0.8, 1.0, 1.0],
    );
    ui.text(
        110.0,
        32.0,
        24.0,
        [1.0, 1.0, 1.0, 1.0],
        Align::Center,
        "ARENA",
    );
    engine.set_ui(&device, &queue, &mut ui);

    let target = color_target(&device, width, height);
    let view = target.create_view(&Default::default());
    let frame = frame_view(
        Vec3::new(0.0, 1.0, 4.5),
        Vec3::new(0.0, 0.6, 0.0),
        width,
        height,
    );
    engine.render(&device, &queue, &frame, &view);
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("poll");
}
