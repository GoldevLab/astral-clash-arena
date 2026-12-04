//! Fighter state machine, two-axis platform physics, moveset frame data,
//! bone-tracked capsules, dodge i-frames, and spring bone simulation.

use std::f32::consts::FRAC_PI_2;

use glam::{Mat4, Quat, Vec3};
use motor_core::{Avatar, HumanBone, HumanoidClip, HumanoidPose, Rig, SpringSim, Transform};
use serde::{Deserialize, Serialize};

use crate::solid::SolidProfile;
use crate::specials::{Kit, ProjectileSpec, ThrowDir};
use crate::stage::StageGeometry;

pub const STEP: f32 = 1.0 / 60.0;
pub const HEIGHT: f32 = 1.65;
const GRAVITY: f32 = 28.0;
/// Half the width of the fighter's body against rock walls.
const SOLID_HALF_WIDTH: f32 = 0.28;
/// Tallest bump a fighter walks or drops onto without it counting as a wall.
const SOLID_STEP_UP: f32 = 0.55;
const GROUND_RESPONSE: f32 = 22.0;
const AIR_RESPONSE: f32 = 8.0;
const BLEND: f32 = 0.07;

const DODGE_DURATION: f32 = 0.34;
const DODGE_IFRAME_START: f32 = 0.02;
const DODGE_IFRAME_END: f32 = 0.24;
const SMASH_CHARGE_MAX: f32 = 0.65;
/// Shield durability; hits drain it, it regenerates when released.
const SHIELD_MAX: f32 = 100.0;
const SHIELD_REGEN: f32 = 10.0;
const SHIELD_DRAIN: f32 = 2.2;
/// A broken shield comes back once it has regenerated this far.
const SHIELD_RECOVER: f32 = 35.0;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FighterSpec {
    pub id: String,
    pub name: String,
    pub title: String,
    pub vrm: String,
    pub weight: f32,
    pub walk_speed: f32,
    pub run_speed: f32,
    pub jump_speed: f32,
    pub air_accel: f32,
    pub power: f32,
    pub accent: [f32; 3],
    /// Special-move set (R). Defaults to the balanced kit when absent from `fighters.json`.
    #[serde(default)]
    pub kit: Kit,
}

impl FighterSpec {
    pub fn custom(name: String, vrm_name: String) -> Self {
        Self {
            id: vrm_name,
            name,
            title: "Challenger".into(),
            vrm: String::new(),
            weight: 100.0,
            walk_speed: 4.6,
            run_speed: 6.8,
            jump_speed: 9.6,
            air_accel: 8.2,
            power: 1.0,
            accent: [0.35, 0.85, 1.0],
            kit: Kit::Blade,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Input {
    pub move_x: f32,
    pub up: bool,
    pub jump: bool,
    pub down: bool,
    pub attack: bool,
    pub attack_held: bool,
    pub dodge: bool,
    /// Held shield button. Shield while grounded; with a direction it rolls instead.
    pub shield: bool,
    /// Just-pressed grab button (F).
    pub grab: bool,
    /// Just-pressed special button (R); direction picks neutral/side/up/down.
    pub special: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveKind {
    Jab,
    Smash,
    UpTilt,
    DownSweep,
    Nair,
    Uair,
    Dair,
    Grab,
    SpecialN,
    SpecialS,
    SpecialU,
    SpecialD,
}

#[derive(Clone, Copy, Debug)]
pub struct MoveData {
    pub startup: f32,
    pub active: f32,
    pub duration: f32,
    pub damage: f32,
    pub base_kb: f32,
    pub kb_scale: f32,
    pub angle_deg: f32,
    pub hitlag: f32,
}

impl MoveKind {
    pub fn data(self) -> MoveData {
        match self {
            MoveKind::Jab => MoveData {
                startup: 0.06,
                active: 0.12,
                duration: 0.34,
                damage: 6.5,
                base_kb: 4.5,
                kb_scale: 0.048,
                angle_deg: 34.0,
                hitlag: 0.07,
            },
            MoveKind::Smash => MoveData {
                startup: 0.15,
                active: 0.13,
                duration: 0.56,
                damage: 17.5,
                base_kb: 8.5,
                kb_scale: 0.125,
                angle_deg: 36.0,
                hitlag: 0.15,
            },
            MoveKind::UpTilt => MoveData {
                startup: 0.08,
                active: 0.14,
                duration: 0.42,
                damage: 10.5,
                base_kb: 6.8,
                kb_scale: 0.085,
                angle_deg: 78.0,
                hitlag: 0.09,
            },
            MoveKind::DownSweep => MoveData {
                startup: 0.09,
                active: 0.16,
                duration: 0.48,
                damage: 11.0,
                base_kb: 6.2,
                kb_scale: 0.078,
                angle_deg: 52.0,
                hitlag: 0.09,
            },
            MoveKind::Nair => MoveData {
                startup: 0.08,
                active: 0.20,
                duration: 0.46,
                damage: 11.5,
                base_kb: 6.0,
                kb_scale: 0.088,
                angle_deg: 46.0,
                hitlag: 0.10,
            },
            MoveKind::Uair => MoveData {
                startup: 0.08,
                active: 0.16,
                duration: 0.44,
                damage: 12.5,
                base_kb: 7.0,
                kb_scale: 0.095,
                angle_deg: 84.0,
                hitlag: 0.11,
            },
            MoveKind::Dair => MoveData {
                startup: 0.11,
                active: 0.16,
                duration: 0.50,
                damage: 14.5,
                base_kb: 7.4,
                kb_scale: 0.11,
                angle_deg: -74.0,
                hitlag: 0.14,
            },
            MoveKind::Grab => MoveData {
                startup: 0.10,
                active: 0.10,
                duration: 0.42,
                damage: 0.0,
                base_kb: 0.0,
                kb_scale: 0.0,
                angle_deg: 0.0,
                hitlag: 0.0,
            },
            MoveKind::SpecialN => MoveData {
                startup: 0.16,
                active: 0.04,
                duration: 0.42,
                damage: 0.0,
                base_kb: 0.0,
                kb_scale: 0.0,
                angle_deg: 0.0,
                hitlag: 0.0,
            },
            MoveKind::SpecialS => MoveData {
                startup: 0.08,
                active: 0.26,
                duration: 0.55,
                damage: 11.0,
                base_kb: 7.5,
                kb_scale: 0.09,
                angle_deg: 34.0,
                hitlag: 0.10,
            },
            MoveKind::SpecialU => MoveData {
                startup: 0.05,
                active: 0.28,
                duration: 0.70,
                damage: 9.5,
                base_kb: 6.5,
                kb_scale: 0.08,
                angle_deg: 80.0,
                hitlag: 0.09,
            },
            MoveKind::SpecialD => MoveData {
                startup: 0.06,
                active: 0.30,
                duration: 0.62,
                damage: 9.0,
                base_kb: 6.0,
                kb_scale: 0.08,
                angle_deg: 55.0,
                hitlag: 0.09,
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Idle,
    Walk,
    Run,
    Jump,
    DoubleJump,
    Fall,
    Land {
        timer: f32,
    },
    ChargeSmash {
        timer: f32,
    },
    Attack {
        kind: MoveKind,
        timer: f32,
        swing_id: u32,
    },
    Dodge {
        timer: f32,
        air: bool,
    },
    Hitstun {
        timer: f32,
    },
    Tumble {
        timer: f32,
    },
    RespawnWait {
        timer: f32,
    },
    Win,
    Defeat,
}

pub struct Clips {
    pub idle: HumanoidClip,
    pub walk: HumanoidClip,
    pub run: HumanoidClip,
    pub jump: HumanoidClip,
    pub double_jump: HumanoidClip,
    pub fall: HumanoidClip,
    pub land: HumanoidClip,
    pub jab: HumanoidClip,
    pub smash: HumanoidClip,
    pub nair: HumanoidClip,
    pub up_atk: HumanoidClip,
    pub down_atk: HumanoidClip,
    pub dair: HumanoidClip,
    pub dodge: HumanoidClip,
    pub hitstun: HumanoidClip,
    pub tumble: HumanoidClip,
    pub win: HumanoidClip,
    pub defeat: HumanoidClip,
}

#[derive(Clone, Copy, Debug)]
pub struct Capsule {
    pub a: Vec3,
    pub b: Vec3,
    pub radius: f32,
}

/// What happened while moving against a rock profile this step.
#[derive(Default)]
struct SolidMove {
    /// Surface height the fighter came down on.
    landed: Option<f32>,
    /// `(direction, ledge_top)` when a wall stopped the horizontal move.
    wall: Option<(f32, f32)>,
}

#[derive(Clone, Debug)]
pub struct Body {
    pub position: Vec3,
    pub velocity: Vec3,
    pub face_right: bool,
    pub grounded: bool,
    pub on_platform: bool,
    pub air_jumps: u8,
    pub air_dodges: u8,
    pub drop_timer: f32,
}

impl Body {
    pub fn new(x: f32, face_right: bool) -> Self {
        Self {
            position: Vec3::new(x, 0.0, 0.0),
            velocity: Vec3::ZERO,
            face_right,
            grounded: true,
            on_platform: false,
            air_jumps: 1,
            air_dodges: 1,
            drop_timer: 0.0,
        }
    }
}

pub struct Fighter {
    pub spec: FighterSpec,
    pub body: Body,
    pub action: Action,
    pub stocks: u8,
    pub percent: f32,
    pub hitlag: f32,
    pub invuln: f32,
    pub flash_timer: f32,
    pub attack_charge: f32,
    pub respawn_percent: f32,
    pub damage_dealt: f32,
    pub kos: u32,
    pub peak_percent: f32,
    pub combo_hits: u32,
    pub combo_damage: f32,
    pub combo_timer: f32,
    ledge_cooldown: f32,
    buf_attack: f32,
    buf_jump: f32,
    buf_dodge: f32,
    buf_special: f32,
    buf_grab: f32,
    shielding: bool,
    shield_hp: f32,
    shield_broken: bool,
    shield_wish_prev: f32,
    shield_pulse: f32,
    fast_fall_sparked: bool,
    /// The up special can be used once per airtime.
    special_up_used: bool,
    pummel_cd: f32,
    /// Seconds left holding an opponent (grabber side).
    pub holding_timer: f32,
    /// Seconds left being held (victim side).
    pub grabbed_timer: f32,
    pub grab_throw: Option<ThrowDir>,
    pub grab_pummel: bool,
    /// Projectile to launch this step; consumed by the match loop.
    pub pending_projectile: Option<ProjectileSpec>,
    /// Name of the special that just started, for the HUD popup.
    pub sfx_special: Option<&'static str>,
    /// Set when a grab connects; the game loop consumes it to play the sound.
    pub sfx_grab: bool,
    pub sfx_throw: bool,
    /// Some(broke) when a shield absorbs a hit this frame.
    pub sfx_shield: Option<bool>,
    /// Seconds until the next puff of running dust.
    run_dust_cd: f32,
    /// Frame counter for ambient effects.
    pub fx_tick: u32,

    anim_time: f32,
    next_swing_id: u32,
    last_hit_swing: u32,
    pub last_evaded_swing: u32,
    posed: bool,
    rig: Rig,
    springs: SpringSim,
    scale: f32,
    lift: f32,
    pose: HumanoidPose,
    locals: Vec<Transform>,
    pub world: Vec<Mat4>,
    pub palette: Vec<Mat4>,

    // One-frame VFX & audio triggers consumed by the match loop.
    pub burst_dust: Option<(Vec3, f32, u32)>,
    pub burst_ring: Option<Vec3>,
    pub burst_trail: bool,
    pub sfx_jump: Option<bool>,
    pub sfx_dodge: bool,
    pub sfx_ledge: bool,
    pub sfx_swing: Option<bool>,
    pub sfx_tech: bool,
    /// Set when landing with enough impact for a thud SFX.
    pub sfx_land: Option<bool>,
    pub sfx_charge: bool,
}

impl Fighter {
    pub fn new(avatar: &Avatar, spec: FighterSpec, spawn_x: f32, face_right: bool) -> Option<Self> {
        let rig = Rig::new(&avatar.skeleton, &avatar.humanoid, avatar.faces_negative_z)?;
        let scale = HEIGHT / avatar.height().max(1.0e-4);
        let springs = SpringSim::new(&avatar.skeleton, &avatar.springs);
        Some(Self {
            spec,
            body: Body::new(spawn_x, face_right),
            action: Action::Idle,
            stocks: 3,
            percent: 0.0,
            hitlag: 0.0,
            invuln: 0.0,
            flash_timer: 0.0,
            attack_charge: 0.0,
            respawn_percent: 0.0,
            damage_dealt: 0.0,
            kos: 0,
            peak_percent: 0.0,
            combo_hits: 0,
            combo_damage: 0.0,
            combo_timer: 0.0,
            ledge_cooldown: 0.0,
            buf_attack: 0.0,
            buf_jump: 0.0,
            buf_dodge: 0.0,
            buf_special: 0.0,
            buf_grab: 0.0,
            shielding: false,
            shield_hp: SHIELD_MAX,
            shield_broken: false,
            shield_wish_prev: 0.0,
            shield_pulse: 0.0,
            fast_fall_sparked: false,
            special_up_used: false,
            pummel_cd: 0.0,
            holding_timer: 0.0,
            grabbed_timer: 0.0,
            grab_throw: None,
            grab_pummel: false,
            pending_projectile: None,
            sfx_special: None,
            sfx_grab: false,
            sfx_throw: false,
            sfx_shield: None,
            run_dust_cd: 0.0,
            fx_tick: 0,
            anim_time: 0.0,
            next_swing_id: 1,
            last_hit_swing: 0,
            last_evaded_swing: 0,
            posed: false,
            rig,
            springs,
            scale,
            lift: -avatar.bounds_min.y * scale,
            pose: HumanoidPose::rest(),
            locals: Vec::new(),
            world: Vec::new(),
            palette: Vec::new(),
            burst_dust: None,
            burst_ring: None,
            burst_trail: false,
            sfx_jump: None,
            sfx_dodge: false,
            sfx_ledge: false,
            sfx_swing: None,
            sfx_tech: false,
            sfx_land: None,
            sfx_charge: false,
        })
    }

    pub fn reset_springs(&mut self) {
        self.springs.reset();
    }

    pub fn reset_for_match(&mut self, spawn_x: f32, face_right: bool) {
        self.reset_for_match_stocks(spawn_x, face_right, 3);
    }

    pub fn reset_for_match_stocks(&mut self, spawn_x: f32, face_right: bool, stocks: u8) {
        self.body = Body::new(spawn_x, face_right);
        self.action = Action::Idle;
        self.stocks = stocks.max(1);
        self.percent = 0.0;
        self.hitlag = 0.0;
        self.invuln = 0.0;
        self.flash_timer = 0.0;
        self.attack_charge = 0.0;
        self.respawn_percent = 0.0;
        self.damage_dealt = 0.0;
        self.kos = 0;
        self.peak_percent = 0.0;
        self.combo_hits = 0;
        self.combo_damage = 0.0;
        self.combo_timer = 0.0;
        self.ledge_cooldown = 0.0;
        self.buf_attack = 0.0;
        self.buf_jump = 0.0;
        self.buf_dodge = 0.0;
        self.buf_special = 0.0;
        self.buf_grab = 0.0;
        self.shielding = false;
        self.shield_hp = SHIELD_MAX;
        self.shield_broken = false;
        self.shield_wish_prev = 0.0;
        self.shield_pulse = 0.0;
        self.fast_fall_sparked = false;
        self.special_up_used = false;
        self.pummel_cd = 0.0;
        self.holding_timer = 0.0;
        self.grabbed_timer = 0.0;
        self.grab_throw = None;
        self.grab_pummel = false;
        self.pending_projectile = None;
        self.sfx_special = None;
        self.sfx_grab = false;
        self.sfx_throw = false;
        self.sfx_shield = None;
        self.run_dust_cd = 0.0;
        self.anim_time = 0.0;
        self.last_hit_swing = 0;
        self.last_evaded_swing = 0;
        self.springs.reset();
        self.burst_dust = None;
        self.burst_ring = None;
        self.burst_trail = false;
        self.sfx_jump = None;
        self.sfx_dodge = false;
        self.sfx_ledge = false;
        self.sfx_swing = None;
        self.sfx_tech = false;
        self.sfx_land = None;
        self.sfx_charge = false;
    }

    pub fn is_charging_smash(&self) -> f32 {
        match self.action {
            Action::ChargeSmash { timer } => (timer / SMASH_CHARGE_MAX).clamp(0.0, 1.0),
            _ => 0.0,
        }
    }

    pub fn is_alive(&self) -> bool {
        !matches!(self.action, Action::RespawnWait { .. }) && self.stocks > 0
    }

    pub fn is_dodging(&self) -> bool {
        matches!(
            self.action,
            Action::Dodge { timer, .. }
                if (DODGE_IFRAME_START..=DODGE_IFRAME_END).contains(&timer)
        )
    }

    pub fn is_vulnerable(&self) -> bool {
        self.is_alive() && self.invuln <= 0.0 && !self.is_dodging()
    }

    /// Steps physics, action states, skeleton pose, and spring bones by `dt`.
    pub fn step(
        &mut self,
        avatar: &Avatar,
        clips: &Clips,
        stage: &StageGeometry,
        input: Input,
        dt: f32,
        allow_control: bool,
    ) {
        self.burst_dust = None;
        self.burst_ring = None;
        self.burst_trail = false;
        self.sfx_jump = None;
        self.sfx_dodge = false;
        self.sfx_ledge = false;
        self.sfx_swing = None;
        self.sfx_tech = false;
        self.sfx_land = None;
        self.sfx_charge = false;
        self.sfx_special = None;
        self.sfx_throw = false;
        self.sfx_shield = None;
        self.fx_tick = self.fx_tick.wrapping_add(1);

        if self.invuln > 0.0 {
            self.invuln = (self.invuln - dt).max(0.0);
        }
        if self.flash_timer > 0.0 {
            self.flash_timer = (self.flash_timer - dt).max(0.0);
        }
        if self.ledge_cooldown > 0.0 {
            self.ledge_cooldown = (self.ledge_cooldown - dt).max(0.0);
        }
        if self.combo_timer > 0.0 {
            self.combo_timer = (self.combo_timer - dt).max(0.0);
            if self.combo_timer <= 0.0 {
                self.combo_hits = 0;
                self.combo_damage = 0.0;
            }
        }
        // Buffer edge inputs for 0.12s (~7 frames) so hits/jumps queued during landing or hitlag fire cleanly.
        const INPUT_BUFFER: f32 = 0.12;
        if allow_control {
            // A grounded press without a direction is a shield tap, so it is not buffered as a roll.
            let shield_tap = self.body.grounded && input.move_x.abs() < 0.01 && !input.down;
            if input.dodge && !shield_tap {
                self.buf_dodge = INPUT_BUFFER;
            }
            if input.attack {
                self.buf_attack = INPUT_BUFFER;
            }
            if input.jump {
                self.buf_jump = INPUT_BUFFER;
            }
            if input.special {
                self.buf_special = INPUT_BUFFER;
            }
            if input.grab {
                self.buf_grab = INPUT_BUFFER;
            }
        } else {
            self.buf_dodge = 0.0;
            self.buf_attack = 0.0;
            self.buf_jump = 0.0;
            self.buf_special = 0.0;
            self.buf_grab = 0.0;
        }
        if self.hitlag > 0.0 {
            self.hitlag = (self.hitlag - dt).max(0.0);
            self.update_world(avatar, 0.0);
            return;
        }

        if let Action::RespawnWait { mut timer } = self.action {
            timer -= dt;
            if timer <= 0.0 {
                self.body.position = Vec3::new(0.0, 5.2, 0.0);
                self.body.velocity = Vec3::new(0.0, -2.0, 0.0);
                self.body.grounded = false;
                self.body.on_platform = false;
                self.body.air_jumps = 1;
                self.special_up_used = false;
                self.body.air_dodges = 1;
                self.percent = self.respawn_percent;
                self.attack_charge = 0.0;
                self.fast_fall_sparked = false;
                self.invuln = 1.65;
                self.action = Action::Fall;
                self.anim_time = 0.0;
                self.springs.reset();
                self.burst_ring = Some(self.body.position);
            } else {
                self.action = Action::RespawnWait { timer };
            }
            self.animate(avatar, clips, dt);
            return;
        }

        if matches!(self.action, Action::Win | Action::Defeat) {
            self.body.velocity.x *= (1.0 - (-10.0 * dt).exp()).min(1.0);
            self.animate(avatar, clips, dt);
            return;
        }

        let mut ctrl = if allow_control {
            input
        } else {
            Input::default()
        };
        if self.holding_timer > 0.0 {
            // While holding: Q pummels, a direction throws.
            self.pummel_cd = (self.pummel_cd - dt).max(0.0);
            if ctrl.attack && self.pummel_cd <= 0.0 {
                self.grab_pummel = true;
                self.pummel_cd = 0.35;
                self.sfx_swing = Some(false);
            }
            let facing = if self.body.face_right { 1.0 } else { -1.0 };
            let throw = if ctrl.up {
                Some(ThrowDir::Up)
            } else if ctrl.down {
                Some(ThrowDir::Down)
            } else if ctrl.move_x * facing > 0.5 {
                Some(ThrowDir::Forward)
            } else if ctrl.move_x * facing < -0.5 {
                Some(ThrowDir::Back)
            } else {
                None
            };
            if throw.is_some() {
                self.grab_throw = throw;
            }
            ctrl = Input::default();
        }
        if self.grabbed_timer > 0.0 {
            ctrl = Input::default();
            self.action = Action::Hitstun { timer: 0.3 };
            self.body.velocity = Vec3::ZERO;
            self.shielding = false;
        }
        self.step_actions_and_physics(stage, ctrl, dt);
        self.animate(avatar, clips, dt);
    }

    /// Moves the body for one step against the rock profile of a model-based stage:
    /// slope following, walls, walk-off, landing on the surface and bumping the underside.
    fn move_on_solid(&mut self, solid: &SolidProfile, prev: Vec3, dt: f32) -> SolidMove {
        let mut out = SolidMove::default();
        let mut pos = prev;
        let on_rock = self.body.grounded && !self.body.on_platform;

        let dx = self.body.velocity.x * dt;
        if dx != 0.0 {
            let dir = dx.signum();
            let nx = pos.x + dx;
            let lead = nx + dir * SOLID_HALF_WIDTH;
            let body_blocked = [0.55, 1.1, HEIGHT - 0.1]
                .iter()
                .any(|h| solid.is_solid(lead, pos.y + h));
            let mut blocked = body_blocked;
            if on_rock {
                match solid.top_at(nx) {
                    Some(t) => {
                        let allow = 1.25 * dx.abs() + 0.12;
                        if body_blocked || t - pos.y > allow {
                            blocked = true;
                        } else {
                            pos.x = nx;
                            if pos.y - t > allow {
                                // The ground falls away faster than a walkable slope.
                                self.body.grounded = false;
                            } else {
                                pos.y = t;
                            }
                        }
                    }
                    None => {
                        pos.x = nx;
                        self.body.grounded = false;
                    }
                }
            } else if !blocked {
                pos.x = nx;
            }
            if blocked {
                let ledge_top = solid
                    .top_between(
                        pos.x + dir * SOLID_HALF_WIDTH,
                        pos.x + dir * (SOLID_HALF_WIDTH + 0.5),
                    )
                    .unwrap_or(pos.y);
                out.wall = Some((dir, ledge_top));
                self.body.velocity.x = 0.0;
            }
        }
        if on_rock && self.body.grounded {
            if let Some(t) = solid.top_at(pos.x) {
                if (t - pos.y).abs() <= SOLID_STEP_UP {
                    pos.y = t;
                }
            }
        }

        if !self.body.grounded {
            let vy = self.body.velocity.y;
            let mut ny = pos.y + vy * dt;
            if vy > 0.0 {
                if let (Some(bottom), Some(top)) = (solid.bottom_at(pos.x), solid.top_at(pos.x)) {
                    let head_prev = pos.y + HEIGHT;
                    if bottom < top - 0.05 && head_prev <= bottom + 0.05 && ny + HEIGHT > bottom {
                        ny = bottom - HEIGHT;
                        self.body.velocity.y = 0.0;
                    }
                }
            } else if let (Some(top), Some(bottom)) = (solid.top_at(pos.x), solid.bottom_at(pos.x))
            {
                if top > bottom + 0.05 && ny <= top && pos.y >= top - SOLID_STEP_UP {
                    out.landed = Some(top);
                    ny = top;
                }
            }
            pos.y = ny;

            // Never leave the body inside the rock: pop up onto the surface or undo the move.
            if out.landed.is_none() && solid.is_solid(pos.x, pos.y + 0.05) {
                match solid.top_at(pos.x) {
                    Some(top) if top - pos.y <= 1.0 && self.body.velocity.y <= 0.0 => {
                        pos.y = top;
                        out.landed = Some(top);
                    }
                    _ => pos = prev,
                }
            }
        }
        self.body.position = pos;
        out
    }

    fn step_actions_and_physics(&mut self, stage: &StageGeometry, input: Input, dt: f32) {
        self.body.drop_timer = (self.body.drop_timer - dt).max(0.0);

        let in_stun = matches!(self.action, Action::Hitstun { .. } | Action::Tumble { .. });
        let in_charge = matches!(self.action, Action::ChargeSmash { .. });
        let in_dodge = matches!(self.action, Action::Dodge { .. });
        let in_land = matches!(self.action, Action::Land { .. });

        // Update timers on timed states.
        match self.action {
            Action::Land { mut timer } => {
                timer -= dt;
                self.action = if timer <= 0.0 {
                    Action::Idle
                } else {
                    Action::Land { timer }
                };
            }
            Action::ChargeSmash { timer } => {
                let next_t = timer + dt;
                if input.attack_held && next_t < SMASH_CHARGE_MAX {
                    self.action = Action::ChargeSmash { timer: next_t };
                    if (next_t / 0.14).floor() > (timer / 0.14).floor() {
                        let dir = if self.body.face_right { 1.0 } else { -1.0 };
                        self.burst_dust = Some((self.body.position, -dir, 3));
                    }
                } else {
                    let charge = if timer <= 0.045 && !input.attack_held {
                        0.0
                    } else {
                        (next_t / SMASH_CHARGE_MAX).clamp(0.0, 1.0)
                    };
                    self.attack_charge = charge;
                    let dir = if self.body.face_right { 1.0 } else { -1.0 };
                    self.body.velocity.x = dir * (5.8 + charge * 2.2);
                    self.burst_dust = Some((self.body.position, -dir, 8 + (charge * 6.0) as u32));
                    if charge >= 0.45 {
                        self.burst_ring = Some(self.body.position + Vec3::Y * 0.7);
                    }
                    let swing_id = self.next_swing_id;
                    self.next_swing_id = self.next_swing_id.wrapping_add(1).max(1);
                    self.action = Action::Attack {
                        kind: MoveKind::Smash,
                        timer: 0.0,
                        swing_id,
                    };
                    self.anim_time = 0.0;
                    self.sfx_swing = Some(true);
                }
            }
            Action::Dodge { mut timer, air } => {
                timer += dt;
                if timer >= DODGE_DURATION {
                    self.action = if self.body.grounded {
                        Action::Idle
                    } else {
                        Action::Fall
                    };
                } else {
                    self.action = Action::Dodge { timer, air };
                }
            }
            Action::Attack {
                kind,
                mut timer,
                swing_id,
            } => {
                let prev_timer = timer;
                timer += dt;
                let data = kind.data();
                let dir = if self.body.face_right { 1.0 } else { -1.0 };
                match kind {
                    MoveKind::SpecialN => {
                        if prev_timer < data.startup && timer >= data.startup {
                            self.pending_projectile = Some(self.spec.kit.projectile());
                            self.burst_ring =
                                Some(self.body.position + Vec3::new(dir * 0.7, 1.1, 0.0));
                        }
                    }
                    MoveKind::SpecialS => {
                        if timer >= data.startup && timer <= data.startup + data.active {
                            self.body.velocity.x = dir * self.spec.kit.dash_speed();
                            self.burst_trail = true;
                        }
                    }
                    MoveKind::SpecialU if timer <= data.startup + data.active => {
                        self.burst_trail = true;
                    }
                    _ => {}
                }
                if timer >= data.duration {
                    self.action = if self.body.grounded {
                        Action::Idle
                    } else {
                        Action::Fall
                    };
                } else {
                    self.action = Action::Attack {
                        kind,
                        timer,
                        swing_id,
                    };
                }
            }
            Action::Hitstun { mut timer } => {
                timer -= dt;
                self.action = if timer <= 0.0 {
                    if self.body.grounded {
                        Action::Idle
                    } else {
                        Action::Fall
                    }
                } else {
                    Action::Hitstun { timer }
                };
            }
            Action::Tumble { mut timer } => {
                timer -= dt;
                self.burst_trail = true;
                self.action = if timer <= 0.0 {
                    if self.body.grounded {
                        Action::Idle
                    } else {
                        Action::Fall
                    }
                } else {
                    Action::Tumble { timer }
                };
            }
            _ => {}
        }

        let in_attack = matches!(
            self.action,
            Action::Attack { .. } | Action::ChargeSmash { .. }
        );
        let can_act = !in_stun && !in_attack && !in_dodge && !in_land && !in_charge;
        let wish_raw = input.move_x.clamp(-1.0, 1.0);
        let was_shielding = self.shielding;
        let flick = wish_raw != 0.0 && self.shield_wish_prev == 0.0;
        self.shield_wish_prev = wish_raw;
        let mut shield_ok = self.body.grounded
            && !self.shield_broken
            && self.shield_hp > 0.0
            && input.shield
            && !in_stun
            && !in_attack
            && !in_dodge
            && !in_land
            && !in_charge;
        // E pressed with a direction (or with down) is a roll, not a shield.
        if input.dodge && self.body.grounded && (wish_raw != 0.0 || input.down) {
            shield_ok = false;
        }
        if input.grab || input.special {
            shield_ok = false;
        }
        // Holding the shield and flicking the stick rolls that way.
        let roll_from_shield = was_shielding && flick && self.body.grounded;
        if roll_from_shield {
            shield_ok = false;
        }
        self.shielding = shield_ok;
        let wish = if shield_ok { 0.0 } else { wish_raw };
        if shield_ok {
            self.shield_pulse -= dt;
            if self.shield_pulse <= 0.0 {
                self.shield_pulse = 0.4;
                self.burst_ring = Some(self.body.position + Vec3::Y * 0.9);
            }
        } else {
            self.shield_hp = (self.shield_hp + SHIELD_REGEN * dt).min(SHIELD_MAX);
            if self.shield_broken && self.shield_hp >= SHIELD_RECOVER {
                self.shield_broken = false;
            }
        }
        let roll_press = input.dodge && (!self.body.grounded || wish_raw != 0.0 || input.down);
        let want_dodge = roll_press || roll_from_shield || self.buf_dodge > 0.0;
        let want_attack = (input.attack || self.buf_attack > 0.0) && !shield_ok;
        let want_jump = input.jump || self.buf_jump > 0.0;
        let want_special = input.special || self.buf_special > 0.0;
        let want_grab = (input.grab || self.buf_grab > 0.0) && self.body.grounded;

        // Initiate dodge (roll on ground or directional air-dodge).
        if can_act && want_dodge && (self.body.grounded || self.body.air_dodges > 0) {
            self.buf_dodge = 0.0;
            self.buf_attack = 0.0;
            self.buf_jump = 0.0;
            self.buf_special = 0.0;
            self.buf_grab = 0.0;
            let air = !self.body.grounded;
            if air {
                self.body.air_dodges -= 1;
                let dir_x = if wish != 0.0 {
                    wish.signum()
                } else if self.body.face_right {
                    1.0
                } else {
                    -1.0
                };
                self.body.velocity.x = dir_x * 6.5;
                self.body.velocity.y = if input.up { 5.2 } else { 1.4 };
            } else {
                let dir_x = if wish != 0.0 {
                    wish.signum()
                } else if self.body.face_right {
                    -1.0
                } else {
                    1.0
                };
                self.body.velocity.x = dir_x * 7.6;
                self.burst_dust = Some((self.body.position, -dir_x, 8));
            }
            self.action = Action::Dodge { timer: 0.0, air };
            self.anim_time = 0.0;
            self.sfx_dodge = true;
        } else if can_act && (want_special || want_grab) {
            self.buf_attack = 0.0;
            self.buf_jump = 0.0;
            self.buf_special = 0.0;
            self.buf_grab = 0.0;
            let kind = if !want_special {
                MoveKind::Grab
            } else if input.up {
                MoveKind::SpecialU
            } else if input.down {
                MoveKind::SpecialD
            } else if wish.abs() > 0.35 {
                MoveKind::SpecialS
            } else {
                MoveKind::SpecialN
            };
            // Up special is once per airtime: refuse a second attempt so it does not
            // lock the fighter into endlag with no recovery boost.
            let refuse_up = kind == MoveKind::SpecialU && self.special_up_used;
            if !refuse_up {
                if wish != 0.0 {
                    self.body.face_right = wish > 0.0;
                }
                self.attack_charge = 0.0;
                let dir = if self.body.face_right { 1.0 } else { -1.0 };
                match kind {
                    MoveKind::SpecialS => {
                        self.body.velocity.x = dir * self.spec.kit.dash_speed();
                        self.burst_dust = Some((self.body.position, -dir, 8));
                    }
                    MoveKind::SpecialU => {
                        self.special_up_used = true;
                        self.body.velocity.y = self.spec.kit.up_speed();
                        self.body.velocity.x = wish * 3.2;
                        self.body.grounded = false;
                        self.body.on_platform = false;
                        self.burst_ring = Some(self.body.position + Vec3::Y * 0.4);
                    }
                    MoveKind::Grab => self.body.velocity.x *= 0.4,
                    _ => self.body.velocity.x *= 0.3,
                }
                let swing_id = self.alloc_swing_id();
                self.action = Action::Attack {
                    kind,
                    timer: 0.0,
                    swing_id,
                };
                self.anim_time = 0.0;
                self.sfx_swing = Some(!matches!(kind, MoveKind::Grab));
                if kind != MoveKind::Grab {
                    self.sfx_special = Some(self.spec.kit.move_name(kind));
                }
            }
        } else if can_act && want_attack {
            self.buf_attack = 0.0;
            self.buf_jump = 0.0;
            self.buf_special = 0.0;
            self.buf_grab = 0.0;
            let kind = if !self.body.grounded {
                if input.down {
                    MoveKind::Dair
                } else if input.up {
                    MoveKind::Uair
                } else {
                    MoveKind::Nair
                }
            } else if input.up {
                MoveKind::UpTilt
            } else if input.down {
                MoveKind::DownSweep
            } else if wish.abs() > 0.35 || self.body.velocity.x.abs() > 2.2 {
                MoveKind::Smash
            } else {
                MoveKind::Jab
            };
            if wish != 0.0 {
                self.body.face_right = wish > 0.0;
            }
            if matches!(kind, MoveKind::Smash) && input.attack_held {
                self.attack_charge = 0.0;
                self.body.velocity.x *= 0.25;
                self.action = Action::ChargeSmash { timer: 0.0 };
                self.anim_time = 0.0;
                self.sfx_charge = true;
            } else {
                self.attack_charge = 0.0;
                let dir = if self.body.face_right { 1.0 } else { -1.0 };
                match kind {
                    MoveKind::Jab => self.body.velocity.x = dir * 1.4,
                    MoveKind::Smash => {
                        self.body.velocity.x = dir * 5.8;
                        self.burst_dust = Some((self.body.position, -dir, 8));
                    }
                    MoveKind::UpTilt | MoveKind::DownSweep => {
                        self.body.velocity.x = dir * 0.8;
                    }
                    MoveKind::Nair | MoveKind::Uair | MoveKind::Dair => {}
                    MoveKind::Grab
                    | MoveKind::SpecialN
                    | MoveKind::SpecialS
                    | MoveKind::SpecialU
                    | MoveKind::SpecialD => {}
                }
                let swing_id = self.next_swing_id;
                self.next_swing_id = self.next_swing_id.wrapping_add(1).max(1);
                self.action = Action::Attack {
                    kind,
                    timer: 0.0,
                    swing_id,
                };
                self.anim_time = 0.0;
                self.sfx_swing = Some(matches!(
                    kind,
                    MoveKind::Smash | MoveKind::Dair | MoveKind::DownSweep
                ));
            }
        } else if can_act {
            // Horizontal steering.
            if wish != 0.0 {
                self.body.face_right = wish > 0.0;
            }
            let target_speed = if wish.abs() > 0.7 {
                wish * self.spec.run_speed
            } else {
                wish * self.spec.walk_speed
            };
            let response = if self.body.grounded {
                GROUND_RESPONSE
            } else {
                self.spec.air_accel
            };
            let follow = 1.0 - (-response * dt).exp();
            let vx_before = self.body.velocity.x;
            self.body.velocity.x += (target_speed - self.body.velocity.x) * follow;
            self.running_dust(vx_before, wish, dt);

            // Drop through platform.
            if self.body.grounded && self.body.on_platform && input.down {
                self.body.drop_timer = 0.22;
                self.body.grounded = false;
                self.body.on_platform = false;
                self.body.velocity.y = -2.2;
                self.action = Action::Fall;
            } else if want_jump {
                if self.body.grounded {
                    self.buf_jump = 0.0;
                    self.body.velocity.y = self.spec.jump_speed;
                    self.body.grounded = false;
                    self.body.on_platform = false;
                    self.action = Action::Jump;
                    self.anim_time = 0.0;
                    self.burst_dust = Some((self.body.position, -wish, 7));
                    self.sfx_jump = Some(false);
                } else if self.body.air_jumps > 0 {
                    self.buf_jump = 0.0;
                    self.body.air_jumps -= 1;
                    self.body.velocity.y = self.spec.jump_speed * 0.94;
                    if wish != 0.0 {
                        self.body.velocity.x = wish * self.spec.walk_speed * 0.9;
                    }
                    self.action = Action::DoubleJump;
                    self.anim_time = 0.0;
                    self.burst_ring = Some(self.body.position);
                    self.sfx_jump = Some(true);
                }
            }
        } else if in_dodge {
            let drag = if self.body.grounded { 5.2 } else { 2.8 };
            self.body.velocity.x *= (-drag * dt).exp();
        } else if in_attack && !self.body.grounded {
            let target = wish * self.spec.walk_speed * 0.85;
            let follow = 1.0 - (-(AIR_RESPONSE * 0.65) * dt).exp();
            self.body.velocity.x += (target - self.body.velocity.x) * follow;
        } else if in_attack && self.body.grounded {
            let follow = 1.0 - (-9.5 * dt).exp();
            self.body.velocity.x *= 1.0 - follow;
        } else if in_stun {
            let drag = if self.body.grounded { 7.5 } else { 1.4 };
            self.body.velocity.x *= (-drag * dt).exp();
            if !self.body.grounded {
                self.body.velocity.x += wish * 3.5 * dt;
            }
        }

        // Fast-fall in air when pressing down (when not in stun or dodging).
        let mut grav = GRAVITY;
        if matches!(self.action, Action::Dodge { air: true, .. }) {
            grav *= 0.45;
        } else if !self.body.grounded && !in_stun && input.down && self.body.velocity.y < 1.5 {
            grav *= 1.65;
            self.body.velocity.y = self.body.velocity.y.min(-10.5);
            if !self.fast_fall_sparked {
                self.fast_fall_sparked = true;
                self.burst_dust = Some((self.body.position + Vec3::Y * 0.4, 0.0, 5));
            }
        }
        if self.body.grounded || self.body.velocity.y > 0.5 {
            self.fast_fall_sparked = false;
        }

        self.buf_dodge = (self.buf_dodge - dt).max(0.0);
        self.buf_attack = (self.buf_attack - dt).max(0.0);
        self.buf_jump = (self.buf_jump - dt).max(0.0);
        self.buf_special = (self.buf_special - dt).max(0.0);
        self.buf_grab = (self.buf_grab - dt).max(0.0);

        let prev_pos = self.body.position;
        if self.body.grounded {
            self.body.velocity.y = 0.0;
        } else {
            self.body.velocity.y -= grav * dt;
        }

        let mut solid_landed: Option<f32> = None;
        let mut solid_wall: Option<(f32, f32)> = None;
        if let Some(solid) = stage.solid.as_ref() {
            let moved = self.move_on_solid(solid, prev_pos, dt);
            solid_landed = moved.landed;
            solid_wall = moved.wall;
        } else {
            self.body.position.x += self.body.velocity.x * dt;
            self.body.position.y += self.body.velocity.y * dt;
        }

        // Check if still supported when walking off a ledge. Rock stages resolve this
        // themselves while moving; only soft platforms need the check there.
        if self.body.grounded && (stage.solid.is_none() || self.body.on_platform) {
            let floor_x_ok = if self.body.on_platform {
                stage.platforms.iter().any(|p| {
                    (self.body.position.y - p.y).abs() < 0.05
                        && self.body.position.x >= p.min_x - 0.18
                        && self.body.position.x <= p.max_x + 0.18
                })
            } else {
                self.body.position.x >= stage.main_floor.min_x - 0.2
                    && self.body.position.x <= stage.main_floor.max_x + 0.2
            };
            if !floor_x_ok {
                self.body.grounded = false;
                self.body.on_platform = false;
            }
        }

        // Landing collision against main deck + drop-through platforms.
        if !self.body.grounded && self.body.velocity.y <= 0.0 {
            let mut landed: Option<(f32, bool)> = None;
            let main = stage.main_floor;
            if let Some(y) = solid_landed {
                landed = Some((y, false));
            } else if stage.solid.is_none()
                && self.body.position.x >= main.min_x - 0.2
                && self.body.position.x <= main.max_x + 0.2
                && prev_pos.y >= main.y - 0.06
                && self.body.position.y <= main.y
            {
                landed = Some((main.y, false));
            }
            if landed.is_none() && self.body.drop_timer <= 0.0 && !input.down {
                for plat in &stage.platforms {
                    if self.body.position.x >= plat.min_x - 0.15
                        && self.body.position.x <= plat.max_x + 0.15
                        && prev_pos.y >= plat.y - 0.06
                        && self.body.position.y <= plat.y
                    {
                        landed = Some((plat.y, true));
                        break;
                    }
                }
            }
            if let Some((y, is_plat)) = landed {
                let impact = -self.body.velocity.y;
                self.body.position.y = y;
                self.body.velocity.y = 0.0;
                self.body.grounded = true;
                self.body.on_platform = is_plat;
                self.body.air_jumps = 1;
                self.special_up_used = false;
                self.body.air_dodges = 1;
                if matches!(self.action, Action::Tumble { .. } | Action::Hitstun { .. }) {
                    if input.dodge || self.buf_dodge > 0.0 {
                        // Ukemi / Ground Tech: negate landing lag with an invulnerable roll!
                        self.buf_dodge = 0.0;
                        let tech_dir = if wish.abs() > 0.1 { wish.signum() } else { 0.0 };
                        self.body.velocity.x = tech_dir * 6.8;
                        self.invuln = self.invuln.max(0.24);
                        self.action = Action::Dodge {
                            timer: 0.0,
                            air: false,
                        };
                        self.anim_time = 0.0;
                        self.burst_ring = Some(self.body.position + Vec3::Y * 0.45);
                        self.burst_dust = Some((self.body.position, -tech_dir, 10));
                        self.sfx_tech = true;
                    } else {
                        self.action = Action::Land { timer: 0.14 };
                        self.anim_time = 0.0;
                        self.burst_dust = Some((self.body.position, 0.0, 12));
                        self.sfx_land = Some(true);
                    }
                } else if matches!(self.action, Action::Dodge { air: true, .. }) {
                    self.action = Action::Land { timer: 0.16 };
                    self.anim_time = 0.0;
                    self.burst_dust = Some((self.body.position, 0.0, 10));
                    self.sfx_land = Some(false);
                } else if !in_attack && !in_dodge && impact > 3.2 {
                    self.action = Action::Land { timer: 0.09 };
                    self.anim_time = 0.0;
                    let heavy = impact > 7.0;
                    self.burst_dust = Some((self.body.position, 0.0, if heavy { 10 } else { 7 }));
                    self.sfx_land = Some(heavy);
                }
            } else if let (true, Some((dir, ledge_top))) = (stage.solid.is_some(), solid_wall) {
                // Rock stages: pulling up over any ledge within reach of the fighter's hands.
                let rise = ledge_top - self.body.position.y;
                if !in_stun
                    && !in_attack
                    && self.ledge_cooldown <= 0.0
                    && rise > 0.05
                    && rise <= 1.3
                {
                    let edge_x = self.body.position.x + dir * SOLID_HALF_WIDTH;
                    self.body.position.y = ledge_top + 0.05;
                    self.body.velocity = Vec3::new(dir * 3.8, 7.6, 0.0);
                    self.body.face_right = dir > 0.0;
                    self.body.air_jumps = 1;
                    self.special_up_used = false;
                    self.body.air_dodges = 1;
                    self.invuln = self.invuln.max(0.28);
                    self.ledge_cooldown = 0.65;
                    self.action = Action::Jump;
                    self.anim_time = 0.0;
                    self.burst_dust = Some((Vec3::new(edge_x, ledge_top, 0.0), -dir, 7));
                    self.sfx_ledge = true;
                }
            } else if stage.solid.is_none()
                && !self.body.grounded
                && !in_stun
                && !in_attack
                && self.ledge_cooldown <= 0.0
                && self.body.velocity.y < 2.2
                && self.body.position.y >= -0.95
                && self.body.position.y <= 0.15
            {
                // Automatic Ledge Vault / Corner Recovery when hugging either deck edge from below.
                let min_x = stage.main_floor.min_x;
                let max_x = stage.main_floor.max_x;
                let snap = if (self.body.position.x - min_x).abs() < 0.65
                    && self.body.position.x <= min_x + 0.18
                {
                    Some((min_x, 1.0_f32))
                } else if (self.body.position.x - max_x).abs() < 0.65
                    && self.body.position.x >= max_x - 0.18
                {
                    Some((max_x, -1.0_f32))
                } else {
                    None
                };
                if let Some((edge_x, inward)) = snap {
                    self.body.position.y = 0.05;
                    self.body.velocity = Vec3::new(inward * 3.8, 7.6, 0.0);
                    self.body.face_right = inward > 0.0;
                    self.body.air_jumps = 1;
                    self.special_up_used = false;
                    self.body.air_dodges = 1;
                    self.invuln = self.invuln.max(0.28);
                    self.ledge_cooldown = 0.65;
                    self.action = Action::Jump;
                    self.anim_time = 0.0;
                    self.burst_dust = Some((Vec3::new(edge_x, 0.0, 0.0), -inward, 7));
                    self.sfx_ledge = true;
                }
            }
        }

        // Update locomotion action when not locked in attack/dodge/land/stun.
        if !matches!(
            self.action,
            Action::ChargeSmash { .. }
                | Action::Attack { .. }
                | Action::Dodge { .. }
                | Action::Land { .. }
                | Action::Hitstun { .. }
                | Action::Tumble { .. }
        ) {
            let next = if self.body.grounded {
                let speed = self.body.velocity.x.abs();
                if speed > self.spec.walk_speed * 0.85 {
                    Action::Run
                } else if speed > 0.35 {
                    Action::Walk
                } else {
                    Action::Idle
                }
            } else if self.body.velocity.y > 0.4 {
                if self.action == Action::DoubleJump {
                    Action::DoubleJump
                } else {
                    Action::Jump
                }
            } else {
                Action::Fall
            };
            if next != self.action {
                if matches!(next, Action::Jump | Action::DoubleJump | Action::Fall)
                    && !matches!(
                        self.action,
                        Action::Jump | Action::DoubleJump | Action::Fall
                    )
                {
                    self.anim_time = 0.0;
                }
                self.action = next;
            }
        }
    }

    pub fn apply_hit(
        &mut self,
        swing_id: u32,
        damage: f32,
        kb_velocity: Vec3,
        hitlag: f32,
        hitstun: f32,
        tumble: bool,
    ) -> bool {
        if swing_id == self.last_hit_swing {
            return false;
        }
        self.last_hit_swing = swing_id;
        self.percent = (self.percent + damage).min(999.0);
        self.peak_percent = self.peak_percent.max(self.percent);
        self.body.velocity = kb_velocity;
        if kb_velocity.y > 0.8 {
            self.body.grounded = false;
            self.body.on_platform = false;
        }
        self.hitlag = hitlag;
        self.flash_timer = hitlag + 0.06;
        self.attack_charge = 0.0;
        self.buf_attack = 0.0;
        self.buf_jump = 0.0;
        self.buf_dodge = 0.0;
        self.buf_special = 0.0;
        self.buf_grab = 0.0;
        self.action = if tumble {
            Action::Tumble { timer: hitstun }
        } else {
            Action::Hitstun { timer: hitstun }
        };
        self.anim_time = 0.0;
        true
    }

    /// Hands out a fresh hit id for attacks that are not tied to an `Action::Attack` swing.
    pub fn alloc_swing_id(&mut self) -> u32 {
        let id = self.next_swing_id;
        self.next_swing_id = self.next_swing_id.wrapping_add(1).max(1);
        id
    }

    /// Whether the fighter still has their up special for this airtime.
    pub fn can_up_special(&self) -> bool {
        !self.special_up_used
    }

    /// True during the active window of a counter stance, which negates melee hits.
    pub fn is_countering(&self) -> bool {
        let data = MoveKind::SpecialD.data();
        matches!(
            self.action,
            Action::Attack { kind: MoveKind::SpecialD, timer, .. }
                if self.spec.kit.counters() && (0.02..=data.startup + data.active).contains(&timer)
        )
    }

    /// Starts holding an opponent after a successful grab.
    pub fn start_holding(&mut self, seconds: f32) {
        self.holding_timer = seconds;
        self.grab_throw = None;
        self.grab_pummel = false;
        self.pummel_cd = 0.2;
        self.sfx_grab = true;
        self.body.velocity.x = 0.0;
        self.action = Action::Idle;
        self.hitlag = 0.05;
    }

    /// Becomes the held fighter: no control, no shield, pinned by the grabber.
    pub fn get_grabbed(&mut self, seconds: f32) {
        self.grabbed_timer = seconds;
        self.holding_timer = 0.0;
        self.grab_throw = None;
        self.grab_pummel = false;
        self.shielding = false;
        self.attack_charge = 0.0;
        self.body.velocity = Vec3::ZERO;
        self.action = Action::Hitstun { timer: 0.3 };
        self.anim_time = 0.0;
    }

    /// Ends being held (thrown, broken out, or the grabber is gone).
    pub fn release_grab(&mut self) {
        self.grabbed_timer = 0.0;
    }

    /// Dust kicked up behind the feet: a puff when a run starts, a skid when reversing at speed,
    /// and a steady trail of small puffs while running fast.
    fn running_dust(&mut self, vx_before: f32, wish: f32, dt: f32) {
        self.run_dust_cd -= dt;
        if !self.body.grounded || self.burst_dust.is_some() {
            return;
        }
        let vx = self.body.velocity.x;
        let run_start = wish.abs() > 0.7 && vx_before.abs() < 1.2 && vx.abs() > 1.2;
        let skid = wish != 0.0 && vx_before * wish < 0.0 && vx_before.abs() > 3.0;
        if run_start || skid {
            let dir = if skid {
                vx_before.signum()
            } else {
                -wish.signum()
            };
            self.burst_dust = Some((self.body.position, dir, if skid { 7 } else { 5 }));
            self.run_dust_cd = 0.12;
        } else if vx.abs() > self.spec.walk_speed * 1.15 && self.run_dust_cd <= 0.0 {
            let fast = (vx.abs() / self.spec.run_speed.max(0.1)).clamp(0.0, 1.0);
            self.burst_dust = Some((self.body.position, -vx.signum(), 1 + (fast * 2.0) as u32));
            self.run_dust_cd = 0.075;
        }
    }

    pub fn is_shielding(&self) -> bool {
        self.shielding
    }

    /// Shield durability as `0..=1`.
    pub fn shield_fraction(&self) -> f32 {
        (self.shield_hp / SHIELD_MAX).clamp(0.0, 1.0)
    }

    /// Takes a hit on the shield: no percent damage, a small push, and the shield drains.
    /// Returns true when the shield breaks; the fighter is then stunned and must wait to recover.
    pub fn absorb_shield_hit(&mut self, swing_id: u32, damage: f32, push_dir_x: f32) -> bool {
        if swing_id == self.last_hit_swing {
            return false;
        }
        self.last_hit_swing = swing_id;
        self.shield_hp = (self.shield_hp - damage * SHIELD_DRAIN - 1.0).max(0.0);
        self.body.velocity.x += push_dir_x * 2.2;
        self.flash_timer = 0.05;
        if self.shield_hp > 0.0 {
            return false;
        }
        self.shield_broken = true;
        self.shielding = false;
        self.body.velocity = Vec3::new(push_dir_x * 5.5, 6.0, 0.0);
        self.body.grounded = false;
        self.body.on_platform = false;
        self.buf_attack = 0.0;
        self.buf_jump = 0.0;
        self.buf_dodge = 0.0;
        self.buf_special = 0.0;
        self.buf_grab = 0.0;
        self.action = Action::Hitstun { timer: 0.9 };
        self.anim_time = 0.0;
        true
    }

    /// Rebounds cleanly out of a simultaneous hitbox clash without dealing damage.
    pub fn apply_clash(&mut self, push_dir_x: f32, hitlag: f32) {
        self.body.velocity.x = push_dir_x * 5.2;
        if !self.body.grounded {
            self.body.velocity.y = 2.2;
        }
        self.hitlag = hitlag;
        self.flash_timer = hitlag + 0.04;
        self.buf_attack = 0.0;
        self.buf_special = 0.0;
        self.buf_grab = 0.0;
        self.action = if self.body.grounded {
            Action::Land { timer: 0.14 }
        } else {
            Action::Fall
        };
        self.anim_time = 0.0;
    }

    fn animate(&mut self, avatar: &Avatar, clips: &Clips, dt: f32) {
        let rate = match self.action {
            Action::Walk => (self.body.velocity.x.abs() / self.spec.walk_speed).clamp(0.5, 1.5),
            Action::Run => (self.body.velocity.x.abs() / self.spec.run_speed).clamp(0.7, 1.4),
            Action::Tumble { .. } => 1.35,
            _ => 1.0,
        };
        self.anim_time += dt * rate;

        let mut target = HumanoidPose::rest();
        match self.action {
            Action::Idle | Action::RespawnWait { .. } => {
                clips.idle.sample(self.anim_time, &mut target)
            }
            Action::Walk => clips.walk.sample(self.anim_time, &mut target),
            Action::Run => clips.run.sample(self.anim_time, &mut target),
            Action::Jump => clips.jump.sample(self.anim_time, &mut target),
            Action::DoubleJump => clips.double_jump.sample(self.anim_time, &mut target),
            Action::Fall => clips.fall.sample(self.anim_time, &mut target),
            Action::Land { .. } => clips.land.sample(self.anim_time, &mut target),
            Action::ChargeSmash { timer } => {
                clips
                    .smash
                    .sample(0.08 + (timer * 22.0).sin() * 0.012, &mut target);
            }
            Action::Dodge { timer, .. } => clips.dodge.sample(timer * 1.4, &mut target),
            Action::Attack { kind, timer, .. } => match kind {
                MoveKind::Jab => clips.jab.sample(timer, &mut target),
                MoveKind::Smash => clips.smash.sample(timer, &mut target),
                MoveKind::UpTilt | MoveKind::Uair => clips.up_atk.sample(timer * 1.45, &mut target),
                MoveKind::DownSweep => clips.down_atk.sample(timer * 1.45, &mut target),
                MoveKind::Nair => clips.nair.sample(timer, &mut target),
                MoveKind::Dair => clips.dair.sample(timer * 1.35, &mut target),
                MoveKind::Grab => clips.jab.sample(timer * 0.8, &mut target),
                MoveKind::SpecialN | MoveKind::SpecialS => clips.smash.sample(timer, &mut target),
                MoveKind::SpecialU => clips.up_atk.sample(timer * 1.3, &mut target),
                MoveKind::SpecialD => {
                    if self.spec.kit.counters() {
                        clips.dodge.sample(timer * 0.7, &mut target)
                    } else {
                        clips.nair.sample(timer * 1.3, &mut target)
                    }
                }
            },
            Action::Hitstun { .. } => clips.hitstun.sample(self.anim_time, &mut target),
            Action::Tumble { .. } => clips.tumble.sample(self.anim_time, &mut target),
            Action::Win => clips.win.sample(self.anim_time, &mut target),
            Action::Defeat => clips.defeat.sample(self.anim_time, &mut target),
        };
        let blend = match self.action {
            Action::Attack { .. }
            | Action::ChargeSmash { .. }
            | Action::Dodge { .. }
            | Action::Hitstun { .. }
            | Action::Tumble { .. } => 0.04,
            _ => BLEND,
        };
        let amount = if self.posed {
            1.0 - (-dt / blend).exp()
        } else {
            1.0
        };
        self.pose.blend_toward(&target, amount);
        self.posed = true;

        self.update_world(avatar, dt);
    }

    pub fn pose_portrait(&mut self, avatar: &Avatar) {
        self.pose = HumanoidPose::rest();
        self.pose.rotations[HumanBone::Spine.index()] = Quat::from_rotation_y(-0.14);
        self.pose.rotations[HumanBone::Head.index()] =
            Quat::from_rotation_x(-0.04) * Quat::from_rotation_y(0.18);
        self.pose.rotations[HumanBone::LeftUpperArm.index()] = Quat::from_rotation_z(-1.12);
        self.pose.rotations[HumanBone::RightUpperArm.index()] = Quat::from_rotation_z(1.12);
        self.pose.rotations[HumanBone::LeftLowerArm.index()] = Quat::from_rotation_y(0.25);
        self.pose.rotations[HumanBone::RightLowerArm.index()] = Quat::from_rotation_y(-0.25);
        self.rig
            .apply(&avatar.skeleton, &self.pose, &mut self.locals);
        let root =
            Mat4::from_rotation_translation(Quat::from_rotation_y(0.16), Vec3::Y * self.lift)
                * Mat4::from_scale(Vec3::splat(self.scale))
                * self.rig.facing_fix();
        avatar
            .skeleton
            .world_matrices(&self.locals, root, &mut self.world);
        avatar.palette(&self.world, &mut self.palette);
    }

    pub fn update_world(&mut self, avatar: &Avatar, dt: f32) {
        self.rig
            .apply(&avatar.skeleton, &self.pose, &mut self.locals);
        let yaw = if matches!(self.action, Action::Win) {
            0.22
        } else if self.body.face_right {
            FRAC_PI_2
        } else {
            -FRAC_PI_2
        };
        let jitter = if self.hitlag > 0.0 {
            Vec3::new((self.hitlag * 220.0).sin() * 0.045, 0.0, 0.0)
        } else {
            Vec3::ZERO
        };
        let root = Mat4::from_rotation_translation(
            Quat::from_rotation_y(yaw),
            self.body.position + jitter + Vec3::Y * self.lift,
        ) * Mat4::from_scale(Vec3::splat(self.scale))
            * self.rig.facing_fix();
        avatar
            .skeleton
            .world_matrices(&self.locals, root, &mut self.world);
        self.springs
            .step(avatar, &self.locals, root, &mut self.world, self.scale, dt);
        avatar.palette(&self.world, &mut self.palette);
    }

    pub fn bone_world(&self, avatar: &Avatar, bone: HumanBone, fallback_offset: Vec3) -> Vec3 {
        if let Some(node) = avatar.humanoid[bone.index()] {
            if let Some(m) = self.world.get(node) {
                return m.w_axis.truncate();
            }
        }
        self.body.position + fallback_offset
    }

    pub fn hurtboxes(&self, avatar: &Avatar) -> [Capsule; 6] {
        let hips = self.bone_world(avatar, HumanBone::Hips, Vec3::Y * 0.85);
        let chest = self.bone_world(avatar, HumanBone::Chest, Vec3::Y * 1.18);
        let neck = self.bone_world(avatar, HumanBone::Neck, Vec3::Y * 1.35);
        let head = self.bone_world(avatar, HumanBone::Head, Vec3::Y * 1.48);
        let l_shoulder =
            self.bone_world(avatar, HumanBone::LeftUpperArm, Vec3::new(0.0, 1.25, 0.15));
        let l_hand = self.bone_world(avatar, HumanBone::LeftHand, Vec3::new(0.0, 0.95, 0.25));
        let r_shoulder = self.bone_world(
            avatar,
            HumanBone::RightUpperArm,
            Vec3::new(0.0, 1.25, -0.15),
        );
        let r_hand = self.bone_world(avatar, HumanBone::RightHand, Vec3::new(0.0, 0.95, -0.25));
        let l_hip = self.bone_world(avatar, HumanBone::LeftUpperLeg, Vec3::new(0.0, 0.78, 0.1));
        let l_foot = self.bone_world(avatar, HumanBone::LeftFoot, Vec3::new(0.0, 0.08, 0.1));
        let r_hip = self.bone_world(avatar, HumanBone::RightUpperLeg, Vec3::new(0.0, 0.78, -0.1));
        let r_foot = self.bone_world(avatar, HumanBone::RightFoot, Vec3::new(0.0, 0.08, -0.1));

        [
            Capsule {
                a: neck,
                b: head + Vec3::Y * 0.14,
                radius: 0.16,
            },
            Capsule {
                a: hips,
                b: chest,
                radius: 0.21,
            },
            Capsule {
                a: l_shoulder,
                b: l_hand,
                radius: 0.11,
            },
            Capsule {
                a: r_shoulder,
                b: r_hand,
                radius: 0.11,
            },
            Capsule {
                a: l_hip,
                b: l_foot,
                radius: 0.13,
            },
            Capsule {
                a: r_hip,
                b: r_foot,
                radius: 0.13,
            },
        ]
    }

    pub fn active_hitbox(&self, avatar: &Avatar) -> Option<(MoveKind, u32, Capsule)> {
        let (kind, swing_id, caps) = self.active_hitboxes(avatar)?;
        caps[0].map(|c| (kind, swing_id, c))
    }

    pub fn active_hitboxes(
        &self,
        avatar: &Avatar,
    ) -> Option<(MoveKind, u32, [Option<Capsule>; 2])> {
        let Action::Attack {
            kind,
            timer,
            swing_id,
        } = self.action
        else {
            return None;
        };
        let data = kind.data();
        if timer < data.startup || timer > data.startup + data.active {
            return None;
        }
        let dir = if self.body.face_right {
            Vec3::X
        } else {
            Vec3::NEG_X
        };
        let caps = match kind {
            MoveKind::Jab => {
                let arm = self.bone_world(avatar, HumanBone::RightUpperArm, Vec3::Y * 1.25);
                let hand = self.bone_world(avatar, HumanBone::RightHand, Vec3::Y * 1.2 + dir * 0.5);
                [
                    Some(Capsule {
                        a: arm,
                        b: hand + dir * 0.28,
                        radius: 0.27,
                    }),
                    None,
                ]
            }
            MoveKind::Smash => {
                let knee = self.bone_world(avatar, HumanBone::RightLowerLeg, Vec3::Y * 0.85);
                let foot =
                    self.bone_world(avatar, HumanBone::RightFoot, Vec3::Y * 1.0 + dir * 0.75);
                [
                    Some(Capsule {
                        a: knee,
                        b: foot + dir * 0.36,
                        radius: 0.34,
                    }),
                    None,
                ]
            }
            MoveKind::UpTilt | MoveKind::Uair => {
                let chest = self.bone_world(avatar, HumanBone::Chest, Vec3::Y * 1.15);
                let r_foot =
                    self.bone_world(avatar, HumanBone::RightFoot, Vec3::Y * 1.65 + dir * 0.3);
                [
                    Some(Capsule {
                        a: chest,
                        b: r_foot + Vec3::Y * 0.38 + dir * 0.2,
                        radius: 0.34,
                    }),
                    None,
                ]
            }
            MoveKind::DownSweep => {
                let hips = self.bone_world(avatar, HumanBone::Hips, Vec3::Y * 0.55);
                let r_foot =
                    self.bone_world(avatar, HumanBone::RightFoot, Vec3::Y * 0.2 + dir * 0.75);
                let l_foot =
                    self.bone_world(avatar, HumanBone::LeftFoot, Vec3::Y * 0.2 - dir * 0.65);
                [
                    Some(Capsule {
                        a: hips - dir * 0.2,
                        b: r_foot + dir * 0.38,
                        radius: 0.32,
                    }),
                    Some(Capsule {
                        a: hips,
                        b: l_foot - dir * 0.24,
                        radius: 0.29,
                    }),
                ]
            }
            MoveKind::Nair => {
                let hips = self.bone_world(avatar, HumanBone::Hips, Vec3::Y * 0.9);
                let r_foot =
                    self.bone_world(avatar, HumanBone::RightFoot, Vec3::Y * 0.6 + dir * 0.5);
                let l_foot =
                    self.bone_world(avatar, HumanBone::LeftFoot, Vec3::Y * 0.7 - dir * 0.45);
                [
                    Some(Capsule {
                        a: hips - dir * 0.22,
                        b: r_foot + dir * 0.24,
                        radius: 0.35,
                    }),
                    Some(Capsule {
                        a: hips,
                        b: l_foot - dir * 0.18,
                        radius: 0.30,
                    }),
                ]
            }
            MoveKind::Dair => {
                let hips = self.bone_world(avatar, HumanBone::Hips, Vec3::Y * 0.7);
                let r_foot =
                    self.bone_world(avatar, HumanBone::RightFoot, -Vec3::Y * 0.1 + dir * 0.2);
                let l_foot =
                    self.bone_world(avatar, HumanBone::LeftFoot, -Vec3::Y * 0.1 - dir * 0.1);
                [
                    Some(Capsule {
                        a: hips,
                        b: r_foot - Vec3::Y * 0.32 + dir * 0.18,
                        radius: 0.36,
                    }),
                    Some(Capsule {
                        a: hips,
                        b: l_foot - Vec3::Y * 0.28,
                        radius: 0.32,
                    }),
                ]
            }
            MoveKind::Grab => {
                let chest = self.bone_world(avatar, HumanBone::Chest, Vec3::Y * 1.15);
                let hand = self.bone_world(avatar, HumanBone::RightHand, Vec3::Y * 1.2 + dir * 0.9);
                [
                    Some(Capsule {
                        a: chest,
                        b: hand + dir * 0.35,
                        radius: 0.34,
                    }),
                    None,
                ]
            }
            MoveKind::SpecialN => [None, None],
            MoveKind::SpecialS => {
                let hips = self.bone_world(avatar, HumanBone::Hips, Vec3::Y * 0.8);
                [
                    Some(Capsule {
                        a: hips,
                        b: hips + dir * 0.75 + Vec3::Y * 0.5,
                        radius: 0.5,
                    }),
                    None,
                ]
            }
            MoveKind::SpecialU => {
                let hips = self.bone_world(avatar, HumanBone::Hips, Vec3::Y * 0.8);
                [
                    Some(Capsule {
                        a: hips + Vec3::Y * 0.2,
                        b: hips + Vec3::Y * 1.7 + dir * 0.15,
                        radius: 0.5,
                    }),
                    None,
                ]
            }
            MoveKind::SpecialD => {
                if self.spec.kit.counters() {
                    [None, None]
                } else {
                    let p = self.body.position;
                    [
                        Some(Capsule {
                            a: p + Vec3::new(-1.15, 0.6, 0.0),
                            b: p + Vec3::new(1.15, 0.6, 0.0),
                            radius: 0.55,
                        }),
                        None,
                    ]
                }
            }
        };
        Some((kind, swing_id, caps))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::specials::{resolve_grabs, step_projectiles, Projectile};
    use motor_core::{Skeleton, Transform};

    fn dummy_avatar() -> Avatar {
        let skeleton = Skeleton::new(
            vec!["hips".into(), "head".into()],
            vec![None, Some(0)],
            vec![
                Transform {
                    translation: Vec3::Y * 0.9,
                    ..Transform::IDENTITY
                },
                Transform {
                    translation: Vec3::Y * 0.6,
                    ..Transform::IDENTITY
                },
            ],
        )
        .unwrap();
        let mut humanoid = [None; HumanBone::COUNT];
        humanoid[HumanBone::Hips.index()] = Some(0);
        humanoid[HumanBone::Head.index()] = Some(1);
        Avatar {
            name: "test".into(),
            skeleton,
            humanoid,
            faces_negative_z: false,
            joints: vec![0, 1],
            inverse_bind: vec![Mat4::IDENTITY; 2],
            vertices: Vec::new(),
            indices: Vec::new(),
            parts: Vec::new(),
            materials: Vec::new(),
            images: Vec::new(),
            bounds_min: Vec3::ZERO,
            bounds_max: Vec3::new(0.5, 1.65, 0.5),
            springs: Vec::new(),
            collider_groups: Vec::new(),
        }
    }

    fn dummy_clips() -> Clips {
        let one = |looping| HumanoidClip {
            name: "c".into(),
            fps: 30.0,
            rotations: vec![None; HumanBone::COUNT],
            hips: vec![Vec3::Y],
            looping,
        };
        Clips {
            idle: one(true),
            walk: one(true),
            run: one(true),
            jump: one(false),
            double_jump: one(false),
            fall: one(false),
            land: one(false),
            jab: one(false),
            smash: one(false),
            nair: one(false),
            up_atk: one(false),
            down_atk: one(false),
            dair: one(false),
            dodge: one(false),
            hitstun: one(false),
            tumble: one(true),
            win: one(true),
            defeat: one(true),
        }
    }

    #[test]
    fn jump_and_double_jump_land_on_stage() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let stage = StageGeometry::default();
        let mut f = Fighter::new(
            &avatar,
            FighterSpec::custom("Test".into(), "t".into()),
            0.0,
            true,
        )
        .unwrap();
        f.step(
            &avatar,
            &clips,
            &stage,
            Input {
                jump: true,
                ..Default::default()
            },
            STEP,
            true,
        );
        for _ in 0..14 {
            f.step(&avatar, &clips, &stage, Input::default(), STEP, true);
        }
        f.step(
            &avatar,
            &clips,
            &stage,
            Input {
                jump: true,
                ..Default::default()
            },
            STEP,
            true,
        );
        let mut peak = 0.0f32;
        for _ in 0..180 {
            f.step(&avatar, &clips, &stage, Input::default(), STEP, true);
            peak = peak.max(f.body.position.y);
        }
        assert!(
            peak > 2.2,
            "double jump should clear platform height: {peak}"
        );
        assert!(f.body.grounded);
    }

    #[test]
    fn running_kicks_up_dust_behind_the_feet() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let stage = StageGeometry::default();
        let mut f = Fighter::new(
            &avatar,
            FighterSpec::custom("Test".into(), "t".into()),
            0.0,
            true,
        )
        .unwrap();
        let run = Input {
            move_x: 1.0,
            ..Default::default()
        };
        let mut puffs = Vec::new();
        for _ in 0..90 {
            f.step(&avatar, &clips, &stage, run, STEP, true);
            if let Some((_, dir, count)) = f.burst_dust.take() {
                puffs.push((dir, count));
            }
        }
        assert!(
            puffs.len() >= 5,
            "a steady trail of puffs, got {}",
            puffs.len()
        );
        // The opening run-start puff and the trail kick dust behind the feet (left when
        // running right). Later frames may skid at a stage edge; those use a different count.
        assert_eq!(puffs[0], (-1.0, 5));
        assert!(
            puffs.iter().filter(|(_, c)| *c <= 2).all(|(d, _)| *d < 0.0),
            "trail puffs go behind: {puffs:?}"
        );
        // Standing still leaves no dust.
        for _ in 0..60 {
            f.step(&avatar, &clips, &stage, Input::default(), STEP, true);
        }
        f.burst_dust = None;
        f.step(&avatar, &clips, &stage, Input::default(), STEP, true);
        assert!(f.burst_dust.is_none());
    }

    #[test]
    fn dodge_grants_temporary_invulnerability() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let stage = StageGeometry::default();
        let mut f = Fighter::new(
            &avatar,
            FighterSpec::custom("Test".into(), "t".into()),
            0.0,
            true,
        )
        .unwrap();
        f.step(
            &avatar,
            &clips,
            &stage,
            Input {
                dodge: true,
                move_x: 1.0,
                ..Default::default()
            },
            STEP,
            true,
        );
        for _ in 0..3 {
            f.step(&avatar, &clips, &stage, Input::default(), STEP, true);
        }
        assert!(f.is_dodging());
        assert!(!f.is_vulnerable());
        for _ in 0..30 {
            f.step(&avatar, &clips, &stage, Input::default(), STEP, true);
        }
        assert!(f.is_vulnerable());
    }

    #[test]
    fn directional_attacks_trigger_and_emit_hitboxes() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let stage = StageGeometry::default();
        let new_fighter = || {
            Fighter::new(
                &avatar,
                FighterSpec::custom("Test".into(), "t".into()),
                0.0,
                true,
            )
            .unwrap()
        };

        // 1) Ground UpTilt (W + Attack)
        let mut up_f = new_fighter();
        up_f.step(
            &avatar,
            &clips,
            &stage,
            Input {
                up: true,
                attack: true,
                ..Default::default()
            },
            STEP,
            true,
        );
        assert!(matches!(
            up_f.action,
            Action::Attack {
                kind: MoveKind::UpTilt,
                ..
            }
        ));
        for _ in 0..7 {
            up_f.step(&avatar, &clips, &stage, Input::default(), STEP, true);
        }
        assert!(up_f.active_hitbox(&avatar).is_some());

        // 2) Ground DownSweep (S + Attack)
        let mut sweep_f = new_fighter();
        sweep_f.step(
            &avatar,
            &clips,
            &stage,
            Input {
                down: true,
                attack: true,
                ..Default::default()
            },
            STEP,
            true,
        );
        assert!(matches!(
            sweep_f.action,
            Action::Attack {
                kind: MoveKind::DownSweep,
                ..
            }
        ));
        for _ in 0..7 {
            sweep_f.step(&avatar, &clips, &stage, Input::default(), STEP, true);
        }
        assert!(sweep_f.active_hitbox(&avatar).is_some());

        // 3) Airborne Meteor Spike Dair (Air + S + Attack)
        let mut dair_f = new_fighter();
        dair_f.step(
            &avatar,
            &clips,
            &stage,
            Input {
                jump: true,
                ..Default::default()
            },
            STEP,
            true,
        );
        for _ in 0..6 {
            dair_f.step(&avatar, &clips, &stage, Input::default(), STEP, true);
        }
        dair_f.step(
            &avatar,
            &clips,
            &stage,
            Input {
                down: true,
                attack: true,
                ..Default::default()
            },
            STEP,
            true,
        );
        assert!(matches!(
            dair_f.action,
            Action::Attack {
                kind: MoveKind::Dair,
                ..
            }
        ));
        // 4) Airborne Up-Air Juggle (Air + W + Attack)
        let mut uair_f = new_fighter();
        uair_f.step(
            &avatar,
            &clips,
            &stage,
            Input {
                jump: true,
                ..Default::default()
            },
            STEP,
            true,
        );
        for _ in 0..5 {
            uair_f.step(&avatar, &clips, &stage, Input::default(), STEP, true);
        }
        uair_f.step(
            &avatar,
            &clips,
            &stage,
            Input {
                up: true,
                attack: true,
                ..Default::default()
            },
            STEP,
            true,
        );
        assert!(matches!(
            uair_f.action,
            Action::Attack {
                kind: MoveKind::Uair,
                ..
            }
        ));
        for _ in 0..6 {
            uair_f.step(&avatar, &clips, &stage, Input::default(), STEP, true);
        }
        assert!(uair_f.active_hitbox(&avatar).is_some());
    }

    #[test]
    fn dual_foot_sweep_hits_behind_fighter_too() {
        let avatar = dummy_avatar();
        let stage = StageGeometry::default();
        let mut att = Fighter::new(
            &avatar,
            FighterSpec::custom("Att".into(), "a".into()),
            0.0,
            true,
        )
        .unwrap();
        let mut def = Fighter::new(
            &avatar,
            FighterSpec::custom("Def".into(), "d".into()),
            -0.65,
            true,
        )
        .unwrap();
        att.action = Action::Attack {
            kind: MoveKind::DownSweep,
            timer: MoveKind::DownSweep.data().startup + 0.02,
            swing_id: 12,
        };
        att.update_world(&avatar, 0.0);
        def.update_world(&avatar, 0.0);

        let mut fighters = [att, def];
        let mut events = Vec::new();
        let mut bursts = Vec::new();
        crate::combat::resolve_combat(
            &mut fighters,
            [&avatar, &avatar],
            &stage,
            &mut events,
            &mut bursts,
        );
        assert!(fighters[1].percent > 0.0);
        assert!(events
            .iter()
            .any(|e| matches!(e, crate::combat::CombatEvent::Hit { defender: 1, .. })));
    }

    #[test]
    fn ledge_vault_saves_recovering_fighter() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let stage = StageGeometry::default();
        let mut f = Fighter::new(
            &avatar,
            FighterSpec::custom("Test".into(), "t".into()),
            stage.main_floor.min_x - 0.35,
            true,
        )
        .unwrap();
        f.body.grounded = false;
        f.body.position.y = -0.35;
        f.body.velocity = Vec3::new(1.5, -2.5, 0.0);
        f.body.air_jumps = 0;

        f.step(&avatar, &clips, &stage, Input::default(), STEP, true);
        assert!(f.sfx_ledge);
        assert!(f.body.velocity.y > 5.0);
        assert!(f.body.velocity.x > 0.0);
        assert_eq!(f.body.air_jumps, 1);
        assert!(f.invuln > 0.0);
    }

    #[test]
    fn input_buffer_fires_attack_immediately_after_landing() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let stage = StageGeometry::default();
        let mut f = Fighter::new(
            &avatar,
            FighterSpec::custom("Test".into(), "t".into()),
            0.0,
            true,
        )
        .unwrap();
        f.action = Action::Land { timer: 0.06 };
        // Press attack while still locked in landing recovery.
        f.step(
            &avatar,
            &clips,
            &stage,
            Input {
                attack: true,
                ..Default::default()
            },
            STEP,
            true,
        );
        assert!(matches!(f.action, Action::Land { .. }));
        // Within 0.12s buffer window, landing finishes and attack fires automatically.
        for _ in 0..4 {
            f.step(&avatar, &clips, &stage, Input::default(), STEP, true);
        }
        assert!(matches!(f.action, Action::Attack { .. }));
    }

    #[test]
    fn input_buffer_fires_special_and_grab_after_landing() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let stage = StageGeometry::default();
        let mut f = Fighter::new(
            &avatar,
            FighterSpec::custom("Test".into(), "t".into()),
            0.0,
            true,
        )
        .unwrap();
        f.action = Action::Land { timer: 0.06 };
        f.step(
            &avatar,
            &clips,
            &stage,
            Input {
                special: true,
                ..Default::default()
            },
            STEP,
            true,
        );
        assert!(matches!(f.action, Action::Land { .. }));
        for _ in 0..4 {
            f.step(&avatar, &clips, &stage, Input::default(), STEP, true);
        }
        assert!(matches!(
            f.action,
            Action::Attack {
                kind: MoveKind::SpecialN,
                ..
            }
        ));

        let mut g = Fighter::new(
            &avatar,
            FighterSpec::custom("Test".into(), "t".into()),
            0.0,
            true,
        )
        .unwrap();
        g.action = Action::Land { timer: 0.06 };
        g.step(
            &avatar,
            &clips,
            &stage,
            Input {
                grab: true,
                ..Default::default()
            },
            STEP,
            true,
        );
        for _ in 0..4 {
            g.step(&avatar, &clips, &stage, Input::default(), STEP, true);
        }
        assert!(matches!(
            g.action,
            Action::Attack {
                kind: MoveKind::Grab,
                ..
            }
        ));
    }

    #[test]
    fn dodging_through_active_hitbox_triggers_evade_without_damage() {
        let avatar = dummy_avatar();
        let stage = StageGeometry::default();
        let mut att = Fighter::new(
            &avatar,
            FighterSpec::custom("Att".into(), "a".into()),
            0.0,
            true,
        )
        .unwrap();
        let mut def = Fighter::new(
            &avatar,
            FighterSpec::custom("Def".into(), "d".into()),
            0.65,
            false,
        )
        .unwrap();
        att.action = Action::Attack {
            kind: MoveKind::Smash,
            timer: MoveKind::Smash.data().startup + 0.02,
            swing_id: 7,
        };
        def.action = Action::Dodge {
            timer: 0.08,
            air: false,
        };
        att.update_world(&avatar, 0.0);
        def.update_world(&avatar, 0.0);

        let mut fighters = [att, def];
        let mut events = Vec::new();
        let mut bursts = Vec::new();
        crate::combat::resolve_combat(
            &mut fighters,
            [&avatar, &avatar],
            &stage,
            &mut events,
            &mut bursts,
        );
        assert_eq!(fighters[1].percent, 0.0);
        assert!(events
            .iter()
            .any(|e| matches!(e, crate::combat::CombatEvent::Evade { evader: 1, .. })));
    }

    #[test]
    fn clashing_active_hitboxes_rebound_without_damage() {
        let avatar = dummy_avatar();
        let stage = StageGeometry::default();
        let mut f0 = Fighter::new(
            &avatar,
            FighterSpec::custom("A".into(), "a".into()),
            -0.55,
            true,
        )
        .unwrap();
        let mut f1 = Fighter::new(
            &avatar,
            FighterSpec::custom("B".into(), "b".into()),
            0.55,
            false,
        )
        .unwrap();
        f0.action = Action::Attack {
            kind: MoveKind::Jab,
            timer: MoveKind::Jab.data().startup + 0.02,
            swing_id: 3,
        };
        f1.action = Action::Attack {
            kind: MoveKind::Jab,
            timer: MoveKind::Jab.data().startup + 0.02,
            swing_id: 4,
        };
        f0.update_world(&avatar, 0.0);
        f1.update_world(&avatar, 0.0);

        let mut fighters = [f0, f1];
        let mut events = Vec::new();
        let mut bursts = Vec::new();
        crate::combat::resolve_combat(
            &mut fighters,
            [&avatar, &avatar],
            &stage,
            &mut events,
            &mut bursts,
        );
        assert_eq!(fighters[0].percent, 0.0);
        assert_eq!(fighters[1].percent, 0.0);
        assert!(fighters[0].body.velocity.x < -1.0);
        assert!(fighters[1].body.velocity.x > 1.0);
        assert!(events
            .iter()
            .any(|e| matches!(e, crate::combat::CombatEvent::Clash { .. })));
    }

    #[test]
    fn tumble_landing_with_dodge_performs_tech() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let stage = StageGeometry::default();
        let mut f = Fighter::new(
            &avatar,
            FighterSpec::custom("Tech".into(), "t".into()),
            0.0,
            true,
        )
        .unwrap();
        f.body.grounded = false;
        f.body.position.y = 0.08;
        f.body.velocity = Vec3::new(1.0, -7.5, 0.0);
        f.action = Action::Tumble { timer: 0.4 };

        f.step(
            &avatar,
            &clips,
            &stage,
            Input {
                dodge: true,
                move_x: 1.0,
                ..Default::default()
            },
            STEP,
            true,
        );
        assert!(f.sfx_tech);
        assert!(matches!(f.action, Action::Dodge { air: false, .. }));
        assert!(f.invuln >= 0.20);
        assert!(f.body.velocity.x > 5.0);
    }

    #[test]
    fn charged_smash_scales_damage_and_knockback() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let stage = StageGeometry::default();
        let mut att = Fighter::new(
            &avatar,
            FighterSpec::custom("A".into(), "a".into()),
            0.0,
            true,
        )
        .unwrap();
        let mut def = Fighter::new(
            &avatar,
            FighterSpec::custom("B".into(), "b".into()),
            0.7,
            false,
        )
        .unwrap();

        att.step(
            &avatar,
            &clips,
            &stage,
            Input {
                move_x: 1.0,
                attack: true,
                attack_held: true,
                ..Default::default()
            },
            STEP,
            true,
        );
        assert!(att.sfx_charge);
        assert!(matches!(att.action, Action::ChargeSmash { .. }));
        for _ in 0..24 {
            att.step(
                &avatar,
                &clips,
                &stage,
                Input {
                    move_x: 1.0,
                    attack_held: true,
                    ..Default::default()
                },
                STEP,
                true,
            );
        }
        assert!(att.is_charging_smash() > 0.5);
        // Release attack to unleash charged Smash.
        att.step(&avatar, &clips, &stage, Input::default(), STEP, true);
        assert!(matches!(
            att.action,
            Action::Attack {
                kind: MoveKind::Smash,
                ..
            }
        ));
        assert!(att.attack_charge > 0.5);

        // Advance to active frames and resolve combat against defender.
        for _ in 0..10 {
            att.step(&avatar, &clips, &stage, Input::default(), STEP, true);
            def.update_world(&avatar, STEP);
        }
        let mut fighters = [att, def];
        let mut events = Vec::new();
        let mut bursts = Vec::new();
        crate::combat::resolve_combat(
            &mut fighters,
            [&avatar, &avatar],
            &stage,
            &mut events,
            &mut bursts,
        );
        assert!(
            fighters[1].percent > MoveKind::Smash.data().damage * 1.2,
            "charged smash should exceed uncharged base damage: {}",
            fighters[1].percent
        );
    }

    fn island_fighter(x: f32) -> (Fighter, StageGeometry) {
        let avatar = dummy_avatar();
        let stage = StageGeometry::for_kind(crate::stage::StageKind::Island);
        let f = Fighter::new(
            &avatar,
            FighterSpec::custom("Test".into(), "t".into()),
            x,
            true,
        )
        .unwrap();
        (f, stage)
    }

    #[test]
    fn island_fighter_follows_the_deck_surface_exactly() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let (mut f, stage) = island_fighter(-6.0);
        let solid = stage.solid.as_ref().unwrap();
        let run = Input {
            move_x: 1.0,
            ..Input::default()
        };
        let mut steps = 0;
        while f.body.position.x < 6.5 && steps < 1200 {
            f.step(&avatar, &clips, &stage, run, STEP, true);
            steps += 1;
            assert!(
                f.body.grounded,
                "fell off the deck at x={}",
                f.body.position.x
            );
            let top = solid.top_at(f.body.position.x).unwrap();
            assert!(
                (f.body.position.y - top).abs() < 0.02,
                "feet {} not on surface {} at x={}",
                f.body.position.y,
                top,
                f.body.position.x
            );
        }
        assert!(f.body.position.x >= 6.5, "never crossed the deck");
    }

    #[test]
    fn island_fighter_walks_off_the_tip_and_falls() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let (mut f, stage) = island_fighter(7.0);
        let run = Input {
            move_x: 1.0,
            ..Input::default()
        };
        for _ in 0..240 {
            f.step(&avatar, &clips, &stage, run, STEP, true);
        }
        assert!(!f.body.grounded);
        assert!(
            f.body.position.y < -3.0,
            "should be falling, y={}",
            f.body.position.y
        );
    }

    #[test]
    fn island_hull_blocks_a_fighter_rising_from_below() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let (mut f, stage) = island_fighter(0.0);
        let solid = stage.solid.as_ref().unwrap();
        let bottom = solid.bottom_at(0.0).unwrap();
        f.body.grounded = false;
        f.body.position = Vec3::new(0.0, bottom - 4.0, 0.0);
        f.body.velocity = Vec3::new(0.0, 9.0, 0.0);
        f.body.air_jumps = 0;
        let mut highest: f32 = f32::MIN;
        for _ in 0..90 {
            f.step(&avatar, &clips, &stage, Input::default(), STEP, true);
            highest = highest.max(f.body.position.y + HEIGHT);
        }
        assert!(
            highest <= bottom + 0.06,
            "head went through the hull: {highest} > {bottom}"
        );
        assert!(!solid.is_solid(f.body.position.x, f.body.position.y + 0.8));
    }

    #[test]
    fn island_wall_stops_a_fighter_flying_into_the_hull() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let (mut f, stage) = island_fighter(0.0);
        let solid = stage.solid.as_ref().unwrap();
        f.body.grounded = false;
        f.body.air_jumps = 0;
        f.body.position = Vec3::new(-9.5, -4.5, 0.0);
        f.body.velocity = Vec3::new(5.0, 0.0, 0.0);
        let run = Input {
            move_x: 1.0,
            ..Input::default()
        };
        for _ in 0..120 {
            f.step(&avatar, &clips, &stage, run, STEP, true);
            for h in [0.2, 0.8, 1.4] {
                assert!(
                    !solid.is_solid(f.body.position.x, f.body.position.y + h),
                    "body inside rock at ({}, {})",
                    f.body.position.x,
                    f.body.position.y
                );
            }
        }
    }

    #[test]
    fn island_ledge_pull_up_returns_a_fighter_to_the_deck() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let (mut f, stage) = island_fighter(0.0);
        let solid = stage.solid.as_ref().unwrap();
        let tip = solid.min_x();
        f.body.grounded = false;
        f.body.air_jumps = 0;
        f.body.position = Vec3::new(tip - 0.6, solid.top_at(tip + 0.4).unwrap() - 0.6, 0.0);
        f.body.velocity = Vec3::new(2.5, -1.0, 0.0);
        let right = Input {
            move_x: 1.0,
            ..Input::default()
        };
        let mut vaulted = false;
        for _ in 0..240 {
            let input = if vaulted { Input::default() } else { right };
            f.step(&avatar, &clips, &stage, input, STEP, true);
            vaulted |= f.sfx_ledge;
        }
        assert!(vaulted, "never pulled up over the ledge");
        assert!(
            f.body.grounded,
            "should end up standing, pos {:?}",
            f.body.position
        );
        assert!(f.body.position.y > -0.6);
    }

    fn shield_fighter() -> (Fighter, StageGeometry) {
        let avatar = dummy_avatar();
        let stage = StageGeometry::default();
        let f = Fighter::new(
            &avatar,
            FighterSpec::custom("Test".into(), "t".into()),
            0.0,
            true,
        )
        .unwrap();
        (f, stage)
    }

    #[test]
    fn holding_shield_stops_movement_and_tap_without_direction_does_not_roll() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let (mut f, stage) = shield_fighter();
        let hold = Input {
            shield: true,
            ..Input::default()
        };
        for _ in 0..20 {
            f.step(&avatar, &clips, &stage, hold, STEP, true);
        }
        assert!(f.is_shielding());
        assert!(!matches!(f.action, Action::Dodge { .. }));
        let x = f.body.position.x;
        let press = Input {
            shield: true,
            dodge: true,
            ..Input::default()
        };
        f.step(&avatar, &clips, &stage, press, STEP, true);
        assert!(f.is_shielding(), "E press alone keeps the shield up");
        assert!(!matches!(f.action, Action::Dodge { .. }));
        assert!((f.body.position.x - x).abs() < 0.01);
    }

    #[test]
    fn shield_roll_needs_a_direction() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let (mut f, stage) = shield_fighter();
        let hold = Input {
            shield: true,
            ..Input::default()
        };
        for _ in 0..10 {
            f.step(&avatar, &clips, &stage, hold, STEP, true);
        }
        let flick = Input {
            shield: true,
            move_x: 1.0,
            ..Input::default()
        };
        f.step(&avatar, &clips, &stage, flick, STEP, true);
        assert!(matches!(f.action, Action::Dodge { air: false, .. }));
    }

    #[test]
    fn shield_absorbs_damage_without_percent_and_breaks_when_drained() {
        let (mut f, _stage) = shield_fighter();
        f.shielding = true;
        assert!(!f.absorb_shield_hit(3, 10.0, 1.0));
        assert_eq!(f.percent, 0.0);
        assert!(f.shield_fraction() < 1.0);
        assert!(!matches!(f.action, Action::Hitstun { .. }));
        assert!(f.absorb_shield_hit(4, 500.0, 1.0));
        assert!(matches!(f.action, Action::Hitstun { .. }));
        assert!(f.shield_broken);
        assert!(!f.is_shielding());
    }

    #[test]
    fn shield_regenerates_after_release() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let (mut f, stage) = shield_fighter();
        f.shield_hp = 50.0;
        // 0.5 -> 1.0 at 10 per second takes 5 seconds.
        for _ in 0..360 {
            f.step(&avatar, &clips, &stage, Input::default(), STEP, true);
        }
        assert!(f.shield_fraction() > 0.99, "got {}", f.shield_fraction());
    }

    fn duel(att_kit: Kit, def_x: f32) -> ([Fighter; 2], StageGeometry, Avatar) {
        let avatar = dummy_avatar();
        let stage = StageGeometry::default();
        let mut spec = FighterSpec::custom("Att".into(), "a".into());
        spec.kit = att_kit;
        let att = Fighter::new(&avatar, spec, 0.0, true).unwrap();
        let def = Fighter::new(
            &avatar,
            FighterSpec::custom("Def".into(), "d".into()),
            def_x,
            false,
        )
        .unwrap();
        ([att, def], stage, avatar)
    }

    #[test]
    fn special_direction_picks_the_move() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let stage = StageGeometry::default();
        let cases = [
            (Input::default(), MoveKind::SpecialN),
            (
                Input {
                    move_x: 1.0,
                    ..Default::default()
                },
                MoveKind::SpecialS,
            ),
            (
                Input {
                    up: true,
                    ..Default::default()
                },
                MoveKind::SpecialU,
            ),
            (
                Input {
                    down: true,
                    ..Default::default()
                },
                MoveKind::SpecialD,
            ),
        ];
        for (dir, want) in cases {
            let mut f = Fighter::new(
                &avatar,
                FighterSpec::custom("T".into(), "t".into()),
                0.0,
                true,
            )
            .unwrap();
            f.step(
                &avatar,
                &clips,
                &stage,
                Input {
                    special: true,
                    ..dir
                },
                STEP,
                true,
            );
            assert!(
                matches!(f.action, Action::Attack { kind, .. } if kind == want),
                "{want:?}"
            );
            assert!(f.sfx_special.is_some());
        }
    }

    #[test]
    fn up_special_launches_once_per_airtime() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let stage = StageGeometry::default();
        let mut f = Fighter::new(
            &avatar,
            FighterSpec::custom("T".into(), "t".into()),
            0.0,
            true,
        )
        .unwrap();
        let up = Input {
            special: true,
            up: true,
            ..Default::default()
        };
        f.step(&avatar, &clips, &stage, up, STEP, true);
        assert!(f.body.velocity.y > 8.0);
        assert!(!f.body.grounded);
        // Back in the air with the move spent: refuse a second attempt entirely.
        f.action = Action::Fall;
        f.body.velocity.y = -3.0;
        f.step(&avatar, &clips, &stage, up, STEP, true);
        assert!(f.body.velocity.y < 0.0, "vy {}", f.body.velocity.y);
        assert!(
            matches!(f.action, Action::Fall),
            "spent up-special must not start endlag"
        );
        assert!(!f.can_up_special());
    }

    #[test]
    fn neutral_special_spawns_a_projectile() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let stage = StageGeometry::default();
        let mut f = Fighter::new(
            &avatar,
            FighterSpec::custom("T".into(), "t".into()),
            0.0,
            true,
        )
        .unwrap();
        f.step(
            &avatar,
            &clips,
            &stage,
            Input {
                special: true,
                ..Default::default()
            },
            STEP,
            true,
        );
        let mut got = None;
        for _ in 0..40 {
            f.step(&avatar, &clips, &stage, Input::default(), STEP, true);
            if let Some(p) = f.pending_projectile.take() {
                got = Some(p);
                break;
            }
        }
        assert!(got.is_some());
    }

    #[test]
    fn projectile_hits_the_opponent() {
        let ([att, def], _stage, avatar) = duel(Kit::Striker, 6.0);
        let mut fighters = [att, def];
        fighters[0].update_world(&avatar, 0.0);
        fighters[1].update_world(&avatar, 0.0);
        let spec = Kit::Striker.projectile();
        let mut projectiles = vec![Projectile::launch(0, &fighters[0], spec, 77)];
        let mut bursts = Vec::new();
        let mut landed = 0;
        for _ in 0..120 {
            let hits = step_projectiles(
                &mut projectiles,
                &mut fighters,
                [&avatar, &avatar],
                STEP,
                &mut bursts,
            );
            landed += hits.len();
        }
        assert_eq!(landed, 1);
        assert!(fighters[1].percent > 0.0);
        assert!(projectiles.is_empty());
    }

    #[test]
    fn shield_absorbs_projectile() {
        let ([att, mut def], _stage, avatar) = duel(Kit::Blade, 4.0);
        def.shielding = true;
        let mut fighters = [att, def];
        fighters[0].update_world(&avatar, 0.0);
        fighters[1].update_world(&avatar, 0.0);
        let mut projectiles = vec![Projectile::launch(
            0,
            &fighters[0],
            Kit::Blade.projectile(),
            78,
        )];
        let mut bursts = Vec::new();
        for _ in 0..90 {
            step_projectiles(
                &mut projectiles,
                &mut fighters,
                [&avatar, &avatar],
                STEP,
                &mut bursts,
            );
        }
        assert_eq!(fighters[1].percent, 0.0);
        assert!(fighters[1].shield_fraction() < 1.0);
    }

    #[test]
    fn counter_reflects_projectile_back() {
        let ([att, mut def], _stage, avatar) = duel(Kit::Blade, 3.0);
        def.spec.kit = Kit::Blade;
        def.action = Action::Attack {
            kind: MoveKind::SpecialD,
            timer: 0.1,
            swing_id: 5,
        };
        let mut fighters = [att, def];
        fighters[0].update_world(&avatar, 0.0);
        fighters[1].update_world(&avatar, 0.0);
        let mut projectiles = vec![Projectile::launch(
            0,
            &fighters[0],
            Kit::Blade.projectile(),
            79,
        )];
        let mut bursts = Vec::new();
        for _ in 0..40 {
            step_projectiles(
                &mut projectiles,
                &mut fighters,
                [&avatar, &avatar],
                STEP,
                &mut bursts,
            );
            // Hold the counter stance open for the test.
            fighters[1].action = Action::Attack {
                kind: MoveKind::SpecialD,
                timer: 0.1,
                swing_id: 5,
            };
            if projectiles.first().is_some_and(|p| p.owner == 1) {
                break;
            }
        }
        assert_eq!(fighters[1].percent, 0.0);
        assert!(projectiles
            .first()
            .is_some_and(|p| p.owner == 1 && p.vel.x < 0.0));
    }

    #[test]
    fn counter_stance_punishes_a_melee_attacker() {
        let ([mut att, mut def], stage, avatar) = duel(Kit::Blade, 0.65);
        att.action = Action::Attack {
            kind: MoveKind::Jab,
            timer: MoveKind::Jab.data().startup + 0.02,
            swing_id: 9,
        };
        def.action = Action::Attack {
            kind: MoveKind::SpecialD,
            timer: 0.1,
            swing_id: 10,
        };
        att.update_world(&avatar, 0.0);
        def.update_world(&avatar, 0.0);
        let mut fighters = [att, def];
        let (mut events, mut bursts) = (Vec::new(), Vec::new());
        crate::combat::resolve_combat(
            &mut fighters,
            [&avatar, &avatar],
            &stage,
            &mut events,
            &mut bursts,
        );
        assert_eq!(fighters[1].percent, 0.0);
        assert!(fighters[0].percent > 5.0, "got {}", fighters[0].percent);
    }

    #[test]
    fn grab_beats_shield_and_holds() {
        let ([mut att, mut def], stage, avatar) = duel(Kit::Blade, 0.65);
        def.shielding = true;
        att.action = Action::Attack {
            kind: MoveKind::Grab,
            timer: MoveKind::Grab.data().startup + 0.02,
            swing_id: 21,
        };
        att.update_world(&avatar, 0.0);
        def.update_world(&avatar, 0.0);
        let mut fighters = [att, def];
        let (mut events, mut bursts) = (Vec::new(), Vec::new());
        crate::combat::resolve_combat(
            &mut fighters,
            [&avatar, &avatar],
            &stage,
            &mut events,
            &mut bursts,
        );
        assert!(fighters[0].holding_timer > 0.0);
        assert!(fighters[1].grabbed_timer > 0.0);
        assert!(!fighters[1].is_shielding());
        assert_eq!(fighters[1].percent, 0.0);
    }

    #[test]
    fn throw_launches_in_the_chosen_direction() {
        for (throw, check) in [
            (ThrowDir::Forward, 1),
            (ThrowDir::Back, -1),
            (ThrowDir::Up, 0),
            (ThrowDir::Down, -2),
        ] {
            let ([mut att, mut def], _stage, _avatar) = duel(Kit::Blade, 0.9);
            att.start_holding(2.0);
            def.get_grabbed(2.0);
            att.grab_throw = Some(throw);
            let mut fighters = [att, def];
            let mut bursts = Vec::new();
            resolve_grabs(&mut fighters, &mut bursts, STEP);
            assert!(fighters[1].percent > 0.0);
            assert_eq!(fighters[0].holding_timer, 0.0);
            assert_eq!(fighters[1].grabbed_timer, 0.0);
            let v = fighters[1].body.velocity;
            match check {
                1 => {
                    assert!(v.y > 1.0);
                    assert!(v.x > 1.0);
                }
                -1 => {
                    assert!(v.y > 1.0);
                    assert!(v.x < -1.0);
                }
                0 => {
                    assert!(v.y > 1.0);
                    assert!(v.x.abs() < 1.5);
                }
                _ => assert!(v.y < -1.0, "down throw should spike, vy={}", v.y),
            }
        }
    }

    #[test]
    fn pummel_adds_damage_and_hold_times_out_into_a_throw() {
        let ([mut att, mut def], _stage, _avatar) = duel(Kit::Blade, 0.9);
        att.start_holding(0.05);
        def.get_grabbed(0.05);
        att.grab_pummel = true;
        let mut fighters = [att, def];
        let mut bursts = Vec::new();
        resolve_grabs(&mut fighters, &mut bursts, STEP);
        assert!(fighters[1].percent >= 2.0);
        for _ in 0..10 {
            resolve_grabs(&mut fighters, &mut bursts, STEP);
        }
        assert_eq!(fighters[0].holding_timer, 0.0);
        assert!(fighters[1].percent > 4.0);
    }

    #[test]
    fn held_fighter_cannot_act_and_stays_pinned() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let ([mut att, mut def], stage, _) = duel(Kit::Blade, 0.9);
        att.start_holding(2.0);
        def.get_grabbed(2.0);
        let mut fighters = [att, def];
        let mut bursts = Vec::new();
        for _ in 0..20 {
            fighters[1].step(
                &avatar,
                &clips,
                &stage,
                Input {
                    move_x: 1.0,
                    attack: true,
                    ..Default::default()
                },
                STEP,
                true,
            );
            resolve_grabs(&mut fighters, &mut bursts, STEP);
        }
        assert!(fighters[1].grabbed_timer > 0.0);
        assert!((fighters[1].body.position.x - 0.85).abs() < 0.01);
    }

    #[test]
    fn every_kit_has_names_for_all_specials() {
        for kit in [Kit::Blade, Kit::Fox, Kit::Sentinel, Kit::Striker] {
            for kind in [
                MoveKind::SpecialN,
                MoveKind::SpecialS,
                MoveKind::SpecialU,
                MoveKind::SpecialD,
            ] {
                assert!(!kit.move_name(kind).is_empty());
            }
            assert!(kit.projectile().damage > 0.0);
        }
    }
}
