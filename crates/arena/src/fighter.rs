//! Fighter state machine, two-axis platform physics, moveset frame data,
//! bone-tracked capsules, dodge i-frames, and spring bone simulation.

use std::f32::consts::FRAC_PI_2;

use glam::{Mat4, Quat, Vec2, Vec3};
use motor_core::{Avatar, HumanBone, HumanoidClip, HumanoidPose, Rig, SpringSim, Transform};
use serde::{Deserialize, Serialize};

use crate::solid::SolidProfile;
use crate::specials::{Kit, ProjectileSpec, ThrowDir};
use crate::stage::StageGeometry;

pub const STEP: f32 = 1.0 / 60.0;
pub const HEIGHT: f32 = 1.65;
pub(crate) const GRAVITY: f32 = 28.0;
/// Horizontal drag per second on a launched fighter while still in hitstun.
pub(crate) const STUN_AIR_DRAG: f32 = 1.4;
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
/// After the shield drops it cannot be raised again for this long (~8f @ 60 Hz).
const SHIELD_DROP_LAG: f32 = 0.14;
/// Minimum hold before a release opens the Perfect Shield window (~1f @ 60 Hz).
const PARRY_MIN_HOLD: f32 = 1.0 / 60.0;
/// Ultimate Perfect Shield: release within ~5 frames before the hit connects.
const PARRY_WINDOW: f32 = 5.0 / 60.0;
/// Defender freeze on a successful Perfect Shield (near-zero so they can punish).
const PARRY_DEFENDER_HITLAG: f32 = 1.0 / 60.0;
/// A grounded jump whose button is no longer held when this time is up becomes a short hop.
const SHORT_HOP_WINDOW: f32 = 0.07;
/// Share of the rising speed a short hop keeps.
const SHORT_HOP_KEEP: f32 = 0.45;
/// Most a held direction can bend a launch (directional influence).
const DI_MAX_DEG: f32 = 18.0;
/// Position shift during hitlag when a direction is held (Automatic Smash DI).
const ASDI_RANGE: f32 = 0.28;
/// L-cancel multiplies aerial landing lag when dodge/shield is buffered on touchdown.
const L_CANCEL: f32 = 0.5;
/// Window after jab startup where grab (or special) cancels the jab.
const JAB_CANCEL: f32 = 0.14;
/// Bounce speed off a wall tech / wall jump.
const WALL_TECH_SPEED: f32 = 7.8;
const WALL_JUMP_SPEED: f32 = 8.4;
/// Crouch-cancel: grounded + down multiplies knockback and shortens hitstun.
const CROUCH_KB: f32 = 0.55;
const CROUCH_STUN: f32 = 0.62;
/// SpecialN startup window where a reverse stick input B-reverses the shot.
const B_REVERSE_WINDOW: f32 = 0.12;
/// Max hits in a grounded mash-A string (punch → hook → kick → upper → finisher).
const JAB_COMBO_MAX: u8 = 5;
/// Linked mash hits skip this fraction of startup so the string doesn't rewind to windup.
const JAB_LINK_IN: f32 = 0.55;
/// Soft pose blend window after a mash-Q link (seconds).
const JAB_LINK_BLEND: f32 = 0.11;
/// How many past connecting moves are remembered for stale-move negation.
const STALE_WINDOW: usize = 9;
/// Extra grounded accel when reversing at run speed (dash dance).
const DASH_DANCE_RESPONSE: f32 = 48.0;
/// Button mashes needed to shave one full second off a grab.
const GRAB_MASH_PER_SEC: f32 = 10.0;
/// Grounded crouch before the jump leaves the ground (~3 frames at 60 Hz).
const JUMP_SQUAT: f32 = 0.05;
/// Horizontal speed while holding crouch (fraction of walk).
const CROUCH_MOVE_SCALE: f32 = 0.38;
/// Min ground speed (or Run state) to start a Fortnite-style slide.
const SLIDE_MIN_SPEED: f32 = 2.4;
/// Horizontal burst when the slide starts.
const SLIDE_SPEED: f32 = 12.0;
/// Seed drop below the lip before hand-bone snap (Mixamo hang reaches overhead).
const LEDGE_HANG_DROP: f32 = 1.55;
/// Seed horizontal offset outside the collision tip (snap pulls hands onto the lip).
const LEDGE_HANG_INSET: f32 = 0.08;
/// Ultimate-style grab box around each lip (metres).
const LEDGE_GRAB_X: f32 = 1.05;
const LEDGE_GRAB_BELOW: f32 = 1.85;
const LEDGE_GRAB_ABOVE: f32 = 0.55;
/// Rising recoveries can still sweetspot the ledge.
const LEDGE_GRAB_VY_MAX: f32 = 7.5;
/// Brief Mixamo "Jumping To Hanging" catch before idle hang.
const LEDGE_GRAB_CATCH: f32 = 0.28;
/// Pull-up window — hands stay on the lip, then the body plants onto the deck.
const LEDGE_CLIMB_DUR: f32 = 1.05;
/// Fraction of the climb while hands stay glued to the stage lip.
const LEDGE_CLIMB_HAND_LOCK: f32 = 0.55;
/// Passive drain while the shield is held (percent of max per second).
const SHIELD_HOLD_DRAIN: f32 = 9.0;
/// Downward launch speed when starting an aerial dive (S+Ctrl).
const DIVE_SPEED: f32 = 14.5;
/// Grace window after walking off a ledge where a grounded jump still counts.
const COYOTE_TIME: f32 = 0.09;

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
            walk_speed: 2.05,
            run_speed: 6.8,
            jump_speed: 9.6,
            air_accel: 8.2,
            power: 1.0,
            accent: [0.35, 0.85, 1.0],
            kit: Kit::Blade,
        }
    }
}

/// A launch after directional influence: holding `stick` across the launch turns it by up
/// to `DI_MAX_DEG` toward the stick and keeps its speed. Holding along it does nothing.
pub fn di_bend(launch: Vec3, stick: Vec2) -> Vec3 {
    let stick = Vec2::new(stick.x.clamp(-1.0, 1.0), stick.y.clamp(-1.0, 1.0)).clamp_length_max(1.0);
    let flat = launch.truncate();
    let speed = flat.length();
    if stick.length_squared() < 0.04 || speed < 1.0 {
        return launch;
    }
    // `perp_dot` is the sine of the angle from the launch to the stick: positive turns
    // the launch counter-clockwise.
    let turn = (flat / speed).perp_dot(stick) * DI_MAX_DEG.to_radians();
    Vec2::from_angle(turn).rotate(flat).extend(launch.z)
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Input {
    pub move_x: f32,
    pub up: bool,
    pub jump: bool,
    /// Held jump button. Releasing it right after a grounded jump makes a short hop.
    pub jump_held: bool,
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
    /// Hold to sprint (Shift). WASD alone walks; Shift+WASD runs.
    pub sprint: bool,
    /// Just-pressed slide / aerial dive (Control). Grounded sprint → slide; air+down → dive.
    pub slide: bool,
}

impl Input {
    /// Drops the just-pressed buttons and keeps the held ones and the directions.
    pub fn clear_edges(&mut self) {
        self.jump = false;
        self.attack = false;
        self.dodge = false;
        self.grab = false;
        self.special = false;
        self.slide = false;
    }
}

/// Just-pressed buttons waiting for the next simulation step.
///
/// The simulation runs at a fixed 60 Hz while input is read once per rendered frame. On a
/// faster display most frames run no step, so a press read on one of them has to be kept
/// until a step consumes it.
#[derive(Clone, Copy, Debug, Default)]
pub struct EdgeLatch {
    jump: bool,
    attack: bool,
    dodge: bool,
    grab: bool,
    special: bool,
    slide: bool,
}

impl EdgeLatch {
    /// Adds this frame's presses to the latch and returns the input with every pending press.
    pub fn merge(&mut self, mut input: Input) -> Input {
        self.jump |= input.jump;
        self.attack |= input.attack;
        self.dodge |= input.dodge;
        self.grab |= input.grab;
        self.special |= input.special;
        self.slide |= input.slide;
        input.jump = self.jump;
        input.attack = self.attack;
        input.dodge = self.dodge;
        input.grab = self.grab;
        input.special = self.special;
        input.slide = self.slide;
        input
    }

    /// Forgets the pending presses once a simulation step has seen them.
    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

/// What a shield did with a hit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShieldOutcome {
    /// The shield took the hit and lost durability.
    Blocked,
    /// The shield shattered and its owner is stunned.
    Broke,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveKind {
    Jab,
    Smash,
    /// Soft forward tilt (between jab and smash).
    FTilt,
    UpTilt,
    /// Charged up smash (shares up-tilt clip, stronger data).
    UpSmash,
    DownSweep,
    /// Charged down smash (shares down-sweep clip, stronger data).
    DownSmash,
    Nair,
    Fair,
    Bair,
    Uair,
    Dair,
    /// Fortnite-style grounded slide (run + Ctrl).
    Slide,
    /// Smash-style aerial dive (S + Ctrl) that spikes and pops ledge hangers.
    Dive,
    Grab,
    SpecialN,
    SpecialS,
    SpecialU,
    SpecialD,
}

/// Which smash is being charged (stick / hold intent).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SmashDir {
    Forward,
    Up,
    Down,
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
    /// Landing lag when this attack touches the ground while airborne. `None` for grounded
    /// moves that should keep swinging through the landing.
    pub fn aerial_landing_lag(self) -> Option<f32> {
        match self {
            MoveKind::Nair => Some(0.18),
            MoveKind::Fair => Some(0.20),
            MoveKind::Bair => Some(0.22),
            MoveKind::Uair => Some(0.20),
            MoveKind::Dair => Some(0.26),
            // Soft landings after a dive feel like a Fortnite/Smash stomp recovery.
            MoveKind::Dive => Some(0.20),
            MoveKind::SpecialN => Some(0.16),
            MoveKind::SpecialS => Some(0.22),
            MoveKind::SpecialU => Some(0.28),
            MoveKind::SpecialD => Some(0.20),
            _ => None,
        }
    }

    /// Pre-hitbox startup or post-active endlag of an aerial lands with no lag (autocancel).
    pub fn aerial_autocancels(self, timer: f32) -> bool {
        let Some(_) = self.aerial_landing_lag() else {
            return false;
        };
        let data = self.data();
        timer < data.startup || timer >= data.startup + data.active
    }

    /// Move stats. `dash` selects the quicker dash-attack profile for Smash.
    pub fn data(self) -> MoveData {
        self.data_ex(false)
    }

    pub fn data_ex(self, dash: bool) -> MoveData {
        if dash && self == MoveKind::Smash {
            // Timed to Capoeira Forward Kick (dash_atk): active covers the kick peak.
            return MoveData {
                startup: 0.18,
                active: 0.22,
                duration: 0.58,
                damage: 12.0,
                base_kb: 6.8,
                kb_scale: 0.09,
                angle_deg: 40.0,
                hitlag: 0.10,
            };
        }
        match self {
            // Full Cross Punch clip, sped ~1.8× so the swing finishes without feeling slow.
            MoveKind::Jab => MoveData {
                startup: 0.20,
                active: 0.22,
                duration: 0.60,
                damage: 6.5,
                base_kb: 4.5,
                kb_scale: 0.048,
                angle_deg: 34.0,
                hitlag: 0.07,
            },
            // Smash matches trimmed roundhouse; active sits on the kick peak.
            MoveKind::Smash => MoveData {
                startup: 0.20,
                active: 0.20,
                duration: 0.62,
                damage: 17.5,
                base_kb: 8.5,
                kb_scale: 0.125,
                angle_deg: 36.0,
                hitlag: 0.15,
            },
            MoveKind::FTilt => MoveData {
                startup: 0.14,
                active: 0.20,
                duration: 0.52,
                damage: 9.5,
                base_kb: 5.8,
                kb_scale: 0.07,
                angle_deg: 38.0,
                hitlag: 0.08,
            },
            MoveKind::UpTilt => MoveData {
                startup: 0.16,
                active: 0.22,
                duration: 0.55,
                damage: 10.5,
                base_kb: 6.8,
                kb_scale: 0.085,
                angle_deg: 78.0,
                hitlag: 0.09,
            },
            MoveKind::UpSmash => MoveData {
                startup: 0.18,
                active: 0.20,
                duration: 0.64,
                damage: 16.5,
                base_kb: 8.2,
                kb_scale: 0.12,
                angle_deg: 88.0,
                hitlag: 0.14,
            },
            MoveKind::DownSweep => MoveData {
                startup: 0.18,
                active: 0.22,
                duration: 0.58,
                damage: 11.0,
                base_kb: 6.2,
                kb_scale: 0.078,
                angle_deg: 52.0,
                hitlag: 0.09,
            },
            MoveKind::DownSmash => MoveData {
                startup: 0.18,
                active: 0.24,
                duration: 0.66,
                damage: 15.5,
                base_kb: 7.6,
                kb_scale: 0.11,
                angle_deg: 32.0,
                hitlag: 0.13,
            },
            MoveKind::Nair => MoveData {
                startup: 0.12,
                active: 0.22,
                duration: 0.55,
                damage: 11.5,
                base_kb: 6.0,
                kb_scale: 0.088,
                angle_deg: 46.0,
                hitlag: 0.10,
            },
            MoveKind::Fair => MoveData {
                startup: 0.14,
                active: 0.20,
                duration: 0.54,
                damage: 13.0,
                base_kb: 6.8,
                kb_scale: 0.1,
                angle_deg: 40.0,
                hitlag: 0.11,
            },
            MoveKind::Bair => MoveData {
                startup: 0.12,
                active: 0.18,
                duration: 0.50,
                damage: 13.5,
                base_kb: 7.2,
                kb_scale: 0.105,
                angle_deg: 148.0,
                hitlag: 0.12,
            },
            MoveKind::Uair => MoveData {
                startup: 0.14,
                active: 0.22,
                duration: 0.52,
                damage: 12.5,
                base_kb: 7.0,
                kb_scale: 0.095,
                angle_deg: 84.0,
                hitlag: 0.11,
            },
            MoveKind::Dair => MoveData {
                startup: 0.16,
                active: 0.20,
                duration: 0.55,
                damage: 14.5,
                base_kb: 7.4,
                kb_scale: 0.11,
                angle_deg: -74.0,
                hitlag: 0.14,
            },
            MoveKind::Slide => MoveData {
                startup: 0.04,
                active: 0.42,
                duration: 0.88,
                damage: 10.5,
                base_kb: 6.4,
                kb_scale: 0.08,
                angle_deg: 28.0,
                hitlag: 0.09,
            },
            MoveKind::Dive => MoveData {
                startup: 0.08,
                active: 0.34,
                duration: 0.62,
                damage: 15.5,
                base_kb: 8.0,
                kb_scale: 0.12,
                angle_deg: -82.0,
                hitlag: 0.15,
            },
            MoveKind::Grab => MoveData {
                startup: 0.08,
                active: 0.22,
                duration: 0.52,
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
                startup: 0.16,
                active: 0.24,
                duration: 0.58,
                damage: 11.0,
                base_kb: 7.5,
                kb_scale: 0.09,
                angle_deg: 34.0,
                hitlag: 0.10,
            },
            MoveKind::SpecialU => MoveData {
                startup: 0.08,
                active: 0.30,
                duration: 0.65,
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
    /// One-shot acceleration from a walk into a sprint.
    WalkToRun {
        timer: f32,
    },
    Run,
    Jump,
    DoubleJump,
    Fall,
    /// Hanging from a deck / island lip (`inward` points onto the stage).
    LedgeHang {
        edge_x: f32,
        inward: f32,
        top: f32,
    },
    /// Climbing up from a ledge hang into a standing plant.
    LedgeClimb {
        timer: f32,
        edge_x: f32,
        inward: f32,
        top: f32,
    },
    Land {
        timer: f32,
    },
    ChargeSmash {
        timer: f32,
        dir: SmashDir,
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
    pub walk_to_run: HumanoidClip,
    pub run: HumanoidClip,
    pub jump: HumanoidClip,
    pub double_jump: HumanoidClip,
    pub fall: HumanoidClip,
    pub land: HumanoidClip,
    pub crouch: HumanoidClip,
    pub jab: HumanoidClip,
    pub jab2: HumanoidClip,
    pub smash: HumanoidClip,
    pub ftilt: HumanoidClip,
    pub nair: HumanoidClip,
    pub fair: HumanoidClip,
    pub bair: HumanoidClip,
    pub up_atk: HumanoidClip,
    pub down_atk: HumanoidClip,
    pub dair: HumanoidClip,
    pub dodge: HumanoidClip,
    pub shield: HumanoidClip,
    pub grab: HumanoidClip,
    pub throw: HumanoidClip,
    pub crouch_walk: HumanoidClip,
    pub special_n: HumanoidClip,
    pub special_u: HumanoidClip,
    pub dash_atk: HumanoidClip,
    pub slide: HumanoidClip,
    /// Mixamo Jumping To Hanging — catch onto the lip.
    pub ledge_grab: HumanoidClip,
    /// Mixamo Hanging Idle — hand on the stage lip.
    pub ledge_hang: HumanoidClip,
    /// Mixamo Freehang Climb — pull up onto the deck.
    pub ledge_climb: HumanoidClip,
    pub dive: HumanoidClip,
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
    /// Direction of travel when a solid wall stopped the fighter this step (sign of vx).
    pub wall_contact: Option<f32>,
    /// Brief window after a wall hit where a wall jump / wall tech still counts.
    wall_cling: f32,
    /// One wall jump per airtime on rock stages.
    wall_jumps: u8,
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
    /// Seconds the shield has been up.
    shield_age: f32,
    /// Seconds until the shield can be raised again after dropping it.
    shield_lock: f32,
    /// Seconds left in which a hit is parried, opened by releasing the shield.
    parry_window: f32,
    /// Seconds left to decide whether a grounded jump is a short hop.
    short_hop_timer: f32,
    /// Grounded crouch before takeoff; >0 means the jump has not left yet.
    jumpsquat: f32,
    /// Seconds left to still allow a grounded jump after leaving the floor.
    coyote: f32,
    /// Set by a hit; the direction held when its hitlag ends bends the launch.
    di_pending: bool,
    fast_fall_sparked: bool,
    /// Holding down on the ground: crouch-cancels incoming hits.
    crouching: bool,
    /// Landing lag after a tumble without a tech: attack becomes a getup jab.
    pub getup_land: bool,
    /// 1..=3 while chaining grounded jabs; 0 when idle.
    pub jab_chain: u8,
    /// Recent moves that connected, used to soften repeated spam.
    move_history: [Option<MoveKind>; STALE_WINDOW],
    move_hist_i: usize,
    /// Running tap-A: a quicker, weaker smash (dash attack).
    pub is_dash_attack: bool,
    pub sfx_waveland: bool,
    /// Seconds shaved off the grab this frame by mashing (applied to the grabber too).
    pub mash_cut: f32,
    /// The up special can be used once per airtime.
    special_up_used: bool,
    pummel_cd: f32,
    /// Seconds left holding an opponent (grabber side).
    pub holding_timer: f32,
    /// Seconds left being held (victim side).
    pub grabbed_timer: f32,
    /// World pin for the clinched victim (midpoint of grabber hands, pulled to chest).
    pub clinch_anchor: Vec3,
    pub grab_throw: Option<ThrowDir>,
    pub grab_pummel: bool,
    /// Brief visual pulse on the grabber's arm after a pummel.
    pummel_anim: f32,
    /// Seconds left playing the throw slam clip after releasing a grab.
    pub throw_anim: f32,
    /// Direction of the throw currently animating (picks clip: slam / up / down / back).
    pub throw_dir: Option<ThrowDir>,
    /// Projectile to launch this step; consumed by the match loop.
    pub pending_projectile: Option<ProjectileSpec>,
    /// Name of the special that just started, for the HUD popup.
    pub sfx_special: Option<&'static str>,
    /// Set when a grab connects; the game loop consumes it to play the sound.
    pub sfx_grab: bool,
    pub sfx_throw: bool,
    /// Set when the shield stops a projectile this frame.
    pub sfx_shield: Option<ShieldOutcome>,
    /// Seconds until the next puff of running dust.
    run_dust_cd: f32,
    /// Frame counter for ambient effects.
    pub fx_tick: u32,
    /// Last opponent who landed a damaging hit (for KO credit). Cleared on respawn.
    pub last_hit_by: Option<usize>,

    anim_time: f32,
    /// Soft blend leftover after a mash-Q combo link (avoids snapping to clip frame 0).
    jab_anim_blend: f32,
    next_swing_id: u32,
    last_hit_swing: u32,
    pub last_evaded_swing: u32,
    posed: bool,
    rig: Rig,
    springs: SpringSim,
    scale: f32,
    lift: f32,
    /// Rest-pose distance from the lowest foot/toe bone to the mesh sole (world Y).
    sole_clearance: f32,
    /// Extra root sink applied while grounded so soles meet the stage.
    foot_plant: f32,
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
        let lift = -avatar.bounds_min.y * scale;
        let springs = SpringSim::new(&avatar.skeleton, &avatar.springs);
        let sole_clearance = Self::measure_sole_clearance(avatar, &rig, scale, lift);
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
            wall_contact: None,
            wall_cling: 0.0,
            wall_jumps: 1,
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
            shield_age: 0.0,
            shield_lock: 0.0,
            parry_window: 0.0,
            short_hop_timer: 0.0,
            jumpsquat: 0.0,
            coyote: 0.0,
            di_pending: false,
            fast_fall_sparked: false,
            crouching: false,
            getup_land: false,
            jab_chain: 0,
            move_history: [None; STALE_WINDOW],
            move_hist_i: 0,
            is_dash_attack: false,
            sfx_waveland: false,
            mash_cut: 0.0,
            special_up_used: false,
            pummel_cd: 0.0,
            holding_timer: 0.0,
            grabbed_timer: 0.0,
            clinch_anchor: Vec3::ZERO,
            grab_throw: None,
            grab_pummel: false,
            pummel_anim: 0.0,
            throw_anim: 0.0,
            throw_dir: None,
            pending_projectile: None,
            sfx_special: None,
            sfx_grab: false,
            sfx_throw: false,
            sfx_shield: None,
            run_dust_cd: 0.0,
            fx_tick: 0,
            last_hit_by: None,
            anim_time: 0.0,
            jab_anim_blend: 0.0,
            next_swing_id: 1,
            last_hit_swing: 0,
            last_evaded_swing: 0,
            posed: false,
            rig,
            springs,
            scale,
            lift,
            sole_clearance,
            foot_plant: 0.0,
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

    /// Lowest foot/toe bone Y in the rest pose after scale+lift — the sole sits at 0.
    fn measure_sole_clearance(avatar: &Avatar, rig: &Rig, scale: f32, lift: f32) -> f32 {
        let mut locals = Vec::new();
        let mut world = Vec::new();
        rig.apply(&avatar.skeleton, &HumanoidPose::rest(), &mut locals);
        let root = Mat4::from_translation(Vec3::Y * lift)
            * Mat4::from_scale(Vec3::splat(scale))
            * rig.facing_fix();
        avatar.skeleton.world_matrices(&locals, root, &mut world);
        Self::lowest_support_y_from(avatar, &world).unwrap_or(0.02)
    }

    fn lowest_support_y_from(avatar: &Avatar, world: &[Mat4]) -> Option<f32> {
        let mut min_y = f32::INFINITY;
        let mut found = false;
        for bone in [
            HumanBone::LeftFoot,
            HumanBone::RightFoot,
            HumanBone::LeftToes,
            HumanBone::RightToes,
        ] {
            if let Some(node) = avatar.humanoid[bone.index()] {
                if let Some(m) = world.get(node) {
                    min_y = min_y.min(m.w_axis.truncate().y);
                    found = true;
                }
            }
        }
        found.then_some(min_y)
    }

    fn wants_foot_plant(&self) -> bool {
        if !self.body.grounded {
            return false;
        }
        self.crouching
            || self.shielding
            || self.holding_timer > 0.0
            || self.grabbed_timer > 0.0
            || matches!(
                self.action,
                Action::Idle
                    | Action::Walk
                    | Action::WalkToRun { .. }
                    | Action::Run
                    | Action::Land { .. }
                    | Action::RespawnWait { .. }
            )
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
        self.last_hit_by = None;
        self.ledge_cooldown = 0.0;
        self.wall_contact = None;
        self.wall_cling = 0.0;
        self.wall_jumps = 1;
        self.crouching = false;
        self.getup_land = false;
        self.jab_chain = 0;
        self.move_history = [None; STALE_WINDOW];
        self.move_hist_i = 0;
        self.is_dash_attack = false;
        self.sfx_waveland = false;
        self.mash_cut = 0.0;
        self.jumpsquat = 0.0;
        self.coyote = 0.0;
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
        self.shield_age = 0.0;
        self.shield_lock = 0.0;
        self.parry_window = 0.0;
        self.short_hop_timer = 0.0;
        self.di_pending = false;
        self.fast_fall_sparked = false;
        self.special_up_used = false;
        self.pummel_cd = 0.0;
        self.holding_timer = 0.0;
        self.grabbed_timer = 0.0;
        self.clinch_anchor = Vec3::ZERO;
        self.grab_throw = None;
        self.grab_pummel = false;
        self.pummel_anim = 0.0;
        self.throw_anim = 0.0;
        self.throw_dir = None;
        self.pending_projectile = None;
        self.sfx_special = None;
        self.sfx_grab = false;
        self.sfx_throw = false;
        self.sfx_shield = None;
        self.run_dust_cd = 0.0;
        self.anim_time = 0.0;
        self.jab_anim_blend = 0.0;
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
            Action::ChargeSmash { timer, .. } => (timer / SMASH_CHARGE_MAX).clamp(0.0, 1.0),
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
        self.sfx_waveland = false;
        self.mash_cut = 0.0;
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
            // A grounded press without direction/down is a shield tap, not a buffered roll.
            let shield_tap = self.body.grounded && input.move_x.abs() < 0.25 && !input.down;
            if input.dodge && !shield_tap {
                self.buf_dodge = INPUT_BUFFER;
            }
            if input.attack {
                // During a mash-Q string, keep the next hit queued through the first
                // punch's longer link lock (otherwise 7f buffer expires mid-swing).
                let jab_queue = matches!(
                    self.action,
                    Action::Attack {
                        kind: MoveKind::Jab,
                        ..
                    }
                ) && self.jab_chain > 0
                    && self.jab_chain < JAB_COMBO_MAX;
                self.buf_attack = if jab_queue {
                    MoveKind::Jab.data().duration
                } else {
                    INPUT_BUFFER
                };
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
            if self.hitlag <= 0.0 && std::mem::take(&mut self.di_pending) && allow_control {
                self.apply_asdi(input);
                self.apply_di(input);
            }
            self.update_world(avatar, 0.0);
            return;
        }
        self.di_pending = false;

        if let Action::RespawnWait { mut timer } = self.action {
            timer -= dt;
            if timer <= 0.0 {
                self.body.position = Vec3::new(0.0, 5.2, 0.0);
                self.body.velocity = Vec3::new(0.0, -2.0, 0.0);
                self.body.grounded = false;
                self.body.on_platform = false;
                self.body.air_jumps = 1;
                self.wall_jumps = 1;
                self.special_up_used = false;
                self.body.air_dodges = 1;
                self.percent = self.respawn_percent;
                self.attack_charge = 0.0;
                self.fast_fall_sparked = false;
                self.short_hop_timer = 0.0;
                self.parry_window = 0.0;
                self.last_hit_by = None;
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
                self.pummel_anim = 0.18;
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
            // Mash attack/jump/special/dodge to escape the grab sooner.
            let mash = (ctrl.attack as u8
                + ctrl.jump as u8
                + ctrl.special as u8
                + ctrl.dodge as u8
                + ctrl.grab as u8) as f32;
            if mash > 0.0 {
                let cut = mash / GRAB_MASH_PER_SEC;
                self.grabbed_timer = (self.grabbed_timer - cut).max(0.0);
                self.mash_cut = cut;
            }
            ctrl = Input::default();
            // Stay Idle so animate can show the clinch-victim overlay (not hitstun flinch).
            self.action = Action::Idle;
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
            // Stick to the rock profile every frame so bumps/dips are followed exactly.
            // A drop steeper than a step becomes a walk-off instead of a teleport.
            if let Some(t) = solid.top_at(pos.x) {
                let dy = t - pos.y;
                if dy.abs() <= SOLID_STEP_UP {
                    pos.y = t;
                } else if dy < -SOLID_STEP_UP {
                    self.body.grounded = false;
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
        self.wall_cling = (self.wall_cling - dt).max(0.0);
        if self.wall_cling <= 0.0 {
            self.wall_contact = None;
        }

        let in_stun = matches!(self.action, Action::Hitstun { .. } | Action::Tumble { .. });
        let in_dodge = matches!(self.action, Action::Dodge { .. });
        let in_land = matches!(self.action, Action::Land { .. });

        // Update timers on timed states.
        match self.action {
            Action::Land { mut timer } => {
                timer -= dt;
                if timer <= 0.0 {
                    self.getup_land = false;
                    self.action = Action::Idle;
                } else {
                    self.action = Action::Land { timer };
                }
            }
            Action::ChargeSmash {
                timer,
                dir: smash_dir,
            } => {
                let next_t = timer + dt;
                // Smash Ultimate / Melee habit: drop charge straight into a shield or roll.
                if input.shield || input.dodge || self.buf_dodge > 0.0 {
                    self.attack_charge = 0.0;
                    self.action = Action::Idle;
                    self.anim_time = 0.0;
                } else if input.attack_held && next_t < SMASH_CHARGE_MAX {
                    if smash_dir == SmashDir::Forward && input.move_x.abs() > 0.45 {
                        self.body.face_right = input.move_x > 0.0;
                    }
                    self.action = Action::ChargeSmash {
                        timer: next_t,
                        dir: smash_dir,
                    };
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
                    let kind = match smash_dir {
                        SmashDir::Forward => MoveKind::Smash,
                        SmashDir::Up => MoveKind::UpSmash,
                        SmashDir::Down => MoveKind::DownSmash,
                    };
                    let face = if self.body.face_right { 1.0 } else { -1.0 };
                    match smash_dir {
                        SmashDir::Forward => {
                            self.body.velocity.x = face * (5.8 + charge * 2.2);
                        }
                        SmashDir::Up | SmashDir::Down => {
                            self.body.velocity.x = face * (1.2 + charge * 0.8);
                        }
                    }
                    self.burst_dust = Some((self.body.position, -face, 8 + (charge * 6.0) as u32));
                    if charge >= 0.45 {
                        self.burst_ring = Some(self.body.position + Vec3::Y * 0.7);
                    }
                    let swing_id = self.next_swing_id;
                    self.next_swing_id = self.next_swing_id.wrapping_add(1).max(1);
                    self.action = Action::Attack {
                        kind,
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
            Action::LedgeClimb {
                mut timer,
                edge_x,
                inward,
                top,
            } => {
                timer += dt;
                let t = (timer / LEDGE_CLIMB_DUR).clamp(0.0, 1.0);
                self.body.velocity = Vec3::ZERO;
                self.body.grounded = false;
                self.body.on_platform = false;
                self.body.face_right = inward > 0.0;
                // Hold under the lip while hands pull; then rise onto the deck.
                // (Hand snap in animate keeps palms on the edge during the lock phase.)
                let hang_x = edge_x + inward * (-LEDGE_HANG_INSET);
                let hang_y = top - LEDGE_HANG_DROP;
                let deck_x = edge_x + inward * 0.48;
                let deck_y = top + 0.05;
                if t < LEDGE_CLIMB_HAND_LOCK {
                    self.body.position.x = hang_x;
                    self.body.position.y = hang_y;
                } else {
                    let u = ((t - LEDGE_CLIMB_HAND_LOCK) / (1.0 - LEDGE_CLIMB_HAND_LOCK))
                        .clamp(0.0, 1.0);
                    let ease = u * u * (3.0 - 2.0 * u);
                    self.body.position.x = hang_x + (deck_x - hang_x) * ease;
                    self.body.position.y = hang_y + (deck_y - hang_y) * ease;
                }
                if timer >= LEDGE_CLIMB_DUR {
                    self.body.position.x = deck_x;
                    self.body.position.y = deck_y;
                    self.body.velocity = Vec3::new(inward * 2.8, 0.0, 0.0);
                    self.body.grounded = true;
                    self.body.air_jumps = 1;
                    self.wall_jumps = 1;
                    self.special_up_used = false;
                    self.body.air_dodges = 1;
                    self.invuln = self.invuln.max(0.22);
                    self.ledge_cooldown = 0.55;
                    self.action = Action::Idle;
                    self.anim_time = 0.0;
                    self.burst_dust = Some((Vec3::new(edge_x, top, 0.0), -inward, 6));
                } else {
                    self.action = Action::LedgeClimb {
                        timer,
                        edge_x,
                        inward,
                        top,
                    };
                }
            }
            Action::Attack {
                kind,
                mut timer,
                swing_id,
            } => {
                let prev_timer = timer;
                timer += dt;
                let data = kind.data_ex(self.is_dash_attack);
                let dir = if self.body.face_right { 1.0 } else { -1.0 };
                let mut slide_rewrote = false;
                match kind {
                    MoveKind::Slide => {
                        // Fortnite jump-cancel out of the slide after startup.
                        if (input.jump || self.buf_jump > 0.0)
                            && timer >= data.startup
                            && self.body.grounded
                        {
                            self.buf_jump = 0.0;
                            self.is_dash_attack = false;
                            self.jumpsquat = JUMP_SQUAT;
                            self.action = Action::Idle;
                            self.anim_time = 0.0;
                            self.burst_dust = Some((self.body.position, -dir, 7));
                            slide_rewrote = true;
                        } else if !self.body.grounded && timer >= data.startup + data.active {
                            // Walked off during the slide: keep momentum as a fall.
                            self.is_dash_attack = false;
                            self.body.velocity.x *= 0.88;
                            self.action = Action::Fall;
                            self.anim_time = 0.0;
                            slide_rewrote = true;
                        } else {
                            // Keep the slide surfing forward while active, then bleed speed.
                            let keep = if timer < data.startup + data.active {
                                0.96
                            } else {
                                0.68
                            };
                            self.body.velocity.x = dir * SLIDE_SPEED * keep
                                + self.body.velocity.x * (1.0 - keep) * 0.10;
                            if !self.body.grounded {
                                self.body.velocity.x *= 0.96;
                            }
                            if self.fx_tick.is_multiple_of(3) {
                                self.burst_dust = Some((self.body.position, -dir, 5));
                            }
                        }
                    }
                    MoveKind::Dive => {
                        // Commit downward like a Smash meteor / Ultimate stomp.
                        self.body.velocity.y = self.body.velocity.y.min(-DIVE_SPEED);
                        self.body.velocity.x *= 0.92;
                        if self.fx_tick.is_multiple_of(4) {
                            self.burst_dust = Some((self.body.position + Vec3::Y * 0.3, 0.0, 4));
                        }
                    }
                    MoveKind::SpecialN => {
                        // B-reverse: flip facing during startup and kick a little that way.
                        if timer < B_REVERSE_WINDOW && !self.body.grounded {
                            let stick = input.move_x;
                            if stick.abs() > 0.45 && (stick > 0.0) != self.body.face_right {
                                self.body.face_right = stick > 0.0;
                                self.body.velocity.x = stick.signum() * 4.2;
                            }
                        }
                        let dir = if self.body.face_right { 1.0 } else { -1.0 };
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
                if !slide_rewrote {
                    if timer >= data.duration {
                        if kind == MoveKind::Jab {
                            self.jab_chain = 0;
                        }
                        self.is_dash_attack = false;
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

        // Recomputed after timed-state updates so a charge cancelled into Idle can shield
        // on the same frame.
        let in_charge = matches!(self.action, Action::ChargeSmash { .. });
        let in_attack = matches!(
            self.action,
            Action::Attack { .. } | Action::ChargeSmash { .. }
        );
        let in_ledge = matches!(
            self.action,
            Action::LedgeHang { .. } | Action::LedgeClimb { .. }
        );
        // Ledge hang: freeze on the lip; jump/up climbs, down drops.
        if let Action::LedgeHang {
            edge_x,
            inward,
            top,
        } = self.action
        {
            self.body.velocity = Vec3::ZERO;
            self.body.grounded = false;
            self.body.on_platform = false;
            // Do not re-seed x/y every frame — `animate` snaps hands onto the collision lip
            // and that pose must stick for both visuals and hurtboxes.
            self.body.face_right = inward > 0.0;
            if input.down {
                self.ledge_cooldown = 0.85;
                self.action = Action::Fall;
                self.anim_time = 0.0;
                self.body.velocity = Vec3::new(-inward * 1.2, -2.5, 0.0);
            } else if input.attack || self.buf_attack > 0.0 {
                // Ledge getup attack: climb onto the lip with a jab hitbox.
                self.buf_attack = 0.0;
                self.body.position.x = edge_x + inward * 0.35;
                self.body.position.y = top + 0.05;
                self.body.grounded = true;
                self.body.velocity = Vec3::new(inward * 3.2, 0.0, 0.0);
                self.body.face_right = inward > 0.0;
                self.invuln = self.invuln.max(0.28);
                self.ledge_cooldown = 0.55;
                self.body.air_jumps = 1;
                self.wall_jumps = 1;
                self.special_up_used = false;
                self.body.air_dodges = 1;
                let swing_id = self.alloc_swing_id();
                self.action = Action::Attack {
                    kind: MoveKind::Jab,
                    timer: 0.0,
                    swing_id,
                };
                self.jab_chain = 1;
                self.anim_time = 0.0;
                self.sfx_swing = Some(true);
                self.sfx_ledge = true;
                self.burst_dust = Some((Vec3::new(edge_x, top, 0.0), -inward, 8));
            } else if input.shield || input.dodge || self.buf_dodge > 0.0 {
                // Ledge roll: invulnerable roll onto the deck.
                self.buf_dodge = 0.0;
                self.body.position.x = edge_x + inward * 0.45;
                self.body.position.y = top + 0.05;
                self.body.grounded = true;
                self.body.face_right = inward > 0.0;
                self.body.velocity = Vec3::new(inward * 8.2, 0.0, 0.0);
                self.invuln = self.invuln.max(0.32);
                self.ledge_cooldown = 0.6;
                self.body.air_jumps = 1;
                self.wall_jumps = 1;
                self.special_up_used = false;
                self.body.air_dodges = 1;
                self.action = Action::Dodge {
                    timer: 0.0,
                    air: false,
                };
                self.anim_time = 0.0;
                self.sfx_dodge = true;
                self.sfx_ledge = true;
                self.burst_dust = Some((Vec3::new(edge_x, top, 0.0), -inward, 9));
            } else if input.up {
                // W / stick-up: Mixamo climb onto the deck (must beat jump — W also sets jump).
                self.buf_jump = 0.0;
                self.invuln = self.invuln.max(LEDGE_CLIMB_DUR + 0.12);
                self.action = Action::LedgeClimb {
                    timer: 0.0,
                    edge_x,
                    inward,
                    top,
                };
                self.anim_time = 0.0;
                self.sfx_ledge = true;
                self.burst_dust = Some((Vec3::new(edge_x, top, 0.0), -inward, 5));
            } else if input.jump || self.buf_jump > 0.0 {
                // Touch JUMP / pure jump (no up): quick hop off the ledge.
                self.buf_jump = 0.0;
                self.body.position.x = edge_x + inward * 0.4;
                self.body.position.y = top + 0.08;
                self.body.grounded = false;
                self.body.on_platform = false;
                self.body.face_right = inward > 0.0;
                self.body.velocity = Vec3::new(inward * 4.5, 7.8, 0.0);
                self.invuln = self.invuln.max(0.22);
                self.ledge_cooldown = 0.5;
                self.body.air_jumps = 1;
                self.wall_jumps = 1;
                self.special_up_used = false;
                self.body.air_dodges = 1;
                self.action = Action::Jump;
                self.anim_time = 0.0;
                self.sfx_ledge = true;
                self.burst_dust = Some((Vec3::new(edge_x, top, 0.0), -inward, 7));
            }
        }
        let jab_cancel = matches!(
            self.action,
            Action::Attack {
                kind: MoveKind::Jab,
                timer,
                ..
            } if timer < JAB_CANCEL
        );
        // Jab cancel keeps the jab locked for movement, but grab/special may interrupt it.
        let can_act = !in_stun
            && !in_attack
            && !in_dodge
            && !in_land
            && !in_charge
            && !in_ledge
            && self.jumpsquat <= 0.0;
        let can_jab_cancel = jab_cancel && !in_stun && !in_dodge && !in_land;
        let wish_raw = input.move_x.clamp(-1.0, 1.0);
        let was_shielding = self.shielding;
        let flick = wish_raw != 0.0 && self.shield_wish_prev == 0.0;
        self.shield_wish_prev = wish_raw;
        self.shield_lock = (self.shield_lock - dt).max(0.0);
        self.parry_window = (self.parry_window - dt).max(0.0);
        let mut shield_ok = self.body.grounded
            && !self.shield_broken
            && self.shield_hp > 0.0
            && self.shield_lock <= 0.0
            && input.shield
            && !in_stun
            && !in_attack
            && !in_dodge
            && !in_land
            && !in_charge;
        // Direction or down with dodge is a roll/spot; a plain hold stays a shield.
        if input.dodge && (!self.body.grounded || wish_raw.abs() > 0.25 || input.down) {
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
        let sliding = matches!(
            self.action,
            Action::Attack {
                kind: MoveKind::Slide,
                ..
            }
        );
        self.crouching = sliding
            || (self.body.grounded
                && input.down
                && !shield_ok
                && !in_stun
                && !in_attack
                && !in_dodge
                && !in_land
                && !in_charge);
        if shield_ok {
            // Raising the bubble again cancels a Perfect Shield attempt.
            self.parry_window = 0.0;
            self.shield_age = if was_shielding {
                self.shield_age + dt
            } else {
                0.0
            };
        } else if was_shielding {
            self.shield_lock = SHIELD_DROP_LAG;
            // Ultimate: release L/R in the last ~5 frames before impact → Perfect Shield.
            if !input.shield && self.shield_age >= PARRY_MIN_HOLD {
                self.parry_window = PARRY_WINDOW;
            }
        }
        // `shield_pulse` is a hit-flash timer (set by absorb_shield_hit), not a idle ring spam.
        if self.shield_pulse > 0.0 {
            self.shield_pulse = (self.shield_pulse - dt).max(0.0);
        }
        if shield_ok {
            // Passive hold drain so camping isn't free (Smash-style).
            self.shield_hp = (self.shield_hp - SHIELD_HOLD_DRAIN * dt).max(0.0);
            if self.shield_hp <= 0.0 {
                let away = if self.body.face_right { -1.0 } else { 1.0 };
                self.shield_broken = true;
                self.shielding = false;
                self.body.velocity = Vec3::new(away * 4.5, 5.5, 0.0);
                self.body.grounded = false;
                self.body.on_platform = false;
                self.action = Action::Hitstun { timer: 0.85 };
                self.anim_time = 0.0;
                self.burst_ring = Some(self.body.position + Vec3::Y * 0.9);
                self.sfx_shield = Some(ShieldOutcome::Broke);
            }
        } else {
            self.shield_hp = (self.shield_hp + SHIELD_REGEN * dt).min(SHIELD_MAX);
            if self.shield_broken && self.shield_hp >= SHIELD_RECOVER {
                self.shield_broken = false;
            }
        }
        let roll_press = input.dodge && (!self.body.grounded || wish_raw.abs() > 0.25);
        // Down without a horizontal stick: spot dodge. Plain E/LB hold stays shield.
        let spot_press = input.dodge && self.body.grounded && wish_raw.abs() <= 0.25 && input.down;
        let want_dodge = roll_press || spot_press || roll_from_shield || self.buf_dodge > 0.0;
        // Sustained A + direction arms smash charge without a fresh press frame.
        let hold_smash_intent =
            input.attack_held && !input.attack && (input.up || input.down || wish_raw.abs() > 0.35);
        let want_attack =
            (input.attack || self.buf_attack > 0.0 || hold_smash_intent) && !shield_ok;
        let want_jump = input.jump || self.buf_jump > 0.0;
        let want_special = input.special || self.buf_special > 0.0;
        let want_grab = (input.grab || self.buf_grab > 0.0) && self.body.grounded;

        // Getup options out of a tumble landing: attack = invulnerable jab, dodge = roll.
        if self.getup_land
            && matches!(self.action, Action::Land { .. })
            && (want_attack || want_dodge || wish.abs() > 0.35)
        {
            self.getup_land = false;
            self.buf_attack = 0.0;
            self.buf_dodge = 0.0;
            self.invuln = self.invuln.max(0.18);
            if want_dodge || wish.abs() > 0.35 {
                let dir_x = if wish.abs() > 0.15 {
                    wish.signum()
                } else if self.body.face_right {
                    -1.0
                } else {
                    1.0
                };
                self.body.velocity.x = dir_x * 7.0;
                self.action = Action::Dodge {
                    timer: 0.0,
                    air: false,
                };
                self.anim_time = 0.0;
                self.burst_dust = Some((self.body.position, -dir_x, 8));
                self.sfx_dodge = true;
            } else {
                let dir = if self.body.face_right { 1.0 } else { -1.0 };
                self.body.velocity.x = dir * 2.2;
                let swing_id = self.alloc_swing_id();
                self.action = Action::Attack {
                    kind: MoveKind::Jab,
                    timer: 0.0,
                    swing_id,
                };
                self.anim_time = 0.0;
                self.sfx_swing = Some(false);
                self.burst_dust = Some((self.body.position, -dir, 7));
            }
        }

        if can_act && want_dodge {
            self.shielding = false;
        }
        // Initiate dodge: grounded spot (down/neutral) or roll (stick), air spot or directional.
        if can_act && want_dodge && (self.body.grounded || self.body.air_dodges > 0) {
            self.buf_dodge = 0.0;
            self.buf_attack = 0.0;
            self.buf_jump = 0.0;
            self.buf_special = 0.0;
            self.buf_grab = 0.0;
            self.short_hop_timer = 0.0;
            let air = !self.body.grounded;
            if air {
                self.body.air_dodges -= 1;
                if wish.abs() < 0.25 && !input.up && !input.down {
                    // Neutral air dodge: bleed speed and hang briefly.
                    self.body.velocity.x *= 0.25;
                    self.body.velocity.y = self.body.velocity.y.max(0.0) * 0.2 + 0.6;
                } else {
                    let dir_x = if wish != 0.0 {
                        wish.signum()
                    } else if self.body.face_right {
                        1.0
                    } else {
                        -1.0
                    };
                    self.body.velocity.x = dir_x * 6.5;
                    self.body.velocity.y = if input.up {
                        5.2
                    } else if input.down {
                        -4.5
                    } else {
                        1.4
                    };
                }
            } else if wish.abs() < 0.25 {
                // Spot dodge: stay put with the same iframes as a roll.
                self.body.velocity.x = 0.0;
                self.burst_dust = Some((self.body.position, 0.0, 6));
            } else {
                let dir_x = wish.signum();
                self.body.velocity.x = dir_x * 7.6;
                self.burst_dust = Some((self.body.position, -dir_x, 8));
            }
            self.action = Action::Dodge { timer: 0.0, air };
            self.anim_time = 0.0;
            self.sfx_dodge = true;
        } else if matches!(
            self.action,
            Action::Attack {
                kind: MoveKind::Jab,
                timer,
                ..
            } if Self::jab_combo_link_open(timer, self.jab_chain)
        ) && want_attack
            && self.body.grounded
            && self.jab_chain < JAB_COMBO_MAX
        {
            self.buf_attack = 0.0;
            self.jab_chain = self.jab_chain.saturating_add(1).min(JAB_COMBO_MAX);
            let dir = if self.body.face_right { 1.0 } else { -1.0 };
            // Later hits step in harder; the finisher lunges.
            let step = 1.15 + self.jab_chain as f32 * 0.65;
            self.body.velocity.x = dir * step;
            if self.jab_chain >= 4 {
                self.body.velocity.y = self.body.velocity.y.max(2.4);
            }
            let swing_id = self.alloc_swing_id();
            // Enter mid-windup so the next clip doesn't rewind to idle frame 0.
            let link_timer = MoveKind::Jab.data().startup * JAB_LINK_IN;
            self.action = Action::Attack {
                kind: MoveKind::Jab,
                timer: link_timer,
                swing_id,
            };
            self.jab_anim_blend = JAB_LINK_BLEND;
            self.sfx_swing = Some(self.jab_chain >= 3);
            self.burst_dust = Some((self.body.position, -dir, 4 + self.jab_chain as u32));
            if self.jab_chain >= JAB_COMBO_MAX {
                self.burst_ring = Some(self.body.position + Vec3::Y * 0.55);
            }
        } else if (can_act || (can_jab_cancel && (want_special || want_grab)))
            && (want_special || want_grab)
        {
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
                self.short_hop_timer = 0.0;
                let faced_right = self.body.face_right;
                if wish != 0.0 {
                    self.body.face_right = wish > 0.0;
                }
                self.attack_charge = 0.0;
                let dir = if self.body.face_right { 1.0 } else { -1.0 };
                let pivoted = kind == MoveKind::Grab && self.body.face_right != faced_right;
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
                    MoveKind::Grab => {
                        if pivoted {
                            // Pivot grab: flip and step into the opponent.
                            self.body.velocity.x = dir * 3.2;
                            self.burst_dust = Some((self.body.position, -dir, 9));
                        } else {
                            self.body.velocity.x *= 0.4;
                        }
                    }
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
        } else if can_act
            && input.slide
            && self.body.grounded
            && (matches!(
                self.action,
                Action::Run | Action::WalkToRun { .. } | Action::Walk
            ) || self.body.velocity.x.abs() >= SLIDE_MIN_SPEED
                || (input.sprint && wish.abs() > 0.15)
                || wish.abs() > 0.55 && self.body.velocity.x.abs() > 1.4)
        {
            // Fortnite derrape: Control while running / with forward momentum.
            let dir = if wish.abs() > 0.15 {
                wish.signum()
            } else if self.body.velocity.x.abs() > 0.2 {
                self.body.velocity.x.signum()
            } else if self.body.face_right {
                1.0
            } else {
                -1.0
            };
            self.body.face_right = dir > 0.0;
            self.body.velocity.x = dir * SLIDE_SPEED;
            self.body.velocity.y = 0.0;
            self.crouching = true;
            self.attack_charge = 0.0;
            self.jab_chain = 0;
            self.is_dash_attack = false;
            let swing_id = self.alloc_swing_id();
            self.action = Action::Attack {
                kind: MoveKind::Slide,
                timer: 0.0,
                swing_id,
            };
            self.anim_time = 0.0;
            self.sfx_swing = Some(true);
            self.burst_dust = Some((self.body.position, -dir, 10));
            self.burst_ring = Some(self.body.position + Vec3::Y * 0.35);
        } else if can_act && input.slide && !self.body.grounded && input.down {
            // Aerial dive (S + Control): Spike / stomp that pops ledge hangers.
            self.buf_attack = 0.0;
            self.attack_charge = 0.0;
            self.jab_chain = 0;
            self.is_dash_attack = false;
            self.body.velocity.y = -DIVE_SPEED;
            self.body.velocity.x *= 0.55;
            let swing_id = self.alloc_swing_id();
            self.action = Action::Attack {
                kind: MoveKind::Dive,
                timer: 0.0,
                swing_id,
            };
            self.anim_time = 0.0;
            self.sfx_swing = Some(true);
            self.burst_dust = Some((self.body.position + Vec3::Y * 0.4, 0.0, 8));
            self.burst_ring = Some(self.body.position);
        } else if can_act && want_attack {
            self.buf_attack = 0.0;
            self.buf_jump = 0.0;
            self.buf_special = 0.0;
            self.buf_grab = 0.0;
            let facing_sign = if self.body.face_right { 1.0 } else { -1.0 };
            let stick_fwd = wish * facing_sign;
            // Sustained A hold (not the press frame) arms vertical / soft-stick smash charge.
            // Fresh press keeps tilts, Fair/Bair, dash attack, and hard-flick smash usable.
            let smash_charge = input.attack_held && !input.attack;
            let kind = if !self.body.grounded {
                if input.down {
                    MoveKind::Dair
                } else if input.up {
                    MoveKind::Uair
                } else if stick_fwd > 0.35 {
                    MoveKind::Fair
                } else if stick_fwd < -0.35 {
                    MoveKind::Bair
                } else {
                    MoveKind::Nair
                }
            } else if input.up {
                if smash_charge {
                    MoveKind::UpSmash
                } else {
                    MoveKind::UpTilt
                }
            } else if input.down {
                if smash_charge {
                    MoveKind::DownSmash
                } else {
                    MoveKind::DownSweep
                }
            } else if self.body.velocity.x.abs() > 2.2 && input.attack {
                // Dash attack: run + A press (even when the key is also "held" that frame).
                MoveKind::Smash
            } else if wish.abs() > 0.72 || (wish.abs() > 0.35 && smash_charge) {
                MoveKind::Smash
            } else if wish.abs() > 0.28 {
                MoveKind::FTilt
            } else {
                MoveKind::Jab
            };
            // Face the stick for grounded moves and Fair; Bair keeps facing (hits behind).
            if self.body.grounded {
                if wish != 0.0 {
                    self.body.face_right = wish > 0.0;
                }
            } else if kind == MoveKind::Fair && wish.abs() > 0.15 {
                self.body.face_right = wish > 0.0;
            }
            let will_dash = kind == MoveKind::Smash
                && self.body.grounded
                && self.body.velocity.x.abs() > 2.2
                && input.attack;
            let charge_dir = if matches!(kind, MoveKind::UpSmash) {
                Some(SmashDir::Up)
            } else if matches!(kind, MoveKind::DownSmash) {
                Some(SmashDir::Down)
            } else if matches!(kind, MoveKind::Smash) && input.attack_held && !will_dash {
                // Hold-to-charge smash; dash attack skips the charge windup.
                Some(SmashDir::Forward)
            } else {
                None
            };
            if let Some(smash_dir) = charge_dir {
                self.attack_charge = 0.0;
                self.jab_chain = 0;
                self.is_dash_attack = false;
                self.body.velocity.x *= 0.25;
                self.action = Action::ChargeSmash {
                    timer: 0.0,
                    dir: smash_dir,
                };
                self.anim_time = 0.0;
                self.sfx_charge = true;
            } else {
                self.attack_charge = 0.0;
                let dir = if self.body.face_right { 1.0 } else { -1.0 };
                self.jab_chain = if kind == MoveKind::Jab { 1 } else { 0 };
                self.is_dash_attack = will_dash;
                match kind {
                    MoveKind::Jab => self.body.velocity.x = dir * 1.4,
                    MoveKind::FTilt => self.body.velocity.x = dir * 2.2,
                    MoveKind::Smash => {
                        let speed = if self.is_dash_attack { 7.4 } else { 5.8 };
                        self.body.velocity.x = dir * speed;
                        self.burst_dust = Some((
                            self.body.position,
                            -dir,
                            if self.is_dash_attack { 10 } else { 8 },
                        ));
                    }
                    MoveKind::UpTilt
                    | MoveKind::UpSmash
                    | MoveKind::DownSweep
                    | MoveKind::DownSmash => {
                        self.body.velocity.x = dir * 0.8;
                    }
                    MoveKind::Nair
                    | MoveKind::Fair
                    | MoveKind::Bair
                    | MoveKind::Uair
                    | MoveKind::Dair
                    | MoveKind::Dive => {}
                    MoveKind::Slide => {}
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
                    MoveKind::Smash
                        | MoveKind::UpSmash
                        | MoveKind::DownSmash
                        | MoveKind::Fair
                        | MoveKind::Bair
                        | MoveKind::Dair
                        | MoveKind::Dive
                        | MoveKind::DownSweep
                        | MoveKind::Slide
                ));
            }
        } else if can_act {
            // Horizontal steering.
            if wish != 0.0 {
                self.body.face_right = wish > 0.0;
            }
            let target_speed = if self.crouching {
                wish * self.spec.walk_speed * CROUCH_MOVE_SCALE
            } else if input.sprint && wish.abs() > 0.2 {
                wish * self.spec.run_speed
            } else if wish.abs() > 0.2 {
                wish * self.spec.walk_speed
            } else {
                0.0
            };
            let response = if self.body.grounded {
                let reversing = wish != 0.0
                    && self.body.velocity.x * wish < 0.0
                    && self.body.velocity.x.abs() > 2.5;
                if reversing {
                    DASH_DANCE_RESPONSE
                } else {
                    GROUND_RESPONSE
                }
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
                if self.body.grounded || self.coyote > 0.0 {
                    // Enter jumpsquat; takeoff happens when the timer ends.
                    // Coyote lets a jump still count a few frames after walking off.
                    self.buf_jump = 0.0;
                    self.coyote = 0.0;
                    self.jumpsquat = JUMP_SQUAT;
                    if self.body.grounded {
                        self.body.velocity.x *= 0.55;
                    }
                    self.burst_dust = Some((self.body.position, -wish, 5));
                } else if self.body.air_jumps > 0 {
                    self.buf_jump = 0.0;
                    self.short_hop_timer = 0.0;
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
            let drag = if self.body.grounded {
                7.5
            } else {
                STUN_AIR_DRAG
            };
            self.body.velocity.x *= (-drag * dt).exp();
            if !self.body.grounded {
                self.body.velocity.x += wish * 3.5 * dt;
            }
        }

        // Jumpsquat: brief crouch, then leave the ground.
        if self.body.grounded {
            self.coyote = COYOTE_TIME;
        } else {
            self.coyote = (self.coyote - dt).max(0.0);
        }

        if self.jumpsquat > 0.0 {
            self.jumpsquat -= dt;
            // Keep Fortnite slide-jump momentum; normal jumps still bleed a bit.
            let squat_drag = if self.body.velocity.x.abs() > 6.5 {
                6.0
            } else {
                22.0
            };
            self.body.velocity.x *= (-squat_drag * dt).exp();
            if self.jumpsquat <= 0.0 && !in_stun && !in_dodge {
                self.jumpsquat = 0.0;
                self.body.velocity.y = self.spec.jump_speed;
                self.body.grounded = false;
                self.body.on_platform = false;
                self.action = Action::Jump;
                self.anim_time = 0.0;
                self.short_hop_timer = SHORT_HOP_WINDOW;
                self.sfx_jump = Some(false);
                self.burst_dust = Some((self.body.position, -self.body.velocity.x.signum(), 7));
            }
        }

        // Short hop: the jump button is no longer held when the window closes.
        if self.short_hop_timer > 0.0 {
            self.short_hop_timer -= dt;
            if self.body.grounded || self.body.velocity.y <= 0.0 || in_stun {
                self.short_hop_timer = 0.0;
            } else if self.short_hop_timer <= 0.0 && !input.jump_held {
                self.body.velocity.y *= SHORT_HOP_KEEP;
            }
        }

        // Fast-fall in air when pressing down (when not in stun or dodging).
        let mut grav = GRAVITY;
        let ledge_locked = matches!(
            self.action,
            Action::LedgeHang { .. } | Action::LedgeClimb { .. }
        );
        if matches!(self.action, Action::Dodge { air: true, .. }) {
            grav *= 0.45;
        } else if !ledge_locked
            && !self.body.grounded
            && !in_stun
            && input.down
            && self.body.velocity.y < 1.5
            && !matches!(
                self.action,
                Action::Attack {
                    kind: MoveKind::Dive,
                    ..
                }
            )
        {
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
        if ledge_locked {
            // Hang / climb own their positions; skip gravity integration.
            self.body.velocity = Vec3::ZERO;
        } else if self.body.grounded {
            self.body.velocity.y = 0.0;
        } else {
            self.body.velocity.y -= grav * dt;
        }

        let mut solid_landed: Option<f32> = None;
        let mut solid_wall: Option<(f32, f32)> = None;
        if !ledge_locked {
            if let Some(solid) = stage.solid.as_ref() {
                let moved = self.move_on_solid(solid, prev_pos, dt);
                solid_landed = moved.landed;
                solid_wall = moved.wall;
            } else {
                self.body.position.x += self.body.velocity.x * dt;
                self.body.position.y += self.body.velocity.y * dt;
            }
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
                self.wall_jumps = 1;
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
                        self.getup_land = true;
                        self.action = Action::Land { timer: 0.22 };
                        self.anim_time = 0.0;
                        self.burst_dust = Some((self.body.position, 0.0, 12));
                        self.sfx_land = Some(true);
                    }
                } else if let Action::Attack { kind, timer, .. } = self.action {
                    if let Some(lag) = kind.aerial_landing_lag() {
                        self.getup_land = false;
                        if kind.aerial_autocancels(timer) {
                            // Autocancel: early/late aerials land clean with almost no lag.
                            self.action = Action::Land { timer: 0.03 };
                            self.anim_time = 0.0;
                            self.burst_dust = Some((self.body.position, 0.0, 5));
                            self.sfx_land = Some(false);
                        } else {
                            // Aerials and air specials cancel into landing lag. Buffering dodge /
                            // shield (L-cancel) halves the freeze so you can keep pressure.
                            let mut lag = lag;
                            let l_cancel = input.dodge || self.buf_dodge > 0.0;
                            if l_cancel {
                                self.buf_dodge = 0.0;
                                lag *= L_CANCEL;
                                self.burst_ring = Some(self.body.position + Vec3::Y * 0.35);
                            }
                            self.action = Action::Land { timer: lag };
                            self.anim_time = 0.0;
                            self.burst_dust =
                                Some((self.body.position, 0.0, if lag > 0.16 { 11 } else { 8 }));
                            self.sfx_land = Some(lag > 0.16);
                        }
                    }
                } else if matches!(self.action, Action::Dodge { air: true, .. }) {
                    // Waveland: keep the air-dodge slide with almost no landing lag.
                    self.getup_land = false;
                    let slide = self.body.velocity.x.clamp(-8.5, 8.5);
                    self.action = Action::Land { timer: 0.05 };
                    self.body.velocity.x = slide;
                    self.anim_time = 0.0;
                    self.burst_dust = Some((self.body.position, -slide.signum(), 9));
                    self.sfx_land = Some(false);
                    self.sfx_waveland = true;
                    self.burst_ring = Some(self.body.position + Vec3::Y * 0.25);
                } else if !in_attack && !in_dodge && impact > 3.2 {
                    self.getup_land = false;
                    self.action = Action::Land { timer: 0.09 };
                    self.anim_time = 0.0;
                    let heavy = impact > 7.0;
                    self.burst_dust = Some((self.body.position, 0.0, if heavy { 10 } else { 7 }));
                    self.sfx_land = Some(heavy);
                }
            } else if stage.solid.is_some() {
                if let Some((dir, ledge_top)) = solid_wall {
                    self.wall_contact = Some(dir);
                    self.wall_cling = 0.12;
                    // Wall tech: dodge into a wall during tumble to bounce off with brief invuln.
                    if in_stun && (input.dodge || self.buf_dodge > 0.0) {
                        self.buf_dodge = 0.0;
                        self.wall_cling = 0.0;
                        self.body.velocity.x = -dir * WALL_TECH_SPEED;
                        self.body.velocity.y = self.body.velocity.y.abs().clamp(3.5, 8.0);
                        self.invuln = self.invuln.max(0.22);
                        self.action = Action::Dodge {
                            timer: 0.0,
                            air: true,
                        };
                        self.anim_time = 0.0;
                        self.burst_ring = Some(self.body.position + Vec3::Y * 0.6);
                        self.burst_dust = Some((self.body.position, dir, 10));
                        self.sfx_tech = true;
                    }
                    let _ = ledge_top;
                }
                // Wall jump can still fire a few frames after the last contact so a jump
                // pressed on the rebound frame still counts.
                if !in_stun
                    && !in_attack
                    && !in_dodge
                    && !matches!(self.action, Action::Jump | Action::DoubleJump)
                    && self.wall_jumps > 0
                    && self.wall_cling > 0.0
                    && (input.jump || self.buf_jump > 0.0)
                {
                    if let Some(dir) = self.wall_contact {
                        self.buf_jump = 0.0;
                        self.wall_jumps -= 1;
                        self.wall_cling = 0.0;
                        self.short_hop_timer = 0.0;
                        self.body.velocity.x = -dir * WALL_JUMP_SPEED;
                        self.body.velocity.y = self.spec.jump_speed * 0.92;
                        self.body.face_right = -dir > 0.0;
                        self.action = Action::DoubleJump;
                        self.anim_time = 0.0;
                        self.burst_dust = Some((self.body.position, dir, 8));
                        self.burst_ring = Some(self.body.position + Vec3::Y * 0.5);
                        self.sfx_jump = Some(true);
                    }
                }
            }
        }

        // Ultimate-style ledge grab: generous lip boxes, rising or falling.
        if !self.body.grounded
            && !in_stun
            && !in_attack
            && !in_ledge
            && !in_dodge
            && self.ledge_cooldown <= 0.0
            && self.body.velocity.y <= LEDGE_GRAB_VY_MAX
        {
            self.try_grab_stage_ledges(stage);
        }

        // Update locomotion action when not locked in attack/dodge/land/stun.
        if let Action::WalkToRun { mut timer } = self.action {
            timer += dt;
            if !self.body.grounded {
                self.action = if self.body.velocity.y > 0.4 {
                    Action::Jump
                } else {
                    Action::Fall
                };
                self.anim_time = 0.0;
            } else if self.crouching || wish.abs() <= 0.2 || !input.sprint {
                self.action = if wish.abs() > 0.2 {
                    Action::Walk
                } else {
                    Action::Idle
                };
                self.anim_time = 0.0;
            } else {
                // Clip end is finalized in `animate` once the walk_to_run sample finishes.
                self.action = Action::WalkToRun { timer };
            }
        } else if !matches!(
            self.action,
            Action::ChargeSmash { .. }
                | Action::Attack { .. }
                | Action::Dodge { .. }
                | Action::Land { .. }
                | Action::Hitstun { .. }
                | Action::Tumble { .. }
                | Action::LedgeHang { .. }
                | Action::LedgeClimb { .. }
        ) {
            let next = if self.body.grounded {
                let moving = wish.abs() > 0.2 || self.body.velocity.x.abs() > 0.35;
                if self.crouching {
                    // Never promote to Run while crouched — keep Walk for crouch_walk.
                    if moving {
                        Action::Walk
                    } else {
                        Action::Idle
                    }
                } else if input.sprint && moving {
                    if matches!(self.action, Action::Walk) {
                        Action::WalkToRun { timer: 0.0 }
                    } else {
                        Action::Run
                    }
                } else if moving {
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
                if matches!(
                    next,
                    Action::Jump | Action::DoubleJump | Action::Fall | Action::WalkToRun { .. }
                ) && !matches!(
                    self.action,
                    Action::Jump | Action::DoubleJump | Action::Fall | Action::WalkToRun { .. }
                ) {
                    self.anim_time = 0.0;
                }
                self.action = next;
            }
        }
    }

    /// Ultimate-style grab boxes around every stage lip (main deck or island tips).
    fn try_grab_stage_ledges(&mut self, stage: &StageGeometry) {
        let pos = self.body.position;
        let rising = self.body.velocity.y > 1.2;
        for (edge_x, inward, top) in stage.ledges() {
            let outside = if inward > 0.0 {
                pos.x <= edge_x + 0.28
            } else {
                pos.x >= edge_x - 0.28
            };
            if !outside {
                continue;
            }
            // Walk-offs drift away from the stage — don't auto-grab those.
            // Recoveries approach the lip (velocity toward stage) or rise into it.
            let toward_stage = self.body.velocity.x * inward >= -0.05 || rising;
            if !toward_stage {
                continue;
            }
            let dx = (pos.x - edge_x).abs();
            let dy = pos.y - top;
            // Walk-offs at deck height must fall; grabs are from below, or a rising sweetspot.
            let from_below = (-LEDGE_GRAB_BELOW..=-0.12).contains(&dy);
            let sweetspot = rising && (-0.85..=LEDGE_GRAB_ABOVE).contains(&dy);
            if dx <= LEDGE_GRAB_X && (from_below || sweetspot) {
                self.grab_ledge(edge_x, inward, top);
                return;
            }
        }
    }

    /// Snaps onto a ledge hang with brief invuln (Smash-style edge grab).
    fn grab_ledge(&mut self, edge_x: f32, inward: f32, top: f32) {
        self.body.velocity = Vec3::ZERO;
        self.body.grounded = false;
        self.body.on_platform = false;
        self.body.position.x = edge_x - inward * LEDGE_HANG_INSET;
        self.body.position.y = top - LEDGE_HANG_DROP;
        self.body.face_right = inward > 0.0;
        self.body.air_jumps = 1;
        self.wall_jumps = 1;
        self.special_up_used = false;
        self.body.air_dodges = 1;
        self.invuln = self.invuln.max(0.45);
        self.wall_cling = 0.0;
        self.action = Action::LedgeHang {
            edge_x,
            inward,
            top,
        };
        self.anim_time = 0.0;
        self.burst_dust = Some((Vec3::new(edge_x, top, 0.0), -inward, 6));
        self.burst_ring = Some(Vec3::new(edge_x, top, 0.0));
        self.sfx_ledge = true;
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
        let mut kb_velocity = kb_velocity;
        let mut hitstun = hitstun;
        let mut tumble = tumble;
        // Crouch cancel: holding down on the ground softens the launch so you can act sooner.
        if self.crouching && self.body.grounded && kb_velocity.y < 6.5 {
            kb_velocity *= CROUCH_KB;
            hitstun *= CROUCH_STUN;
            tumble = false;
            self.burst_dust = Some((self.body.position, 0.0, 5));
        }
        self.body.velocity = kb_velocity;
        if kb_velocity.y > 0.8 {
            self.body.grounded = false;
            self.body.on_platform = false;
        }
        self.hitlag = hitlag;
        self.flash_timer = hitlag + 0.06;
        self.attack_charge = 0.0;
        self.short_hop_timer = 0.0;
        self.jumpsquat = 0.0;
        self.parry_window = 0.0;
        self.getup_land = false;
        self.di_pending = hitlag > 0.0;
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

    /// Whether a wall jump is still available this airtime.
    pub fn can_wall_jump(&self) -> bool {
        self.wall_jumps > 0
    }

    /// Records a move that dealt damage so repeating it deals less.
    pub fn note_connecting_move(&mut self, kind: MoveKind) {
        self.move_history[self.move_hist_i % STALE_WINDOW] = Some(kind);
        self.move_hist_i = self.move_hist_i.wrapping_add(1);
    }

    /// Damage / knockback multiplier from recent repeats of `kind` (1.0 = fresh).
    pub fn stale_mult(&self, kind: MoveKind) -> f32 {
        let n = self
            .move_history
            .iter()
            .filter(|m| **m == Some(kind))
            .count();
        match n {
            0 => 1.0,
            1 => 0.92,
            2 => 0.84,
            3 => 0.78,
            _ => 0.72,
        }
    }

    /// Link window so mashing A/Q keeps the string flowing.
    /// First hand punch waits until near the end of active so the cross lands fully;
    /// later hits cancel mid-active for a snappy mash string.
    fn jab_combo_link_open(timer: f32, chain: u8) -> bool {
        let data = MoveKind::Jab.data();
        let open = if chain <= 1 {
            data.startup + data.active * 0.95
        } else {
            (data.startup + data.active * 0.45).max(0.16)
        };
        timer >= open && timer < data.duration
    }

    /// Which body part the current mash-A step uses for hitboxes.
    fn jab_step_uses_legs(chain: u8) -> bool {
        matches!(chain, 3 | 5)
    }

    /// Extra damage/kb as the mash-A string climbs to the finisher.
    pub fn jab_finisher_mult(&self) -> f32 {
        match self.jab_chain {
            0 | 1 => 1.0,
            2 => 1.06,
            3 => 1.14,
            4 => 1.22,
            _ => 1.42,
        }
    }

    /// Launch angle per mash-A step so kicks pop and the uppercut lifts.
    pub fn jab_combo_launch_angle(&self, base: f32) -> f32 {
        match self.jab_chain {
            3 => 42.0,
            4 => 74.0,
            5 => 48.0,
            _ => base,
        }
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
        self.pummel_anim = 0.0;
        self.throw_anim = 0.0;
        self.throw_dir = None;
        self.pummel_cd = 0.2;
        self.sfx_grab = true;
        self.body.velocity = Vec3::ZERO;
        self.action = Action::Idle;
        self.anim_time = 0.0;
        self.hitlag = 0.05;
        // Fallback pin until animate refreshes from hand bones.
        let dir = if self.body.face_right { 1.0 } else { -1.0 };
        self.clinch_anchor = self.body.position + Vec3::new(dir * 0.55, 0.0, 0.0);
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
        self.action = Action::Idle;
        self.anim_time = 0.0;
    }

    /// Ends being held (thrown, broken out, or the grabber is gone).
    pub fn release_grab(&mut self) {
        self.grabbed_timer = 0.0;
    }

    /// World pin used to hold the victim between the grabber's hands.
    pub fn clinch_pin(&self) -> Vec3 {
        let dir = if self.body.face_right { 1.0 } else { -1.0 };
        if self.clinch_anchor.length_squared() > 1.0e-4 {
            self.clinch_anchor
        } else {
            self.body.position + Vec3::new(dir * 0.55, 0.0, 0.0)
        }
    }

    /// Rebuild pose/world after a clinch snap without advancing gameplay time.
    pub fn refresh_pose(&mut self, avatar: &Avatar, clips: &Clips) {
        self.animate(avatar, clips, 0.0);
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

    /// Raw shield points for an online snapshot. Zero while the guard is down.
    pub fn shield_points(&self) -> f32 {
        if self.shielding {
            self.shield_hp
        } else {
            0.0
        }
    }

    /// Guest pose: show the host's shield without running the local guard rules.
    pub fn apply_net_shield(&mut self, points: f32) {
        if points > 0.0 {
            self.shielding = true;
            self.shield_broken = false;
            self.shield_hp = points.clamp(1.0, SHIELD_MAX);
        } else {
            self.shielding = false;
        }
    }

    /// Seconds of remaining hit-flash / ripple after a blocked strike.
    pub fn shield_hit_flash(&self) -> f32 {
        self.shield_pulse
    }

    /// Animation clock for online snapshots.
    pub fn anim_time_for_net(&self) -> f32 {
        self.anim_time
    }

    pub fn set_anim_time_from_net(&mut self, t: f32) {
        self.anim_time = t.max(0.0);
        if let Action::LedgeClimb {
            edge_x,
            inward,
            top,
            ..
        } = self.action
        {
            self.action = Action::LedgeClimb {
                timer: t.max(0.0),
                edge_x,
                inward,
                top,
            };
        }
    }

    /// Directional influence: the direction held as hitlag ends bends the launch by up to
    /// `DI_MAX_DEG`. Only the part of the stick across the launch counts, so holding along
    /// the launch does nothing, and the launch speed never changes.
    /// Shifts the fighter a short distance during hitlag. Holding into the blast zone
    /// makes a borderline KO connect; holding away can save a stock.
    fn apply_asdi(&mut self, input: Input) {
        let stick = Vec2::new(
            input.move_x.clamp(-1.0, 1.0),
            (input.up as i8 - input.down as i8) as f32,
        )
        .clamp_length_max(1.0);
        if stick.length_squared() < 0.04 {
            return;
        }
        self.body.position.x += stick.x * ASDI_RANGE;
        if !self.body.grounded {
            self.body.position.y += stick.y * ASDI_RANGE;
        }
    }

    fn apply_di(&mut self, input: Input) {
        if self.body.grounded
            || !matches!(self.action, Action::Hitstun { .. } | Action::Tumble { .. })
        {
            return;
        }
        let stick = Vec2::new(input.move_x, (input.up as i8 - input.down as i8) as f32);
        self.body.velocity = di_bend(self.body.velocity, stick);
    }

    /// True during the Perfect Shield window after releasing the shield button.
    pub fn can_parry(&self) -> bool {
        self.parry_window > 0.0
            && self.body.grounded
            && !self.shielding
            && matches!(
                self.action,
                Action::Idle | Action::Walk | Action::WalkToRun { .. } | Action::Run
            )
    }

    /// Perfect Shield / Parry: no damage, no shield wear, no pushback, and no shield-drop
    /// lag so the defender can punish immediately (Ultimate advantage). Returns false when
    /// this swing has already been dealt with.
    pub fn parry(&mut self, swing_id: u32) -> bool {
        if swing_id == self.last_hit_swing {
            return false;
        }
        self.last_hit_swing = swing_id;
        self.parry_window = 0.0;
        // Skip shield-drop lag — the ~3f+ edge vs a normal block.
        self.shield_lock = 0.0;
        self.flash_timer = 0.18;
        self.hitlag = PARRY_DEFENDER_HITLAG;
        self.invuln = self.invuln.max(0.14);
        self.burst_ring = Some(self.body.position + Vec3::Y * 0.85);
        true
    }

    /// Takes a hit on the shield: no percent damage, a small push, and the shield drains.
    /// Returns `None` when this swing already hit the shield. On `Broke` the fighter is
    /// stunned and must wait for the shield to recover.
    pub fn absorb_shield_hit(
        &mut self,
        swing_id: u32,
        damage: f32,
        push_dir_x: f32,
    ) -> Option<ShieldOutcome> {
        if swing_id == self.last_hit_swing {
            return None;
        }
        self.last_hit_swing = swing_id;
        self.shield_hp = (self.shield_hp - damage * SHIELD_DRAIN - 1.0).max(0.0);
        self.body.velocity.x += push_dir_x * 2.2;
        // Shield stun: freeze both the block frames and any drop/grab attempt for a beat.
        self.hitlag = (0.05 + damage * 0.005).clamp(0.05, 0.2);
        self.flash_timer = self.hitlag.max(0.05);
        // Bubble reacts: flash + expand for a few frames (Smash-style).
        self.shield_pulse = (0.14 + damage * 0.008).clamp(0.14, 0.28);
        if self.shield_hp > 0.0 {
            return Some(ShieldOutcome::Blocked);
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
        Some(ShieldOutcome::Broke)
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

    /// Forward clinch reach for the grab attack (no dedicated grab clip).
    #[cfg(test)]
    fn apply_grab_reach(pose: &mut HumanoidPose, wind: f32) {
        let wind = wind.clamp(0.0, 1.0);
        // Ease out to full reach mid-move, then slight settle.
        let reach = if wind < 0.4 {
            (wind / 0.4).clamp(0.0, 1.0)
        } else if wind < 0.75 {
            1.0
        } else {
            (1.0 - (wind - 0.75) / 0.25 * 0.25).clamp(0.75, 1.0)
        };
        pose.rotations[HumanBone::Spine.index()] =
            Quat::from_rotation_y(0.10 * reach) * Quat::from_rotation_x(0.08 * reach);
        pose.rotations[HumanBone::Chest.index()] = Quat::from_rotation_x(0.12 * reach);
        // Both arms stretch forward for a two-hand grab.
        pose.rotations[HumanBone::RightUpperArm.index()] = Quat::from_rotation_z(0.55 * reach)
            * Quat::from_rotation_y(-1.15 * reach)
            * Quat::from_rotation_x(-0.35 * reach);
        pose.rotations[HumanBone::RightLowerArm.index()] =
            Quat::from_rotation_y(-0.95 * reach) * Quat::from_rotation_x(-0.15 * reach);
        pose.rotations[HumanBone::LeftUpperArm.index()] = Quat::from_rotation_z(-0.50 * reach)
            * Quat::from_rotation_y(1.05 * reach)
            * Quat::from_rotation_x(-0.30 * reach);
        pose.rotations[HumanBone::LeftLowerArm.index()] =
            Quat::from_rotation_y(0.85 * reach) * Quat::from_rotation_x(-0.12 * reach);
    }

    /// Hold clinch while pinning an opponent; `pummel` nudges a short punch.
    fn apply_grab_hold(pose: &mut HumanoidPose, time: f32, pummel: f32) {
        let breathe = (time * 6.0).sin() * 0.04;
        pose.rotations[HumanBone::Spine.index()] =
            Quat::from_rotation_y(0.08) * Quat::from_rotation_x(0.06 + breathe);
        pose.rotations[HumanBone::Chest.index()] = Quat::from_rotation_x(0.10);
        let wrap = 1.0;
        pose.rotations[HumanBone::RightUpperArm.index()] = Quat::from_rotation_z(0.75 * wrap)
            * Quat::from_rotation_y(-0.95 * wrap)
            * Quat::from_rotation_x(-0.55 * wrap);
        pose.rotations[HumanBone::RightLowerArm.index()] =
            Quat::from_rotation_y(-1.25 * wrap) * Quat::from_rotation_x(0.35 * wrap);
        pose.rotations[HumanBone::LeftUpperArm.index()] = Quat::from_rotation_z(-0.70 * wrap)
            * Quat::from_rotation_y(0.90 * wrap)
            * Quat::from_rotation_x(-0.50 * wrap);
        pose.rotations[HumanBone::LeftLowerArm.index()] =
            Quat::from_rotation_y(1.15 * wrap) * Quat::from_rotation_x(0.30 * wrap);
        if pummel > 0.0 {
            let p = (pummel / 0.18).clamp(0.0, 1.0);
            pose.rotations[HumanBone::RightUpperArm.index()] = Quat::from_rotation_z(0.35)
                * Quat::from_rotation_y(-1.35 * p)
                * Quat::from_rotation_x(-0.8 * p);
            pose.rotations[HumanBone::RightLowerArm.index()] =
                Quat::from_rotation_y(-0.4) * Quat::from_rotation_x(-0.9 * p);
        }
    }

    /// Victim clinch: arms raised against the grabber, torso leaning back, soft struggle.
    fn apply_grabbed_victim(pose: &mut HumanoidPose, time: f32, mash_boost: f32) {
        let struggle = (time * (7.0 + mash_boost * 10.0)).sin() * (0.06 + mash_boost * 0.08);
        pose.rotations[HumanBone::Spine.index()] =
            Quat::from_rotation_x(-0.18 + struggle) * Quat::from_rotation_y(struggle * 0.5);
        pose.rotations[HumanBone::Chest.index()] =
            Quat::from_rotation_x(-0.12) * Quat::from_rotation_z(struggle * 0.35);
        pose.rotations[HumanBone::Head.index()] =
            Quat::from_rotation_x(-0.2) * Quat::from_rotation_y(struggle * 0.4);
        // Arms push up toward the grabber's hold.
        pose.rotations[HumanBone::RightUpperArm.index()] = Quat::from_rotation_z(0.35)
            * Quat::from_rotation_y(-0.55)
            * Quat::from_rotation_x(-1.15 + struggle);
        pose.rotations[HumanBone::RightLowerArm.index()] =
            Quat::from_rotation_y(-0.35) * Quat::from_rotation_x(-0.55);
        pose.rotations[HumanBone::LeftUpperArm.index()] = Quat::from_rotation_z(-0.35)
            * Quat::from_rotation_y(0.55)
            * Quat::from_rotation_x(-1.15 - struggle);
        pose.rotations[HumanBone::LeftLowerArm.index()] =
            Quat::from_rotation_y(0.35) * Quat::from_rotation_x(-0.55);
    }

    /// Maps move timer onto the full clip so the punch / kick finishes visually.
    fn attack_anim_t(timer: f32, move_dur: f32, clip: &HumanoidClip) -> f32 {
        let clip_dur = clip.duration().max(0.001);
        let move_dur = move_dur.max(0.001);
        (timer / move_dur).clamp(0.0, 1.0) * clip_dur
    }

    /// Mash-Q string sampling: linked hits skip the clip windup so the combo stays fluid.
    fn jab_combo_anim_t(timer: f32, move_dur: f32, clip: &HumanoidClip, chain: u8) -> f32 {
        let clip_dur = clip.duration().max(0.001);
        let move_dur = move_dur.max(0.001);
        let u = (timer / move_dur).clamp(0.0, 1.0);
        if chain <= 1 {
            // Reach full punch extension before the typical mash cancel (~95% active).
            let u = (u / 0.72).clamp(0.0, 1.0);
            return u * clip_dur;
        }
        // Start each linked clip near the swing, not the settle/idle head.
        let head = match chain {
            2 => 0.18,
            3 => 0.22,
            4 => 0.16,
            _ => 0.26,
        };
        (head + u * (1.0 - head)) * clip_dur
    }

    fn animate(&mut self, avatar: &Avatar, clips: &Clips, dt: f32) {
        let crouch_cap = self.spec.walk_speed * CROUCH_MOVE_SCALE;
        let rate = if self.crouching && self.body.grounded {
            if matches!(
                self.action,
                Action::Walk | Action::WalkToRun { .. } | Action::Run
            ) {
                (self.body.velocity.x.abs() / crouch_cap.max(0.1)).clamp(0.55, 1.1)
            } else {
                1.0
            }
        } else {
            match self.action {
                Action::Walk => {
                    (self.body.velocity.x.abs() / self.spec.walk_speed).clamp(0.55, 1.05)
                }
                Action::WalkToRun { .. } => 1.05,
                Action::Run => (self.body.velocity.x.abs() / self.spec.run_speed).clamp(0.7, 1.4),
                Action::Tumble { .. } => 1.35,
                _ => 1.0,
            }
        };
        self.anim_time += dt * rate;
        self.pummel_anim = (self.pummel_anim - dt).max(0.0);
        self.throw_anim = (self.throw_anim - dt).max(0.0);

        let mut target = HumanoidPose::rest();
        if self.throw_anim > 0.0 {
            let throw_dur = 0.48_f32.max(0.001);
            let progress = ((0.48 - self.throw_anim) / throw_dur).clamp(0.0, 1.0);
            let clip = match self.throw_dir.unwrap_or(ThrowDir::Forward) {
                ThrowDir::Forward => &clips.throw,
                ThrowDir::Back => &clips.dodge,
                ThrowDir::Up => &clips.up_atk,
                ThrowDir::Down => &clips.down_atk,
            };
            clip.sample(progress * clip.duration(), &mut target);
        } else if self.holding_timer > 0.0 {
            // Clinch frame of Grab And Slam reach (not the slam itself).
            clips.grab.sample(
                (clips.grab.duration() * 0.72).min(clips.grab.duration()),
                &mut target,
            );
            Self::apply_grab_hold(&mut target, self.anim_time, self.pummel_anim);
        } else if self.grabbed_timer > 0.0 {
            clips.idle.sample(self.anim_time * 0.35, &mut target);
            let mash_boost = (self.mash_cut * 8.0).clamp(0.0, 1.0);
            Self::apply_grabbed_victim(&mut target, self.anim_time, mash_boost);
        } else if self.shielding {
            // Mixamo guard-up idle — avatar protects while the shield bubble VFX stays up.
            clips.shield.sample(self.anim_time, &mut target);
        } else if self.crouching && self.body.grounded {
            // Always prefer the crouch clips while holding down on the ground —
            // do not require Idle/Walk so a leftover action cannot skip the squat.
            if matches!(
                self.action,
                Action::Walk | Action::WalkToRun { .. } | Action::Run
            ) && self.body.velocity.x.abs() > 0.18
            {
                clips.crouch_walk.sample(self.anim_time, &mut target);
            } else {
                // Planted crouch-walk stance with a tiny sway — dedicated Mixamo
                // crouch idles fold the torso flat and look broken.
                let sway = (self.anim_time * 1.6).sin() * 0.025;
                clips.crouch.sample((0.05 + sway).max(0.0), &mut target);
            }
        } else {
            match self.action {
                Action::Idle | Action::RespawnWait { .. } => {
                    clips.idle.sample(self.anim_time, &mut target)
                }
                Action::Walk => clips.walk.sample(self.anim_time, &mut target),
                Action::WalkToRun { .. } => {
                    let dur = clips.walk_to_run.duration().max(0.12);
                    let t = self.anim_time.min(dur);
                    clips.walk_to_run.sample(t, &mut target);
                    if self.anim_time >= dur {
                        self.action = Action::Run;
                        self.anim_time = 0.0;
                    }
                }
                Action::Run => clips.run.sample(self.anim_time, &mut target),
                Action::Jump => clips.jump.sample(self.anim_time, &mut target),
                Action::DoubleJump => clips.double_jump.sample(self.anim_time, &mut target),
                Action::Fall => clips.fall.sample(self.anim_time, &mut target),
                Action::LedgeHang { .. } => {
                    // First beat: Mixamo Jumping-To-Hanging catch, then Hanging Idle loop.
                    if self.anim_time < LEDGE_GRAB_CATCH && clips.ledge_grab.duration() > 0.05 {
                        let t = (self.anim_time / LEDGE_GRAB_CATCH.max(0.001))
                            * clips.ledge_grab.duration().max(0.001);
                        clips.ledge_grab.sample(t, &mut target);
                    } else {
                        let hang_t = (self.anim_time - LEDGE_GRAB_CATCH).max(0.0);
                        clips.ledge_hang.sample(hang_t, &mut target);
                    }
                }
                Action::LedgeClimb { timer, .. } => {
                    // Freehang Climb: sample through the pull-up while hands lock on the lip.
                    let t = Self::attack_anim_t(timer, LEDGE_CLIMB_DUR, &clips.ledge_climb);
                    clips.ledge_climb.sample(t, &mut target);
                }
                Action::Land { .. } => clips.land.sample(self.anim_time, &mut target),
                Action::ChargeSmash { timer, dir } => {
                    let clip = match dir {
                        SmashDir::Forward => &clips.smash,
                        SmashDir::Up => &clips.up_atk,
                        SmashDir::Down => &clips.down_atk,
                    };
                    clip.sample(0.08 + (timer * 22.0).sin() * 0.012, &mut target);
                }
                Action::Dodge { timer, .. } => {
                    let t = Self::attack_anim_t(timer, DODGE_DURATION, &clips.dodge);
                    clips.dodge.sample(t, &mut target);
                }
                Action::Attack { kind, timer, .. } => {
                    let move_dur = kind.data_ex(self.is_dash_attack).duration;
                    match kind {
                        MoveKind::Jab => {
                            // Mash string: cross → hook → thrust kick → uppercut → roundhouse.
                            let clip = match self.jab_chain {
                                0 | 1 => &clips.jab,
                                2 => &clips.jab2,
                                3 => &clips.ftilt,
                                4 => &clips.up_atk,
                                _ => &clips.smash,
                            };
                            let t = Self::jab_combo_anim_t(timer, move_dur, clip, self.jab_chain);
                            clip.sample(t, &mut target);
                        }
                        MoveKind::Smash => {
                            let clip = if self.is_dash_attack {
                                &clips.dash_atk
                            } else {
                                &clips.smash
                            };
                            let t = Self::attack_anim_t(timer, move_dur, clip);
                            clip.sample(t, &mut target);
                        }
                        MoveKind::FTilt => {
                            let t = Self::attack_anim_t(timer, move_dur, &clips.ftilt);
                            clips.ftilt.sample(t, &mut target);
                        }
                        MoveKind::UpTilt | MoveKind::UpSmash | MoveKind::Uair => {
                            let t = Self::attack_anim_t(timer, move_dur, &clips.up_atk);
                            clips.up_atk.sample(t, &mut target);
                        }
                        MoveKind::DownSweep | MoveKind::DownSmash => {
                            let t = Self::attack_anim_t(timer, move_dur, &clips.down_atk);
                            clips.down_atk.sample(t, &mut target);
                        }
                        MoveKind::Nair => {
                            let t = Self::attack_anim_t(timer, move_dur, &clips.nair);
                            clips.nair.sample(t, &mut target);
                        }
                        MoveKind::Fair => {
                            let t = Self::attack_anim_t(timer, move_dur, &clips.fair);
                            clips.fair.sample(t, &mut target);
                        }
                        MoveKind::Bair => {
                            let t = Self::attack_anim_t(timer, move_dur, &clips.bair);
                            clips.bair.sample(t, &mut target);
                        }
                        MoveKind::Dair => {
                            let t = Self::attack_anim_t(timer, move_dur, &clips.dair);
                            clips.dair.sample(t, &mut target);
                        }
                        MoveKind::Slide => {
                            // Running Slide: snap into the low derrape, surf, slight recover.
                            let u = (timer / move_dur.max(0.001)).clamp(0.0, 1.0);
                            let biased = if u < 0.14 {
                                (u / 0.14) * 0.28
                            } else if u < 0.78 {
                                0.28 + ((u - 0.14) / 0.64) * 0.42
                            } else {
                                0.70 + ((u - 0.78) / 0.22) * 0.28
                            };
                            let t = biased * clips.slide.duration().max(0.001);
                            clips.slide.sample(t, &mut target);
                        }
                        MoveKind::Dive => {
                            let t = Self::attack_anim_t(timer, move_dur, &clips.dive);
                            clips.dive.sample(t, &mut target);
                        }
                        MoveKind::Grab => {
                            let t = Self::attack_anim_t(timer, move_dur, &clips.grab);
                            clips.grab.sample(t, &mut target);
                        }
                        MoveKind::SpecialN => {
                            let t = Self::attack_anim_t(timer, move_dur, &clips.special_n);
                            clips.special_n.sample(t, &mut target);
                        }
                        MoveKind::SpecialS => {
                            let t = Self::attack_anim_t(timer, move_dur, &clips.dash_atk);
                            clips.dash_atk.sample(t, &mut target);
                        }
                        MoveKind::SpecialU => {
                            let t = Self::attack_anim_t(timer, move_dur, &clips.special_u);
                            clips.special_u.sample(t, &mut target);
                        }
                        MoveKind::SpecialD => {
                            if self.spec.kit.counters() {
                                let t = Self::attack_anim_t(timer, move_dur, &clips.shield);
                                clips.shield.sample(t, &mut target);
                            } else {
                                let t = Self::attack_anim_t(timer, move_dur, &clips.nair);
                                clips.nair.sample(t, &mut target);
                            }
                        }
                    }
                }
                Action::Hitstun { .. } => clips.hitstun.sample(self.anim_time, &mut target),
                Action::Tumble { .. } => clips.tumble.sample(self.anim_time, &mut target),
                Action::Win => clips.win.sample(self.anim_time, &mut target),
                Action::Defeat => clips.defeat.sample(self.anim_time, &mut target),
            };
        } // holding_timer else
        self.jab_anim_blend = (self.jab_anim_blend - dt).max(0.0);
        let blend = if self.throw_anim > 0.0 {
            0.012
        } else if self.holding_timer > 0.0 {
            0.03
        } else if self.crouching && self.body.grounded {
            // Snap into the squat so holding S reads immediately.
            0.018
        } else if self.shielding {
            // Ease into the Mixamo guard-up while the shield bubble stays on.
            0.045
        } else if self.jab_anim_blend > 0.0 {
            // Soft carry from the previous mash hit into the next clip.
            0.09
        } else {
            match self.action {
                Action::Attack {
                    kind: MoveKind::Jab,
                    ..
                } => 0.028,
                Action::Attack { .. } | Action::ChargeSmash { .. } => 0.012,
                Action::LedgeHang { .. } => 0.03,
                // Snap into the pull-up so the climb clip reads immediately.
                Action::LedgeClimb { .. } => 0.018,
                Action::Dodge { .. } | Action::Hitstun { .. } | Action::Tumble { .. } => 0.04,
                _ => BLEND,
            }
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
        let facing = self.rig.facing_fix();
        let scale_m = Mat4::from_scale(Vec3::splat(self.scale));
        let build_root = |plant: f32| {
            Mat4::from_rotation_translation(
                Quat::from_rotation_y(yaw),
                self.body.position + jitter + Vec3::Y * (self.lift - plant),
            ) * scale_m
                * facing
        };
        // Probe once without plant, then sink the root so the lowest sole meets the
        // contact surface (`body.position.y` — flat floors, soft platforms, or solid rock).
        let mut root = build_root(0.0);
        avatar
            .skeleton
            .world_matrices(&self.locals, root, &mut self.world);
        if self.wants_foot_plant() {
            if let Some(low) = Self::lowest_support_y_from(avatar, &self.world) {
                let target = self.body.position.y + self.sole_clearance;
                self.foot_plant = (low - target).clamp(-0.15, 0.55);
            } else {
                self.foot_plant = 0.0;
            }
        } else {
            self.foot_plant = 0.0;
        }
        if self.foot_plant.abs() > 1.0e-4 {
            root = build_root(self.foot_plant);
            avatar
                .skeleton
                .world_matrices(&self.locals, root, &mut self.world);
        }
        // Hang / early climb: keep a hand on the stage lip so palms don't float up.
        // Mixamo hang/climb clips reach overhead; the body hangs under the tip until mid pull-up.
        let lip_snap = match self.action {
            Action::LedgeHang { edge_x, top, .. } => Some((edge_x, top, 1.0)),
            Action::LedgeClimb {
                timer, edge_x, top, ..
            } => {
                let t = (timer / LEDGE_CLIMB_DUR).clamp(0.0, 1.0);
                if t < LEDGE_CLIMB_HAND_LOCK {
                    // Full lock while hanging under the lip.
                    Some((edge_x, top, 1.0))
                } else if t < 0.82 {
                    // Ease hands off as the body mounts the deck.
                    let fade = 1.0 - (t - LEDGE_CLIMB_HAND_LOCK) / (0.82 - LEDGE_CLIMB_HAND_LOCK);
                    Some((edge_x, top, fade.clamp(0.0, 1.0)))
                } else {
                    None
                }
            }
            _ => None,
        };
        if let Some((edge_x, top, weight)) = lip_snap {
            if self.snap_hang_hands_to_lip(avatar, edge_x, top, weight) {
                root = Mat4::from_rotation_translation(
                    Quat::from_rotation_y(yaw),
                    self.body.position + jitter + Vec3::Y * self.lift,
                ) * scale_m
                    * facing;
                avatar
                    .skeleton
                    .world_matrices(&self.locals, root, &mut self.world);
            }
        }
        // Clinch: publish hand midpoint so resolve_grabs can pin the victim between arms.
        if self.holding_timer > 0.0
            || matches!(
                self.action,
                Action::Attack {
                    kind: MoveKind::Grab,
                    ..
                }
            )
        {
            self.update_clinch_anchor(avatar);
        }
        self.springs
            .step(avatar, &self.locals, root, &mut self.world, self.scale, dt);
        avatar.palette(&self.world, &mut self.palette);
    }

    /// Midpoint of both hands, pulled slightly toward the chest — victim clinch pin.
    fn update_clinch_anchor(&mut self, avatar: &Avatar) {
        let dir = if self.body.face_right { 1.0 } else { -1.0 };
        let fallback = self.body.position + Vec3::new(dir * 0.55, 0.0, 0.0);
        let lh = self.bone_pos(avatar, HumanBone::LeftHand);
        let rh = self.bone_pos(avatar, HumanBone::RightHand);
        let mut anchor = match (lh, rh) {
            (Some(a), Some(b)) => {
                let mid = (a + b) * 0.5;
                // Hands sit in front; pull back toward the grabber's chest.
                Vec3::new(mid.x - dir * 0.15, self.body.position.y, 0.0)
            }
            (Some(a), None) | (None, Some(a)) => {
                Vec3::new(a.x - dir * 0.12, self.body.position.y, 0.0)
            }
            (None, None) => fallback,
        };
        let min_sep = 0.42;
        if (anchor.x - self.body.position.x).abs() < min_sep {
            anchor.x = self.body.position.x + dir * min_sep;
        }
        // Keep the victim roughly in arm's reach (Smash clinch spacing).
        let max_sep = 0.72;
        if (anchor.x - self.body.position.x).abs() > max_sep {
            anchor.x = self.body.position.x + dir * max_sep;
        }
        self.clinch_anchor = anchor;
    }

    pub fn bone_world(&self, avatar: &Avatar, bone: HumanBone, fallback_offset: Vec3) -> Vec3 {
        self.bone_pos(avatar, bone)
            .unwrap_or_else(|| self.body.position + fallback_offset)
    }

    /// Move the root so the nearest hand sits on the stage collision lip `(edge_x, top)`.
    /// `weight` (0..=1) fades the correction during climb getup. Returns true when adjusted.
    fn snap_hang_hands_to_lip(
        &mut self,
        avatar: &Avatar,
        edge_x: f32,
        top: f32,
        weight: f32,
    ) -> bool {
        let weight = weight.clamp(0.0, 1.0);
        if weight <= 1.0e-3 {
            return false;
        }
        // Tiny outward bias so the torso stays just outside the solid tip.
        let outward = if self.body.face_right { -1.0 } else { 1.0 };
        let lip = Vec3::new(edge_x + outward * 0.03, top, 0.0);
        let mut best: Option<(f32, Vec3)> = None;
        for bone in [HumanBone::RightHand, HumanBone::LeftHand] {
            if let Some(p) = self.bone_pos(avatar, bone) {
                let d = (p - lip).length();
                if best.is_none_or(|(bd, _)| d < bd) {
                    best = Some((d, p));
                }
            }
        }
        let Some((dist, hand)) = best else {
            return false;
        };
        // Mixamo hang/climb reach overhead; ignore rest/punch binds so idle doesn't teleport.
        // Climb mid-frames drop the reach slightly — allow a softer threshold while weighted.
        let min_reach = 1.35 - 0.35 * (1.0 - weight);
        if hand.y < self.body.position.y + min_reach {
            return false;
        }
        // Overhead hang clips start ~1.5–2m off the lip; still pull them onto it.
        if dist > 2.4 {
            return false;
        }
        let err = (lip - hand) * weight;
        self.body.position.x += err.x.clamp(-1.5, 1.5);
        self.body.position.y += err.y.clamp(-1.5, 1.5);
        true
    }

    /// Exact skeleton joint in world space — `None` if the bone is unmapped.
    pub fn bone_pos(&self, avatar: &Avatar, bone: HumanBone) -> Option<Vec3> {
        let node = avatar.humanoid[bone.index()]?;
        self.world.get(node).map(|m| m.w_axis.truncate())
    }

    /// Capsule that follows two skeleton joints exactly (no invented reach).
    fn skel_capsule(
        &self,
        avatar: &Avatar,
        a: HumanBone,
        b: HumanBone,
        radius: f32,
    ) -> Option<Capsule> {
        Some(Capsule {
            a: self.bone_pos(avatar, a)?,
            b: self.bone_pos(avatar, b)?,
            radius: radius * self.scale.max(0.55),
        })
    }

    fn push_skel(
        &self,
        avatar: &Avatar,
        a: HumanBone,
        b: HumanBone,
        radius: f32,
        out: &mut [Option<Capsule>],
        n: &mut usize,
    ) {
        if *n >= out.len() {
            return;
        }
        if let Some(c) = self.skel_capsule(avatar, a, b, radius) {
            out[*n] = Some(c);
            *n += 1;
        }
    }

    /// Full-body hurtboxes built only from mapped skeleton segments.
    pub fn hurtboxes(&self, avatar: &Avatar) -> [Option<Capsule>; 12] {
        let mut out = [None; 12];
        let mut n = 0;
        let ledge = matches!(self.action, Action::LedgeHang { .. });
        let (head_r, torso_r, arm_r, leg_r) = if ledge {
            (0.10, 0.12, 0.07, 0.04)
        } else {
            (0.11, 0.13, 0.065, 0.085)
        };

        self.push_skel(
            avatar,
            HumanBone::Neck,
            HumanBone::Head,
            head_r,
            &mut out,
            &mut n,
        );
        if out.iter().all(|c| c.is_none()) {
            self.push_skel(
                avatar,
                HumanBone::Chest,
                HumanBone::Head,
                head_r,
                &mut out,
                &mut n,
            );
        }
        self.push_skel(
            avatar,
            HumanBone::Hips,
            HumanBone::Chest,
            torso_r,
            &mut out,
            &mut n,
        );
        self.push_skel(
            avatar,
            HumanBone::Chest,
            HumanBone::Neck,
            torso_r * 0.85,
            &mut out,
            &mut n,
        );

        for (u, l, h) in [
            (
                HumanBone::LeftUpperArm,
                HumanBone::LeftLowerArm,
                HumanBone::LeftHand,
            ),
            (
                HumanBone::RightUpperArm,
                HumanBone::RightLowerArm,
                HumanBone::RightHand,
            ),
        ] {
            self.push_skel(avatar, u, l, arm_r, &mut out, &mut n);
            self.push_skel(avatar, l, h, arm_r * 0.92, &mut out, &mut n);
        }

        if !ledge {
            for (u, l, f) in [
                (
                    HumanBone::LeftUpperLeg,
                    HumanBone::LeftLowerLeg,
                    HumanBone::LeftFoot,
                ),
                (
                    HumanBone::RightUpperLeg,
                    HumanBone::RightLowerLeg,
                    HumanBone::RightFoot,
                ),
            ] {
                self.push_skel(avatar, u, l, leg_r, &mut out, &mut n);
                self.push_skel(avatar, l, f, leg_r * 0.9, &mut out, &mut n);
            }
        }
        out
    }

    pub fn active_hitbox(&self, avatar: &Avatar) -> Option<(MoveKind, u32, Capsule)> {
        let (kind, swing_id, caps) = self.active_hitboxes(avatar)?;
        caps.into_iter()
            .flatten()
            .next()
            .map(|c| (kind, swing_id, c))
    }

    /// Strike capsules from the live skeleton only — no phantom reach past the fist/foot.
    pub fn active_hitboxes(
        &self,
        avatar: &Avatar,
    ) -> Option<(MoveKind, u32, [Option<Capsule>; 4])> {
        let Action::Attack {
            kind,
            timer,
            swing_id,
        } = self.action
        else {
            return None;
        };
        let data = kind.data_ex(self.is_dash_attack);
        if timer < data.startup || timer > data.startup + data.active {
            return None;
        }

        let mut caps = [None; 4];
        let mut n = 0;
        let fist_r = 0.09;
        let foot_r = 0.10;
        let shin_r = 0.085;

        match kind {
            MoveKind::Jab => {
                if Self::jab_step_uses_legs(self.jab_chain) {
                    let lead = if self.jab_chain >= 5 {
                        // Finisher roundhouse: both legs so the kick reads.
                        [
                            (
                                HumanBone::RightUpperLeg,
                                HumanBone::RightLowerLeg,
                                HumanBone::RightFoot,
                            ),
                            (
                                HumanBone::LeftUpperLeg,
                                HumanBone::LeftLowerLeg,
                                HumanBone::LeftFoot,
                            ),
                        ]
                        .as_slice()
                    } else {
                        [(
                            HumanBone::RightUpperLeg,
                            HumanBone::RightLowerLeg,
                            HumanBone::RightFoot,
                        )]
                        .as_slice()
                    };
                    for &(u, l, f) in lead {
                        self.push_skel(avatar, u, l, shin_r, &mut caps, &mut n);
                        self.push_skel(avatar, l, f, foot_r, &mut caps, &mut n);
                    }
                } else if self.jab_chain == 4 {
                    // Uppercut: lead fist + forearm rising.
                    self.push_skel(
                        avatar,
                        HumanBone::RightUpperArm,
                        HumanBone::RightLowerArm,
                        fist_r,
                        &mut caps,
                        &mut n,
                    );
                    self.push_skel(
                        avatar,
                        HumanBone::RightLowerArm,
                        HumanBone::RightHand,
                        fist_r * 1.05,
                        &mut caps,
                        &mut n,
                    );
                } else {
                    self.push_skel(
                        avatar,
                        HumanBone::RightUpperArm,
                        HumanBone::RightLowerArm,
                        fist_r * 0.85,
                        &mut caps,
                        &mut n,
                    );
                    self.push_skel(
                        avatar,
                        HumanBone::RightLowerArm,
                        HumanBone::RightHand,
                        fist_r,
                        &mut caps,
                        &mut n,
                    );
                    if self.jab_chain == 2 {
                        // Hook: both fists so the swing fills space.
                        self.push_skel(
                            avatar,
                            HumanBone::LeftLowerArm,
                            HumanBone::LeftHand,
                            fist_r * 0.9,
                            &mut caps,
                            &mut n,
                        );
                    }
                }
            }
            MoveKind::Smash
            | MoveKind::FTilt
            | MoveKind::SpecialS
            | MoveKind::UpTilt
            | MoveKind::UpSmash
            | MoveKind::Fair
            | MoveKind::Uair => {
                self.push_skel(
                    avatar,
                    HumanBone::RightUpperLeg,
                    HumanBone::RightLowerLeg,
                    shin_r,
                    &mut caps,
                    &mut n,
                );
                self.push_skel(
                    avatar,
                    HumanBone::RightLowerLeg,
                    HumanBone::RightFoot,
                    foot_r,
                    &mut caps,
                    &mut n,
                );
            }
            MoveKind::Bair => {
                // Back aerial: trailing leg/foot (still skeleton-exact).
                self.push_skel(
                    avatar,
                    HumanBone::LeftUpperLeg,
                    HumanBone::LeftLowerLeg,
                    shin_r,
                    &mut caps,
                    &mut n,
                );
                self.push_skel(
                    avatar,
                    HumanBone::LeftLowerLeg,
                    HumanBone::LeftFoot,
                    foot_r,
                    &mut caps,
                    &mut n,
                );
            }
            MoveKind::DownSweep | MoveKind::DownSmash | MoveKind::Nair | MoveKind::Slide => {
                for (u, l, f) in [
                    (
                        HumanBone::RightUpperLeg,
                        HumanBone::RightLowerLeg,
                        HumanBone::RightFoot,
                    ),
                    (
                        HumanBone::LeftUpperLeg,
                        HumanBone::LeftLowerLeg,
                        HumanBone::LeftFoot,
                    ),
                ] {
                    self.push_skel(avatar, u, l, shin_r, &mut caps, &mut n);
                    self.push_skel(avatar, l, f, foot_r, &mut caps, &mut n);
                }
            }
            MoveKind::Dair | MoveKind::Dive => {
                for (u, l, f) in [
                    (
                        HumanBone::RightUpperLeg,
                        HumanBone::RightLowerLeg,
                        HumanBone::RightFoot,
                    ),
                    (
                        HumanBone::LeftUpperLeg,
                        HumanBone::LeftLowerLeg,
                        HumanBone::LeftFoot,
                    ),
                ] {
                    self.push_skel(avatar, l, f, foot_r, &mut caps, &mut n);
                    self.push_skel(avatar, u, l, shin_r * 0.9, &mut caps, &mut n);
                }
            }
            MoveKind::Grab => {
                self.push_skel(
                    avatar,
                    HumanBone::RightLowerArm,
                    HumanBone::RightHand,
                    fist_r * 1.05,
                    &mut caps,
                    &mut n,
                );
                self.push_skel(
                    avatar,
                    HumanBone::LeftLowerArm,
                    HumanBone::LeftHand,
                    fist_r * 1.05,
                    &mut caps,
                    &mut n,
                );
            }
            MoveKind::SpecialN => {}
            MoveKind::SpecialU => {
                self.push_skel(
                    avatar,
                    HumanBone::Hips,
                    HumanBone::Chest,
                    0.14,
                    &mut caps,
                    &mut n,
                );
                self.push_skel(
                    avatar,
                    HumanBone::Chest,
                    HumanBone::Head,
                    0.12,
                    &mut caps,
                    &mut n,
                );
            }
            MoveKind::SpecialD => {
                if !self.spec.kit.counters() {
                    self.push_skel(
                        avatar,
                        HumanBone::LeftFoot,
                        HumanBone::RightFoot,
                        0.16,
                        &mut caps,
                        &mut n,
                    );
                    self.push_skel(
                        avatar,
                        HumanBone::Hips,
                        HumanBone::Chest,
                        0.14,
                        &mut caps,
                        &mut n,
                    );
                }
            }
        }

        if caps.iter().all(|c| c.is_none()) {
            return None;
        }
        Some((kind, swing_id, caps))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::specials::{resolve_grabs, step_projectiles, Projectile};
    use motor_core::{Skeleton, Transform};

    fn dummy_avatar() -> Avatar {
        // Arms/legs along -Z (VRM0 forward). `faces_negative_z` must be true so
        // facing_fix + yaw map those limbs onto the fighter's facing ±X.
        let names = vec![
            "hips".into(),
            "chest".into(),
            "neck".into(),
            "head".into(),
            "r_upper_arm".into(),
            "r_lower_arm".into(),
            "r_hand".into(),
            "l_upper_arm".into(),
            "l_lower_arm".into(),
            "l_hand".into(),
            "r_upper_leg".into(),
            "r_lower_leg".into(),
            "r_foot".into(),
            "l_upper_leg".into(),
            "l_lower_leg".into(),
            "l_foot".into(),
        ];
        let parents = vec![
            None,
            Some(0),
            Some(1),
            Some(2),
            Some(1),
            Some(4),
            Some(5),
            Some(1),
            Some(7),
            Some(8),
            Some(0),
            Some(10),
            Some(11),
            Some(0),
            Some(13),
            Some(14),
        ];
        let t = |x: f32, y: f32, z: f32| Transform {
            translation: Vec3::new(x, y, z),
            ..Transform::IDENTITY
        };
        let locals = vec![
            t(0.0, 0.90, 0.0),
            t(0.0, 0.28, 0.0),
            t(0.0, 0.22, 0.0),
            t(0.0, 0.14, 0.0),
            // Arms already at full punch so combat tests match active-frame contact.
            t(0.14, 0.14, 0.0),
            t(0.0, 0.0, -0.34),
            t(0.0, 0.0, -0.32),
            t(-0.14, 0.14, 0.0),
            t(0.0, 0.0, -0.34),
            t(0.0, 0.0, -0.32),
            // Legs kicked forward for sweeps / kicks at duel spacing.
            t(0.08, -0.04, 0.0),
            t(0.0, -0.18, -0.34),
            t(0.0, -0.16, -0.34),
            t(-0.08, -0.04, 0.0),
            t(0.0, -0.18, -0.34),
            t(0.0, -0.16, -0.34),
        ];
        let skeleton = Skeleton::new(names, parents, locals).unwrap();
        let mut humanoid = [None; HumanBone::COUNT];
        humanoid[HumanBone::Hips.index()] = Some(0);
        humanoid[HumanBone::Chest.index()] = Some(1);
        humanoid[HumanBone::Neck.index()] = Some(2);
        humanoid[HumanBone::Head.index()] = Some(3);
        humanoid[HumanBone::RightUpperArm.index()] = Some(4);
        humanoid[HumanBone::RightLowerArm.index()] = Some(5);
        humanoid[HumanBone::RightHand.index()] = Some(6);
        humanoid[HumanBone::LeftUpperArm.index()] = Some(7);
        humanoid[HumanBone::LeftLowerArm.index()] = Some(8);
        humanoid[HumanBone::LeftHand.index()] = Some(9);
        humanoid[HumanBone::RightUpperLeg.index()] = Some(10);
        humanoid[HumanBone::RightLowerLeg.index()] = Some(11);
        humanoid[HumanBone::RightFoot.index()] = Some(12);
        humanoid[HumanBone::LeftUpperLeg.index()] = Some(13);
        humanoid[HumanBone::LeftLowerLeg.index()] = Some(14);
        humanoid[HumanBone::LeftFoot.index()] = Some(15);
        Avatar {
            name: "test".into(),
            skeleton,
            humanoid,
            faces_negative_z: true,
            joints: (0..16).collect(),
            inverse_bind: vec![Mat4::IDENTITY; 16],
            vertices: Vec::new(),
            indices: Vec::new(),
            parts: Vec::new(),
            materials: Vec::new(),
            images: Vec::new(),
            bounds_min: Vec3::ZERO,
            bounds_max: Vec3::new(0.5, 1.65, 0.5),
            springs: Vec::new(),
            collider_groups: Vec::new(),
            blink: Vec::new(),
            mouth: Vec::new(),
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
            walk_to_run: one(false),
            run: one(true),
            jump: one(false),
            double_jump: one(false),
            fall: one(false),
            land: one(false),
            crouch: one(true),
            jab: one(false),
            jab2: one(false),
            smash: one(false),
            ftilt: one(false),
            nair: one(false),
            fair: one(false),
            bair: one(false),
            up_atk: one(false),
            down_atk: one(false),
            dair: one(false),
            dodge: one(false),
            shield: one(true),
            grab: one(false),
            throw: one(false),
            crouch_walk: one(true),
            special_n: one(false),
            special_u: one(false),
            dash_atk: one(false),
            slide: one(false),
            ledge_grab: one(false),
            ledge_hang: one(true),
            ledge_climb: one(false),
            dive: one(false),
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
        // Holding the button through the rise makes the first jump a full hop.
        let held = Input {
            jump_held: true,
            ..Default::default()
        };
        f.step(
            &avatar,
            &clips,
            &stage,
            Input { jump: true, ..held },
            STEP,
            true,
        );
        for _ in 0..14 {
            f.step(&avatar, &clips, &stage, held, STEP, true);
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
            sprint: true,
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
    fn wasd_walks_and_shift_sprints_with_walk_to_run() {
        let avatar = dummy_avatar();
        let mut clips = dummy_clips();
        clips.walk_to_run = HumanoidClip {
            name: "w2r".into(),
            fps: 30.0,
            rotations: vec![None; HumanBone::COUNT],
            hips: vec![Vec3::Y; 12],
            looping: false,
        };
        let stage = StageGeometry::default();
        let mut f = test_fighter(&avatar, 0.0, true);
        let walk = Input {
            move_x: 1.0,
            ..Default::default()
        };
        for _ in 0..20 {
            f.step(&avatar, &clips, &stage, walk, STEP, true);
        }
        assert!(
            matches!(f.action, Action::Walk),
            "WASD alone should walk, got {:?}",
            f.action
        );
        assert!(
            f.body.velocity.x.abs() <= f.spec.walk_speed + 0.35,
            "walk speed too high: {}",
            f.body.velocity.x
        );
        let sprint = Input {
            move_x: 1.0,
            sprint: true,
            ..Default::default()
        };
        f.step(&avatar, &clips, &stage, sprint, STEP, true);
        assert!(
            matches!(f.action, Action::WalkToRun { .. } | Action::Run),
            "Shift should enter walk-to-run or run, got {:?}",
            f.action
        );
        for _ in 0..40 {
            f.step(&avatar, &clips, &stage, sprint, STEP, true);
        }
        assert!(
            matches!(f.action, Action::Run),
            "after transition should run, got {:?}",
            f.action
        );
        assert!(
            f.body.velocity.x.abs() > f.spec.walk_speed + 0.4,
            "sprint should exceed walk speed: {}",
            f.body.velocity.x
        );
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
        {
            let data = MoveKind::UpTilt.data();
            let into_active = data.startup + data.active * 0.5;
            let frames = ((into_active / STEP).ceil() as i32 + 1).max(1);
            for _ in 0..frames {
                up_f.step(&avatar, &clips, &stage, Input::default(), STEP, true);
            }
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
        {
            let data = MoveKind::DownSweep.data();
            let into_active = data.startup + data.active * 0.5;
            let frames = ((into_active / STEP).ceil() as i32 + 1).max(1);
            for _ in 0..frames {
                sweep_f.step(&avatar, &clips, &stage, Input::default(), STEP, true);
            }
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
        {
            let data = MoveKind::Uair.data();
            let into_active = data.startup + data.active * 0.5;
            let frames = ((into_active / STEP).ceil() as i32 + 1).max(1);
            for _ in 0..frames {
                uair_f.step(&avatar, &clips, &stage, Input::default(), STEP, true);
            }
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
            0.48,
            false,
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
            &[&avatar, &avatar],
            &stage,
            &mut events,
            &mut bursts,
            None,
        );
        assert!(fighters[1].percent > 0.0);
        assert!(events
            .iter()
            .any(|e| matches!(e, crate::combat::CombatEvent::Hit { defender: 1, .. })));
    }

    #[test]
    fn ledge_grab_then_climb_saves_recovering_fighter() {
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
        assert!(
            matches!(f.action, Action::LedgeHang { .. }),
            "expected ledge hang, got {:?}",
            f.action
        );
        assert_eq!(f.body.air_jumps, 1);
        assert!(f.invuln > 0.0);

        let climb = Input {
            up: true,
            ..Input::default()
        };
        f.step(&avatar, &clips, &stage, climb, STEP, true);
        assert!(matches!(f.action, Action::LedgeClimb { .. }));
        for _ in 0..80 {
            f.step(&avatar, &clips, &stage, Input::default(), STEP, true);
        }
        assert!(f.body.grounded, "climb should plant on the deck");
        assert!(f.body.position.y > -0.05);
    }

    #[test]
    fn ledge_jump_and_roll_are_distinct_getups() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let stage = StageGeometry::default();
        let hang = |f: &mut Fighter| {
            f.body.grounded = false;
            f.body.position.x = stage.main_floor.min_x - 0.35;
            f.body.position.y = -0.35;
            f.body.velocity = Vec3::new(1.5, -2.5, 0.0);
            f.body.air_jumps = 0;
            f.ledge_cooldown = 0.0;
            f.step(&avatar, &clips, &stage, Input::default(), STEP, true);
            assert!(matches!(f.action, Action::LedgeHang { .. }));
        };
        let mut fj = Fighter::new(
            &avatar,
            FighterSpec::custom("J".into(), "j".into()),
            0.0,
            true,
        )
        .unwrap();
        hang(&mut fj);
        fj.step(
            &avatar,
            &clips,
            &stage,
            Input {
                jump: true,
                ..Input::default()
            },
            STEP,
            true,
        );
        assert!(
            matches!(fj.action, Action::Jump),
            "ledge jump should hop, got {:?}",
            fj.action
        );

        // W sets both up+jump — climb anim must win over the hop.
        let mut fw = Fighter::new(
            &avatar,
            FighterSpec::custom("W".into(), "w".into()),
            0.0,
            true,
        )
        .unwrap();
        hang(&mut fw);
        fw.step(
            &avatar,
            &clips,
            &stage,
            Input {
                up: true,
                jump: true,
                ..Input::default()
            },
            STEP,
            true,
        );
        assert!(
            matches!(fw.action, Action::LedgeClimb { .. }),
            "up+jump (W) should climb with anim, got {:?}",
            fw.action
        );

        let mut fr = Fighter::new(
            &avatar,
            FighterSpec::custom("R".into(), "r".into()),
            0.0,
            true,
        )
        .unwrap();
        hang(&mut fr);
        fr.step(
            &avatar,
            &clips,
            &stage,
            Input {
                shield: true,
                ..Input::default()
            },
            STEP,
            true,
        );
        assert!(
            matches!(fr.action, Action::Dodge { air: false, .. }),
            "ledge roll should dodge onto deck, got {:?}",
            fr.action
        );
        assert!(fr.body.grounded);
    }

    #[test]
    fn aerial_stick_picks_fair_and_bair_without_flipping_on_bair() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let stage = StageGeometry::default();
        let mut fair_f = Fighter::new(
            &avatar,
            FighterSpec::custom("F".into(), "f".into()),
            0.0,
            true,
        )
        .unwrap();
        fair_f.body.grounded = false;
        fair_f.body.face_right = true;
        fair_f.body.position.y = 1.2;
        fair_f.step(
            &avatar,
            &clips,
            &stage,
            Input {
                move_x: 1.0,
                attack: true,
                ..Input::default()
            },
            STEP,
            true,
        );
        assert!(
            matches!(
                fair_f.action,
                Action::Attack {
                    kind: MoveKind::Fair,
                    ..
                }
            ),
            "expected Fair, got {:?}",
            fair_f.action
        );
        assert!(fair_f.body.face_right);

        let mut bair_f = Fighter::new(
            &avatar,
            FighterSpec::custom("B".into(), "b".into()),
            0.0,
            true,
        )
        .unwrap();
        bair_f.body.grounded = false;
        bair_f.body.face_right = true;
        bair_f.body.position.y = 1.2;
        bair_f.step(
            &avatar,
            &clips,
            &stage,
            Input {
                move_x: -1.0,
                attack: true,
                ..Input::default()
            },
            STEP,
            true,
        );
        assert!(
            matches!(
                bair_f.action,
                Action::Attack {
                    kind: MoveKind::Bair,
                    ..
                }
            ),
            "expected Bair, got {:?}",
            bair_f.action
        );
        assert!(
            bair_f.body.face_right,
            "Bair must keep facing; got face_right={}",
            bair_f.body.face_right
        );
    }

    #[test]
    fn soft_stick_is_ftilt_and_hold_up_charges_up_smash() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let stage = StageGeometry::default();
        let mut ft = Fighter::new(
            &avatar,
            FighterSpec::custom("T".into(), "t".into()),
            0.0,
            true,
        )
        .unwrap();
        ft.step(
            &avatar,
            &clips,
            &stage,
            Input {
                move_x: 0.45,
                attack: true,
                ..Input::default()
            },
            STEP,
            true,
        );
        assert!(
            matches!(
                ft.action,
                Action::Attack {
                    kind: MoveKind::FTilt,
                    ..
                }
            ),
            "expected FTilt, got {:?}",
            ft.action
        );

        let mut us = Fighter::new(
            &avatar,
            FighterSpec::custom("U".into(), "u".into()),
            0.0,
            true,
        )
        .unwrap();
        // Sustained A hold (no press frame) + up arms up-smash charge.
        us.step(
            &avatar,
            &clips,
            &stage,
            Input {
                up: true,
                attack_held: true,
                ..Input::default()
            },
            STEP,
            true,
        );
        assert!(
            matches!(
                us.action,
                Action::ChargeSmash {
                    dir: SmashDir::Up,
                    ..
                }
            ),
            "expected Up smash charge, got {:?}",
            us.action
        );
        // Fresh up+A must stay an up-tilt, not a charge.
        let mut ut = Fighter::new(
            &avatar,
            FighterSpec::custom("UT".into(), "ut".into()),
            0.0,
            true,
        )
        .unwrap();
        ut.step(
            &avatar,
            &clips,
            &stage,
            Input {
                up: true,
                attack: true,
                attack_held: true,
                ..Input::default()
            },
            STEP,
            true,
        );
        assert!(
            matches!(
                ut.action,
                Action::Attack {
                    kind: MoveKind::UpTilt,
                    ..
                }
            ),
            "up+A tap should be UpTilt, got {:?}",
            ut.action
        );
    }

    #[test]
    fn rising_recovery_can_sweetspot_the_ledge() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let stage = StageGeometry::default();
        let edge = stage.main_floor.min_x;
        let mut f = Fighter::new(
            &avatar,
            FighterSpec::custom("Test".into(), "t".into()),
            edge - 0.55,
            true,
        )
        .unwrap();
        f.body.grounded = false;
        f.body.position.y = -1.2;
        f.body.velocity = Vec3::new(2.0, 4.5, 0.0);
        f.body.air_jumps = 0;
        let mut grabbed = false;
        for _ in 0..45 {
            f.step(&avatar, &clips, &stage, Input::default(), STEP, true);
            if matches!(f.action, Action::LedgeHang { .. }) {
                grabbed = true;
                break;
            }
        }
        assert!(
            grabbed,
            "rising recovery should sweetspot the lip, got {:?}",
            f.action
        );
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
            0.48,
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
            &[&avatar, &avatar],
            &stage,
            &mut events,
            &mut bursts,
            None,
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
        // Spacing where both fully-extended fists meet on the fight plane.
        let mut f0 = Fighter::new(
            &avatar,
            FighterSpec::custom("A".into(), "a".into()),
            -0.60,
            true,
        )
        .unwrap();
        let mut f1 = Fighter::new(
            &avatar,
            FighterSpec::custom("B".into(), "b".into()),
            0.60,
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
            &[&avatar, &avatar],
            &stage,
            &mut events,
            &mut bursts,
            None,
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
        {
            let data = MoveKind::Smash.data();
            let into_active = data.startup + data.active * 0.5;
            let frames = ((into_active / STEP).ceil() as i32 + 2).max(1);
            for _ in 0..frames {
                att.step(&avatar, &clips, &stage, Input::default(), STEP, true);
                def.update_world(&avatar, STEP);
            }
        }
        let mut fighters = [att, def];
        let mut events = Vec::new();
        let mut bursts = Vec::new();
        crate::combat::resolve_combat(
            &mut fighters,
            &[&avatar, &avatar],
            &stage,
            &mut events,
            &mut bursts,
            None,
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
        let mut grabbed = false;
        let mut climb_started = false;
        for _ in 0..400 {
            let input = if climb_started {
                Input::default()
            } else if grabbed {
                Input {
                    up: true,
                    ..Input::default()
                }
            } else {
                right
            };
            f.step(&avatar, &clips, &stage, input, STEP, true);
            if matches!(f.action, Action::LedgeHang { .. }) {
                grabbed = true;
            }
            if matches!(f.action, Action::LedgeClimb { .. }) {
                climb_started = true;
            }
            if matches!(f.action, Action::Idle) && climb_started && f.body.grounded {
                break;
            }
        }
        assert!(grabbed, "never grabbed the island ledge");
        assert!(
            climb_started,
            "never started Mixamo climb, action {:?}",
            f.action
        );
        assert!(
            f.body.grounded,
            "should end up standing, pos {:?} action {:?}",
            f.body.position, f.action
        );
        let top = solid.top_at(f.body.position.x).unwrap_or(0.0);
        assert!(
            f.body.position.y > top - 0.35,
            "should be near deck top={top} pos {:?} action {:?}",
            f.body.position,
            f.action
        );
    }

    #[test]
    fn run_plus_control_starts_a_slide_attack() {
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
        f.action = Action::Run;
        f.body.velocity.x = 7.0;
        let slide = Input {
            move_x: 1.0,
            sprint: true,
            slide: true,
            ..Input::default()
        };
        f.step(&avatar, &clips, &stage, slide, STEP, true);
        assert!(
            matches!(
                f.action,
                Action::Attack {
                    kind: MoveKind::Slide,
                    ..
                }
            ),
            "expected slide, got {:?}",
            f.action
        );
        assert!(f.body.velocity.x > 8.0);

        // Momentum alone (Walk + vx) should still derrape — Fortnite feel.
        let mut fw = Fighter::new(
            &avatar,
            FighterSpec::custom("Walk".into(), "w".into()),
            0.0,
            true,
        )
        .unwrap();
        fw.action = Action::Walk;
        fw.body.velocity.x = 3.0;
        fw.step(
            &avatar,
            &clips,
            &stage,
            Input {
                move_x: 1.0,
                slide: true,
                ..Input::default()
            },
            STEP,
            true,
        );
        assert!(
            matches!(
                fw.action,
                Action::Attack {
                    kind: MoveKind::Slide,
                    ..
                }
            ),
            "walk+momentum should slide, got {:?}",
            fw.action
        );
    }

    #[test]
    fn air_down_plus_control_starts_a_dive() {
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
        f.body.grounded = false;
        f.body.position.y = 2.5;
        f.body.velocity = Vec3::new(1.0, 1.0, 0.0);
        f.action = Action::Fall;
        let dive = Input {
            down: true,
            slide: true,
            ..Input::default()
        };
        f.step(&avatar, &clips, &stage, dive, STEP, true);
        assert!(
            matches!(
                f.action,
                Action::Attack {
                    kind: MoveKind::Dive,
                    ..
                }
            ),
            "expected dive, got {:?}",
            f.action
        );
        assert!(f.body.velocity.y < -10.0);
    }

    #[test]
    fn slide_jump_cancels_into_jumpsquat() {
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
        f.action = Action::Attack {
            kind: MoveKind::Slide,
            timer: 0.12,
            swing_id: 1,
        };
        f.body.velocity.x = 10.0;
        let cancel = Input {
            jump: true,
            ..Input::default()
        };
        f.step(&avatar, &clips, &stage, cancel, STEP, true);
        assert!(f.jumpsquat > 0.0, "slide should jump-cancel");
        assert!(f.body.velocity.x > 6.0, "keep slide momentum into the jump");
    }

    #[test]
    fn dive_pops_a_ledge_hanger_through_invuln() {
        let avatar = dummy_avatar();
        let stage = StageGeometry::default();
        let mut att = Fighter::new(
            &avatar,
            FighterSpec::custom("A".into(), "a".into()),
            0.0,
            false,
        )
        .unwrap();
        let mut def = Fighter::new(
            &avatar,
            FighterSpec::custom("B".into(), "b".into()),
            stage.main_floor.min_x - 0.14,
            true,
        )
        .unwrap();
        def.action = Action::LedgeHang {
            edge_x: stage.main_floor.min_x,
            inward: 1.0,
            top: 0.0,
        };
        def.body.position = Vec3::new(stage.main_floor.min_x - 0.14, -0.55, 0.0);
        def.invuln = 0.4;
        def.update_world(&avatar, 0.0);
        att.body.grounded = false;
        // Above the hanger (after hang snap), facing them, feet pointed down.
        att.body.position = Vec3::new(def.body.position.x, def.body.position.y + 0.9, 0.0);
        att.action = Action::Attack {
            kind: MoveKind::Dive,
            timer: MoveKind::Dive.data().startup + 0.02,
            swing_id: 9,
        };
        // faces_negative_z mirrors X/Z rotation signs in the rig — +X folds the
        // bind-forward legs downward onto the hanger below.
        for bone in [
            HumanBone::RightUpperLeg,
            HumanBone::LeftUpperLeg,
            HumanBone::RightLowerLeg,
            HumanBone::LeftLowerLeg,
        ] {
            att.pose.rotations[bone.index()] = Quat::from_rotation_x(1.45);
        }
        att.update_world(&avatar, 0.0);
        let mut fighters = [att, def];
        let mut events = Vec::new();
        let mut bursts = Vec::new();
        crate::combat::resolve_combat(
            &mut fighters,
            &[&avatar, &avatar],
            &stage,
            &mut events,
            &mut bursts,
            None,
        );
        assert!(
            events
                .iter()
                .any(|e| matches!(e, crate::combat::CombatEvent::Hit { defender: 1, .. })),
            "dive should hit through ledge invuln"
        );
        assert!(
            !matches!(fighters[1].action, Action::LedgeHang { .. }),
            "hanger should be knocked off"
        );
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
        assert_eq!(
            f.absorb_shield_hit(3, 10.0, 1.0),
            Some(ShieldOutcome::Blocked)
        );
        assert_eq!(f.percent, 0.0);
        assert!(f.shield_fraction() < 1.0);
        assert!(!matches!(f.action, Action::Hitstun { .. }));
        assert_eq!(
            f.absorb_shield_hit(4, 500.0, 1.0),
            Some(ShieldOutcome::Broke)
        );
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
                &[&avatar, &avatar],
                STEP,
                &mut bursts,
                None,
            );
            landed += hits.hits.len();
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
                &[&avatar, &avatar],
                STEP,
                &mut bursts,
                None,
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
                &[&avatar, &avatar],
                STEP,
                &mut bursts,
                None,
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
        let ([mut att, mut def], stage, avatar) = duel(Kit::Blade, 0.48);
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
            &[&avatar, &avatar],
            &stage,
            &mut events,
            &mut bursts,
            None,
        );
        assert_eq!(fighters[1].percent, 0.0);
        assert!(fighters[0].percent > 5.0, "got {}", fighters[0].percent);
    }

    #[test]
    fn grab_attack_has_a_full_reach_window() {
        let data = MoveKind::Grab.data();
        assert!(
            data.active >= 0.2,
            "grab active frames too short: {}",
            data.active
        );
        assert!(
            data.duration >= 0.5,
            "grab recovery truncates the reach: {}",
            data.duration
        );
        let mut pose = HumanoidPose::rest();
        Fighter::apply_grab_reach(&mut pose, 0.5);
        let arm = pose.rotations[HumanBone::RightUpperArm.index()];
        assert!(
            arm.angle_between(glam::Quat::IDENTITY) > 0.4,
            "mid-grab should extend the arms"
        );
        let mut hold = HumanoidPose::rest();
        Fighter::apply_grab_hold(&mut hold, 0.0, 0.0);
        assert!(
            hold.rotations[HumanBone::LeftUpperArm.index()].angle_between(glam::Quat::IDENTITY)
                > 0.35,
            "grab hold should clinch both arms"
        );
        let mut victim = HumanoidPose::rest();
        Fighter::apply_grabbed_victim(&mut victim, 0.0, 0.5);
        assert!(
            victim.rotations[HumanBone::RightUpperArm.index()].angle_between(glam::Quat::IDENTITY)
                > 0.4,
            "grabbed victim should raise arms against the clinch"
        );
    }

    #[test]
    fn grab_beats_shield_and_holds() {
        let ([mut att, mut def], stage, avatar) = duel(Kit::Blade, 0.48);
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
            &[&avatar, &avatar],
            &stage,
            &mut events,
            &mut bursts,
            None,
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
            // Stick alone must not free the grab; mashing buttons is the escape route.
            fighters[1].step(
                &avatar,
                &clips,
                &stage,
                Input {
                    move_x: 1.0,
                    ..Default::default()
                },
                STEP,
                true,
            );
            resolve_grabs(&mut fighters, &mut bursts, STEP);
        }
        assert!(fighters[1].grabbed_timer > 0.0);
        // Clinch pin sits between the grabber's hands (~0.55m fallback without a real rig).
        let pin = fighters[0].clinch_pin().x;
        assert!(
            (fighters[1].body.position.x - pin).abs() < 0.02,
            "victim should snap to clinch pin {pin}, got {}",
            fighters[1].body.position.x
        );
        assert!(!fighters[1].body.face_right, "victim faces the grabber");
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

    fn test_fighter(avatar: &Avatar, x: f32, face_right: bool) -> Fighter {
        Fighter::new(
            avatar,
            FighterSpec::custom("Test".into(), "t".into()),
            x,
            face_right,
        )
        .unwrap()
    }

    #[test]
    fn jab_chains_into_a_five_hit_mash_combo() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let stage = StageGeometry::default();
        let mut f = test_fighter(&avatar, 0.0, true);
        f.jab_chain = 1;
        let data = MoveKind::Jab.data();
        // First punch must nearly finish; later hits cancel mid-active.
        let first_link = data.startup + data.active * 0.95;
        let later_link = data.startup + data.active * 0.5;
        assert!(Fighter::jab_combo_link_open(first_link, 1));
        assert!(!Fighter::jab_combo_link_open(later_link, 1));
        assert!(Fighter::jab_combo_link_open(later_link, 2));

        for next in 2..=5 {
            let link_t = if next == 2 { first_link } else { later_link };
            f.action = Action::Attack {
                kind: MoveKind::Jab,
                timer: link_t,
                swing_id: next as u32,
            };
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
            assert_eq!(f.jab_chain, next);
            let link_in = data.startup * JAB_LINK_IN;
            assert!(
                matches!(
                    f.action,
                    Action::Attack {
                        kind: MoveKind::Jab,
                        timer,
                        ..
                    } if (timer - link_in).abs() < STEP * 1.5
                ),
                "linked jab should enter mid-windup, not frame 0"
            );
            assert!(f.jab_anim_blend > 0.05, "soft blend should open on link");
        }
        assert!(f.jab_finisher_mult() > 1.3);
        assert!(f.jab_combo_launch_angle(34.0) > 40.0);
        assert!(Fighter::jab_step_uses_legs(3));
        assert!(Fighter::jab_step_uses_legs(5));
        assert!(!Fighter::jab_step_uses_legs(1));
        // Linked sampling must start past the clip head so the string doesn't rewind.
        let clip = HumanoidClip {
            name: "jab".into(),
            fps: 30.0,
            rotations: vec![None; HumanBone::COUNT],
            hips: vec![Vec3::Y; 30],
            looping: false,
        };
        let t0 = Fighter::jab_combo_anim_t(0.0, data.duration, &clip, 3);
        assert!(t0 > 0.15 * clip.duration());
    }

    #[test]
    fn jab_move_lasts_long_enough_for_the_full_clip() {
        let data = MoveKind::Jab.data();
        assert!(
            data.duration >= 0.55 && data.duration <= 0.72,
            "jab duration {} should compress the full swing, not crawl or chop it",
            data.duration
        );
        // Active window must cover the mid-clip impact (≈55–65% of the move).
        let impact = data.duration * 0.60;
        assert!(
            impact >= data.startup && impact <= data.startup + data.active,
            "jab impact at {impact:.3} outside active {}..{}",
            data.startup,
            data.startup + data.active
        );
        let clip = HumanoidClip {
            name: "jab".into(),
            fps: 30.0,
            rotations: vec![None; HumanBone::COUNT],
            hips: vec![Vec3::Y; 33],
            looping: false,
        };
        let t0 = Fighter::attack_anim_t(0.0, data.duration, &clip);
        let t1 = Fighter::attack_anim_t(data.duration, data.duration, &clip);
        assert_eq!(t0, 0.0);
        assert!(
            (t1 - clip.duration()).abs() < 0.001,
            "end of jab should sample end of clip, got {t1}"
        );
    }

    #[test]
    fn grounded_idle_plants_toes_near_the_stage() {
        let avatar = dummy_avatar();
        let mut clips = dummy_clips();
        clips.idle.hips = vec![Vec3::Y];
        clips.idle.looping = true;
        let stage = StageGeometry::default();
        let mut f = test_fighter(&avatar, 0.0, true);
        f.body.grounded = true;
        f.action = Action::Idle;
        f.posed = false;
        for _ in 0..8 {
            f.step(&avatar, &clips, &stage, Input::default(), STEP, true);
        }
        assert!(f.body.grounded);
        if let Some(low) = Fighter::lowest_support_y_from(&avatar, &f.world) {
            let target = f.body.position.y + f.sole_clearance;
            assert!(
                (low - target).abs() < 0.05,
                "support bone y={low} target={target} sole_clearance={}",
                f.sole_clearance
            );
        }
    }

    #[test]
    fn foot_plant_targets_elevated_platforms_not_world_zero() {
        let avatar = dummy_avatar();
        let mut clips = dummy_clips();
        clips.idle.hips = vec![Vec3::Y];
        clips.idle.looping = true;
        let stage = StageGeometry::for_kind(crate::stage::StageKind::Colosseum);
        let mut f = test_fighter(&avatar, 0.0, true);
        f.body.grounded = true;
        f.body.on_platform = true;
        f.body.position.y = 2.15;
        f.action = Action::Idle;
        f.posed = false;
        for _ in 0..8 {
            f.step(&avatar, &clips, &stage, Input::default(), STEP, true);
        }
        if let Some(low) = Fighter::lowest_support_y_from(&avatar, &f.world) {
            let target = f.body.position.y + f.sole_clearance;
            assert!(
                (low - target).abs() < 0.08,
                "platform plant missed: low={low} target={target} plant={}",
                f.foot_plant
            );
        }
        assert!(
            f.foot_plant < 0.5,
            "plant should not clamp from absolute Y, got {}",
            f.foot_plant
        );
    }

    #[test]
    fn crouch_pose_pulls_hips_down() {
        let avatar = dummy_avatar();
        let mut clips = dummy_clips();
        // Fake a standing-height idle and a deep crouch clip.
        clips.idle.hips = vec![Vec3::Y];
        clips.crouch.hips = vec![Vec3::new(0.0, 0.48, 0.0)];
        clips.crouch.looping = true;
        let stage = StageGeometry::default();
        let mut f = test_fighter(&avatar, 0.0, true);
        f.body.grounded = true;
        f.action = Action::Idle;
        f.posed = false;
        for _ in 0..12 {
            f.step(
                &avatar,
                &clips,
                &stage,
                Input {
                    down: true,
                    ..Default::default()
                },
                STEP,
                true,
            );
        }
        assert!(f.crouching);
        assert!(
            f.pose.hips.y < 0.75,
            "crouch should lower hips, got {}",
            f.pose.hips.y
        );
    }

    #[test]
    fn smash_and_up_tilt_active_windows_cover_mid_clip_impact() {
        for kind in [
            MoveKind::Smash,
            MoveKind::UpTilt,
            MoveKind::Uair,
            MoveKind::DownSweep,
            MoveKind::Nair,
            MoveKind::Dair,
            MoveKind::SpecialS,
            MoveKind::SpecialU,
        ] {
            let data = kind.data();
            let impact = data.duration * 0.55;
            assert!(
                impact >= data.startup && impact <= data.startup + data.active,
                "{kind:?} impact {impact:.3} outside active {}..{}",
                data.startup,
                data.startup + data.active
            );
        }
        let dash = MoveKind::Smash.data_ex(true);
        let impact = dash.duration * 0.55;
        assert!(
            impact >= dash.startup && impact <= dash.startup + dash.active,
            "dash smash impact {impact:.3} outside active"
        );
    }

    #[test]
    fn jab_hitbox_is_live_through_the_extension() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let stage = StageGeometry::default();
        let mut f = test_fighter(&avatar, 0.0, true);
        f.body.grounded = true;
        f.action = Action::Idle;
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
        assert!(matches!(
            f.action,
            Action::Attack {
                kind: MoveKind::Jab,
                ..
            }
        ));
        let data = MoveKind::Jab.data();
        // Advance into the middle of the active window.
        let target = data.startup + data.active * 0.5;
        let mut t = 0.0;
        while t < target {
            if let Action::Attack { timer, .. } = f.action {
                t = timer;
            }
            f.step(&avatar, &clips, &stage, Input::default(), STEP, true);
        }
        let boxes = f.active_hitboxes(&avatar);
        assert!(
            boxes.is_some(),
            "jab should have a live hitbox mid-extension"
        );
        let (_, _, caps) = boxes.unwrap();
        assert!(caps[0].is_some());
    }

    #[test]
    fn stale_moves_deal_less_after_repeating() {
        let avatar = dummy_avatar();
        let mut f = test_fighter(&avatar, 0.0, true);
        assert_eq!(f.stale_mult(MoveKind::Smash), 1.0);
        for _ in 0..3 {
            f.note_connecting_move(MoveKind::Smash);
        }
        assert!(f.stale_mult(MoveKind::Smash) < 0.85);
        assert_eq!(f.stale_mult(MoveKind::Jab), 1.0);
    }

    #[test]
    fn air_dodge_landing_is_a_waveland() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let stage = StageGeometry::default();
        let mut f = test_fighter(&avatar, 0.0, true);
        f.body.grounded = false;
        f.body.position = Vec3::new(0.0, 0.12, 0.0);
        f.body.velocity = Vec3::new(6.0, -8.0, 0.0);
        f.action = Action::Dodge {
            timer: 0.1,
            air: true,
        };
        f.step(&avatar, &clips, &stage, Input::default(), STEP, true);
        let Action::Land { timer } = f.action else {
            panic!("expected waveland land, got {:?}", f.action);
        };
        assert!(timer <= 0.06, "waveland lag was {timer}");
        assert!(
            f.body.velocity.x.abs() > 4.0,
            "waveland should keep slide, vx={}",
            f.body.velocity.x
        );
    }

    #[test]
    fn down_dodge_on_the_ground_is_a_spot_dodge() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let stage = StageGeometry::default();
        let mut f = test_fighter(&avatar, 0.0, true);
        f.step(
            &avatar,
            &clips,
            &stage,
            Input {
                dodge: true,
                down: true,
                ..Default::default()
            },
            STEP,
            true,
        );
        assert!(matches!(f.action, Action::Dodge { air: false, .. }));
        assert!(
            f.body.velocity.x.abs() < 0.1,
            "spot dodge should not slide, vx={}",
            f.body.velocity.x
        );
    }

    #[test]
    fn mashing_shortens_a_grab() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let stage = StageGeometry::default();
        let mut held = test_fighter(&avatar, 1.0, false);
        held.get_grabbed(1.5);
        let before = held.grabbed_timer;
        held.step(
            &avatar,
            &clips,
            &stage,
            Input {
                attack: true,
                jump: true,
                dodge: true,
                ..Default::default()
            },
            STEP,
            true,
        );
        assert!(
            held.grabbed_timer < before - 0.2,
            "mash should cut grab time: {before} -> {}",
            held.grabbed_timer
        );
    }

    #[test]
    fn running_tap_a_is_a_dash_attack() {
        // Dash attack still requires being in a sprint/run state.
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let stage = StageGeometry::default();
        let mut f = test_fighter(&avatar, 0.0, true);
        f.body.velocity.x = 5.5;
        f.action = Action::Run;
        f.step(
            &avatar,
            &clips,
            &stage,
            Input {
                attack: true,
                move_x: 1.0,
                ..Default::default()
            },
            STEP,
            true,
        );
        assert!(f.is_dash_attack, "expected dash attack from a run tap");
        assert!(matches!(
            f.action,
            Action::Attack {
                kind: MoveKind::Smash,
                ..
            }
        ));
        let dash = MoveKind::Smash.data_ex(true);
        let full = MoveKind::Smash.data();
        assert!(dash.startup < full.startup);
        assert!(dash.damage < full.damage);
    }

    #[test]
    fn dash_dance_reverses_faster_than_normal() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let stage = StageGeometry::default();
        let mut dash = test_fighter(&avatar, 0.0, true);
        let mut crawl = test_fighter(&avatar, 0.0, true);
        dash.body.velocity.x = 5.0;
        crawl.body.velocity.x = 1.5; // under the dash-dance speed gate
        let d0 = dash.body.velocity.x;
        let c0 = crawl.body.velocity.x;
        let rev = Input {
            move_x: -1.0,
            ..Default::default()
        };
        dash.step(&avatar, &clips, &stage, rev, STEP, true);
        crawl.step(&avatar, &clips, &stage, rev, STEP, true);
        let dash_cut = d0 - dash.body.velocity.x;
        let crawl_cut = c0 - crawl.body.velocity.x;
        assert!(
            dash_cut > crawl_cut + 1.5,
            "dash dance should snatch velocity harder: dash_cut={dash_cut} crawl_cut={crawl_cut}"
        );
    }

    #[test]
    fn waveland_sets_sfx_flag() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let stage = StageGeometry::default();
        let mut f = test_fighter(&avatar, 0.0, true);
        f.body.grounded = false;
        f.body.position = Vec3::new(0.0, 0.12, 0.0);
        f.body.velocity = Vec3::new(6.0, -8.0, 0.0);
        f.action = Action::Dodge {
            timer: 0.1,
            air: true,
        };
        f.step(&avatar, &clips, &stage, Input::default(), STEP, true);
        assert!(f.sfx_waveland, "waveland should raise the SFX/popup flag");
    }

    #[test]
    fn grounded_jump_uses_jumpsquat_before_leaving() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let stage = StageGeometry::default();
        let mut f = test_fighter(&avatar, 0.0, true);
        f.step(
            &avatar,
            &clips,
            &stage,
            Input {
                jump: true,
                jump_held: true,
                ..Default::default()
            },
            STEP,
            true,
        );
        assert!(f.body.grounded, "first frame should still be on the ground");
        assert!(f.jumpsquat > 0.0);
        for _ in 0..6 {
            f.step(
                &avatar,
                &clips,
                &stage,
                Input {
                    jump_held: true,
                    ..Default::default()
                },
                STEP,
                true,
            );
        }
        assert!(!f.body.grounded, "jumpsquat should have taken off");
        assert!(matches!(f.action, Action::Jump));
        assert_eq!(f.jumpsquat, 0.0);
    }

    #[test]
    fn early_aerial_autocancels_on_landing() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let stage = StageGeometry::default();
        let mut f = test_fighter(&avatar, 0.0, true);
        f.body.position = Vec3::new(0.0, 0.12, 0.0);
        f.body.velocity = Vec3::new(0.0, -8.0, 0.0);
        f.body.grounded = false;
        f.action = Action::Attack {
            kind: MoveKind::Nair,
            timer: 0.02,
            swing_id: 3,
        };
        assert!(MoveKind::Nair.aerial_autocancels(0.02));
        f.step(&avatar, &clips, &stage, Input::default(), STEP, true);
        let Action::Land { timer } = f.action else {
            panic!("expected autocancel land, got {:?}", f.action);
        };
        assert!(timer <= 0.04, "autocancel lag was {timer}");
    }

    #[test]
    fn pivot_grab_flips_and_steps_in() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let stage = StageGeometry::default();
        let mut f = test_fighter(&avatar, 0.0, true);
        assert!(f.body.face_right);
        f.step(
            &avatar,
            &clips,
            &stage,
            Input {
                grab: true,
                move_x: -1.0,
                ..Default::default()
            },
            STEP,
            true,
        );
        assert!(!f.body.face_right, "pivot grab should turn around");
        assert!(matches!(
            f.action,
            Action::Attack {
                kind: MoveKind::Grab,
                ..
            }
        ));
        assert!(
            f.body.velocity.x < -1.0,
            "pivot grab should step into the turn, vx={}",
            f.body.velocity.x
        );
    }

    #[test]
    fn holding_down_on_the_ground_sets_crouching() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let stage = StageGeometry::default();
        let mut f = test_fighter(&avatar, 0.0, true);
        f.body.grounded = true;
        f.action = Action::Idle;
        for _ in 0..4 {
            f.step(
                &avatar,
                &clips,
                &stage,
                Input {
                    down: true,
                    ..Default::default()
                },
                STEP,
                true,
            );
        }
        assert!(f.body.grounded, "should stay grounded while crouching");
        assert!(f.crouching, "holding S/down must set crouching");
        assert!(matches!(
            f.action,
            Action::Idle | Action::Walk | Action::Run
        ));
    }

    #[test]
    fn crouch_walk_stays_slow_and_does_not_run() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let stage = StageGeometry::default();
        let mut f = test_fighter(&avatar, 0.0, true);
        f.body.grounded = true;
        f.action = Action::Idle;
        for _ in 0..30 {
            f.step(
                &avatar,
                &clips,
                &stage,
                Input {
                    down: true,
                    move_x: 1.0,
                    ..Default::default()
                },
                STEP,
                true,
            );
        }
        assert!(f.crouching);
        assert!(
            matches!(f.action, Action::Walk),
            "crouch move must stay Walk, got {:?}",
            f.action
        );
        let cap = f.spec.walk_speed * CROUCH_MOVE_SCALE + 0.35;
        assert!(
            f.body.velocity.x.abs() <= cap,
            "crouch walk too fast: vx={} cap={}",
            f.body.velocity.x,
            cap
        );
    }

    #[test]
    fn crouch_cancel_softens_a_grounded_hit() {
        let avatar = dummy_avatar();
        let mut standing = test_fighter(&avatar, 0.0, true);
        let mut crouching = test_fighter(&avatar, 0.0, true);
        crouching.crouching = true;
        let launch = Vec3::new(10.0, 4.0, 0.0);
        assert!(standing.apply_hit(1, 12.0, launch, 0.08, 0.5, true));
        assert!(crouching.apply_hit(1, 12.0, launch, 0.08, 0.5, true));
        assert!(
            crouching.body.velocity.length() < standing.body.velocity.length() * 0.7,
            "crouch kb {} vs stand {}",
            crouching.body.velocity.length(),
            standing.body.velocity.length()
        );
        assert!(matches!(crouching.action, Action::Hitstun { .. }));
        assert!(matches!(standing.action, Action::Tumble { .. }));
    }

    #[test]
    fn special_n_b_reverses_during_startup() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let stage = StageGeometry::default();
        let mut f = test_fighter(&avatar, 0.0, true);
        f.body.grounded = false;
        f.body.face_right = true;
        f.action = Action::Attack {
            kind: MoveKind::SpecialN,
            timer: 0.02,
            swing_id: 3,
        };
        f.step(
            &avatar,
            &clips,
            &stage,
            Input {
                move_x: -1.0,
                ..Default::default()
            },
            STEP,
            true,
        );
        assert!(!f.body.face_right, "B-reverse should flip facing");
        assert!(f.body.velocity.x < 0.0, "B-reverse should kick left");
    }

    #[test]
    fn tumble_landing_can_getup_attack() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let stage = StageGeometry::default();
        let mut f = test_fighter(&avatar, 0.0, true);
        f.getup_land = true;
        f.action = Action::Land { timer: 0.2 };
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
        assert!(
            matches!(
                f.action,
                Action::Attack {
                    kind: MoveKind::Jab,
                    ..
                }
            ),
            "getup should jab, got {:?}",
            f.action
        );
        assert!(f.invuln > 0.0);
        assert!(!f.getup_land);
    }

    #[test]
    fn charging_smash_cancels_into_shield() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let stage = StageGeometry::default();
        let mut f = test_fighter(&avatar, 0.0, true);
        f.action = Action::ChargeSmash {
            timer: 0.2,
            dir: SmashDir::Forward,
        };
        f.step(
            &avatar,
            &clips,
            &stage,
            Input {
                shield: true,
                attack_held: true,
                ..Default::default()
            },
            STEP,
            true,
        );
        assert!(f.is_shielding(), "charge should cancel into shield");
        assert!(matches!(
            f.action,
            Action::Idle | Action::Walk | Action::Run
        ));
    }

    #[test]
    fn jab_cancels_into_a_grab() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let stage = StageGeometry::default();
        let mut f = test_fighter(&avatar, 0.0, true);
        f.action = Action::Attack {
            kind: MoveKind::Jab,
            timer: 0.05,
            swing_id: 2,
        };
        f.step(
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
        assert!(
            matches!(
                f.action,
                Action::Attack {
                    kind: MoveKind::Grab,
                    ..
                }
            ),
            "jab should cancel into grab, got {:?}",
            f.action
        );
    }

    #[test]
    fn wall_tech_bounces_off_the_island_hull() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let (mut f, stage) = island_fighter(0.0);
        let solid = stage.solid.as_ref().unwrap();
        // Place just outside the left hull facing into it while tumbling.
        let tip = solid.min_x();
        f.body.grounded = false;
        f.body.position = Vec3::new(tip - 0.55, -3.0, 0.0);
        f.body.velocity = Vec3::new(6.0, -1.0, 0.0);
        f.action = Action::Tumble { timer: 0.8 };
        f.buf_dodge = 0.1;
        for _ in 0..30 {
            f.step(&avatar, &clips, &stage, Input::default(), STEP, true);
            if f.sfx_tech {
                break;
            }
        }
        assert!(f.sfx_tech, "expected a wall tech");
        assert!(
            f.body.velocity.x < -1.0,
            "tech should bounce left away from the hull, vx={}",
            f.body.velocity.x
        );
        assert!(f.invuln > 0.0);
    }

    #[test]
    fn wall_jump_kicks_off_the_island_hull() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let (mut f, stage) = island_fighter(0.0);
        let solid = stage.solid.as_ref().unwrap();
        let tip = solid.min_x();
        f.body.grounded = false;
        f.body.air_jumps = 0;
        f.wall_jumps = 1;
        f.ledge_cooldown = 1.0;
        f.action = Action::Fall;
        // Mid-hull (not near the lip) so contact is a wall jump, not a ledge grab.
        f.body.position = Vec3::new(tip - 0.22, -2.4, 0.0);
        f.body.velocity = Vec3::new(7.0, -0.4, 0.0);
        // Drive into the hull until contact sticks, then jump.
        let mut saw_wall = false;
        for _ in 0..40 {
            f.step(
                &avatar,
                &clips,
                &stage,
                Input {
                    move_x: 1.0,
                    ..Default::default()
                },
                STEP,
                true,
            );
            if f.wall_contact.is_some() {
                saw_wall = true;
                break;
            }
        }
        assert!(
            saw_wall,
            "never touched the hull (pos={:?})",
            f.body.position
        );
        f.step(
            &avatar,
            &clips,
            &stage,
            Input {
                move_x: 1.0,
                jump: true,
                ..Default::default()
            },
            STEP,
            true,
        );
        assert!(
            matches!(f.action, Action::DoubleJump),
            "expected wall jump, got {:?} wall={:?} wj={} aj={} pos={:?}",
            f.action,
            f.wall_contact,
            f.wall_jumps,
            f.body.air_jumps,
            f.body.position
        );
        assert_eq!(f.wall_jumps, 0);
        assert!(f.body.velocity.x < 0.0, "wall jump should kick outward");
    }

    #[test]
    fn landing_an_aerial_puts_you_in_lag_and_l_cancel_halves_it() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let stage = StageGeometry::default();
        let land = |l_cancel: bool| {
            let mut f = test_fighter(&avatar, 0.0, true);
            f.body.position = Vec3::new(0.0, 0.12, 0.0);
            f.body.velocity = Vec3::new(0.0, -8.0, 0.0);
            f.body.grounded = false;
            f.action = Action::Attack {
                kind: MoveKind::Nair,
                timer: 0.15,
                swing_id: 9,
            };
            if l_cancel {
                f.buf_dodge = 0.1;
            }
            f.step(&avatar, &clips, &stage, Input::default(), STEP, true);
            f
        };
        let full = land(false);
        let Action::Land { timer: full_lag } = full.action else {
            panic!("expected landing lag, got {:?}", full.action);
        };
        assert!(
            (full_lag - 0.18).abs() < 0.001,
            "nair landing lag was {full_lag}"
        );

        let cancel = land(true);
        let Action::Land { timer: cancel_lag } = cancel.action else {
            panic!("expected L-cancelled landing, got {:?}", cancel.action);
        };
        assert!(
            (cancel_lag - full_lag * L_CANCEL).abs() < 0.001,
            "L-cancel {cancel_lag} should be half of {full_lag}"
        );
    }

    #[test]
    fn asdi_shifts_position_during_hitlag_without_changing_launch_speed() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let stage = StageGeometry::default();
        let mut f = test_fighter(&avatar, 0.0, true);
        f.body.grounded = false;
        assert!(f.apply_hit(1, 10.0, Vec3::new(12.0, 8.0, 0.0), 0.1, 0.5, true));
        let speed = f.body.velocity.length();
        let input = Input {
            move_x: -1.0,
            up: true,
            ..Default::default()
        };
        // Drain hitlag so ASDI + DI fire.
        while f.hitlag > 0.0 {
            f.step(&avatar, &clips, &stage, input, STEP, true);
        }
        assert!(
            f.body.position.x < -0.15,
            "ASDI should have shifted left, got x={}",
            f.body.position.x
        );
        assert!(
            (f.body.velocity.length() - speed).abs() < 0.02,
            "DI/ASDI must keep launch speed"
        );
    }

    #[test]
    fn edge_latch_keeps_a_press_until_a_step_takes_it() {
        let mut latch = EdgeLatch::default();
        let pressed = latch.merge(Input {
            attack: true,
            move_x: 1.0,
            ..Default::default()
        });
        assert!(pressed.attack);
        // The next rendered frame no longer reports the press, and no step has run yet.
        let pending = latch.merge(Input::default());
        assert!(pending.attack, "the press is still waiting for a step");
        assert!(!pending.jump && !pending.special && !pending.grab && !pending.dodge);
        assert_eq!(pending.move_x, 0.0, "directions are never latched");
        latch.clear();
        assert!(!latch.merge(Input::default()).attack);
    }

    #[test]
    fn tapping_jump_is_a_short_hop_and_holding_it_a_full_hop() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let stage = StageGeometry::default();
        let peak_when_held_for = |steps: usize| {
            let mut f = test_fighter(&avatar, 0.0, true);
            let mut peak = 0.0f32;
            for i in 0..120 {
                let input = Input {
                    jump: i == 0,
                    jump_held: i < steps,
                    ..Default::default()
                };
                f.step(&avatar, &clips, &stage, input, STEP, true);
                peak = peak.max(f.body.position.y);
            }
            assert!(f.body.grounded);
            peak
        };
        let tap = peak_when_held_for(2);
        let full = peak_when_held_for(40);
        // v^2 / 2g = 9.6^2 / 56 for the default fighter.
        assert!((full - 1.65).abs() < 0.12, "full hop height {full}");
        assert!(
            tap > 0.6 && tap < full * 0.62,
            "short hop {tap} vs full hop {full}"
        );
        // Letting go after the window has closed no longer cuts the jump.
        let late = peak_when_held_for(8);
        assert!((late - full).abs() < 0.01, "late release {late} vs {full}");
    }

    /// Velocity the moment hitlag ends, with `input` held throughout the freeze.
    fn launch_with(input: Input, launch: Vec3) -> Vec3 {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let stage = StageGeometry::default();
        let mut f = test_fighter(&avatar, 0.0, true);
        assert!(f.apply_hit(7, 10.0, launch, 0.1, 0.5, true));
        while f.hitlag > 0.0 {
            f.step(&avatar, &clips, &stage, input, STEP, true);
        }
        f.body.velocity
    }

    #[test]
    fn held_direction_bends_the_launch_without_changing_its_speed() {
        let up = Vec3::new(0.0, 15.0, 0.0);
        let none = launch_with(Input::default(), up);
        assert_eq!(none, up, "no direction, no change");

        // Along the launch does nothing.
        let along = launch_with(
            Input {
                up: true,
                ..Default::default()
            },
            up,
        );
        assert!((along - up).length() < 1.0e-4, "{along}");

        // Across the launch bends it the full 18 degrees that way.
        for side in [1.0f32, -1.0] {
            let bent = launch_with(
                Input {
                    move_x: side,
                    ..Default::default()
                },
                up,
            );
            assert!((bent.length() - 15.0).abs() < 1.0e-3, "speed kept: {bent}");
            let from_vertical = bent.x.atan2(bent.y).to_degrees();
            assert!(
                (from_vertical - side * DI_MAX_DEG).abs() < 0.05,
                "bent {from_vertical} degrees toward {side}"
            );
        }

        // A sideways launch held upward climbs; held downward it flattens.
        let side = Vec3::new(12.0, 9.0, 0.0);
        let raised = launch_with(
            Input {
                up: true,
                ..Default::default()
            },
            side,
        );
        let lowered = launch_with(
            Input {
                down: true,
                ..Default::default()
            },
            side,
        );
        assert!(raised.y > 9.5 && raised.x < 12.0, "{raised}");
        assert!(lowered.y < 8.5 && lowered.x > 12.0, "{lowered}");
        assert!((raised.length() - 15.0).abs() < 1.0e-3);
    }

    /// Defender that held the shield for a moment and let go on the last step.
    fn fighter_that_just_released_shield(avatar: &Avatar, x: f32) -> Fighter {
        let clips = dummy_clips();
        let stage = StageGeometry::default();
        let mut def = test_fighter(avatar, x, false);
        let hold = Input {
            shield: true,
            ..Default::default()
        };
        for _ in 0..6 {
            def.step(avatar, &clips, &stage, hold, STEP, true);
        }
        assert!(def.is_shielding());
        def.step(avatar, &clips, &stage, Input::default(), STEP, true);
        // Passive hold drain is real; refill so the parry test measures wear from the hit only.
        def.shield_hp = SHIELD_MAX;
        assert!(!def.is_shielding());
        def
    }

    fn jab_into(def: Fighter, avatar: &Avatar) -> ([Fighter; 2], Vec<crate::combat::CombatEvent>) {
        let stage = StageGeometry::default();
        let mut att = test_fighter(avatar, 0.0, true);
        att.action = Action::Attack {
            kind: MoveKind::Jab,
            timer: MoveKind::Jab.data().startup + 0.02,
            swing_id: 9,
        };
        att.update_world(avatar, 0.0);
        let mut fighters = [att, def];
        fighters[1].update_world(avatar, 0.0);
        let (mut events, mut bursts) = (Vec::new(), Vec::new());
        crate::combat::resolve_combat(
            &mut fighters,
            &[avatar, avatar],
            &stage,
            &mut events,
            &mut bursts,
            None,
        );
        (fighters, events)
    }

    #[test]
    fn releasing_the_shield_just_before_a_hit_parries_it() {
        use crate::combat::{CombatEvent, PARRY_FREEZE};
        let avatar = dummy_avatar();
        let def = fighter_that_just_released_shield(&avatar, 0.65);
        assert!(def.can_parry());
        // Ultimate-sized window: ~5 frames at 60 Hz.
        assert!((PARRY_WINDOW - 5.0 / 60.0).abs() < 1.0e-4);
        let (fighters, events) = jab_into(def, &avatar);
        assert!(
            matches!(events.as_slice(), [CombatEvent::Parry { defender: 1, .. }]),
            "{events:?}"
        );
        assert_eq!(fighters[1].percent, 0.0);
        assert_eq!(
            fighters[1].shield_fraction(),
            1.0,
            "a parry costs no shield"
        );
        assert_eq!(fighters[1].body.velocity.x, 0.0, "and no pushback");
        assert!(matches!(fighters[1].action, Action::Idle));
        // Attacker frozen; defender nearly free and skips shield-drop lag to punish.
        assert_eq!(fighters[0].hitlag, PARRY_FREEZE);
        assert!(fighters[1].hitlag <= PARRY_DEFENDER_HITLAG + 1.0e-4);
        assert_eq!(fighters[1].shield_lock, 0.0, "parry skips shield-drop lag");
    }

    #[test]
    fn the_parry_window_closes_quickly() {
        use crate::combat::CombatEvent;
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let stage = StageGeometry::default();
        let mut def = fighter_that_just_released_shield(&avatar, 0.65);
        for _ in 0..6 {
            def.step(&avatar, &clips, &stage, Input::default(), STEP, true);
        }
        assert!(!def.can_parry());
        let (fighters, events) = jab_into(def, &avatar);
        assert!(matches!(events.as_slice(), [CombatEvent::Hit { .. }]));
        assert!(fighters[1].percent > 0.0);
    }

    #[test]
    fn a_held_shield_blocks_without_parrying_and_one_swing_wears_it_once() {
        use crate::combat::CombatEvent;
        let avatar = dummy_avatar();
        let stage = StageGeometry::default();
        let mut def = test_fighter(&avatar, 0.65, false);
        def.shielding = true;
        let (mut fighters, events) = jab_into(def, &avatar);
        assert!(
            matches!(
                events.as_slice(),
                [CombatEvent::Shield { broke: false, .. }]
            ),
            "{events:?}"
        );
        let worn = fighters[1].shield_fraction();
        assert!(worn < 1.0);
        // The jab stays active for several frames; the same swing must not hit the shield,
        // spark or sound again.
        let (mut events, mut bursts) = (Vec::new(), Vec::new());
        crate::combat::resolve_combat(
            &mut fighters,
            &[&avatar, &avatar],
            &stage,
            &mut events,
            &mut bursts,
            None,
        );
        assert!(events.is_empty(), "{events:?}");
        assert_eq!(fighters[1].shield_fraction(), worn);
    }

    #[test]
    fn a_dropped_shield_cannot_come_straight_back_up() {
        let avatar = dummy_avatar();
        let clips = dummy_clips();
        let stage = StageGeometry::default();
        let mut def = fighter_that_just_released_shield(&avatar, 0.65);
        let hold = Input {
            shield: true,
            ..Default::default()
        };
        def.step(&avatar, &clips, &stage, hold, STEP, true);
        assert!(!def.is_shielding(), "still in shield-drop lag");
        for _ in 0..((SHIELD_DROP_LAG / STEP) as usize + 1) {
            def.step(&avatar, &clips, &stage, hold, STEP, true);
        }
        assert!(def.is_shielding());
        assert!(
            !def.can_parry(),
            "raising the shield closes the parry window"
        );
    }

    #[test]
    fn a_parry_sends_a_projectile_back() {
        let avatar = dummy_avatar();
        let att = test_fighter(&avatar, 0.0, true);
        let def = fighter_that_just_released_shield(&avatar, 2.0);
        let mut fighters = [att, def];
        fighters[0].update_world(&avatar, 0.0);
        fighters[1].update_world(&avatar, 0.0);
        let mut projectiles = vec![Projectile::launch(
            0,
            &fighters[0],
            Kit::Blade.projectile(),
            77,
        )];
        projectiles[0].pos.x = 1.6;
        let mut bursts = Vec::new();
        let report = step_projectiles(
            &mut projectiles,
            &mut fighters,
            &[&avatar, &avatar],
            STEP,
            &mut bursts,
            None,
        );
        assert_eq!(report.parries.len(), 1);
        assert!(report.hits.is_empty());
        assert_eq!(fighters[1].percent, 0.0);
        assert!(projectiles[0].owner == 1 && projectiles[0].vel.x < 0.0);
    }

    mod cpu {
        use super::*;
        use crate::ai::{CpuBrain, Difficulty};
        use crate::specials::GRAB_HOLD;

        #[derive(Debug, Default)]
        struct MatchLog {
            winner: Option<usize>,
            seconds: f32,
            kos: [u32; 2],
            damage: [f32; 2],
            blocks: u32,
            parries: u32,
            grabs: u32,
            /// KOs of a fighter nobody had touched for four seconds, per victim.
            self_destructs: [u32; 2],
        }

        /// Plays a whole CPU-vs-CPU stock match with the same step order as the game loop.
        fn cpu_match(diffs: [Difficulty; 2], seed: u32, stage: &StageGeometry) -> MatchLog {
            use crate::combat::{resolve_combat, CombatEvent};
            let avatar = dummy_avatar();
            let clips = dummy_clips();
            let mut fighters = [
                test_fighter(&avatar, -3.0, true),
                test_fighter(&avatar, 3.0, false),
            ];
            fighters[1].spec.kit = Kit::Striker;
            let mut brains = [
                CpuBrain::with_seed(seed),
                CpuBrain::with_seed(seed.wrapping_mul(0x9E37_79B9) ^ 0x5bd1_e995),
            ];
            let mut projectiles = Vec::new();
            let mut swing = 0x4000_0000u32;
            let (mut events, mut bursts) = (Vec::new(), Vec::new());
            let mut log = MatchLog::default();
            let mut last_hit_by: [Option<f32>; 2] = [None, None];
            for step in 0..(180 * 60) {
                log.seconds = step as f32 * STEP;
                let i0 = brains[0].decide(&fighters[0], &fighters[1], stage, diffs[0], STEP);
                let i1 = brains[1].decide(&fighters[1], &fighters[0], stage, diffs[1], STEP);
                fighters[0].step(&avatar, &clips, stage, i0, STEP, true);
                fighters[1].step(&avatar, &clips, stage, i1, STEP, true);
                for (idx, f) in fighters.iter_mut().enumerate() {
                    if let Some(spec) = f.pending_projectile.take() {
                        swing += 1;
                        projectiles.push(Projectile::launch(idx, f, spec, swing));
                    }
                }
                events.clear();
                bursts.clear();
                resolve_combat(
                    &mut fighters,
                    &[&avatar, &avatar],
                    stage,
                    &mut events,
                    &mut bursts,
                    None,
                );
                for f in &mut fighters {
                    log.grabs += std::mem::take(&mut f.sfx_grab) as u32;
                }
                resolve_grabs(&mut fighters, &mut bursts, STEP);
                let report = step_projectiles(
                    &mut projectiles,
                    &mut fighters,
                    &[&avatar, &avatar],
                    STEP,
                    &mut bursts,
                    None,
                );
                log.parries += report.parries.len() as u32;
                for hit in &report.hits {
                    last_hit_by[1 - hit.owner] = Some(log.seconds);
                }
                for ev in &events {
                    match ev {
                        CombatEvent::Hit { defender, .. } => {
                            last_hit_by[*defender] = Some(log.seconds)
                        }
                        CombatEvent::Shield { .. } => log.blocks += 1,
                        CombatEvent::Parry { .. } => log.parries += 1,
                        CombatEvent::Ko { victim, killer, .. } => {
                            log.kos[*killer] += 1;
                            // Nobody touched them for a while: they went out on their own.
                            let untouched =
                                last_hit_by[*victim].is_none_or(|t| log.seconds - t > 4.0);
                            log.self_destructs[*victim] += untouched as u32;
                            last_hit_by[*victim] = None;
                        }
                        _ => {}
                    }
                }
                for f in &fighters {
                    assert!(
                        f.body.position.is_finite() && f.body.velocity.is_finite(),
                        "fighter state went non-finite at {}s",
                        log.seconds
                    );
                }
                if fighters[0].stocks == 0 || fighters[1].stocks == 0 {
                    log.winner = Some(if fighters[0].stocks > 0 { 0 } else { 1 });
                    break;
                }
            }
            if log.winner.is_none() {
                // Clock ran out: same rules as the live match (stocks, then lower percent).
                log.winner = crate::timeout_winner(
                    [fighters[0].stocks, fighters[1].stocks],
                    [fighters[0].percent, fighters[1].percent],
                );
                // True percent ties after 3 minutes: break on damage dealt so the suite
                // still asserts a finish instead of treating a softlock as success.
                if log.winner.is_none() {
                    let d0 = fighters[0].damage_dealt;
                    let d1 = fighters[1].damage_dealt;
                    if (d0 - d1).abs() > 1.0 {
                        log.winner = Some(if d0 > d1 { 0 } else { 1 });
                    }
                }
            }
            log.damage = [fighters[0].damage_dealt, fighters[1].damage_dealt];
            log
        }

        /// Steps a CPU against a motionless opponent until `done`, returning the seconds taken.
        fn cpu_seconds_until(
            stage: &StageGeometry,
            cpu_at: Vec3,
            foe_at: Vec3,
            limit: f32,
            done: impl Fn(&Fighter, &Fighter) -> bool,
        ) -> Option<f32> {
            let avatar = dummy_avatar();
            let clips = dummy_clips();
            let mut cpu = test_fighter(&avatar, cpu_at.x, true);
            let mut foe = test_fighter(&avatar, foe_at.x, false);
            for (f, at) in [(&mut cpu, cpu_at), (&mut foe, foe_at)] {
                f.body.position = at;
                f.body.grounded = false;
                // Let both fall onto whatever they were placed over.
                for _ in 0..30 {
                    f.step(&avatar, &clips, stage, Input::default(), STEP, true);
                }
            }
            let mut brain = CpuBrain::with_seed(4242);
            for step in 0..(limit / STEP) as u32 {
                let input = brain.decide(&cpu, &foe, stage, Difficulty::Rival, STEP);
                cpu.step(&avatar, &clips, stage, input, STEP, true);
                foe.step(&avatar, &clips, stage, Input::default(), STEP, true);
                if done(&cpu, &foe) {
                    return Some(step as f32 * STEP);
                }
            }
            None
        }

        #[test]
        fn cpu_l_cancels_aerials_on_harder_levels() {
            let avatar = dummy_avatar();
            let stage = StageGeometry::default();
            let foe = test_fighter(&avatar, 2.0, false);
            let mut cancels = [0u32; 3];
            for (i, diff) in [Difficulty::Chill, Difficulty::Normal, Difficulty::Rival]
                .into_iter()
                .enumerate()
            {
                let mut brain = CpuBrain::with_seed(7);
                for _ in 0..80 {
                    let mut me = test_fighter(&avatar, 0.0, true);
                    me.body.grounded = false;
                    me.body.position.y = 0.45;
                    me.body.velocity.y = -5.0;
                    me.action = Action::Attack {
                        kind: MoveKind::Nair,
                        timer: 0.2,
                        swing_id: 4,
                    };
                    let input = brain.decide(&me, &foe, &stage, diff, STEP);
                    cancels[i] += input.dodge as u32;
                }
            }
            assert_eq!(cancels[0], 0, "Chill must not L-cancel");
            assert!(cancels[1] > 5, "Normal L-cancelled {}", cancels[1]);
            assert!(
                cancels[2] > cancels[1],
                "Rival {} should L-cancel more than Normal {}",
                cancels[2],
                cancels[1]
            );
        }

        #[test]
        fn cpu_climbs_to_an_opponent_on_the_top_platform() {
            use crate::stage::StageKind;
            for kind in [StageKind::Sanctum, StageKind::Island] {
                let stage = StageGeometry::for_kind(kind);
                let top = stage
                    .platforms
                    .iter()
                    .max_by(|a, b| a.y.total_cmp(&b.y))
                    .copied()
                    .unwrap();
                let foe_at = Vec3::new((top.min_x + top.max_x) * 0.5, top.y + 0.3, 0.0);
                for start_x in [-6.5, 0.2, 6.5] {
                    let took = cpu_seconds_until(
                        &stage,
                        Vec3::new(start_x, 0.6, 0.0),
                        foe_at,
                        18.0,
                        |cpu, foe| {
                            (cpu.body.position.y - foe.body.position.y).abs() < 0.9
                                && (cpu.body.position.x - foe.body.position.x).abs() < 1.6
                        },
                    );
                    assert!(
                        took.is_some(),
                        "{kind:?}: CPU starting at x={start_x} never got up to the top platform"
                    );
                }
            }
        }

        #[test]
        fn cpu_jumps_off_a_low_island_shelf_back_toward_the_deck() {
            use crate::stage::StageKind;
            let stage = StageGeometry::for_kind(StageKind::Island);
            let avatar = dummy_avatar();
            let clips = dummy_clips();
            let foe = test_fighter(&avatar, 0.0, false);
            let mut me = test_fighter(&avatar, -8.4, true);
            me.body.position = Vec3::new(-8.4, -0.9, 0.0);
            me.body.grounded = true;
            me.body.on_platform = false;
            let mut brain = CpuBrain::with_seed(42);
            let mut jumped = false;
            for _ in 0..30 {
                let input = brain.decide(&me, &foe, &stage, Difficulty::Normal, STEP);
                if input.jump {
                    jumped = true;
                }
                me.step(&avatar, &clips, &stage, input, STEP, true);
                if me.body.position.y > 0.2 || me.body.position.x > -7.5 {
                    break;
                }
            }
            assert!(
                jumped,
                "CPU on a low Island shelf should jump toward the deck"
            );
        }

        #[test]
        fn cpu_comes_down_from_a_platform_to_an_opponent_on_the_floor() {
            use crate::stage::StageKind;
            for kind in [StageKind::Sanctum, StageKind::Island] {
                let stage = StageGeometry::for_kind(kind);
                for plat in &stage.platforms {
                    let mid = (plat.min_x + plat.max_x) * 0.5;
                    let took = cpu_seconds_until(
                        &stage,
                        Vec3::new(mid, plat.y + 0.3, 0.0),
                        Vec3::new(mid, 0.6, 0.0),
                        8.0,
                        |cpu, foe| {
                            cpu.body.grounded
                                && (cpu.body.position.y - foe.body.position.y).abs() < 0.6
                        },
                    );
                    assert!(
                        took.is_some(),
                        "{kind:?}: CPU stayed on the platform at y={}",
                        plat.y
                    );
                }
            }
        }

        /// Whole CPU-vs-CPU matches on every arena: they end in a KO win well inside the
        /// clock, nobody throws a stock away untouched, and the harder CPU wins more.
        #[test]
        fn cpu_matches_finish_and_the_harder_cpu_wins_more() {
            use crate::stage::StageKind;
            let stages = [
                StageKind::Colosseum,
                StageKind::Sanctum,
                StageKind::Forge,
                StageKind::Island,
            ];
            let mut rival_wins = 0;
            let mut rival_games = 0;
            let mut self_destructs = 0;
            let mut games = 0;
            for kind in stages {
                let stage = StageGeometry::for_kind(kind);
                for diffs in [
                    [Difficulty::Rival, Difficulty::Chill],
                    [Difficulty::Chill, Difficulty::Rival],
                    [Difficulty::Rival, Difficulty::Rival],
                    [Difficulty::Normal, Difficulty::Normal],
                ] {
                    for seed in 1..=6 {
                        let log = cpu_match(diffs, seed * 7919, &stage);
                        assert!(
                            log.winner.is_some(),
                            "{kind:?} {diffs:?} seed {seed} stalled: {log:?}"
                        );
                        games += 1;
                        self_destructs += log.self_destructs[0] + log.self_destructs[1];
                        if diffs[0] != diffs[1] {
                            rival_games += 1;
                            let rival = (diffs[1] == Difficulty::Rival) as usize;
                            rival_wins += (log.winner == Some(rival)) as u32;
                        }
                    }
                }
            }
            // Precise hits + ledge recoveries raise untouched falls; keep under ~1.5 / game.
            assert!(
                self_destructs * 2 <= games * 3,
                "{self_destructs} untouched self-destructs in {games} matches"
            );
            assert!(
                rival_wins * 3 >= rival_games * 2,
                "Rival beat Chill only {rival_wins} times in {rival_games}"
            );
        }

        /// Share of `trials` knockdowns the CPU techs, played out on the real fighter.
        fn tech_rate(diff: Difficulty, trials: u32) -> f32 {
            let avatar = dummy_avatar();
            let clips = dummy_clips();
            let stage = StageGeometry::default();
            let foe = test_fighter(&avatar, -4.0, true);
            let mut brain = CpuBrain::new();
            let mut teched = 0;
            for _ in 0..trials {
                let mut me = test_fighter(&avatar, 1.0, false);
                // Standing first, so the brain sees each knockdown as a new one.
                brain.decide(&me, &foe, &stage, diff, STEP);
                me.body.position.y = 1.6;
                me.body.grounded = false;
                me.body.velocity = Vec3::new(0.0, -3.0, 0.0);
                me.action = Action::Tumble { timer: 1.0 };
                for _ in 0..60 {
                    let input = brain.decide(&me, &foe, &stage, diff, STEP);
                    me.step(&avatar, &clips, &stage, input, STEP, true);
                    if me.sfx_tech {
                        teched += 1;
                        break;
                    }
                    if me.body.grounded {
                        break;
                    }
                }
            }
            teched as f32 / trials as f32
        }

        #[test]
        fn cpu_techs_knockdowns_by_difficulty() {
            assert_eq!(tech_rate(Difficulty::Chill, 60), 0.0);
            let normal = tech_rate(Difficulty::Normal, 200);
            let rival = tech_rate(Difficulty::Rival, 200);
            assert!((0.2..0.5).contains(&normal), "normal techs {normal}");
            assert!(rival > 0.7, "rival techs {rival}");
        }

        /// The launch a Rival CPU ends up with after steering the hit `launch`.
        fn rival_steered_launch(launch: Vec3, stage: &StageGeometry) -> (Vec3, Vec3) {
            let avatar = dummy_avatar();
            let foe = test_fighter(&avatar, -4.0, true);
            for seed in 1.. {
                let mut brain = CpuBrain::with_seed(seed);
                let mut me = test_fighter(&avatar, 0.0, false);
                // Prime the brain so a stun plan is rolled on the next hit.
                brain.decide(&me, &foe, stage, Difficulty::Rival, STEP);
                assert!(me.apply_hit(3, 12.0, launch, 0.1, 0.72, true));
                let input = brain.decide(&me, &foe, stage, Difficulty::Rival, STEP);
                assert!(!input.attack && !input.jump && !input.special);
                let stick = Vec2::new(input.move_x, (input.up as i8 - input.down as i8) as f32);
                // Skip seeds that rolled "do not DI this hit".
                if stick == Vec2::ZERO && seed <= 40 {
                    continue;
                }
                return (me.body.position, di_bend(launch, stick));
            }
            unreachable!()
        }

        #[test]
        fn cpu_steers_launches_away_from_the_blast_zones() {
            use crate::combat::launch_is_lethal;
            let stage = StageGeometry::default();
            let lethal = |pos: Vec3, v: Vec3| launch_is_lethal(pos, v, 0.72, 8.2, &stage);
            let mut saved = 0;
            // Sideways, diagonal and straight-up launches of growing strength.
            for angle in [20.0f32, 36.0, 55.0, 84.0] {
                for speed in (14..=44).map(|s| s as f32) {
                    let rad = angle.to_radians();
                    let launch = Vec3::new(rad.cos(), rad.sin(), 0.0) * speed;
                    let (pos, steered) = rival_steered_launch(launch, &stage);
                    let survivable = [-1.0f32, 0.0, 1.0].iter().any(|&x| {
                        [-1.0f32, 0.0, 1.0]
                            .iter()
                            .any(|&y| !lethal(pos, di_bend(launch, Vec2::new(x, y))))
                    });
                    assert_eq!(
                        lethal(pos, steered),
                        !survivable,
                        "launch {angle} deg at {speed} m/s: the CPU's steer loses a stock it could keep"
                    );
                    saved += (lethal(pos, launch) && !lethal(pos, steered)) as u32;
                }
            }
            assert!(saved >= 4, "steering only saved {saved} launches");
        }

        #[test]
        fn cpu_picks_the_throw_from_position_and_damage() {
            let avatar = dummy_avatar();
            let stage = StageGeometry::default();
            let floor = stage.main_floor;
            let mut brain = CpuBrain::new();
            let mut holder = |x: f32, face_right: bool, foe_pct: f32, diff: Difficulty| {
                let mut me = test_fighter(&avatar, x, face_right);
                let mut foe = test_fighter(&avatar, x + 0.85, !face_right);
                me.start_holding(GRAB_HOLD);
                me.holding_timer = 0.9;
                foe.percent = foe_pct;
                brain.decide(&me, &foe, &stage, diff, STEP)
            };
            // Fresh grab: pummel first.
            {
                let mut me = test_fighter(&avatar, 0.0, true);
                let foe = test_fighter(&avatar, 0.85, false);
                me.start_holding(GRAB_HOLD);
                let mut early = CpuBrain::new();
                let input = early.decide(&me, &foe, &stage, Difficulty::Rival, STEP);
                assert!(input.attack && input.move_x == 0.0 && !input.up && !input.down);
            }
            let low = holder(0.0, true, 20.0, Difficulty::Rival);
            assert!(low.down && !low.up, "low percent mid-stage: down throw");
            let kill = holder(0.0, true, 130.0, Difficulty::Rival);
            assert!(kill.up && !kill.down, "kill percent mid-stage: up throw");
            // By the right edge facing inward: the edge is behind, so the stick goes right
            // (a back throw off the stage).
            let edge = holder(floor.max_x - 1.0, false, 70.0, Difficulty::Rival);
            assert!(edge.move_x > 0.5 && !edge.up && !edge.down);
            let easy = holder(floor.max_x - 1.0, false, 70.0, Difficulty::Chill);
            assert!(easy.move_x < -0.5, "easy CPU always throws forward");
        }

        /// How often the CPU answers a fresh smash swing with (shield, dodge).
        fn reactions(diff: Difficulty, trials: u32) -> (f32, f32) {
            let avatar = dummy_avatar();
            let stage = StageGeometry::default();
            let me = test_fighter(&avatar, 1.2, false);
            let mut foe = test_fighter(&avatar, 0.0, true);
            let mut brain = CpuBrain::new();
            let (mut shields, mut dodges) = (0, 0);
            for swing_id in 1..=trials {
                foe.action = Action::Attack {
                    kind: MoveKind::Smash,
                    timer: 0.02,
                    swing_id,
                };
                // A long step runs every cooldown out, so each swing is judged fresh.
                let input = brain.decide(&me, &foe, &stage, diff, 2.0);
                shields += input.shield as u32;
                dodges += input.dodge as u32;
            }
            (
                shields as f32 / trials as f32,
                dodges as f32 / trials as f32,
            )
        }

        #[test]
        fn cpu_shields_and_dodges_more_on_harder_levels() {
            let (easy_shield, easy_dodge) = reactions(Difficulty::Chill, 400);
            let (rival_shield, rival_dodge) = reactions(Difficulty::Rival, 400);
            assert!(easy_shield < 0.12 && easy_dodge < 0.15);
            assert!(rival_shield > 0.25, "rival shields {rival_shield}");
            assert!(rival_dodge > 0.2, "rival dodges {rival_dodge}");
        }

        #[test]
        fn cpu_holds_the_shield_until_the_attack_is_over() {
            let avatar = dummy_avatar();
            let stage = StageGeometry::default();
            let me = test_fighter(&avatar, 1.2, false);
            let mut foe = test_fighter(&avatar, 0.0, true);
            let mut brain = CpuBrain::new();
            let data = MoveKind::Smash.data();
            // Find a swing the CPU decides to shield.
            let mut swing_id = 0;
            loop {
                swing_id += 1;
                assert!(swing_id < 200, "rival never shielded");
                foe.action = Action::Attack {
                    kind: MoveKind::Smash,
                    timer: 0.02,
                    swing_id,
                };
                if brain
                    .decide(&me, &foe, &stage, Difficulty::Rival, 2.0)
                    .shield
                {
                    break;
                }
            }
            // It stays up for every remaining frame the swing can still hit.
            let mut timer = 0.02;
            while timer + STEP <= data.startup + data.active {
                timer += STEP;
                foe.action = Action::Attack {
                    kind: MoveKind::Smash,
                    timer,
                    swing_id,
                };
                let input = brain.decide(&me, &foe, &stage, Difficulty::Rival, STEP);
                assert!(input.shield, "shield dropped at {timer}s into the smash");
            }
            // And comes down soon after.
            foe.action = Action::Idle;
            let mut released = false;
            for _ in 0..30 {
                released |= !brain
                    .decide(&me, &foe, &stage, Difficulty::Rival, STEP)
                    .shield;
            }
            assert!(released);
        }
    }
}
