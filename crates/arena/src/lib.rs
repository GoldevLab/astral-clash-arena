//! Arena — 1v1 3D VRM Platform Fighter powered by `motor`.
//! Supports both native desktop (Vulkan/DX12/Metal) and browser WebGPU PWA (`wasm32`).

pub mod ai;
pub mod assets_io;
pub mod audio;
pub mod camera;
pub mod combat;
pub mod fighter;
pub mod fx;
pub mod gamepad;
pub mod island;
pub mod net;
pub mod session;
pub mod solid;
pub mod specials;
pub mod stage;
pub mod ui_screens;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use anyhow::Result;
use glam::{Mat4, Vec3};
use motor_core::{perspective_webgpu, Avatar, Burst, Clock, FrameView, HumanBone};
use motor_gpu::{wgpu, Engine, UiList, UiTextureId};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Fullscreen, Window, WindowId};

use crate::ai::{CpuBrain, Difficulty};
use crate::assets_io::{load_all_assets, LoadedAssets};
use crate::audio::{MusicLevel, SoundEngine};
use crate::camera::CameraRig;
use crate::combat::{resolve_combat, CombatEvent};
use crate::fighter::{Action, Clips, EdgeLatch, Fighter, FighterSpec, Input, ShieldOutcome, STEP};
use crate::gamepad::{GamepadManager, PadActions};
use crate::net::{merge_inputs, unpack_input, NetClient};
use crate::session::Session;
use crate::specials::{resolve_grabs, step_projectiles, Kit, Projectile};
use crate::stage::{build_epic_stage, post_for_stage, StageGeometry, StageKind};
use crate::ui_screens::{
    build_ui, is_phone_viewport, FloatingPopup, HitRegion, MatchMode, Screen, TouchButton,
    TouchControl, UiAction, UiModel,
};
use arena_net::{FighterSnap, QueueMode, ShotSnap};

#[cfg(target_arch = "wasm32")]
fn report_web_progress(progress: f32, message: &str) {
    if let Some(win) = web_sys::window() {
        let key = wasm_bindgen::JsValue::from_str("__arenaProgress");
        if let Ok(val) = js_sys::Reflect::get(&win, &key) {
            if let Ok(func) = wasm_bindgen::JsCast::dyn_into::<js_sys::Function>(val) {
                let _ = func.call2(
                    &win,
                    &wasm_bindgen::JsValue::from_f64(progress as f64),
                    &wasm_bindgen::JsValue::from_str(message),
                );
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn report_web_error(message: &str) {
    if let Some(win) = web_sys::window() {
        let key = wasm_bindgen::JsValue::from_str("__arenaError");
        if let Ok(val) = js_sys::Reflect::get(&win, &key) {
            if let Ok(func) = wasm_bindgen::JsCast::dyn_into::<js_sys::Function>(val) {
                let _ = func.call1(&win, &wasm_bindgen::JsValue::from_str(message));
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn read_web_safe_insets() -> Option<[f32; 4]> {
    let win = web_sys::window()?;
    let key = wasm_bindgen::JsValue::from_str("__arenaSafeInsets");
    let val = js_sys::Reflect::get(&win, &key).ok()?;
    if val.is_undefined() || val.is_null() {
        return None;
    }
    let top = js_sys::Reflect::get(&val, &"top".into()).ok()?.as_f64()? as f32;
    let right = js_sys::Reflect::get(&val, &"right".into()).ok()?.as_f64()? as f32;
    let bottom = js_sys::Reflect::get(&val, &"bottom".into())
        .ok()?
        .as_f64()? as f32;
    let left = js_sys::Reflect::get(&val, &"left".into()).ok()?.as_f64()? as f32;
    Some([top.max(0.0), right.max(0.0), bottom.max(0.0), left.max(0.0)])
}

#[cfg(target_arch = "wasm32")]
fn web_vibrate(ms: u32) {
    if let Some(win) = web_sys::window() {
        let nav = win.navigator();
        if let Ok(val) = js_sys::Reflect::get(&nav, &wasm_bindgen::JsValue::from_str("vibrate")) {
            if let Ok(func) = wasm_bindgen::JsCast::dyn_into::<js_sys::Function>(val) {
                let _ = func.call1(&nav, &wasm_bindgen::JsValue::from_f64(ms as f64));
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn web_vibrate(_ms: u32) {}

#[derive(Clone, Debug, Default)]
pub struct LaunchArgs {
    pub autostart_match: bool,
}

/// Complete game simulation + presentation state decoupled from windowing so headless GPU tests
/// and the interactive native/WebGPU window share the exact same renderer & physics code.
pub struct ArenaWorld {
    pub stage: StageGeometry,
    pub camera: CameraRig,
    pub specs: Vec<FighterSpec>,
    pub avatars: Vec<Avatar>,
    pub clips: Clips,
    pub char_ids: Vec<usize>,
    pub mirror_char_ids: Vec<Option<usize>>,
    pub portraits: Vec<UiTextureId>,

    pub p1_pick: usize,
    pub p2_pick: usize,
    pub active_slot: usize,
    pub mode: MatchMode,
    pub difficulty: Difficulty,
    pub stock_count: u8,
    pub sudden_death: bool,
    pub training_last_hit: f32,
    pub training_max_combo: u32,
    pub training_dummy_pct: f32,
    finish_slowmo: Option<(usize, f32)>,

    pub fighters: [Fighter; 2],
    pub cpu: CpuBrain,
    pub screen: Screen,
    pub show_controls: bool,
    pub show_touch_pad: bool,
    /// Last phone/desktop class. A class change drops the manual touch override.
    phone_pad: bool,
    /// Player override from the touch toggle. `None` follows the viewport.
    touch_override: Option<bool>,

    pub intro_elapsed: f32,
    /// Title boot cinematic over the live WebGPU stage (seconds since engine ready).
    pub boot_reveal: f32,
    /// Title: Online PVP submenu open (pick 1v1 / 2v2).
    pub title_online_open: bool,
    /// Title menu list scroll offset in px.
    pub title_menu_scroll: f32,
    /// Last computed max scroll for the Title menu.
    title_scroll_max: f32,
    pub match_clock: f32,
    pub ko_banner_timer: f32,
    pub ko_banner_text: String,
    pub winner: Option<usize>,
    pub time: f32,

    pub held_keys: HashSet<KeyCode>,
    pub just_pressed_keys: HashSet<KeyCode>,
    pub cursor: [f32; 2],
    pub active_touches: HashMap<u64, [f32; 2]>,
    pub touch_buttons: Vec<TouchButton>,
    /// Free Fire style left stick capture zone from the last Fight HUD frame.
    pub touch_stick_zone: Option<motor_gpu::UiRect>,
    pub stick_touch_id: Option<u64>,
    pub stick_origin: [f32; 2],
    /// Stick direction in -1..1 (x right, y down).
    pub stick_vec: [f32; 2],
    pub touch_jump_pulse: bool,
    pub touch_attack_pulse: bool,
    /// Countdown for Free Fire-style hold-to-jab auto-fire on the ATK button.
    touch_atk_repeat: f32,
    pub touch_dodge_pulse: bool,
    pub touch_special_pulse: bool,
    pub touch_grab_pulse: bool,
    pub touch_slide_pulse: bool,
    /// CSS safe-area insets [top, right, bottom, left] from the web probe (logical px).
    pub safe_inset: [f32; 4],
    pub hit_regions: Vec<HitRegion>,
    pub ui_list: UiList,
    pub sound: SoundEngine,
    pub gamepad: GamepadManager,
    pub net: NetClient,
    pad_actions: [PadActions; 2],
    /// Presses read on rendered frames that ran no simulation step yet.
    edge_latch: [EdgeLatch; 2],
    /// Screen to return to when the pause menu closes.
    paused_from: Screen,
    pub scores: [u32; 2],
    pub popups: Vec<FloatingPopup>,
    pub status_toast: Option<(String, [f32; 4], f32)>,

    /// When set, the chain pose is the body. Physics and the CPU do not move it.
    pub chain_authority: bool,
    accum: f32,
    last_intro_stage: i32,
    events: Vec<CombatEvent>,
    bursts: Vec<Burst>,
    projectiles: Vec<Projectile>,
    next_projectile_swing: u32,
}

impl ArenaWorld {
    pub fn build(
        engine: &mut Engine,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        stage: StageGeometry,
        assets: LoadedAssets,
    ) -> Result<Self> {
        let LoadedAssets {
            specs,
            avatars,
            clips,
        } = assets;

        let mut char_ids = Vec::with_capacity(avatars.len());
        let mut portraits = Vec::with_capacity(avatars.len());
        for (i, avatar) in avatars.iter().enumerate() {
            let cid = engine.add_character(device, queue, avatar)?;
            char_ids.push(cid);

            // Render a crisp 3D head-and-shoulders studio portrait of this VRM fighter.
            let mut preview = Fighter::new(avatar, specs[i].clone(), 0.0, true)
                .expect("avatar has valid humanoid rig");
            preview.pose_portrait(avatar);
            engine.set_character_palette(queue, cid, &preview.palette);
            let ac = specs[i].accent;
            engine.set_character_style(
                queue,
                cid,
                [1.0, 1.0, 1.0, 0.0],
                [ac[0], ac[1], ac[2], 0.55],
            );
            let head = preview.bone_world(avatar, HumanBone::Head, Vec3::Y * 1.44);
            engine.set_shadow_focus(head, 2.2);
            let eye = head + Vec3::new(0.16, 0.03, 0.78);
            let look = head + Vec3::new(0.0, -0.02, 0.0);
            let p_frame = FrameView {
                view: Mat4::look_at_rh(eye, look, Vec3::Y),
                proj: perspective_webgpu(30f32.to_radians(), 1.0, 0.05, 60.0),
                eye,
                time: 0.0,
                dt: 0.016,
            };
            let tex_id = engine.render_character_portrait(device, queue, cid, &p_frame);
            portraits.push(tex_id);
        }

        let mirror_char_ids = vec![None; avatars.len()];
        let p1_pick = 0;
        let p2_pick = if specs.len() > 1 { 1 } else { 0 };
        let f0 = Fighter::new(&avatars[p1_pick], specs[p1_pick].clone(), -2.8, true)
            .expect("P1 valid humanoid");
        let f1 = Fighter::new(&avatars[p2_pick], specs[p2_pick].clone(), 2.8, false)
            .expect("P2 valid humanoid");

        engine.set_shadow_focus(Vec3::new(0.0, 2.0, 0.0), 12.0);
        engine.post = post_for_stage(stage.kind);

        let mut world = Self {
            stage,
            camera: CameraRig::new(),
            specs,
            avatars,
            clips,
            char_ids,
            mirror_char_ids,
            portraits,
            p1_pick,
            p2_pick,
            active_slot: 0,
            mode: MatchMode::VsCpu,
            difficulty: Difficulty::Normal,
            stock_count: 3,
            sudden_death: false,
            training_last_hit: 0.0,
            training_max_combo: 0,
            training_dummy_pct: 0.0,
            finish_slowmo: None,
            fighters: [f0, f1],
            cpu: CpuBrain::new(),
            screen: Screen::Title,
            show_controls: false,
            show_touch_pad: false,
            phone_pad: false,
            touch_override: None,
            intro_elapsed: 0.0,
            boot_reveal: 0.0,
            title_online_open: false,
            title_menu_scroll: 0.0,
            title_scroll_max: 0.0,
            match_clock: 180.0,
            ko_banner_timer: 0.0,
            ko_banner_text: String::new(),
            winner: None,
            time: 0.0,
            held_keys: HashSet::new(),
            just_pressed_keys: HashSet::new(),
            cursor: [0.0, 0.0],
            active_touches: HashMap::new(),
            touch_buttons: Vec::new(),
            touch_stick_zone: None,
            stick_touch_id: None,
            stick_origin: [0.0, 0.0],
            stick_vec: [0.0, 0.0],
            touch_jump_pulse: false,
            touch_attack_pulse: false,
            touch_atk_repeat: 0.0,
            touch_dodge_pulse: false,
            touch_special_pulse: false,
            touch_grab_pulse: false,
            touch_slide_pulse: false,
            safe_inset: [0.0; 4],
            hit_regions: Vec::new(),
            ui_list: UiList::new(),
            sound: SoundEngine::new(),
            gamepad: GamepadManager::new(),
            net: NetClient::new(),
            pad_actions: [PadActions::default(); 2],
            edge_latch: [EdgeLatch::default(); 2],
            paused_from: Screen::Fight,
            scores: [0, 0],
            popups: Vec::new(),
            status_toast: None,
            chain_authority: false,
            accum: 0.0,
            last_intro_stage: -1,
            events: Vec::new(),
            bursts: Vec::new(),
            projectiles: Vec::new(),
            next_projectile_swing: 0x4000_0000,
        };
        world.sync_active_fighters(engine, device, queue)?;
        world.pose_for_menu(queue, engine);
        Ok(world)
    }

    pub fn set_toast(&mut self, msg: impl Into<String>, color: [f32; 4], secs: f32) {
        self.status_toast = Some((msg.into(), color, secs.max(0.2)));
    }

    fn slot_char_id(
        &mut self,
        engine: &mut Engine,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        slot: usize,
    ) -> Result<usize> {
        let pick = if slot == 0 {
            self.p1_pick
        } else {
            self.p2_pick
        };
        if slot == 1 && self.p1_pick == self.p2_pick {
            if let Some(cid) = self.mirror_char_ids[pick] {
                return Ok(cid);
            }
            let cid = engine.add_character(device, queue, &self.avatars[pick])?;
            self.mirror_char_ids[pick] = Some(cid);
            return Ok(cid);
        }
        Ok(self.char_ids[pick])
    }

    pub fn sync_active_fighters(
        &mut self,
        engine: &mut Engine,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Result<()> {
        let c0 = self.slot_char_id(engine, device, queue, 0)?;
        let c1 = self.slot_char_id(engine, device, queue, 1)?;
        for &id in &self.char_ids {
            engine.set_character_visible(id, id == c0 || id == c1);
        }
        for id in self.mirror_char_ids.iter().flatten().copied() {
            engine.set_character_visible(id, id == c1);
        }

        let p0 = Fighter::new(
            &self.avatars[self.p1_pick],
            self.specs[self.p1_pick].clone(),
            -2.8,
            true,
        )
        .expect("P1 valid humanoid");
        let mut p1_spec = self.specs[self.p2_pick].clone();
        if self.p1_pick == self.p2_pick {
            p1_spec.accent = [1.0, 0.30, 0.46];
        }
        let p1 = Fighter::new(&self.avatars[self.p2_pick], p1_spec, 2.8, false)
            .expect("P2 valid humanoid");
        self.fighters = [p0, p1];
        engine.clear_bursts(queue);
        Ok(())
    }

    fn pose_for_menu(&mut self, queue: &wgpu::Queue, engine: &mut Engine) {
        let (x0, x1) = if self.screen == Screen::Title {
            (0.2, 4.0)
        } else {
            (-2.4, 2.4)
        };
        self.fighters[0].body.position = Vec3::new(x0, 0.0, 0.0);
        self.fighters[0].body.face_right = true;
        self.fighters[0].reset_springs();
        self.fighters[1].body.position = Vec3::new(x1, 0.0, 0.0);
        self.fighters[1].body.face_right = false;
        self.fighters[1].reset_springs();
        let av0 = &self.avatars[self.p1_pick];
        let av1 = &self.avatars[self.p2_pick];
        self.fighters[0].step(av0, &self.clips, &self.stage, Input::default(), STEP, false);
        self.fighters[1].step(av1, &self.clips, &self.stage, Input::default(), STEP, false);
        self.upload_character_visuals(engine, queue);
    }

    fn boot_online_match(
        &mut self,
        engine: &mut Engine,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) {
        self.net.session.matched = false;
        self.net.session.frame = 0;
        self.net.session.remote_input = [None; 4];
        self.net.session.last_state = None;

        let players = &self.net.session.players;
        let (p1, p2) = match self.net.session.mode {
            QueueMode::Ones => {
                let a = players
                    .iter()
                    .find(|p| p.slot == 0)
                    .map(|p| p.pick as usize)
                    .unwrap_or(self.p1_pick);
                let b = players
                    .iter()
                    .find(|p| p.slot == 1)
                    .map(|p| p.pick as usize)
                    .unwrap_or(self.p2_pick);
                (a, b)
            }
            QueueMode::Twos => {
                // Duo-share MVP: two bodies, team picks from first member of each side.
                let a = players
                    .iter()
                    .find(|p| p.team == 0)
                    .map(|p| p.pick as usize)
                    .unwrap_or(self.p1_pick);
                let b = players
                    .iter()
                    .find(|p| p.team == 1)
                    .map(|p| p.pick as usize)
                    .unwrap_or(self.p2_pick);
                (a, b)
            }
        };
        let n = self.specs.len().max(1);
        self.p1_pick = p1 % n;
        self.p2_pick = p2 % n;
        self.mode = match self.net.session.mode {
            QueueMode::Ones => MatchMode::Online1v1,
            QueueMode::Twos => MatchMode::Online2v2,
        };
        self.scores = [0, 0];
        if matches!(self.net.session.stocks, 1 | 3 | 5) {
            self.stock_count = self.net.session.stocks;
        }
        let kind = StageKind::from_index(self.net.session.stage);
        if self.stage.kind != kind {
            self.stage = StageGeometry::for_kind(kind);
            let scene = build_epic_stage(&self.stage);
            engine.set_scene(device, &scene);
            engine.post = post_for_stage(kind);
        }
        self.set_toast(
            format!("MATCH FOUND · {}", self.net.session.mode.label()),
            [0.35, 0.94, 1.0, 1.0],
            2.0,
        );
        self.begin_match(engine, device, queue, false);
    }

    fn online_host_inputs(&self, local: Input) -> (Input, Input) {
        let my = self.net.session.slot as usize;
        let mut slots = [Input::default(); 4];
        if my < 4 {
            slots[my] = local;
        }
        for (i, remote) in self.net.session.remote_input.iter().enumerate() {
            if i == my {
                continue;
            }
            if let Some((bits, mx)) = *remote {
                slots[i] = unpack_input(bits, mx);
            }
        }
        match self.net.session.mode {
            QueueMode::Ones => (slots[0], slots[1]),
            QueueMode::Twos => (
                merge_inputs(slots[0], slots[1]),
                merge_inputs(slots[2], slots[3]),
            ),
        }
    }

    pub fn begin_match(
        &mut self,
        engine: &mut Engine,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        skip_intro: bool,
    ) {
        let _ = self.sync_active_fighters(engine, device, queue);
        self.fighters[0].reset_for_match_stocks(-3.0, true, self.stock_count);
        self.fighters[1].reset_for_match_stocks(3.0, false, self.stock_count);
        self.projectiles.clear();
        if self.mode == MatchMode::Training {
            self.fighters[1].respawn_percent = self.training_dummy_pct;
            self.fighters[1].percent = self.training_dummy_pct;
        }
        self.sudden_death = false;
        self.training_last_hit = 0.0;
        self.training_max_combo = 0;
        self.finish_slowmo = None;
        self.intro_elapsed = if skip_intro { 3.4 } else { 0.0 };
        self.match_clock = 180.0;
        self.ko_banner_timer = 0.0;
        self.ko_banner_text.clear();
        self.popups.clear();
        self.status_toast = None;
        self.winner = None;
        self.screen = if skip_intro {
            Screen::Fight
        } else {
            Screen::Intro
        };
        self.show_controls = false;
        // Phone-only Free Fire HUD; desktop/large screens stay keyboard/gamepad.
        self.show_touch_pad = false;
        self.stick_touch_id = None;
        self.stick_vec = [0.0, 0.0];
        self.camera.snap_fight();
        self.accum = 0.0;
        self.last_intro_stage = -1;
        self.edge_latch = [EdgeLatch::default(); 2];

        let av0 = &self.avatars[self.p1_pick];
        let av1 = &self.avatars[self.p2_pick];
        self.fighters[0].step(av0, &self.clips, &self.stage, Input::default(), STEP, false);
        self.fighters[1].step(av1, &self.clips, &self.stage, Input::default(), STEP, false);
        self.upload_character_visuals(engine, queue);
    }

    fn read_human_inputs(&mut self) -> (Input, Input) {
        let p1_alt = self.mode != MatchMode::Local2P;
        let pad0 = self.pad_actions[0];
        let pad1 = self.pad_actions[1];
        let merge = |kbd: Input, pad: PadActions| -> Input {
            let move_x = if kbd.move_x.abs() > 0.05 {
                kbd.move_x
            } else {
                pad.input.move_x
            };
            Input {
                move_x,
                up: kbd.up || pad.input.up,
                jump: (kbd.jump || pad.input.jump) && !(kbd.attack || pad.input.attack),
                jump_held: kbd.jump_held || pad.input.jump_held,
                down: kbd.down || pad.input.down,
                attack: kbd.attack || pad.input.attack,
                attack_held: kbd.attack_held || pad.input.attack_held,
                dodge: kbd.dodge || pad.input.dodge,
                shield: kbd.shield || pad.input.shield,
                grab: kbd.grab || pad.input.grab,
                special: kbd.special || pad.input.special,
                sprint: kbd.sprint || pad.input.sprint,
                slide: kbd.slide || pad.input.slide,
            }
        };

        let stick_x = self.stick_vec[0];
        let stick_y = self.stick_vec[1];
        // On touch, stick Y aims smash/special/DI while ATK or SPEC is held.
        let aim_vert =
            self.is_touch_held(TouchControl::Attack) || self.is_touch_held(TouchControl::Special);
        let stick_vert = !self.show_touch_pad || aim_vert;
        let left1 = self.held_keys.contains(&KeyCode::KeyA)
            || (p1_alt && self.held_keys.contains(&KeyCode::ArrowLeft));
        let right1 = self.held_keys.contains(&KeyCode::KeyD)
            || (p1_alt && self.held_keys.contains(&KeyCode::ArrowRight));
        let down1 = self.held_keys.contains(&KeyCode::KeyS)
            || (p1_alt && self.held_keys.contains(&KeyCode::ArrowDown))
            || self.is_touch_held(TouchControl::Down)
            || (stick_vert && stick_y > 0.48);
        // JUMP must not feed aim-up: holding JUMP + ATK was forcing Uair/UpTilt on touch.
        let up1 = self.held_keys.contains(&KeyCode::KeyW)
            || (p1_alt && self.held_keys.contains(&KeyCode::ArrowUp))
            || (stick_vert && stick_y < -0.55);
        let atk1 = self.just_pressed_keys.contains(&KeyCode::KeyQ)
            || (p1_alt
                && (self.just_pressed_keys.contains(&KeyCode::KeyK)
                    || self.just_pressed_keys.contains(&KeyCode::Enter)))
            || self.touch_attack_pulse;
        let atk1_held = self.held_keys.contains(&KeyCode::KeyQ)
            || (p1_alt
                && (self.held_keys.contains(&KeyCode::KeyK)
                    || self.held_keys.contains(&KeyCode::Enter)))
            || self.is_touch_held(TouchControl::Attack);
        let jump1 = (self.just_pressed_keys.contains(&KeyCode::KeyW)
            || (p1_alt && self.just_pressed_keys.contains(&KeyCode::ArrowUp))
            || self.touch_jump_pulse)
            && !atk1;
        // Full hop needs JUMP held; do not route this through aim-up.
        let jump_held1 = up1 || self.is_touch_held(TouchControl::Jump);
        let shield1 = self.held_keys.contains(&KeyCode::KeyE)
            || (p1_alt && self.held_keys.contains(&KeyCode::ShiftRight))
            || self.is_touch_held(TouchControl::Dodge);
        let dodge1 = self.just_pressed_keys.contains(&KeyCode::KeyE)
            || (p1_alt && self.just_pressed_keys.contains(&KeyCode::ShiftRight))
            || self.touch_dodge_pulse;
        // Shift / RUN = sprint. Pegged stick also auto-sprints (Free Fire).
        let stick_mag = (stick_x * stick_x + stick_y * stick_y).sqrt();
        let sprint1 = self.held_keys.contains(&KeyCode::ShiftLeft)
            || self.is_touch_held(TouchControl::Sprint)
            || (self.show_touch_pad && stick_mag > 0.88);
        let slide1 = self.just_pressed_keys.contains(&KeyCode::ControlLeft)
            || (p1_alt && self.just_pressed_keys.contains(&KeyCode::ControlRight))
            || self.touch_slide_pulse;
        let kbd_x = (right1 as i8 - left1 as i8) as f32;
        let move_x = if stick_x.abs() > 0.18 {
            stick_x.clamp(-1.0, 1.0)
        } else {
            kbd_x
        };
        let k1 = Input {
            move_x,
            up: up1,
            jump: jump1,
            jump_held: jump_held1,
            down: down1,
            attack: atk1,
            attack_held: atk1_held,
            dodge: dodge1,
            shield: shield1,
            grab: self.just_pressed_keys.contains(&KeyCode::KeyF)
                || (p1_alt && self.just_pressed_keys.contains(&KeyCode::KeyL))
                || self.touch_grab_pulse,
            special: self.just_pressed_keys.contains(&KeyCode::KeyR)
                || (p1_alt && self.just_pressed_keys.contains(&KeyCode::KeyJ))
                || self.touch_special_pulse,
            sprint: sprint1,
            slide: slide1,
        };
        let i1 = merge(k1, pad0);

        let i2 = if self.mode != MatchMode::Local2P {
            Input::default()
        } else {
            let left2 = self.held_keys.contains(&KeyCode::ArrowLeft);
            let right2 = self.held_keys.contains(&KeyCode::ArrowRight);
            let up2 = self.held_keys.contains(&KeyCode::ArrowUp);
            let down2 = self.held_keys.contains(&KeyCode::ArrowDown);
            let atk2 = self.just_pressed_keys.contains(&KeyCode::KeyK)
                || self.just_pressed_keys.contains(&KeyCode::Enter);
            let atk2_held =
                self.held_keys.contains(&KeyCode::KeyK) || self.held_keys.contains(&KeyCode::Enter);
            let jump2 = self.just_pressed_keys.contains(&KeyCode::ArrowUp) && !atk2;
            // Shield/dodge stay on RShift and / — ControlRight is sprint only.
            let shield2 = self.held_keys.contains(&KeyCode::ShiftRight)
                || self.held_keys.contains(&KeyCode::Slash);
            let dodge2 = self.just_pressed_keys.contains(&KeyCode::ShiftRight)
                || self.just_pressed_keys.contains(&KeyCode::Slash);
            let k2 = Input {
                move_x: (right2 as i8 - left2 as i8) as f32,
                up: up2,
                jump: jump2,
                jump_held: up2,
                down: down2,
                attack: atk2,
                attack_held: atk2_held,
                dodge: dodge2,
                shield: shield2,
                grab: self.just_pressed_keys.contains(&KeyCode::KeyL),
                special: self.just_pressed_keys.contains(&KeyCode::KeyJ),
                // P2: ControlRight sprints; Period starts slide / dive.
                sprint: self.held_keys.contains(&KeyCode::ControlRight),
                slide: self.just_pressed_keys.contains(&KeyCode::Period),
            };
            merge(k2, pad1)
        };
        (i1, i2)
    }

    fn is_touch_held(&self, ctrl: TouchControl) -> bool {
        if !self.show_touch_pad {
            return false;
        }
        for (id, pos) in &self.active_touches {
            // Stick finger is reserved for locomotion — ignore it on action buttons.
            if self.stick_touch_id == Some(*id) {
                continue;
            }
            for b in &self.touch_buttons {
                if b.control == ctrl && b.rect.contains(pos[0], pos[1]) {
                    return true;
                }
            }
        }
        false
    }

    /// Free Fire dynamic stick: first contact in the left zone becomes the origin.
    fn try_capture_stick(&mut self, id: u64, x: f32, y: f32) -> bool {
        if !self.show_touch_pad || self.stick_touch_id.is_some() {
            return false;
        }
        let Some(zone) = self.touch_stick_zone else {
            return false;
        };
        if !zone.contains(x, y) {
            return false;
        }
        self.stick_touch_id = Some(id);
        self.stick_origin = [x, y];
        self.stick_vec = [0.0, 0.0];
        true
    }

    fn sync_stick_from_touches(&mut self) {
        let Some(id) = self.stick_touch_id else {
            self.stick_vec = [0.0, 0.0];
            return;
        };
        let Some(pos) = self.active_touches.get(&id).copied() else {
            self.stick_touch_id = None;
            self.stick_vec = [0.0, 0.0];
            return;
        };
        let dx = pos[0] - self.stick_origin[0];
        let dy = pos[1] - self.stick_origin[1];
        let radius = self
            .touch_stick_zone
            .map(|z| z.w.min(z.h) * 0.42)
            .unwrap_or(70.0)
            .max(40.0);
        let len = (dx * dx + dy * dy).sqrt();
        if len < 8.0 {
            self.stick_vec = [0.0, 0.0];
        } else {
            let scale = (len / radius).min(1.0) / len;
            self.stick_vec = [dx * scale, dy * scale];
        }
    }

    fn release_stick(&mut self, id: u64) {
        if self.stick_touch_id == Some(id) {
            self.stick_touch_id = None;
            self.stick_vec = [0.0, 0.0];
        }
    }

    /// Hold ATK = jab auto-fire; stick+hold still charges smash via `attack_held`.
    fn tick_touch_attack_autofire(&mut self, dt: f32) {
        if !self.show_touch_pad || !self.is_touch_held(TouchControl::Attack) {
            self.touch_atk_repeat = 0.0;
            return;
        }
        if self.touch_atk_repeat <= 0.0 {
            // Click already pulsed this press; schedule the next jab edge.
            self.touch_atk_repeat = 0.14;
            return;
        }
        self.touch_atk_repeat -= dt;
        if self.touch_atk_repeat <= 0.0 {
            self.touch_attack_pulse = true;
            self.touch_atk_repeat = 0.14;
        }
    }

    fn refresh_safe_insets(&mut self) {
        #[cfg(target_arch = "wasm32")]
        {
            if let Some(inset) = read_web_safe_insets() {
                self.safe_inset = inset;
            }
        }
    }

    fn touch_points_for_ui(&self) -> Vec<[f32; 2]> {
        self.active_touches
            .iter()
            .filter(|(id, _)| self.stick_touch_id != Some(**id))
            .map(|(_, p)| *p)
            .collect()
    }

    pub fn step_frame(
        &mut self,
        engine: &mut Engine,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        dt: f32,
        width: u32,
        height: u32,
    ) -> FrameView {
        let dt = dt.clamp(0.0, 0.05);
        self.time += dt;

        self.pad_actions = self.gamepad.poll();
        for slot in 0..2 {
            if self.pad_actions[slot].newly_connected {
                self.sound.unlock();
                self.set_toast(
                    format!("GAMEPAD P{} CONNECTED", slot + 1),
                    [0.32, 0.94, 1.0, 1.0],
                    2.6,
                );
            }
        }

        // Keyboard + gamepad shortcuts on screens.
        self.handle_menu_keys(engine, device, queue);
        self.refresh_safe_insets();
        self.sync_stick_from_touches();
        // Touch cluster only on phones (portrait + landscape). Never on large screens.
        if matches!(self.screen, Screen::Fight | Screen::Intro) {
            let phone = is_phone_viewport(width as f32, height as f32);
            if phone != self.phone_pad {
                self.phone_pad = phone;
                self.touch_override = None;
            }
            self.show_touch_pad = self.touch_override.unwrap_or(phone);
        }
        if self.screen == Screen::Fight {
            self.tick_touch_attack_autofire(dt);
        }

        if self.ko_banner_timer > 0.0 {
            self.ko_banner_timer = (self.ko_banner_timer - dt).max(0.0);
        }
        if let Some((_, _, ref mut ttl)) = self.status_toast {
            *ttl -= dt;
            if *ttl <= 0.0 {
                self.status_toast = None;
            }
        }
        for p in &mut self.popups {
            p.age += dt;
        }
        self.popups.retain(|p| p.age < p.ttl);

        self.net.poll();
        if self.net.session.host_notice {
            self.net.session.host_notice = false;
            self.set_toast("YOU ARE HOST", [0.35, 0.94, 1.0, 1.0], 2.4);
        }
        if matches!(
            self.screen,
            Screen::Queue | Screen::Intro | Screen::Fight | Screen::Pause
        ) && self.mode.is_online()
        {
            self.net.tick_keepalive(dt);
        }
        if let Some(slot) = self.net.session.peer_left.take() {
            self.set_toast(
                format!("PLAYER {slot} DISCONNECTED"),
                [1.0, 0.45, 0.35, 1.0],
                2.8,
            );
            if matches!(self.screen, Screen::Fight | Screen::Intro | Screen::Pause)
                && self.mode.is_online()
            {
                let team_of = |s: u8| -> usize {
                    if self.net.session.mode == QueueMode::Twos {
                        if s < 2 {
                            0
                        } else {
                            1
                        }
                    } else {
                        s as usize
                    }
                };
                let my_team = team_of(self.net.session.slot);
                let left_team = team_of(slot);
                if left_team != my_team {
                    self.finish_match(my_team.min(1));
                }
            }
        }
        if self.screen == Screen::Queue {
            if self.net.session.matched {
                self.boot_online_match(engine, device, queue);
            } else if !self.net.session.searching
                && self.net.session.status.contains("Disconnected")
            {
                // Soft-fail back so the player can requeue.
                self.set_toast(self.net.session.status.clone(), [1.0, 0.45, 0.35, 1.0], 2.5);
                self.boot_reveal = 3.0;
                self.screen = Screen::Title;
            }
        }

        self.sound.set_music(match self.screen {
            Screen::Intro | Screen::Fight => MusicLevel::Battle,
            Screen::Pause => MusicLevel::Ducked,
            Screen::Title | Screen::Select | Screen::Victory | Screen::Queue => MusicLevel::Off,
        });
        self.sound.tick_music();

        match self.screen {
            Screen::Queue => {
                self.camera.update_menu(self.time, dt);
            }
            Screen::Title | Screen::Select => {
                if self.screen == Screen::Title && self.boot_reveal < 3.0 {
                    let prev = self.boot_reveal;
                    self.boot_reveal = (self.boot_reveal + dt).min(3.0);
                    // Slam FX when the brand hits and when the menu unlocks.
                    if prev < 0.18 && self.boot_reveal >= 0.18 {
                        self.camera.add_trauma(0.28);
                        self.camera.add_impact_zoom(0.35);
                        self.bursts.push(Burst::shockwave_flash(
                            Vec3::new(0.0, 1.6, 0.0),
                            Vec3::new(1.0, 0.85, 0.25),
                            2.2,
                        ));
                    }
                    if prev < 1.45 && self.boot_reveal >= 1.45 {
                        self.camera.add_trauma(0.12);
                        self.bursts.push(Burst::shockwave_flash(
                            Vec3::new(0.0, 1.4, 0.0),
                            Vec3::new(0.35, 0.85, 1.0),
                            1.4,
                        ));
                    }
                }
                self.accum += dt;
                while self.accum >= STEP {
                    self.accum -= STEP;
                    let av0 = &self.avatars[self.p1_pick];
                    let av1 = &self.avatars[self.p2_pick];
                    self.fighters[0].step(
                        av0,
                        &self.clips,
                        &self.stage,
                        Input::default(),
                        STEP,
                        false,
                    );
                    self.fighters[1].step(
                        av1,
                        &self.clips,
                        &self.stage,
                        Input::default(),
                        STEP,
                        false,
                    );
                }
                if self.screen == Screen::Title && self.boot_reveal < 2.35 {
                    self.camera
                        .update_boot_reveal(self.boot_reveal / 2.35, self.time, dt);
                } else {
                    self.camera.update_menu(self.time, dt);
                }
            }
            Screen::Intro => {
                self.intro_elapsed += dt;
                self.accum += dt;
                while self.accum >= STEP {
                    self.accum -= STEP;
                    let av0 = &self.avatars[self.p1_pick];
                    let av1 = &self.avatars[self.p2_pick];
                    self.fighters[0].step(
                        av0,
                        &self.clips,
                        &self.stage,
                        Input::default(),
                        STEP,
                        false,
                    );
                    self.fighters[1].step(
                        av1,
                        &self.clips,
                        &self.stage,
                        Input::default(),
                        STEP,
                        false,
                    );
                }
                self.camera.update_intro(self.intro_elapsed / 3.2, dt);
                if self.intro_elapsed >= 1.55 {
                    let step_t = self.intro_elapsed - 1.55;
                    let stage = if step_t < 0.55 {
                        0
                    } else if step_t < 1.10 {
                        1
                    } else if step_t < 1.65 {
                        2
                    } else {
                        3
                    };
                    if stage > self.last_intro_stage {
                        self.last_intro_stage = stage;
                        self.sound.play_countdown(stage == 3);
                    }
                }
                if self.intro_elapsed >= 3.6 {
                    self.screen = Screen::Fight;
                }
            }
            Screen::Fight => {
                if self.chain_authority {
                    // A leftover KO cinematic must not end the chain match.
                    self.finish_slowmo = None;
                }
                let mut sim_dt = dt;
                if let Some((win, ref mut rem)) = self.finish_slowmo {
                    *rem -= dt;
                    if *rem <= 0.0 {
                        self.finish_slowmo = None;
                        self.finish_match(win);
                        sim_dt = 0.0;
                    } else {
                        sim_dt = dt * 0.26;
                    }
                }
                if self.screen == Screen::Fight {
                    // Presses wait in the latch until a simulation step runs: a display
                    // faster than 60 Hz renders frames with no step in them.
                    let (p1_raw, p2_raw) = self.read_human_inputs();
                    let mut p1_in = self.edge_latch[0].merge(p1_raw);
                    let mut p2_in = self.edge_latch[1].merge(p2_raw);
                    if !self.chain_authority
                        && self.mode != MatchMode::Training
                        && !self.sudden_death
                        && self.finish_slowmo.is_none()
                    {
                        self.match_clock = (self.match_clock - sim_dt).max(0.0);
                    }
                    if self.chain_authority {
                        self.accum = 0.0;
                    } else {
                        self.accum += sim_dt;
                    }
                    let mut first_substep = true;
                    while self.accum >= STEP {
                        self.accum -= STEP;
                        match self.mode {
                            MatchMode::VsCpu => {
                                p2_in = self.cpu.decide(
                                    &self.fighters[1],
                                    &self.fighters[0],
                                    &self.stage,
                                    self.difficulty,
                                    STEP,
                                );
                            }
                            MatchMode::Training => {
                                p2_in =
                                    self.cpu
                                        .decide_training(&self.fighters[1], &self.stage, STEP);
                            }
                            MatchMode::Local2P | MatchMode::Online1v1 | MatchMode::Online2v2 => {}
                        }
                        let av0 = &self.avatars[self.p1_pick];
                        let av1 = &self.avatars[self.p2_pick];
                        let ctrl_ok = self.finish_slowmo.is_none();
                        if self.mode.is_online() {
                            self.net.session.frame = self.net.session.frame.wrapping_add(1);
                            self.net.send_input(self.net.session.frame, &p1_in);
                            if self.net.session.host {
                                let (h0, h1) = self.online_host_inputs(p1_in);
                                self.fighters[0].step(
                                    av0,
                                    &self.clips,
                                    &self.stage,
                                    h0,
                                    STEP,
                                    ctrl_ok,
                                );
                                self.fighters[1].step(
                                    av1,
                                    &self.clips,
                                    &self.stage,
                                    h1,
                                    STEP,
                                    ctrl_ok,
                                );
                            } else if let Some((_, snaps, clock, shots, stage, stocks)) =
                                self.net.session.last_state.clone()
                            {
                                self.match_clock = clock;
                                if matches!(stocks, 1 | 3 | 5) {
                                    self.stock_count = stocks;
                                }
                                let kind = StageKind::from_index(stage);
                                if self.stage.kind != kind {
                                    self.stage = StageGeometry::for_kind(kind);
                                    let scene = build_epic_stage(&self.stage);
                                    engine.set_scene(device, &scene);
                                    engine.post = post_for_stage(kind);
                                }
                                for s in &snaps {
                                    let idx = s.slot as usize;
                                    if idx >= 2 {
                                        continue;
                                    }
                                    let prev_pct = self.fighters[idx].percent;
                                    let prev_stocks = self.fighters[idx].stocks;
                                    apply_fighter_snap(&mut self.fighters[idx], s);
                                    let avatar = &self.avatars
                                        [if idx == 0 { self.p1_pick } else { self.p2_pick }];
                                    self.fighters[idx].refresh_pose(avatar, &self.clips);
                                    let gained = s.percent - prev_pct;
                                    if gained > 0.4 {
                                        let heavy = gained > 12.0;
                                        let contact = self.fighters[idx].body.position + Vec3::Y;
                                        fx::hit(
                                            self.fighters[idx].spec.kit,
                                            contact,
                                            Vec3::X,
                                            (gained / 18.0).clamp(0.2, 1.4),
                                            heavy,
                                            &mut self.bursts,
                                        );
                                        self.sound.play_hit(heavy, false);
                                        self.camera.add_trauma(if heavy { 0.28 } else { 0.12 });
                                    }
                                    if s.stocks < prev_stocks {
                                        self.ko_banner_timer = 1.2;
                                        self.ko_banner_text = "K.O.!".into();
                                        self.sound.play_ko();
                                    }
                                }
                                self.projectiles = shots
                                    .iter()
                                    .map(|shot| Projectile {
                                        owner: shot.owner as usize,
                                        pos: Vec3::new(shot.x, shot.y, 0.0),
                                        vel: Vec3::new(shot.vx, shot.vy, 0.0),
                                        radius: shot.radius,
                                        damage: 0.0,
                                        base_kb: 0.0,
                                        life: 1.0,
                                        age: shot.age,
                                        color: Vec3::ONE,
                                        swing_id: 0,
                                    })
                                    .collect();
                                for shot in &self.projectiles {
                                    let owner = shot.owner.min(1);
                                    fx::projectile(
                                        self.fighters[owner].spec.kit,
                                        shot.pos,
                                        shot.vel,
                                        shot.radius,
                                        (shot.age * 60.0) as u32,
                                        &mut self.bursts,
                                    );
                                }
                            }
                        } else {
                            self.fighters[0].step(
                                av0,
                                &self.clips,
                                &self.stage,
                                p1_in,
                                STEP,
                                ctrl_ok,
                            );
                            self.fighters[1].step(
                                av1,
                                &self.clips,
                                &self.stage,
                                p2_in,
                                STEP,
                                ctrl_ok,
                            );
                        }
                        for (idx, f) in self.fighters.iter_mut().enumerate() {
                            if let Some(spec) = f.pending_projectile.take() {
                                self.next_projectile_swing =
                                    self.next_projectile_swing.wrapping_add(1);
                                self.projectiles.push(Projectile::launch(
                                    idx,
                                    f,
                                    spec,
                                    self.next_projectile_swing,
                                ));
                            }
                        }
                        for f in &self.fighters {
                            if let (Some(name), Action::Attack { kind, .. }) =
                                (f.sfx_special, f.action)
                            {
                                let facing = if f.body.face_right { 1.0 } else { -1.0 };
                                self.sound.play_special(match f.spec.kit {
                                    Kit::Blade => 0,
                                    Kit::Fox => 1,
                                    Kit::Sentinel => 2,
                                    Kit::Striker => 3,
                                });
                                let mut cast_bursts = Vec::new();
                                fx::cast(
                                    f.spec.kit,
                                    kind,
                                    f.body.position,
                                    facing,
                                    &mut cast_bursts,
                                );
                                for burst in &cast_bursts {
                                    engine.spawn_burst(queue, burst);
                                }
                                self.popups.push(FloatingPopup {
                                    pos: f.body.position + Vec3::Y * 2.0,
                                    text: name.into(),
                                    color: [
                                        f.spec.accent[0],
                                        f.spec.accent[1],
                                        f.spec.accent[2],
                                        1.0,
                                    ],
                                    age: 0.0,
                                    ttl: 0.7,
                                    big: false,
                                });
                            }
                            if let Some(dbl) = f.sfx_jump {
                                self.sound.play_jump(dbl);
                            }
                            if f.sfx_dodge {
                                self.sound.play_dodge();
                            }
                            if f.sfx_charge {
                                self.sound.play_charge();
                            }
                            if let Some(heavy) = f.sfx_swing {
                                self.sound.play_swing(heavy);
                                let facing = if f.body.face_right { 1.0 } else { -1.0 };
                                let mut swing_bursts = Vec::new();
                                fx::swing_arc(
                                    f.spec.kit,
                                    f.body.position,
                                    facing,
                                    heavy,
                                    &mut swing_bursts,
                                );
                                for burst in &swing_bursts {
                                    engine.spawn_burst(queue, burst);
                                }
                            }
                            if f.sfx_dodge {
                                let facing = if f.body.face_right { 1.0 } else { -1.0 };
                                let mut ghost = Vec::new();
                                fx::afterimage(f.spec.kit, f.body.position, facing, &mut ghost);
                                // A second ghost slightly behind for a readable smear.
                                fx::afterimage(
                                    f.spec.kit,
                                    f.body.position
                                        + Vec3::new(
                                            if f.body.face_right { -0.35 } else { 0.35 },
                                            0.1,
                                            0.0,
                                        ),
                                    facing,
                                    &mut ghost,
                                );
                                for burst in &ghost {
                                    engine.spawn_burst(queue, burst);
                                }
                            }
                            // Kit aura + dash trails keep fighters readable in motion.
                            let tick = (self.time * 60.0) as u32;
                            if let Some(aura) = fx::aura(f.spec.kit, f.body.position, tick) {
                                engine.spawn_burst(queue, &aura);
                            }
                            let speed = f.body.velocity.x.abs();
                            if speed > 5.5 && tick.is_multiple_of(3) {
                                let mut trails = Vec::new();
                                fx::trail(f.spec.kit, f.body.position + Vec3::Y * 0.6, &mut trails);
                                for burst in &trails {
                                    engine.spawn_burst(queue, burst);
                                }
                            }
                            if f.sfx_ledge {
                                self.sound.play_ledge();
                                self.popups.push(FloatingPopup {
                                    pos: f.body.position + Vec3::Y * 1.4,
                                    text: "LEDGE!".into(),
                                    color: [0.42, 0.92, 1.0, 1.0],
                                    age: 0.0,
                                    ttl: 0.55,
                                    big: false,
                                });
                            }
                            if f.sfx_tech {
                                self.sound.play_tech();
                                self.popups.push(FloatingPopup {
                                    pos: f.body.position + Vec3::Y * 1.4,
                                    text: "TECH!".into(),
                                    color: [0.35, 0.96, 0.72, 1.0],
                                    age: 0.0,
                                    ttl: 0.65,
                                    big: false,
                                });
                            }
                            if f.sfx_waveland {
                                self.sound.play_dodge();
                                self.popups.push(FloatingPopup {
                                    pos: f.body.position + Vec3::Y * 1.35,
                                    text: "WAVELAND!".into(),
                                    color: [0.55, 0.88, 1.0, 1.0],
                                    age: 0.0,
                                    ttl: 0.55,
                                    big: false,
                                });
                            }
                            if let Some(heavy) = f.sfx_land {
                                self.sound.play_land(heavy);
                            }
                        }
                        // Consume edge triggers only on the first substep of the render frame.
                        if first_substep {
                            p1_in.clear_edges();
                            p2_in.clear_edges();
                            self.edge_latch = [EdgeLatch::default(); 2];
                            first_substep = false;
                        }

                        self.events.clear();
                        self.bursts.clear();
                        let avs = [&self.avatars[self.p1_pick], &self.avatars[self.p2_pick]];
                        let run_auth = !self.mode.is_online() || self.net.session.host;
                        if run_auth {
                            resolve_combat(
                                &mut self.fighters,
                                &avs,
                                &self.stage,
                                &mut self.events,
                                &mut self.bursts,
                                None,
                            );
                        }
                        for f in &mut self.fighters {
                            if std::mem::take(&mut f.sfx_grab) {
                                self.sound.play_grab();
                            }
                        }
                        let proj = if run_auth {
                            resolve_grabs(&mut self.fighters, &mut self.bursts, STEP);
                            // Grabber animate already ran in step; refresh hold pose → re-pin →
                            // victim pose so the clinch sits in the hands this frame.
                            let n = self.fighters.len();
                            for att in 0..n {
                                if self.fighters[att].holding_timer <= 0.0 {
                                    continue;
                                }
                                let av_att = avs[att.min(avs.len() - 1)];
                                self.fighters[att].refresh_pose(av_att, &self.clips);
                                let Some(def) = (0..n)
                                    .find(|&j| j != att && self.fighters[j].grabbed_timer > 0.0)
                                else {
                                    continue;
                                };
                                let pin = self.fighters[att].clinch_pin();
                                self.fighters[def].body.position.x = pin.x;
                                self.fighters[def].body.position.y =
                                    self.fighters[att].body.position.y;
                                self.fighters[def].body.face_right =
                                    !self.fighters[att].body.face_right;
                                let av_def = avs[def.min(avs.len() - 1)];
                                self.fighters[def].refresh_pose(av_def, &self.clips);
                            }
                            for f in &mut self.fighters {
                                if std::mem::take(&mut f.sfx_throw) {
                                    self.sound.play_throw();
                                }
                            }
                            step_projectiles(
                                &mut self.projectiles,
                                &mut self.fighters,
                                &avs,
                                STEP,
                                &mut self.bursts,
                                None,
                            )
                        } else {
                            crate::specials::ProjectileReport::default()
                        };
                        if self.mode.is_online() && self.net.session.host {
                            let snaps = [
                                fighter_to_snap(0, &self.fighters[0]),
                                fighter_to_snap(1, &self.fighters[1]),
                            ];
                            let shots: Vec<ShotSnap> = self
                                .projectiles
                                .iter()
                                .map(|shot| ShotSnap {
                                    owner: shot.owner as u8,
                                    x: shot.pos.x,
                                    y: shot.pos.y,
                                    vx: shot.vel.x,
                                    vy: shot.vel.y,
                                    radius: shot.radius,
                                    age: shot.age,
                                })
                                .collect();
                            self.net.send_state(
                                self.net.session.frame,
                                &snaps,
                                self.match_clock,
                                shots,
                                self.stage.kind.index(),
                                self.stock_count,
                            );
                        }
                        for hit in &proj.hits {
                            self.camera.add_trauma(0.18);
                            self.sound.play_hit(false, false);
                            if hit.owner == 0 {
                                self.training_last_hit = hit.damage;
                            }
                        }
                        for &(_, contact) in &proj.parries {
                            self.on_parry(contact);
                        }
                        // Projectile shield absorbs set this after combat melee shield events.
                        for f in &mut self.fighters {
                            if let Some(outcome) = f.sfx_shield.take() {
                                let broke = outcome == ShieldOutcome::Broke;
                                self.sound.play_shield(broke);
                                if broke {
                                    self.camera.add_trauma(0.4);
                                }
                            }
                        }
                        for burst in &self.bursts {
                            engine.spawn_burst(queue, burst);
                        }
                        let mut parried: Vec<Vec3> = Vec::new();
                        for ev in &self.events {
                            match ev {
                                CombatEvent::Hit {
                                    attacker,
                                    contact,
                                    damage,
                                    charge,
                                    heavy,
                                    meteor,
                                    lethal,
                                    ..
                                } => {
                                    if *attacker == 0 {
                                        self.training_last_hit = *damage;
                                        self.training_max_combo = self
                                            .training_max_combo
                                            .max(self.fighters[0].combo_hits);
                                    }
                                    if *lethal {
                                        self.camera.add_trauma(0.68);
                                        self.camera.add_impact_zoom(0.48);
                                        self.sound.play_lethal_hit();
                                        web_vibrate(40);
                                    } else {
                                        self.camera.add_trauma(if *heavy { 0.42 } else { 0.16 });
                                        if *charge >= 0.45 {
                                            self.camera.add_impact_zoom(0.24);
                                        }
                                        self.sound.play_hit(*heavy, *meteor);
                                        web_vibrate(if *heavy { 28 } else { 12 });
                                    }
                                    let (text, color, big) = if *meteor {
                                        (
                                            format!("SPIKE! +{:.0}%", damage),
                                            [0.30, 0.94, 1.0, 1.0],
                                            true,
                                        )
                                    } else if *lethal {
                                        (
                                            format!("FINISH! +{:.0}%", damage),
                                            [1.0, 0.34, 0.28, 1.0],
                                            true,
                                        )
                                    } else if *charge >= 0.45 {
                                        (
                                            format!("CHARGED! +{:.0}%", damage),
                                            [1.0, 0.88, 0.28, 1.0],
                                            true,
                                        )
                                    } else if *heavy {
                                        (
                                            format!("SMASH! +{:.0}%", damage),
                                            [1.0, 0.82, 0.25, 1.0],
                                            true,
                                        )
                                    } else {
                                        (format!("+{:.0}%", damage), [0.98, 0.98, 1.0, 1.0], false)
                                    };
                                    self.popups.push(FloatingPopup {
                                        pos: *contact + Vec3::Y * 0.25,
                                        text,
                                        color,
                                        age: 0.0,
                                        ttl: if big { 0.78 } else { 0.52 },
                                        big,
                                    });
                                }
                                CombatEvent::Shield { contact, broke } => {
                                    self.sound.play_shield(*broke);
                                    self.camera.add_trauma(if *broke { 0.45 } else { 0.12 });
                                    if *broke {
                                        self.popups.push(FloatingPopup {
                                            pos: *contact + Vec3::Y * 0.35,
                                            text: "SHIELD BREAK!".into(),
                                            color: [1.0, 0.55, 0.2, 1.0],
                                            age: 0.0,
                                            ttl: 0.8,
                                            big: true,
                                        });
                                    }
                                }
                                CombatEvent::Parry { contact, .. } => {
                                    parried.push(*contact);
                                }
                                CombatEvent::Evade { pos, .. } => {
                                    self.sound.play_dodge();
                                    self.popups.push(FloatingPopup {
                                        pos: *pos + Vec3::Y * 0.25,
                                        text: "DODGE!".into(),
                                        color: [0.32, 0.94, 1.0, 1.0],
                                        age: 0.0,
                                        ttl: 0.55,
                                        big: false,
                                    });
                                }
                                CombatEvent::Clash { pos } => {
                                    self.camera.add_trauma(0.32);
                                    self.sound.play_clash();
                                    self.popups.push(FloatingPopup {
                                        pos: *pos + Vec3::Y * 0.35,
                                        text: "CLASH!".into(),
                                        color: [1.0, 0.88, 0.30, 1.0],
                                        age: 0.0,
                                        ttl: 0.65,
                                        big: true,
                                    });
                                }
                                CombatEvent::Ko { victim, killer, .. } => {
                                    self.camera.add_trauma(0.85);
                                    self.sound.play_ko();
                                    web_vibrate(55);
                                    if self.mode == MatchMode::Training {
                                        self.fighters[*victim].stocks = self.stock_count.max(1);
                                        if *victim == 1 {
                                            self.fighters[*victim].respawn_percent =
                                                self.training_dummy_pct;
                                        }
                                        self.fighters[*victim].action =
                                            Action::RespawnWait { timer: 0.40 };
                                    } else if self.fighters[*victim].stocks == 0 {
                                        self.ko_banner_timer = 1.25;
                                        self.ko_banner_text = "GAME!".into();
                                    } else {
                                        self.ko_banner_timer = 1.45;
                                        self.ko_banner_text = if killer == victim {
                                            "K.O.!  SELF-DESTRUCT".into()
                                        } else {
                                            format!("K.O.!  {}", self.fighters[*killer].spec.name)
                                        };
                                    }
                                }
                            }
                        }

                        for contact in parried {
                            self.on_parry(contact);
                        }

                        if self.mode != MatchMode::Training
                            && self.finish_slowmo.is_none()
                            && (self.fighters[0].stocks == 0 || self.fighters[1].stocks == 0)
                        {
                            let win = if self.fighters[0].stocks > 0 { 0 } else { 1 };
                            self.finish_slowmo = Some((win, 0.80));
                            break;
                        }
                    }
                    if !self.chain_authority
                        && self.mode != MatchMode::Training
                        && !self.sudden_death
                        && self.finish_slowmo.is_none()
                        && self.match_clock <= 0.0
                        && self.screen == Screen::Fight
                    {
                        let [a, b] = &self.fighters;
                        match timeout_winner([a.stocks, b.stocks], [a.percent, b.percent]) {
                            Some(win) => self.finish_match(win),
                            None => self.enter_sudden_death(engine, queue),
                        }
                    }

                    if self.screen == Screen::Fight {
                        let p0 = self.fighters[0].body.position;
                        let p1 = self.fighters[1].body.position;
                        let focus_center =
                            Vec3::new((p0.x + p1.x) * 0.5, ((p0.y + p1.y) * 0.5).max(0.5), 0.0);
                        let focus_r = ((p0 - p1).length() * 0.5 + 3.0).clamp(5.0, 13.0);
                        engine.set_shadow_focus(focus_center, focus_r);
                        self.camera.update_fight(
                            [p0, p1],
                            [
                                self.fighters[0].body.velocity,
                                self.fighters[1].body.velocity,
                            ],
                            [self.fighters[0].is_alive(), self.fighters[1].is_alive()],
                            dt,
                            self.show_touch_pad,
                        );
                    }
                }
            }
            Screen::Pause => {
                // World stays frozen cleanly while pause menu overlays!
            }
            Screen::Victory => {
                self.accum += dt;
                while self.accum >= STEP {
                    self.accum -= STEP;
                    let av0 = &self.avatars[self.p1_pick];
                    let av1 = &self.avatars[self.p2_pick];
                    self.fighters[0].step(
                        av0,
                        &self.clips,
                        &self.stage,
                        Input::default(),
                        STEP,
                        false,
                    );
                    self.fighters[1].step(
                        av1,
                        &self.clips,
                        &self.stage,
                        Input::default(),
                        STEP,
                        false,
                    );
                }
                let w_idx = self.winner.unwrap_or(0);
                self.camera
                    .update_victory(self.fighters[w_idx].body.position, dt);
            }
        }

        self.just_pressed_keys.clear();
        self.touch_jump_pulse = false;
        self.touch_attack_pulse = false;
        self.touch_dodge_pulse = false;
        self.touch_special_pulse = false;
        self.touch_grab_pulse = false;
        self.touch_slide_pulse = false;

        self.upload_character_visuals(engine, queue);

        let frame = self.camera.frame_view(width, height, self.time, dt);

        // Build UI overlay for this frame.
        let touch_points = self.touch_points_for_ui();
        let model = UiModel {
            screen: self.screen,
            show_controls: self.show_controls,
            show_touch_pad: self.show_touch_pad,
            touch_stick_vec: self.stick_vec,
            touch_stick_origin: self.stick_origin,
            touch_stick_active: self.stick_touch_id.is_some(),
            touch_points: &touch_points,
            safe_inset: self.safe_inset,
            muted: self.sound.is_muted(),
            width: width.max(1) as f32,
            height: height.max(1) as f32,
            cursor: self.cursor,
            time: self.time,
            specs: &self.specs,
            portraits: &self.portraits,
            p1_pick: self.p1_pick,
            p2_pick: self.p2_pick,
            active_slot: self.active_slot,
            mode: self.mode,
            difficulty: self.difficulty,
            stock_count: self.stock_count,
            sudden_death: self.sudden_death,
            training_last_hit: self.training_last_hit,
            training_max_combo: self.training_max_combo,
            training_dummy_pct: self.training_dummy_pct,
            intro_elapsed: self.intro_elapsed,
            boot_reveal: self.boot_reveal,
            title_online_open: self.title_online_open,
            title_menu_scroll: self.title_menu_scroll,
            match_clock: self.match_clock,
            ko_banner_timer: self.ko_banner_timer,
            ko_banner_text: &self.ko_banner_text,
            winner: self.winner,
            scores: self.scores,
            fighters: &self.fighters,
            popups: &self.popups,
            status_toast: self
                .status_toast
                .as_ref()
                .map(|(m, c, t)| (m.as_str(), *c, *t)),
            frame: &frame,
            stage: &self.stage,
            queue_status: &self.net.session.status,
            queue_waiting: self.net.session.waiting,
            queue_need: self.net.session.need,
            online_slot: self.net.session.slot,
            online_host: self.net.session.host,
        };
        let out = build_ui(
            &model,
            &|px, s| engine.measure_text(px, s),
            &mut self.ui_list,
        );
        self.hit_regions = out.regions;
        self.touch_buttons = out.touch_buttons;
        self.touch_stick_zone = out.touch_stick;
        self.title_scroll_max = out.title_scroll_max;
        self.title_menu_scroll = self.title_menu_scroll.clamp(0.0, self.title_scroll_max);
        engine.set_ui(device, queue, &mut self.ui_list);

        if self.stage.kind == StageKind::Island {
            let (sun, sky, fills) = crate::island::daylight(self.time);
            engine.set_lighting(sun, sky, fills);
        }

        frame
    }

    /// Pauses the intro or the fight, or returns to whichever of the two was paused, so
    /// pausing during the countdown does not skip it.
    fn toggle_pause(&mut self) {
        match self.screen {
            Screen::Intro | Screen::Fight => {
                self.paused_from = self.screen;
                self.screen = Screen::Pause;
                self.edge_latch = [EdgeLatch::default(); 2];
            }
            Screen::Pause => self.screen = self.paused_from,
            Screen::Title | Screen::Select | Screen::Victory | Screen::Queue => {}
        }
    }

    /// Feedback for a Perfect Shield: bell, zoom and a clear "PARRY!" callout.
    fn on_parry(&mut self, contact: Vec3) {
        self.sound.play_parry();
        self.camera.add_trauma(0.28);
        self.camera.add_impact_zoom(0.38);
        self.popups.push(FloatingPopup {
            pos: contact + Vec3::Y * 0.4,
            text: "PARRY!".into(),
            color: [1.0, 0.95, 0.55, 1.0],
            age: 0.0,
            ttl: 0.95,
            big: true,
        });
    }

    pub fn enter_sudden_death(&mut self, engine: &mut Engine, queue: &wgpu::Queue) {
        self.sudden_death = true;
        self.ko_banner_timer = 1.65;
        self.ko_banner_text = "SUDDEN DEATH!".into();
        for (idx, (spawn_x, right)) in [(-3.0_f32, true), (3.0_f32, false)].into_iter().enumerate()
        {
            self.fighters[idx].reset_for_match_stocks(spawn_x, right, 1);
            self.fighters[idx].percent = 300.0;
            self.fighters[idx].peak_percent = 300.0;
            self.fighters[idx].invuln = 0.75;
            let color = Vec3::from_array(self.fighters[idx].spec.accent);
            engine.spawn_burst(
                queue,
                &Burst::shockwave_flash(Vec3::new(spawn_x, 0.9, 0.0), color, 1.8),
            );
        }
        self.camera.snap_fight();
        self.camera.add_trauma(0.45);
        self.sound.play_sudden_death();
    }

    pub fn finish_match(&mut self, win_idx: usize) {
        let lose_idx = 1 - win_idx;
        self.winner = Some(win_idx);
        self.scores[win_idx] = self.scores[win_idx].saturating_add(1);
        self.screen = Screen::Victory;
        self.fighters[win_idx].action = Action::Win;
        self.fighters[win_idx].body.position = Vec3::new(0.8, 0.0, 0.0);
        self.fighters[win_idx].body.velocity = Vec3::ZERO;
        self.fighters[win_idx].body.grounded = true;
        self.fighters[win_idx].body.face_right = true;
        self.fighters[win_idx].reset_springs();
        self.fighters[lose_idx].action = Action::Defeat;
        self.fighters[lose_idx].body.position = Vec3::new(2.15, 0.0, -2.1);
        self.fighters[lose_idx].body.velocity = Vec3::ZERO;
        self.fighters[lose_idx].body.grounded = true;
        self.fighters[lose_idx].body.face_right = false;
        self.fighters[lose_idx].reset_springs();
        self.sound.play_victory();
    }

    fn upload_character_visuals(&self, engine: &mut Engine, queue: &wgpu::Queue) {
        let c0 = self.char_ids[self.p1_pick];
        let c1 = if self.p1_pick == self.p2_pick {
            self.mirror_char_ids[self.p2_pick].unwrap_or(c0)
        } else {
            self.char_ids[self.p2_pick]
        };
        let ids = [c0, c1];
        for (idx, &cid) in ids.iter().enumerate() {
            let f = &self.fighters[idx];
            let visible = !matches!(f.action, Action::RespawnWait { .. }) && f.stocks > 0
                || matches!(
                    self.screen,
                    Screen::Victory | Screen::Title | Screen::Select
                );
            engine.set_character_visible(cid, visible);
            engine.set_character_palette(queue, cid, &f.palette);

            let invuln_pulse = if f.invuln > 0.0 {
                0.5 + 0.5 * (self.time * 18.0).sin()
            } else {
                0.0
            };
            let charge = f.is_charging_smash();
            let charge_pulse = 0.5 + 0.5 * (self.time * 26.0).sin();
            let flash = if f.flash_timer > 0.0 {
                [1.0, 0.96, 0.9, 0.85]
            } else if charge > 0.0 {
                [
                    1.0,
                    0.86,
                    0.24,
                    (0.14 + 0.34 * charge) * (0.55 + 0.45 * charge_pulse),
                ]
            } else if f.invuln > 0.0 {
                [0.45, 0.94, 1.0, 0.24 * invuln_pulse]
            } else {
                [1.0, 1.0, 1.0, 0.0]
            };
            let accent = f.spec.accent;
            let rim = if charge > 0.0 {
                [1.0, 0.88, 0.28, 0.72 + 0.28 * charge_pulse]
            } else if f.is_dodging() {
                [0.24, 0.94, 1.0, 0.98]
            } else if f.invuln > 0.0 {
                [0.42, 0.94, 1.0, 0.72 + 0.28 * invuln_pulse]
            } else {
                [accent[0], accent[1], accent[2], 0.42]
            };
            engine.set_character_style(queue, cid, flash, rim);
        }
    }

    fn handle_menu_keys(
        &mut self,
        engine: &mut Engine,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) {
        if self.just_pressed_keys.contains(&KeyCode::KeyT) {
            self.show_touch_pad = !self.show_touch_pad;
            self.touch_override = Some(self.show_touch_pad);
        }
        if self.just_pressed_keys.contains(&KeyCode::KeyM) {
            self.sound.toggle_mute();
        }
        if self.just_pressed_keys.contains(&KeyCode::KeyC)
            && matches!(self.screen, Screen::Title | Screen::Select | Screen::Pause)
        {
            self.show_controls = !self.show_controls;
        }

        let pad0 = self.pad_actions[0];
        let esc = self.just_pressed_keys.contains(&KeyCode::Escape) || pad0.cancel;
        let pause_key = self.just_pressed_keys.contains(&KeyCode::KeyP) || pad0.pause;
        let confirm = self.just_pressed_keys.contains(&KeyCode::Enter)
            || self.just_pressed_keys.contains(&KeyCode::Space)
            || pad0.confirm;

        if self.show_controls {
            if esc || confirm {
                self.show_controls = false;
            }
            return;
        }

        match self.screen {
            Screen::Title => {
                if confirm {
                    self.apply_action(UiAction::PlayVsCpu, engine, device, queue);
                }
            }
            Screen::Queue => {
                if esc {
                    self.apply_action(UiAction::CancelQueue, engine, device, queue);
                }
            }
            Screen::Select => {
                if esc {
                    self.apply_action(UiAction::BackToTitle, engine, device, queue);
                } else if self.just_pressed_keys.contains(&KeyCode::ArrowLeft)
                    || self.just_pressed_keys.contains(&KeyCode::KeyA)
                    || pad0.nav_left
                {
                    let n = self.specs.len();
                    let next = if self.active_slot == 0 {
                        (self.p1_pick + n - 1) % n
                    } else {
                        (self.p2_pick + n - 1) % n
                    };
                    self.apply_action(UiAction::PickFighter(next), engine, device, queue);
                } else if self.just_pressed_keys.contains(&KeyCode::ArrowRight)
                    || self.just_pressed_keys.contains(&KeyCode::KeyD)
                    || pad0.nav_right
                {
                    let n = self.specs.len();
                    let next = if self.active_slot == 0 {
                        (self.p1_pick + 1) % n
                    } else {
                        (self.p2_pick + 1) % n
                    };
                    self.apply_action(UiAction::PickFighter(next), engine, device, queue);
                } else if self.just_pressed_keys.contains(&KeyCode::KeyR) {
                    self.apply_action(
                        UiAction::RandomFighter(self.active_slot),
                        engine,
                        device,
                        queue,
                    );
                } else if self.just_pressed_keys.contains(&KeyCode::KeyG) {
                    self.apply_action(UiAction::CycleStage, engine, device, queue);
                } else if self.just_pressed_keys.contains(&KeyCode::Tab) && !self.mode.is_online() {
                    self.active_slot = 1 - self.active_slot;
                } else if confirm {
                    self.apply_action(UiAction::StartMatch, engine, device, queue);
                }
            }
            Screen::Intro => {
                if esc || pause_key {
                    self.toggle_pause();
                }
            }
            Screen::Fight => {
                if esc || pause_key {
                    self.toggle_pause();
                } else if self.mode == MatchMode::Training {
                    if self.just_pressed_keys.contains(&KeyCode::KeyT) {
                        self.apply_action(UiAction::TrainingReset, engine, device, queue);
                    } else if self.just_pressed_keys.contains(&KeyCode::KeyY) {
                        self.apply_action(UiAction::TrainingCycleDummyPct, engine, device, queue);
                    }
                }
            }
            Screen::Pause => {
                if esc || pause_key {
                    self.toggle_pause();
                }
            }
            Screen::Victory => {
                if confirm {
                    self.apply_action(UiAction::Rematch, engine, device, queue);
                } else if esc {
                    self.apply_action(UiAction::BackToTitle, engine, device, queue);
                }
            }
        }
    }

    pub fn handle_pointer_click(
        &mut self,
        x: f32,
        y: f32,
        engine: &mut Engine,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) {
        self.cursor = [x, y];
        self.sound.unlock();
        for b in &self.touch_buttons {
            if b.rect.contains(x, y) {
                match b.control {
                    TouchControl::Jump => self.touch_jump_pulse = true,
                    TouchControl::Attack => self.touch_attack_pulse = true,
                    TouchControl::Dodge => {
                        // Hold = shield. Pulse dodge when directed (roll / air dodge) or with DROP
                        // (spot). Neutral grounded press alone must not steal the shield raise.
                        let directed = self.stick_vec[0].abs() > 0.35
                            || self.stick_vec[1].abs() > 0.35
                            || self.is_touch_held(TouchControl::Down);
                        if directed {
                            self.touch_dodge_pulse = true;
                        }
                    }
                    TouchControl::Special => self.touch_special_pulse = true,
                    TouchControl::Grab => self.touch_grab_pulse = true,
                    TouchControl::Slide => self.touch_slide_pulse = true,
                    TouchControl::Down | TouchControl::Sprint => {}
                }
                return;
            }
        }
        // Check from top (last drawn = modals/buttons) down.
        let hit = self
            .hit_regions
            .iter()
            .rev()
            .find(|r| r.rect.contains(x, y))
            .map(|r| r.action);
        if let Some(action) = hit {
            self.apply_action(action, engine, device, queue);
        }
    }

    pub fn apply_action(
        &mut self,
        action: UiAction,
        engine: &mut Engine,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) {
        self.sound.play_ui(matches!(
            action,
            UiAction::PlayVsCpu
                | UiAction::Play2P
                | UiAction::PlayTraining
                | UiAction::ToggleOnlineMenu
                | UiAction::Queue1v1
                | UiAction::Queue2v2
                | UiAction::StartMatch
                | UiAction::Rematch
                | UiAction::RestartMatch
        ));
        match action {
            UiAction::PlayVsCpu => {
                self.mode = MatchMode::VsCpu;
                self.active_slot = 0;
                self.screen = Screen::Select;
            }
            UiAction::Play2P => {
                self.mode = MatchMode::Local2P;
                self.active_slot = 0;
                self.screen = Screen::Select;
            }
            UiAction::PlayTraining => {
                self.mode = MatchMode::Training;
                self.active_slot = 0;
                self.screen = Screen::Select;
            }
            UiAction::ToggleOnlineMenu => {
                self.title_online_open = !self.title_online_open;
                // Keep the expanded rows in view when opening PVP.
                if self.title_online_open {
                    self.title_menu_scroll = 0.0;
                }
            }
            UiAction::Queue1v1 => {
                self.title_online_open = false;
                self.mode = MatchMode::Online1v1;
                self.active_slot = 0;
                self.screen = Screen::Select;
                self.set_toast(
                    "PICK YOUR PILOT · THEN FIND MATCH",
                    [1.0, 0.78, 0.18, 1.0],
                    2.2,
                );
                let _ = self.sync_active_fighters(engine, device, queue);
                self.pose_for_menu(queue, engine);
            }
            UiAction::Queue2v2 => {
                self.title_online_open = false;
                self.mode = MatchMode::Online2v2;
                self.active_slot = 0;
                self.screen = Screen::Select;
                self.set_toast(
                    "PICK YOUR PILOT · THEN FIND 2V2",
                    [1.0, 0.78, 0.18, 1.0],
                    2.2,
                );
                let _ = self.sync_active_fighters(engine, device, queue);
                self.pose_for_menu(queue, engine);
            }
            UiAction::CancelQueue => {
                self.net.cancel();
                self.boot_reveal = 3.0;
                self.screen = Screen::Title;
            }
            UiAction::OpenSelect => {
                if self.mode.is_online()
                    && (self.net.session.matched
                        || matches!(
                            self.screen,
                            Screen::Queue
                                | Screen::Intro
                                | Screen::Fight
                                | Screen::Pause
                                | Screen::Victory
                        ))
                {
                    self.net.cancel();
                }
                self.screen = Screen::Select;
                let _ = self.sync_active_fighters(engine, device, queue);
                self.pose_for_menu(queue, engine);
            }
            UiAction::ToggleControls => {
                self.show_controls = !self.show_controls;
            }
            UiAction::ToggleDifficulty => {
                self.difficulty = self.difficulty.next();
            }
            UiAction::CycleMode => {
                self.mode = self.mode.next();
            }
            UiAction::CycleStage => {
                let next_kind = self.stage.kind.next();
                self.stage = StageGeometry::for_kind(next_kind);
                let scene = build_epic_stage(&self.stage);
                engine.set_scene(device, &scene);
                engine.post = post_for_stage(next_kind);
                self.set_toast(
                    format!("STAGE: {}", next_kind.name().to_uppercase()),
                    [0.68, 0.58, 1.0, 1.0],
                    2.0,
                );
            }
            UiAction::CycleStocks => {
                self.stock_count = match self.stock_count {
                    3 => 5,
                    5 => 1,
                    _ => 3,
                };
            }
            UiAction::TrainingReset => {
                self.training_last_hit = 0.0;
                self.training_max_combo = 0;
                self.popups.clear();
                self.fighters[0].reset_for_match_stocks(-2.5, true, self.stock_count);
                self.fighters[1].reset_for_match_stocks(2.5, false, self.stock_count);
                self.projectiles.clear();
                self.fighters[1].respawn_percent = self.training_dummy_pct;
                self.fighters[1].percent = self.training_dummy_pct;
                let av0 = &self.avatars[self.p1_pick];
                let av1 = &self.avatars[self.p2_pick];
                self.fighters[0].step(av0, &self.clips, &self.stage, Input::default(), STEP, false);
                self.fighters[1].step(av1, &self.clips, &self.stage, Input::default(), STEP, false);
                engine.spawn_burst(
                    queue,
                    &Burst::spawn_ring(Vec3::new(-2.5, 0.6, 0.0), Vec3::new(0.24, 0.90, 1.0)),
                );
                engine.spawn_burst(
                    queue,
                    &Burst::spawn_ring(Vec3::new(2.5, 0.6, 0.0), Vec3::new(1.0, 0.34, 0.48)),
                );
                self.camera.snap_fight();
                self.set_toast("TRAINING RESET", [0.35, 0.94, 1.0, 1.0], 1.4);
            }
            UiAction::TrainingCycleDummyPct => {
                self.training_dummy_pct = match self.training_dummy_pct as i32 {
                    0 => 50.0,
                    50 => 100.0,
                    _ => 0.0,
                };
                self.fighters[1].respawn_percent = self.training_dummy_pct;
                self.fighters[1].percent = self.training_dummy_pct;
                self.set_toast(
                    format!("DUMMY DAMAGE: {:.0}%", self.training_dummy_pct),
                    [1.0, 0.84, 0.28, 1.0],
                    1.6,
                );
            }
            UiAction::SelectSlot(slot) => {
                self.active_slot = slot.min(1);
            }
            UiAction::PickFighter(idx) => {
                if idx < self.specs.len() {
                    if self.active_slot == 0 {
                        self.p1_pick = idx;
                        if self.mode == MatchMode::Local2P {
                            self.active_slot = 1;
                        }
                    } else {
                        self.p2_pick = idx;
                    }
                    let _ = self.sync_active_fighters(engine, device, queue);
                    self.pose_for_menu(queue, engine);
                }
            }
            UiAction::RandomFighter(slot) => {
                let n = self.specs.len();
                if n > 1 {
                    let slot = slot.min(1);
                    let cur = if slot == 0 {
                        self.p1_pick
                    } else {
                        self.p2_pick
                    };
                    let seed = ((self.time * 1000.0) as usize)
                        .wrapping_add(self.p1_pick * 7 + self.p2_pick * 13 + slot * 3 + 1);
                    let mut next = seed % n;
                    if next == cur {
                        next = (next + 1) % n;
                    }
                    if slot == 0 {
                        self.p1_pick = next;
                    } else {
                        self.p2_pick = next;
                    }
                    let _ = self.sync_active_fighters(engine, device, queue);
                    self.pose_for_menu(queue, engine);
                }
            }
            UiAction::StartMatch => {
                if self.mode.is_online() {
                    let mode = match self.mode {
                        MatchMode::Online2v2 => QueueMode::Twos,
                        _ => QueueMode::Ones,
                    };
                    self.screen = Screen::Queue;
                    self.scores = [0, 0];
                    self.net.connect_and_queue(
                        mode,
                        "Pilot",
                        self.p1_pick as u8,
                        self.stage.kind.index(),
                        self.stock_count,
                    );
                } else {
                    self.begin_match(engine, device, queue, false);
                }
            }
            UiAction::Rematch | UiAction::RestartMatch => {
                if self.mode.is_online() {
                    // Leave the finished room before the next queue, or the server
                    // still treats this pilot as already in a match.
                    self.net.cancel();
                    let mode = match self.mode {
                        MatchMode::Online2v2 => QueueMode::Twos,
                        _ => QueueMode::Ones,
                    };
                    self.screen = Screen::Queue;
                    self.scores = [0, 0];
                    self.net.connect_and_queue(
                        mode,
                        "Pilot",
                        self.p1_pick as u8,
                        self.stage.kind.index(),
                        self.stock_count,
                    );
                } else {
                    self.begin_match(engine, device, queue, false);
                }
            }
            UiAction::BackToTitle => {
                if self.mode.is_online() {
                    self.net.cancel();
                }
                self.scores = [0, 0];
                self.show_controls = false;
                self.boot_reveal = 3.0;
                self.screen = Screen::Title;
                let _ = self.sync_active_fighters(engine, device, queue);
                self.pose_for_menu(queue, engine);
            }
            UiAction::Resume => {
                if self.screen == Screen::Pause {
                    self.toggle_pause();
                }
            }
            UiAction::TogglePause => self.toggle_pause(),
            UiAction::ToggleTouchPad => {
                self.show_touch_pad = !self.show_touch_pad;
                self.touch_override = Some(self.show_touch_pad);
            }
            UiAction::ToggleMute => {
                self.sound.toggle_mute();
            }
        }
    }
}

fn fighter_to_snap(slot: u8, f: &Fighter) -> FighterSnap {
    let anim = match f.action {
        Action::LedgeClimb { timer, .. } => timer,
        Action::Attack { timer, .. } | Action::Land { timer } | Action::Dodge { timer, .. } => {
            timer
        }
        Action::Hitstun { timer } | Action::Tumble { timer } => timer,
        _ => f.anim_time_for_net(),
    };
    FighterSnap {
        slot,
        x: f.body.position.x,
        y: f.body.position.y,
        vx: f.body.velocity.x,
        vy: f.body.velocity.y,
        percent: f.percent,
        stocks: f.stocks,
        face: if f.body.face_right { 1 } else { -1 },
        alive: f.is_alive(),
        action: action_to_u8(f.action),
        anim,
        kind: match f.action {
            Action::Attack { kind, .. } => move_to_u8(kind),
            _ => 0,
        },
        shield: f.shield_points(),
    }
}

fn apply_fighter_snap(f: &mut Fighter, s: &FighterSnap) {
    f.body.position.x = s.x;
    f.body.position.y = s.y;
    f.body.velocity.x = s.vx;
    f.body.velocity.y = s.vy;
    f.percent = s.percent;
    f.stocks = s.stocks;
    f.body.face_right = s.face >= 0;
    f.action = action_from_snap(s);
    f.set_anim_time_from_net(s.anim);
    f.apply_net_shield(s.shield);
}

fn action_to_u8(a: Action) -> u8 {
    match a {
        Action::Idle => 0,
        Action::Walk | Action::WalkToRun { .. } => 1,
        Action::Run => 2,
        Action::Jump | Action::DoubleJump => 3,
        Action::Fall => 4,
        Action::Land { .. } => 5,
        Action::Attack { .. } | Action::ChargeSmash { .. } => 6,
        Action::Dodge { .. } => 7,
        Action::Hitstun { .. } => 8,
        Action::Tumble { .. } => 9,
        Action::RespawnWait { .. } => 10,
        Action::Win => 11,
        Action::Defeat => 12,
        Action::LedgeHang { .. } => 13,
        Action::LedgeClimb { .. } => 14,
    }
}

fn action_from_snap(s: &FighterSnap) -> Action {
    let inward = if s.face >= 0 { 1.0 } else { -1.0 };
    // Reconstruct ledge lip from snapped body so guests keep the hang/climb pose.
    let edge_x = s.x + inward * 0.08;
    let top = s.y + 1.55;
    match s.action {
        1 => Action::Walk,
        2 => Action::Run,
        3 => Action::Jump,
        4 => Action::Fall,
        5 => Action::Land {
            timer: s.anim.max(0.08),
        },
        6 => Action::Attack {
            kind: move_from_u8(s.kind),
            timer: s.anim.max(0.05),
            swing_id: 0,
        },
        7 => Action::Dodge {
            timer: s.anim.max(0.05),
            air: false,
        },
        8 => Action::Hitstun {
            timer: s.anim.max(0.08),
        },
        9 => Action::Tumble {
            timer: s.anim.max(0.1),
        },
        10 => Action::RespawnWait { timer: 0.5 },
        11 => Action::Win,
        12 => Action::Defeat,
        13 => Action::LedgeHang {
            edge_x,
            inward,
            top,
        },
        14 => Action::LedgeClimb {
            timer: s.anim.max(0.0),
            edge_x,
            inward,
            top,
        },
        _ => Action::Idle,
    }
}

fn move_to_u8(kind: crate::fighter::MoveKind) -> u8 {
    use crate::fighter::MoveKind::*;
    match kind {
        Jab => 0,
        Smash => 1,
        FTilt => 2,
        UpTilt => 3,
        UpSmash => 4,
        DownSweep => 5,
        DownSmash => 6,
        Nair => 7,
        Fair => 8,
        Bair => 9,
        Uair => 10,
        Dair => 11,
        Slide => 12,
        Dive => 13,
        Grab => 14,
        SpecialN => 15,
        SpecialS => 16,
        SpecialU => 17,
        SpecialD => 18,
    }
}

fn move_from_u8(kind: u8) -> crate::fighter::MoveKind {
    use crate::fighter::MoveKind::*;
    match kind {
        1 => Smash,
        2 => FTilt,
        3 => UpTilt,
        4 => UpSmash,
        5 => DownSweep,
        6 => DownSmash,
        7 => Nair,
        8 => Fair,
        9 => Bair,
        10 => Uair,
        11 => Dair,
        12 => Slide,
        13 => Dive,
        14 => Grab,
        15 => SpecialN,
        16 => SpecialS,
        17 => SpecialU,
        18 => SpecialD,
        _ => Jab,
    }
}

/// Who wins when the clock runs out: more stocks, then the lower damage as shown on the
/// HUD. `None` is a true tie, which goes to sudden death.
pub(crate) fn timeout_winner(stocks: [u8; 2], percent: [f32; 2]) -> Option<usize> {
    if stocks[0] != stocks[1] {
        return Some(if stocks[0] > stocks[1] { 0 } else { 1 });
    }
    let (p0, p1) = (percent[0].round(), percent[1].round());
    if p0 == p1 {
        None
    } else {
        Some(if p0 < p1 { 0 } else { 1 })
    }
}

#[allow(dead_code)]
enum InitEvent {
    Ready {
        session: Box<Session>,
        world: Box<ArenaWorld>,
    },
    Failed(String),
}

/// Deduplicates left-button presses so winit's chorded `pointermove` button events
/// while held down and synthetic mouse events right after touch taps never double-fire UI actions.
#[derive(Clone, Copy, Debug)]
struct PointerDedup {
    left_down: bool,
    last_touch_time: f32,
    last_click_time: f32,
}

impl Default for PointerDedup {
    fn default() -> Self {
        Self {
            left_down: false,
            last_touch_time: -10.0,
            last_click_time: -10.0,
        }
    }
}

impl PointerDedup {
    fn on_mouse_left(&mut self, pressed: bool, now: f32) -> bool {
        if pressed {
            let duplicate = self.left_down
                || (now - self.last_touch_time) < 0.25
                || (now - self.last_click_time) < 0.035;
            self.left_down = true;
            if duplicate {
                return false;
            }
            self.last_click_time = now;
            true
        } else {
            self.left_down = false;
            false
        }
    }

    fn on_touch_start(&mut self, now: f32) {
        self.last_touch_time = now;
    }
}

struct AppRunner {
    args: LaunchArgs,
    #[allow(dead_code)]
    proxy: winit::event_loop::EventLoopProxy<InitEvent>,
    window: Option<Arc<Window>>,
    session: Option<Session>,
    world: Option<ArenaWorld>,
    clock: Clock,
    pointer: PointerDedup,
    init_started: bool,
    fatal: Option<String>,
}

impl ApplicationHandler<InitEvent> for AppRunner {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.init_started {
            return;
        }
        self.init_started = true;

        #[allow(unused_mut)]
        let mut attrs =
            Window::default_attributes().with_title("Astral Clash — 3D VRM Platform Fighter");

        #[cfg(not(target_arch = "wasm32"))]
        {
            attrs = attrs.with_inner_size(winit::dpi::LogicalSize::new(1280.0, 720.0));
        }

        #[cfg(target_arch = "wasm32")]
        {
            use wasm_bindgen::JsCast;
            use winit::platform::web::WindowAttributesExtWebSys;
            if let Some(win) = web_sys::window() {
                let lw = win
                    .inner_width()
                    .ok()
                    .and_then(|v| v.as_f64())
                    .unwrap_or(1280.0)
                    .max(320.0);
                let lh = win
                    .inner_height()
                    .ok()
                    .and_then(|v| v.as_f64())
                    .unwrap_or(720.0)
                    .max(240.0);
                attrs = attrs.with_inner_size(winit::dpi::LogicalSize::new(lw, lh));
                if let Some(doc) = win.document() {
                    if let Some(el) = doc.get_element_by_id("arena-canvas") {
                        if let Ok(canvas) = el.dyn_into::<web_sys::HtmlCanvasElement>() {
                            attrs = attrs.with_canvas(Some(canvas));
                        }
                    }
                }
            }
        }

        let window = Arc::new(
            event_loop
                .create_window(attrs)
                .expect("failed to create arena window"),
        );
        self.window = Some(window.clone());
        let display = event_loop.owned_display_handle();
        let args = self.args.clone();

        #[cfg(not(target_arch = "wasm32"))]
        {
            let mut progress = |_p: f32, _msg: &str| {};
            let res = pollster::block_on(async move {
                let stage = StageGeometry::for_kind(StageKind::Island);
                let scene = build_epic_stage(&stage);
                let mut session = Session::open(display, window.clone(), &scene).await?;
                let assets = load_all_assets(&mut progress).await?;
                let mut world = ArenaWorld::build(
                    &mut session.engine,
                    &session.device,
                    &session.queue,
                    stage,
                    assets,
                )?;
                if args.autostart_match {
                    world.begin_match(&mut session.engine, &session.device, &session.queue, true);
                }
                Ok::<_, anyhow::Error>((session, world))
            });
            match res {
                Ok((session, world)) => {
                    self.session = Some(session);
                    self.world = Some(world);
                    self.clock = Clock::new();
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                }
                Err(e) => {
                    log::error!("Startup failed: {e:#}");
                    self.fatal = Some(format!("{e:#}"));
                    event_loop.exit();
                }
            }
        }

        #[cfg(target_arch = "wasm32")]
        {
            let proxy = self.proxy.clone();
            wasm_bindgen_futures::spawn_local(async move {
                let mut progress = |p: f32, msg: &str| report_web_progress(p, msg);
                let res: Result<(Session, ArenaWorld)> = async {
                    // Progress is silent power for the HTML boot ritual — no "loading" copy.
                    report_web_progress(0.08, "");
                    let stage = StageGeometry::for_kind(StageKind::Island);
                    let scene = build_epic_stage(&stage);
                    let mut session = Session::open(display, window.clone(), &scene).await?;
                    report_web_progress(0.22, "");
                    let assets = load_all_assets(&mut progress).await?;
                    report_web_progress(0.96, "");
                    let mut world = ArenaWorld::build(
                        &mut session.engine,
                        &session.device,
                        &session.queue,
                        stage,
                        assets,
                    )?;
                    if args.autostart_match {
                        world.begin_match(
                            &mut session.engine,
                            &session.device,
                            &session.queue,
                            true,
                        );
                    }
                    report_web_progress(1.0, "");
                    Ok((session, world))
                }
                .await;

                match res {
                    Ok((session, world)) => {
                        let _ = proxy.send_event(InitEvent::Ready {
                            session: Box::new(session),
                            world: Box::new(world),
                        });
                    }
                    Err(e) => {
                        let msg = format!("{e:#}");
                        log::error!("WebGPU startup failed: {msg}");
                        report_web_error(&msg);
                        let _ = proxy.send_event(InitEvent::Failed(msg));
                    }
                }
            });
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: InitEvent) {
        match event {
            InitEvent::Ready { session, world } => {
                self.session = Some(*session);
                self.world = Some(*world);
                self.clock = Clock::new();
                if let Some(w) = &self.window {
                    let size = w.inner_size();
                    if let Some(s) = &mut self.session {
                        s.resize(size.width, size.height);
                    }
                    w.request_redraw();
                }
            }
            InitEvent::Failed(msg) => {
                self.fatal = Some(msg);
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => {
                event_loop.exit();
            }
            WindowEvent::Resized(size) => {
                if let Some(s) = &mut self.session {
                    s.resize(size.width, size.height);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(w) = &mut self.world {
                    w.cursor = [position.x as f32, position.y as f32];
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                if let Some(w) = &mut self.world {
                    if w.screen == Screen::Title {
                        let dy = match delta {
                            MouseScrollDelta::LineDelta(_, y) => -y * 36.0,
                            MouseScrollDelta::PixelDelta(p) => -p.y as f32,
                        };
                        w.title_menu_scroll =
                            (w.title_menu_scroll + dy).clamp(0.0, w.title_scroll_max);
                    }
                }
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                let now = self.world.as_ref().map(|w| w.time).unwrap_or(0.0);
                if self
                    .pointer
                    .on_mouse_left(state == ElementState::Pressed, now)
                {
                    if let (Some(w), Some(s)) = (&mut self.world, &mut self.session) {
                        w.handle_pointer_click(
                            w.cursor[0],
                            w.cursor[1],
                            &mut s.engine,
                            &s.device,
                            &s.queue,
                        );
                    }
                }
            }
            WindowEvent::Touch(touch) => {
                if let (Some(w), Some(s)) = (&mut self.world, &mut self.session) {
                    let size = s.window().inner_size();
                    if is_phone_viewport(size.width as f32, size.height as f32) {
                        w.show_touch_pad = true;
                    }
                    let x = touch.location.x as f32;
                    let y = touch.location.y as f32;
                    match touch.phase {
                        TouchPhase::Started => {
                            self.pointer.on_touch_start(w.time);
                            w.sound.unlock();
                            w.active_touches.insert(touch.id, [x, y]);
                            if w.try_capture_stick(touch.id, x, y) {
                                // Stick owns this finger — do not treat as a UI tap.
                            } else {
                                w.handle_pointer_click(x, y, &mut s.engine, &s.device, &s.queue);
                            }
                        }
                        TouchPhase::Moved => {
                            w.active_touches.insert(touch.id, [x, y]);
                        }
                        TouchPhase::Ended | TouchPhase::Cancelled => {
                            w.release_stick(touch.id);
                            w.active_touches.remove(&touch.id);
                        }
                    }
                }
            }
            WindowEvent::DroppedFile(_path) => {
                // Custom VRM uploads are disabled — roster is fixed.
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let PhysicalKey::Code(code) = event.physical_key else {
                    return;
                };
                if code == KeyCode::F11 && event.state == ElementState::Pressed && !event.repeat {
                    if let Some(win) = &self.window {
                        let next = if win.fullscreen().is_some() {
                            None
                        } else {
                            Some(Fullscreen::Borderless(None))
                        };
                        win.set_fullscreen(next);
                    }
                }
                if let Some(w) = &mut self.world {
                    w.sound.unlock();
                    match event.state {
                        ElementState::Pressed => {
                            if !event.repeat {
                                w.just_pressed_keys.insert(code);
                            }
                            w.held_keys.insert(code);
                            // Title menu scroll: arrows / page keys.
                            if w.screen == Screen::Title {
                                let step = match code {
                                    KeyCode::ArrowDown => 40.0,
                                    KeyCode::ArrowUp => -40.0,
                                    KeyCode::PageDown => 90.0,
                                    KeyCode::PageUp => -90.0,
                                    _ => 0.0,
                                };
                                if step != 0.0 {
                                    w.title_menu_scroll =
                                        (w.title_menu_scroll + step).clamp(0.0, w.title_scroll_max);
                                }
                            }
                        }
                        ElementState::Released => {
                            w.held_keys.remove(&code);
                        }
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                #[cfg(target_arch = "wasm32")]
                if let Some(win) = &self.window {
                    if let Some(web_win) = web_sys::window() {
                        if let (Ok(lw), Ok(lh)) = (web_win.inner_width(), web_win.inner_height()) {
                            if let (Some(w), Some(h)) = (lw.as_f64(), lh.as_f64()) {
                                let dpr = win.scale_factor();
                                let cur = win.inner_size();
                                let tw = (w * dpr).round().max(1.0) as u32;
                                let th = (h * dpr).round().max(1.0) as u32;
                                if cur.width.abs_diff(tw) > 2 || cur.height.abs_diff(th) > 2 {
                                    let _ =
                                        win.request_inner_size(winit::dpi::LogicalSize::new(w, h));
                                }
                            }
                        }
                    }
                }

                if let (Some(w), Some(s), Some(win)) =
                    (&mut self.world, &mut self.session, &self.window)
                {
                    let dt = self.clock.tick();
                    let size = win.inner_size();
                    let frame = w.step_frame(
                        &mut s.engine,
                        &s.device,
                        &s.queue,
                        dt,
                        size.width,
                        size.height,
                    );
                    if let Err(e) = s.render(&frame) {
                        log::error!("Render error: {e:#}");
                    }
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }
}

pub fn run_native(args: LaunchArgs) -> Result<()> {
    let event_loop = EventLoop::<InitEvent>::with_user_event().build()?;
    event_loop.set_control_flow(ControlFlow::Poll);
    let proxy = event_loop.create_proxy();
    let mut runner = AppRunner {
        args,
        proxy,
        window: None,
        session: None,
        world: None,
        clock: Clock::new(),
        pointer: PointerDedup::default(),
        init_started: false,
        fatal: None,
    };
    event_loop.run_app(&mut runner)?;
    if let Some(err) = runner.fatal {
        anyhow::bail!("{err}");
    }
    Ok(())
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn wasm_main() {
    use winit::platform::web::EventLoopExtWebSys;

    console_error_panic_hook::set_once();
    let _ = console_log::init_with_level(log::Level::Info);

    let event_loop = EventLoop::<InitEvent>::with_user_event()
        .build()
        .expect("build event loop");
    event_loop.set_control_flow(ControlFlow::Poll);
    let proxy = event_loop.create_proxy();
    let runner = AppRunner {
        args: LaunchArgs::default(),
        proxy,
        window: None,
        session: None,
        world: None,
        clock: Clock::new(),
        pointer: PointerDedup::default(),
        init_started: false,
        fatal: None,
    };
    event_loop.spawn_app(runner);
}

#[cfg(test)]
mod tests {
    use super::{timeout_winner, PointerDedup};

    #[test]
    fn time_out_goes_to_stocks_then_lower_damage_then_sudden_death() {
        assert_eq!(timeout_winner([2, 1], [150.0, 0.0]), Some(0));
        assert_eq!(timeout_winner([1, 3], [0.0, 150.0]), Some(1));
        // Level on stocks: the less damaged fighter wins.
        assert_eq!(timeout_winner([2, 2], [40.0, 85.0]), Some(0));
        assert_eq!(timeout_winner([2, 2], [85.0, 40.0]), Some(1));
        // The HUD shows whole percents, so a difference it cannot show is a tie.
        assert_eq!(timeout_winner([2, 2], [40.2, 40.4]), None);
        assert_eq!(timeout_winner([1, 1], [0.0, 0.0]), None);
    }

    #[test]
    fn pointer_dedup_suppresses_chorded_press_and_touch_ghost_click() {
        let mut p = PointerDedup::default();
        // Fresh initial click fires cleanly even near t=0.
        assert!(p.on_mouse_left(true, 0.05));
        // Duplicate pressed without release (e.g. winit chorded pointermove) is suppressed.
        assert!(!p.on_mouse_left(true, 0.06));
        // Releasing and quickly firing another synthetic press in same frame is suppressed.
        assert!(!p.on_mouse_left(false, 0.06));
        assert!(!p.on_mouse_left(true, 0.06));
        // After release and normal human delay, next click fires cleanly.
        assert!(!p.on_mouse_left(false, 0.12));
        assert!(p.on_mouse_left(true, 0.25));
        assert!(!p.on_mouse_left(false, 0.26));

        // Synthetic mouse click right after a touch tap is suppressed until the window passes.
        p.on_touch_start(1.0);
        assert!(!p.on_mouse_left(true, 1.05));
        assert!(!p.on_mouse_left(false, 1.06));
        assert!(p.on_mouse_left(true, 1.35));
    }
}
