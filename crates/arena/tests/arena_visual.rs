//! Off-screen GPU verification & visual capture of all Arena screens:
//! Title, Fighter Select (with 3D portraits), Fight HUD + Burst VFX, and Victory.

use std::path::Path;

use arena::assets_io::load_all_assets;
use arena::fighter::STEP;
use arena::fx;
use arena::specials::Kit;
use arena::stage::{build_epic_stage, StageGeometry, StageKind};
use arena::ui_screens::{FloatingPopup, MatchMode, Screen, UiAction};
use arena::ArenaWorld;
use glam::Vec3;
use motor_core::Burst;
use motor_gpu::{request_device, wgpu, Engine};

const TARGET_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
const WIDTH: u32 = 1280;
const HEIGHT: u32 = 720;

fn gpu() -> Option<(wgpu::Device, wgpu::Queue)> {
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    match pollster::block_on(request_device(&instance, None)) {
        Ok((_, device, queue)) => Some((device, queue)),
        Err(err) => {
            if std::env::var_os("MOTOR_REQUIRE_GPU").is_some() {
                panic!("no usable GPU: {err:#}");
            }
            eprintln!("skipped, no usable GPU: {err:#}");
            None
        }
    }
}

fn color_target(device: &wgpu::Device) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("arena test target"),
        size: wgpu::Extent3d {
            width: WIDTH,
            height: HEIGHT,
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

fn save_png(device: &wgpu::Device, queue: &wgpu::Queue, texture: &wgpu::Texture, path: &Path) {
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let row_bytes = (WIDTH * 4).div_ceil(align) * align;
    let staging = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("png staging"),
        size: row_bytes as u64 * HEIGHT as u64,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &staging,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row_bytes),
                rows_per_image: Some(HEIGHT),
            },
        },
        wgpu::Extent3d {
            width: WIDTH,
            height: HEIGHT,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([encoder.finish()]);

    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    rx.recv().unwrap().unwrap();
    let mapped = slice.get_mapped_range().unwrap();
    let mut rgba = Vec::with_capacity((WIDTH * HEIGHT * 4) as usize);
    for row in 0..HEIGHT as usize {
        let off = row * row_bytes as usize;
        rgba.extend_from_slice(&mapped[off..off + WIDTH as usize * 4]);
    }
    drop(mapped);
    staging.unmap();

    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let file = std::fs::File::create(path).unwrap();
    let mut enc = png::Encoder::new(file, WIDTH, HEIGHT);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc.write_header().unwrap();
    w.write_image_data(&rgba).unwrap();
}

/// Displays faster than 60 Hz render frames that run no simulation step. A press that
/// lands on one of those frames must still reach the fighter on the next step.
#[test]
fn presses_survive_render_frames_without_a_sim_step() {
    use arena::fighter::Action;
    use winit::keyboard::KeyCode;

    let Some((device, queue)) = gpu() else {
        return;
    };
    let stage = StageGeometry::default();
    let scene = build_epic_stage(&stage);
    let mut engine = pollster::block_on(Engine::new(&device, WIDTH, HEIGHT, TARGET_FORMAT, &scene))
        .expect("engine builds");
    let mut progress = |_: f32, _: &str| {};
    let assets = pollster::block_on(load_all_assets(&mut progress)).expect("load all arena assets");
    let mut world =
        ArenaWorld::build(&mut engine, &device, &queue, stage, assets).expect("build arena world");
    world.mode = MatchMode::Training;
    world.begin_match(&mut engine, &device, &queue, true);

    // A 240 Hz display: three render frames out of four run no simulation step.
    let dt = 1.0 / 240.0;
    let presses = 16;
    let mut registered = 0;
    for press in 0..presses {
        // Let the previous jab finish, and shift the phase against the 60 Hz step each time.
        for _ in 0..(200 + press) {
            world.step_frame(&mut engine, &device, &queue, dt, WIDTH, HEIGHT);
        }
        assert!(
            !matches!(world.fighters[0].action, Action::Attack { .. }),
            "fighter is idle before press {press}"
        );
        world.just_pressed_keys.insert(KeyCode::KeyQ);
        let mut attacked = false;
        for _ in 0..8 {
            world.step_frame(&mut engine, &device, &queue, dt, WIDTH, HEIGHT);
            attacked |= matches!(world.fighters[0].action, Action::Attack { .. });
        }
        registered += attacked as u32;
    }
    assert_eq!(
        registered, presses as u32,
        "every attack press must register at 240 Hz"
    );
}

#[test]
fn render_all_arena_screens() {
    let Some((device, queue)) = gpu() else {
        return;
    };
    let stage = StageGeometry::default();
    let scene = build_epic_stage(&stage);
    let mut engine = pollster::block_on(Engine::new(&device, WIDTH, HEIGHT, TARGET_FORMAT, &scene))
        .expect("engine builds");
    let mut progress = |_: f32, _: &str| {};
    let assets = pollster::block_on(load_all_assets(&mut progress)).expect("load all arena assets");
    let mut world =
        ArenaWorld::build(&mut engine, &device, &queue, stage, assets).expect("build arena world");
    assert!(world.specs.len() >= 4);
    assert_eq!(world.portraits.len(), world.specs.len());

    let tex = color_target(&device);
    let view = tex.create_view(&Default::default());
    let out_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp");

    // 1. Title screen (warm up 30 frames for astral fire particles!).
    for _ in 0..30 {
        let frame = world.step_frame(&mut engine, &device, &queue, STEP, WIDTH, HEIGHT);
        engine.render(&device, &queue, &frame, &view);
    }
    save_png(&device, &queue, &tex, &out_dir.join("arena_title.png"));

    // 1b. Controls & moveset sheet over the title.
    world.show_controls = true;
    for _ in 0..2 {
        let frame = world.step_frame(&mut engine, &device, &queue, STEP, WIDTH, HEIGHT);
        engine.render(&device, &queue, &frame, &view);
    }
    save_png(&device, &queue, &tex, &out_dir.join("arena_controls.png"));
    world.show_controls = false;

    // 2. Fighter Select screen (shows all 4 VRM portraits + stats + stage rule).
    world.apply_action(UiAction::OpenSelect, &mut engine, &device, &queue);
    assert_eq!(world.screen, Screen::Select);
    for _ in 0..6 {
        let frame = world.step_frame(&mut engine, &device, &queue, STEP, WIDTH, HEIGHT);
        engine.render(&device, &queue, &frame, &view);
    }
    save_png(&device, &queue, &tex, &out_dir.join("arena_select.png"));

    // 2b. Switch live to Sky Sanctum (3-platform aurora stage) & render a Training preview.
    world.apply_action(UiAction::CycleStage, &mut engine, &device, &queue);
    assert_eq!(world.stage.kind, StageKind::Sanctum);
    assert_eq!(world.stage.platforms.len(), 3);
    world.mode = MatchMode::Training;
    world.begin_match(&mut engine, &device, &queue, true);
    world.training_last_hit = 17.5;
    world.training_max_combo = 4;
    for _ in 0..24 {
        let frame = world.step_frame(&mut engine, &device, &queue, STEP, WIDTH, HEIGHT);
        engine.render(&device, &queue, &frame, &view);
    }
    save_png(&device, &queue, &tex, &out_dir.join("arena_sanctum.png"));

    // 2c. Switch live to Solar Forge (0-platform duel stage) & return to Colosseum for Fight HUD.
    world.apply_action(UiAction::CycleStage, &mut engine, &device, &queue);
    assert_eq!(world.stage.kind, StageKind::Forge);
    assert!(world.stage.platforms.is_empty());
    for _ in 0..24 {
        let frame = world.step_frame(&mut engine, &device, &queue, STEP, WIDTH, HEIGHT);
        engine.render(&device, &queue, &frame, &view);
    }
    save_png(&device, &queue, &tex, &out_dir.join("arena_forge.png"));

    // 2d. Sky Island: the model-based stage with exact rock collision.
    world.apply_action(UiAction::CycleStage, &mut engine, &device, &queue);
    assert_eq!(world.stage.kind, StageKind::Island);
    assert!(world.stage.solid.is_some());
    world.mode = MatchMode::VsCpu;
    world.begin_match(&mut engine, &device, &queue, true);
    for _ in 0..90 {
        let frame = world.step_frame(&mut engine, &device, &queue, STEP, WIDTH, HEIGHT);
        engine.render(&device, &queue, &frame, &view);
    }
    save_png(&device, &queue, &tex, &out_dir.join("arena_island.png"));

    // Same fight later in the daytime arc, so the sun and light have moved.
    world.time = 45.0;
    for _ in 0..8 {
        let frame = world.step_frame(&mut engine, &device, &queue, STEP, WIDTH, HEIGHT);
        engine.render(&device, &queue, &frame, &view);
    }
    save_png(
        &device,
        &queue,
        &tex,
        &out_dir.join("arena_island_noon.png"),
    );

    world.time = 90.0;
    for _ in 0..8 {
        let frame = world.step_frame(&mut engine, &device, &queue, STEP, WIDTH, HEIGHT);
        engine.render(&device, &queue, &frame, &view);
    }
    save_png(
        &device,
        &queue,
        &tex,
        &out_dir.join("arena_island_late.png"),
    );

    world.apply_action(UiAction::CycleStage, &mut engine, &device, &queue);
    assert_eq!(world.stage.kind, StageKind::Colosseum);
    world.mode = MatchMode::VsCpu;

    // 3. Fight screen with combat clash & sparks + HUD!
    world.begin_match(&mut engine, &device, &queue, true);
    world.fighters[0].percent = 47.0;
    world.fighters[0].combo_hits = 3;
    world.fighters[0].combo_damage = 38.0;
    world.fighters[0].combo_timer = 1.2;
    world.fighters[1].percent = 118.0;
    world.fighters[1].stocks = 2;
    world.popups.push(FloatingPopup {
        pos: Vec3::new(0.4, 1.5, 0.0),
        text: "SMASH! +18%".into(),
        color: [1.0, 0.82, 0.25, 1.0],
        age: 0.1,
        ttl: 0.72,
        big: true,
    });
    engine.spawn_burst(
        &queue,
        &Burst::hit_sparks(
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::X,
            1.4,
            Vec3::new(0.24, 0.86, 1.0),
        ),
    );
    engine.spawn_burst(
        &queue,
        &Burst::shockwave_flash(Vec3::new(0.0, 1.0, 0.0), Vec3::new(1.0, 0.8, 0.3), 1.6),
    );
    for _ in 0..10 {
        let frame = world.step_frame(&mut engine, &device, &queue, STEP, WIDTH, HEIGHT);
        engine.render(&device, &queue, &frame, &view);
    }
    save_png(&device, &queue, &tex, &out_dir.join("arena_fight.png"));

    // 3a. Desktop fight HUD keeps the phone touch cluster off.
    world.show_touch_pad = true;
    for _ in 0..2 {
        let frame = world.step_frame(&mut engine, &device, &queue, STEP, WIDTH, HEIGHT);
        engine.render(&device, &queue, &frame, &view);
    }
    assert!(
        world.touch_buttons.is_empty(),
        "desktop fight HUD must not layout phone touch buttons"
    );
    assert!(
        world.touch_stick_zone.is_none(),
        "desktop fight HUD must not layout the phone move stick"
    );
    save_png(&device, &queue, &tex, &out_dir.join("arena_touch.png"));
    world.show_touch_pad = false;

    // 3b. Per-fighter effects side by side: hit, projectile, ring and ko flair for each kit.
    for _ in 0..60 {
        let frame = world.step_frame(&mut engine, &device, &queue, STEP, WIDTH, HEIGHT);
        engine.render(&device, &queue, &frame, &view);
    }
    for (i, kit) in [Kit::Blade, Kit::Fox, Kit::Sentinel, Kit::Striker]
        .into_iter()
        .enumerate()
    {
        let x = -6.0 + i as f32 * 4.0;
        let mut bursts = Vec::new();
        fx::hit(kit, Vec3::new(x, 1.6, 0.0), Vec3::X, 1.2, true, &mut bursts);
        fx::ring(kit, Vec3::new(x, 0.1, 0.0), &mut bursts);
        fx::projectile(
            kit,
            Vec3::new(x, 0.8, 0.0),
            Vec3::X * 12.0,
            0.4,
            0,
            &mut bursts,
        );
        for b in &bursts {
            engine.spawn_burst(&queue, b);
        }
    }
    for t in 0..7 {
        // Shield bubbles: full on the left pair, nearly broken on the right pair.
        for (i, kit) in [Kit::Blade, Kit::Fox, Kit::Sentinel, Kit::Striker]
            .into_iter()
            .enumerate()
        {
            let frac = if i < 2 { 1.0 } else { 0.2 };
            let centre = Vec3::new(-6.0 + i as f32 * 4.0, 3.6, 0.0);
            let mut shield = Vec::new();
            fx::shield(kit, centre, frac, t, 0.0, &mut shield);
            for b in &shield {
                engine.spawn_burst(&queue, b);
            }
        }
        let frame = world.step_frame(&mut engine, &device, &queue, STEP, WIDTH, HEIGHT);
        engine.render(&device, &queue, &frame, &view);
    }
    save_png(&device, &queue, &tex, &out_dir.join("arena_fx.png"));

    // 3b2. Smash-style run dust on the quieter sanctum stage: a dash-start cloud
    // plus a trail of smaller puffs along the deck.
    world.apply_action(UiAction::CycleStage, &mut engine, &device, &queue);
    assert_eq!(world.stage.kind, StageKind::Sanctum);
    world.begin_match(&mut engine, &device, &queue, true);
    for _ in 0..30 {
        let frame = world.step_frame(&mut engine, &device, &queue, STEP, WIDTH, HEIGHT);
        engine.render(&device, &queue, &frame, &view);
    }
    engine.spawn_burst(
        &queue,
        &Burst::dust(Vec3::new(-2.5, 0.05, 0.0), -1.0, 10, 1.6),
    );
    for i in 0..6 {
        let x = -1.4 + i as f32 * 0.9;
        engine.spawn_burst(&queue, &Burst::dust(Vec3::new(x, 0.05, 0.0), -1.0, 3, 0.95));
    }
    for _ in 0..8 {
        let frame = world.step_frame(&mut engine, &device, &queue, STEP, WIDTH, HEIGHT);
        engine.render(&device, &queue, &frame, &view);
    }
    save_png(&device, &queue, &tex, &out_dir.join("arena_dust.png"));

    // 3c. The other two fighters, mid-fight.
    world.p1_pick = 2;
    world.p2_pick = 3;
    world.begin_match(&mut engine, &device, &queue, true);
    for _ in 0..140 {
        let frame = world.step_frame(&mut engine, &device, &queue, STEP, WIDTH, HEIGHT);
        engine.render(&device, &queue, &frame, &view);
    }
    save_png(&device, &queue, &tex, &out_dir.join("arena_fight2.png"));
    world.p1_pick = 0;
    world.p2_pick = 1;

    // 4. Victory screen.
    world.fighters[0].kos = 2;
    world.fighters[0].damage_dealt = 248.0;
    world.fighters[1].stocks = 0;
    world.finish_match(0);
    for _ in 0..60 {
        let frame = world.step_frame(&mut engine, &device, &queue, STEP, WIDTH, HEIGHT);
        engine.render(&device, &queue, &frame, &view);
    }
    save_png(&device, &queue, &tex, &out_dir.join("arena_victory.png"));
}
