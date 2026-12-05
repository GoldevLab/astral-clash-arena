//! Responsive CPU opponent AI: off-stage recovery, platform chasing, attack mixups,
//! shielding and punishing, throw choice, launch steering (DI) and ground techs.

use glam::{Vec2, Vec3};

use crate::combat::launch_margin;
use crate::fighter::{di_bend, Action, Fighter, Input, MoveKind};
use crate::specials::GRAB_HOLD;
use crate::stage::{Platform, StageGeometry};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Difficulty {
    Chill,
    Normal,
    Rival,
}

impl Difficulty {
    pub fn label(self) -> &'static str {
        match self {
            Difficulty::Chill => "EASY",
            Difficulty::Normal => "NORMAL",
            Difficulty::Rival => "RIVAL",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Difficulty::Chill => Difficulty::Normal,
            Difficulty::Normal => Difficulty::Rival,
            Difficulty::Rival => Difficulty::Chill,
        }
    }
}

/// How the CPU deals with one stretch of hitstun, decided once when it starts so the
/// difficulty odds are per hit and not per frame.
#[derive(Clone, Copy, Debug)]
struct StunPlan {
    /// Tech the landing instead of bouncing.
    tech: bool,
    /// Steer the launch away from the blast zone.
    di: bool,
}

pub struct CpuBrain {
    cooldown: f32,
    jump_cooldown: f32,
    /// Seconds left holding the jump button, so a jump comes out as a full hop.
    jump_hold: f32,
    /// The next jump is released at once, for a short hop.
    hop_short: bool,
    /// Seconds left holding the shield up.
    shield_hold: f32,
    /// Strike back as soon as the shield comes down.
    punish: bool,
    /// Opponent swing already reacted to, so each attack is judged once.
    seen_swing: u32,
    stun_plan: Option<StunPlan>,
    rng: u32,
}

impl Default for CpuBrain {
    fn default() -> Self {
        Self::new()
    }
}

impl CpuBrain {
    pub fn new() -> Self {
        Self {
            cooldown: 0.0,
            jump_cooldown: 0.0,
            jump_hold: 0.0,
            hop_short: false,
            shield_hold: 0.0,
            punish: false,
            seen_swing: 0,
            stun_plan: None,
            rng: 0x1357_9BDF,
        }
    }

    /// A brain whose random choices follow `seed`, so two CPUs do not mirror each other.
    pub fn with_seed(seed: u32) -> Self {
        Self {
            // Xorshift never leaves zero.
            rng: seed.max(1),
            ..Self::new()
        }
    }

    fn tick(&mut self, dt: f32) {
        self.cooldown = (self.cooldown - dt).max(0.0);
        self.jump_cooldown = (self.jump_cooldown - dt).max(0.0);
        self.jump_hold = (self.jump_hold - dt).max(0.0);
        self.shield_hold = (self.shield_hold - dt).max(0.0);
    }

    /// Holds the jump button after a jump press so it is a full hop, unless a short hop
    /// was asked for.
    fn hold_jump(&mut self, mut input: Input) -> Input {
        if input.jump {
            self.jump_hold = if std::mem::take(&mut self.hop_short) {
                0.0
            } else {
                0.25
            };
        }
        input.jump_held = self.jump_hold > 0.0;
        // CPU chases at sprint when pushing hard on the stick.
        if input.move_x.abs() > 0.55 {
            input.sprint = true;
        }
        input
    }

    fn rand01(&mut self) -> f32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        (x >> 8) as f32 / 16_777_216.0
    }

    pub fn decide(
        &mut self,
        me: &Fighter,
        foe: &Fighter,
        stage: &StageGeometry,
        diff: Difficulty,
        dt: f32,
    ) -> Input {
        self.tick(dt);
        let input = self.think(me, foe, stage, diff);
        self.hold_jump(input)
    }

    /// Hitstun: steer the launch while the hit freezes, drift back toward the stage, and
    /// tech the landing.
    fn react_in_stun(&mut self, me: &Fighter, stage: &StageGeometry, diff: Difficulty) -> Input {
        let plan = match self.stun_plan {
            Some(plan) => plan,
            None => {
                let (tech_p, di_p) = match diff {
                    Difficulty::Chill => (0.0, 0.0),
                    Difficulty::Normal => (0.35, 0.4),
                    Difficulty::Rival => (0.85, 0.9),
                };
                let plan = StunPlan {
                    tech: self.rand01() < tech_p,
                    di: self.rand01() < di_p,
                };
                self.stun_plan = Some(plan);
                plan
            }
        };
        let mut input = Input::default();
        let pos = me.body.position;
        let vel = me.body.velocity;
        let floor = stage.main_floor;
        let centre = (floor.min_x + floor.max_x) * 0.5;
        let to_centre = if pos.x >= centre { -1.0 } else { 1.0 };

        if me.hitlag > 0.0 {
            if plan.di && me.grabbed_timer <= 0.0 {
                let stick = safest_di(me, stage);
                input.move_x = stick.x;
                input.up = stick.y > 0.0;
                input.down = stick.y < 0.0;
            }
            return input;
        }
        if me.body.grounded {
            return input;
        }
        if plan.tech && me.wall_contact.is_some() {
            input.dodge = true;
        } else if plan.tech && vel.y < -2.0 && near_landing(pos, stage) {
            input.dodge = true;
            input.move_x = to_centre;
        } else if plan.di && (pos.x < floor.min_x || pos.x > floor.max_x) {
            input.move_x = to_centre;
        }
        input
    }

    /// Holding the opponent: pummel longer the more damaged they are, then pick a throw.
    fn throw(
        &mut self,
        me: &Fighter,
        foe: &Fighter,
        stage: &StageGeometry,
        diff: Difficulty,
    ) -> Input {
        let mut input = Input::default();
        let pummel_time = 0.3 + (foe.percent / 150.0).min(1.0) * 0.7;
        if me.holding_timer > GRAB_HOLD - pummel_time {
            input.attack = true;
            return input;
        }
        let floor = stage.main_floor;
        let centre = (floor.min_x + floor.max_x) * 0.5;
        let half = (floor.max_x - floor.min_x) * 0.5;
        let pos = me.body.position;
        let edge_side = if pos.x >= centre { 1.0 } else { -1.0 };
        let near_edge = (pos.x - centre).abs() > half * 0.5;
        if diff == Difficulty::Chill {
            input.move_x = if me.body.face_right { 1.0 } else { -1.0 };
        } else if foe.percent >= 110.0 && !near_edge {
            // Mid-stage at kill percent: straight up through the ceiling.
            input.up = true;
        } else if foe.percent < 40.0 && !near_edge {
            // Low percent: slam down to keep them close for a follow-up.
            input.down = true;
        } else {
            // Otherwise toward the nearer edge, forward or back.
            input.move_x = edge_side;
        }
        input
    }

    fn think(
        &mut self,
        me: &Fighter,
        foe: &Fighter,
        stage: &StageGeometry,
        diff: Difficulty,
    ) -> Input {
        if !me.is_alive() {
            self.stun_plan = None;
            self.shield_hold = 0.0;
            self.punish = false;
            return Input::default();
        }
        if me.grabbed_timer > 0.0 {
            self.shield_hold = 0.0;
            self.punish = false;
            let mut input = Input::default();
            let mash_p = match diff {
                Difficulty::Chill => 0.12,
                Difficulty::Normal => 0.32,
                Difficulty::Rival => 0.55,
            };
            if self.rand01() < mash_p {
                input.attack = true;
                if self.rand01() < 0.55 {
                    input.jump = true;
                }
                if self.rand01() < 0.4 {
                    input.dodge = true;
                }
            }
            return input;
        }
        if matches!(me.action, Action::Hitstun { .. } | Action::Tumble { .. }) {
            self.shield_hold = 0.0;
            self.punish = false;
            return self.react_in_stun(me, stage, diff);
        }
        self.stun_plan = None;

        let mut input = Input::default();
        let pos = me.body.position;
        let floor = stage.main_floor;

        if me.holding_timer > 0.0 {
            return self.throw(me, foe, stage, diff);
        }

        // Ledge mixup: climb, jump, roll, drop, or getup attack by difficulty.
        if matches!(me.action, Action::LedgeHang { .. }) {
            let mut hang = Input::default();
            let r = self.rand01();
            let (drop_p, atk_p, roll_p, jump_p) = match diff {
                Difficulty::Chill => (0.04, 0.08, 0.10, 0.25),
                Difficulty::Normal => (0.08, 0.16, 0.18, 0.28),
                Difficulty::Rival => (0.10, 0.22, 0.24, 0.28),
            };
            if r < drop_p {
                hang.down = true;
            } else if r < drop_p + atk_p {
                hang.attack = true;
            } else if r < drop_p + atk_p + roll_p {
                hang.shield = true;
            } else if r < drop_p + atk_p + roll_p + jump_p {
                hang.jump = true;
            } else {
                hang.up = true;
            }
            return hang;
        }
        if matches!(me.action, Action::LedgeClimb { .. }) {
            return Input::default();
        }

        // 1. Off-stage recovery priority!
        if pos.x < floor.min_x + 0.4 || pos.x > floor.max_x - 0.4 {
            self.shield_hold = 0.0;
            self.punish = false;
            input.move_x = if pos.x < 0.0 { 1.0 } else { -1.0 };
            if me.body.grounded {
                // Standing on the lip: walk back in. On a lower rock shelf under the
                // deck (Island), jump so we do not soft-lock against the hull wall.
                if pos.y < floor.y - 0.35 && self.jump_cooldown <= 0.0 {
                    input.jump = true;
                    self.jump_cooldown = 0.28;
                }
                return input;
            }
            let sinking = me.body.velocity.y < -1.0;
            if me.wall_contact.is_some() && me.can_wall_jump() && self.jump_cooldown <= 0.0 {
                input.jump = true;
                self.jump_cooldown = 0.2;
            } else if pos.y < 1.2
                && me.body.velocity.y < 1.0
                && me.body.air_jumps > 0
                && self.jump_cooldown <= 0.0
            {
                input.jump = true;
                self.jump_cooldown = 0.28;
            } else if pos.y < -0.4 && sinking && me.body.air_jumps == 0 {
                if me.can_up_special() {
                    // Out of jumps: the up special gets back (once per airtime).
                    input.special = true;
                    input.up = true;
                } else if me.body.air_dodges > 0 && pos.y < -0.9 {
                    // Nothing else left: an upward air dodge buys the last bit of height.
                    input.dodge = true;
                    input.up = true;
                }
            }
            return input;
        }

        if !foe.is_alive() {
            // Return toward center stage while waiting for respawn.
            if pos.x.abs() > 1.5 {
                input.move_x = -pos.x.signum() * 0.7;
            }
            return input;
        }

        // Edgeguard hold on Rival when opponent is knocked off-stage so CPU doesn't walk into the blast zone.
        let foe_offstage =
            foe.body.position.x < floor.min_x - 0.1 || foe.body.position.x > floor.max_x + 0.1;
        if diff == Difficulty::Rival && foe_offstage {
            let guard_x = if foe.body.position.x < 0.0 {
                floor.min_x + 0.75
            } else {
                floor.max_x - 0.75
            };
            let to_guard = guard_x - pos.x;
            if to_guard.abs() > 0.35 {
                input.move_x = to_guard.signum() * 0.9;
            } else if self.cooldown <= 0.0 {
                let foe_dx = foe.body.position.x - pos.x;
                let foe_dy = foe.body.position.y - pos.y;
                if foe_dx.abs() < 1.55 && foe_dy.abs() < 1.5 {
                    input.move_x = foe_dx.signum();
                    input.attack = true;
                    self.cooldown = 0.22;
                } else if foe_dx.abs() < 7.5 && foe_dy.abs() < 1.1 && me.body.grounded {
                    // Shoot at the recovering opponent from the ledge. Dashing out after
                    // them carries past the point of return, so the CPU stays on stage.
                    input.special = true;
                    input.move_x = foe_dx.signum() * 0.2;
                    self.cooldown = 0.9;
                }
            }
            return input;
        }

        let dx = foe.body.position.x - pos.x;
        let dy = foe.body.position.y - pos.y;
        let dist_x = dx.abs();

        // Getup mixup after a missed tech.
        if me.getup_land && matches!(me.action, Action::Land { .. }) {
            let r = self.rand01();
            match diff {
                Difficulty::Chill => {
                    if r < 0.35 {
                        input.attack = true;
                    }
                }
                Difficulty::Normal => {
                    if r < 0.45 {
                        input.attack = true;
                    } else if r < 0.75 {
                        input.dodge = true;
                        input.move_x = dx.signum();
                    }
                }
                Difficulty::Rival => {
                    if r < 0.35 {
                        input.attack = true;
                    } else {
                        input.dodge = true;
                        input.move_x = if r < 0.7 { dx.signum() } else { -dx.signum() };
                    }
                }
            }
            return input;
        }

        // Crouch-cancel: hold down when a light hit is coming and we are not shielding.
        if me.body.grounded
            && !me.is_shielding()
            && matches!(foe.action, Action::Attack { kind, .. } if kind == MoveKind::Jab || kind == MoveKind::DownSweep || kind == MoveKind::Nair)
            && dist_x < 1.8
            && dy.abs() < 1.0
        {
            let p = match diff {
                Difficulty::Chill => 0.0,
                Difficulty::Normal => 0.22,
                Difficulty::Rival => 0.55,
            };
            if self.rand01() < p {
                input.down = true;
                input.move_x = 0.0;
                return input;
            }
        }

        // Shield up: hold it through the attack, then strike back while they recover.
        if self.shield_hold > 0.0 && me.body.grounded {
            input.shield = true;
            return input;
        }
        if std::mem::take(&mut self.punish)
            && me.body.grounded
            && dist_x < 1.5
            && dy.abs() < 1.0
            && self.cooldown <= 0.0
        {
            input.move_x = dx.signum() * 0.2;
            if self.rand01() < 0.45 {
                input.grab = true;
            } else {
                input.attack = true;
                input.down = foe.percent < 60.0;
            }
            self.cooldown = 0.4;
            return input;
        }

        // 2. Chase & spacing — close into real skeleton reach (~0.6–0.7 m fists/feet).
        let aggro = match diff {
            Difficulty::Chill => 0.65,
            Difficulty::Normal => 0.88,
            Difficulty::Rival => 1.0,
        };
        if dist_x > 0.72 {
            let toward = dx.signum();
            let ledge_pad = 0.55;
            let safe = (pos.x + toward * 0.45) > floor.min_x + ledge_pad
                && (pos.x + toward * 0.45) < floor.max_x - ledge_pad;
            if safe {
                input.move_x = toward * aggro;
            } else if dist_x > 1.4 {
                // Opponent is far past the lip — don't chase off; hold center.
                input.move_x = -pos.x.signum() * 0.55;
            } else {
                input.move_x = toward * aggro * 0.45;
            }
        } else if dist_x > 0.32 && self.cooldown > 0.0 {
            input.move_x = dx.signum() * 0.35;
        }

        // Height. A ground jump alone does not reach a platform, so the climb is jump, then
        // double jump at the top of the rise, by way of a lower platform when the opponent
        // stands higher than both jumps reach.
        let plat_above = stage.platforms.iter().any(|p| {
            p.y > pos.y + 0.4 && (foe.body.position.x >= p.min_x && foe.body.position.x <= p.max_x)
        });
        let foe_settled = foe.body.grounded && foe.body.on_platform;
        let step = if me.body.grounded && foe_settled && dy > CLIMB_REACH {
            stepping_platform(pos, foe.body.position, stage)
        } else {
            None
        };
        if let Some(step) = step {
            let under = pos.x.clamp(step.min_x + 0.5, step.max_x - 0.5);
            if (under - pos.x).abs() > 0.25 {
                input.move_x = (under - pos.x).signum() * aggro;
            } else {
                input.move_x = 0.0;
                if self.jump_cooldown <= 0.0 {
                    input.jump = true;
                    self.jump_cooldown = 0.3;
                }
            }
            return input;
        }
        if (dy > 1.3 || plat_above && dy > 0.8)
            && me.body.grounded
            && self.jump_cooldown <= 0.0
            && self.rand01() < 0.16
        {
            input.jump = true;
            self.jump_cooldown = 0.45;
        } else if !me.body.grounded
            && dy > 1.0
            && me.body.air_jumps > 0
            && me.body.velocity.y < 1.5
            && me.body.velocity.y > -6.0
            && self.jump_cooldown <= 0.0
            && (foe_settled || dist_x < 2.2)
        {
            input.jump = true;
            self.jump_cooldown = 0.3;
        } else if !me.body.grounded && dy < -1.4 && me.body.velocity.y < 0.0 {
            input.down = true;
        } else if me.body.grounded
            && me.body.on_platform
            && dy < -1.2
            && foe.body.grounded
            && self.cooldown <= 0.0
            && self.rand01() < 0.08
        {
            // Opponent is on the floor below: drop through instead of waiting up here.
            input.down = true;
            return input;
        }

        // 3. React once to each incoming attack: dodge it, shield it, or eat it.
        if let Action::Attack {
            kind,
            timer,
            swing_id,
        } = foe.action
        {
            let foe_faces_me = (dx < 0.0) == foe.body.face_right;
            let shot = kind == MoveKind::SpecialN && foe_faces_me && dist_x < 9.0;
            // React a bit outside contact range so startup is readable; strikes stay tighter.
            let melee = kind != MoveKind::SpecialN && dist_x < 1.35;
            if swing_id != self.seen_swing
                && (melee || shot)
                && dy.abs() < 1.3
                && self.cooldown <= 0.0
            {
                self.seen_swing = swing_id;
                let (dodge_p, shield_p, punish_p) = match diff {
                    Difficulty::Chill => (0.08, 0.06, 0.0),
                    Difficulty::Normal => (0.22, 0.2, 0.4),
                    Difficulty::Rival => (0.3, 0.38, 0.8),
                };
                let r = self.rand01();
                if r < dodge_p && melee {
                    input.dodge = true;
                    input.move_x = -dx.signum();
                    self.cooldown = 0.48;
                    return input;
                }
                // A shield does not stop a grab, so it is only raised against strikes.
                if r < dodge_p + shield_p && me.body.grounded && kind != MoveKind::Grab {
                    let data = kind.data();
                    let until_over = if shot {
                        let speed = foe.spec.kit.projectile().speed.max(1.0);
                        (data.startup - timer).max(0.0) + dist_x / speed
                    } else {
                        data.startup + data.active - timer
                    };
                    self.shield_hold = (until_over + 0.08).clamp(0.14, 0.9);
                    self.punish = melee && self.rand01() < punish_p;
                    self.cooldown = 0.2;
                    input.shield = true;
                    return input;
                }
            }
        }

        // Specials and grabs: zone with projectiles, dash in with side-B, counter or burst,
        // and grab a turtling opponent.
        if self.cooldown <= 0.0 && me.body.grounded {
            let spec_chance = match diff {
                Difficulty::Chill => 0.004,
                Difficulty::Normal => 0.014,
                Difficulty::Rival => 0.028,
            };
            // Mid-range dash special to close space.
            if dist_x > 1.8
                && dist_x < 4.8
                && dy.abs() < 1.1
                && dash_stays_on_stage(me, dx.signum(), stage)
                && self.rand01() < spec_chance * 1.4
            {
                input.special = true;
                input.move_x = dx.signum();
                self.cooldown = 0.85;
                return input;
            }
            // Neutral special as a zoning tool.
            if dist_x > 2.6 && dist_x < 9.0 && dy.abs() < 1.2 && self.rand01() < spec_chance {
                input.special = true;
                input.move_x = dx.signum() * 0.2;
                self.cooldown = 0.9;
                return input;
            }
            // Down special: counter when the foe is swinging, otherwise a burst at point-blank.
            if dist_x < 1.05
                && dy.abs() < 1.2
                && self.rand01() < spec_chance * 1.1
                && (matches!(foe.action, Action::Attack { .. }) || dist_x < 0.75)
            {
                input.special = true;
                input.down = true;
                input.move_x = 0.0;
                self.cooldown = 0.75;
                return input;
            }
            if foe.is_shielding() && dist_x < 0.85 && self.rand01() < 0.18 {
                input.grab = true;
                input.move_x = 0.0;
                self.cooldown = 0.6;
                return input;
            }
        }

        let strike_rate = match diff {
            Difficulty::Chill => 0.38,
            Difficulty::Normal => 0.22,
            Difficulty::Rival => 0.12,
        };

        // Fortnite slide when sprinting into mid-range, and aerial dive to edgeguard hangs.
        if self.cooldown <= 0.0
            && me.body.grounded
            && input.move_x.abs() > 0.55
            && dist_x > 1.4
            && dist_x < 4.2
            && dy.abs() < 0.9
            && self.rand01() < 0.14
        {
            input.sprint = true;
            input.slide = true;
            self.cooldown = 0.55;
            return input;
        }
        if matches!(foe.action, Action::LedgeHang { .. })
            && !me.body.grounded
            && self.cooldown <= 0.0
            && self.rand01() < 0.35
        {
            input.down = true;
            input.slide = true;
            self.cooldown = 0.7;
            return input;
        }

        if self.cooldown <= 0.0 && dist_x < 1.05 && dy.abs() < 1.55 {
            if !me.body.grounded {
                if dy < -0.45 && self.rand01() < 0.65 {
                    input.down = true;
                } else if dy > 0.45 && self.rand01() < 0.70 {
                    input.up = true;
                } else {
                    // Fair when approaching, Bair when the foe is behind facing.
                    let facing = if me.body.face_right { 1.0 } else { -1.0 };
                    let ahead = dx.signum() == facing;
                    if ahead && dist_x > 0.35 {
                        input.move_x = dx.signum();
                    } else if !ahead && dist_x > 0.35 && self.rand01() < 0.55 {
                        input.move_x = -facing;
                    }
                }
                input.attack = true;
                self.cooldown = strike_rate;
            } else if dist_x < 0.88 {
                let r = self.rand01();
                if r < 0.18 && self.jump_cooldown <= 0.0 {
                    // Short hop into an aerial keeps the pressure low to the ground.
                    input.jump = true;
                    self.hop_short = diff != Difficulty::Chill && self.rand01() < 0.6;
                    self.jump_cooldown = 0.4;
                } else if dy > 0.45 && r < 0.48 {
                    input.up = true;
                    input.attack = true;
                    input.attack_held = foe.percent > 75.0 && r > 0.85;
                    self.cooldown = strike_rate;
                } else if r < 0.65 && foe.percent < 55.0 {
                    input.down = true;
                    input.attack = true;
                    self.cooldown = strike_rate;
                } else {
                    // Soft stick → F-tilt; hard / hold → smash; run → dash attack.
                    let running = me.body.velocity.x.abs() > 2.2;
                    let smash = !running && foe.percent > 70.0 && r > 0.88;
                    input.move_x = dx.signum()
                        * if running || smash || r < 0.55 {
                            1.0
                        } else if r < 0.85 {
                            0.45
                        } else {
                            0.0
                        };
                    input.attack = true;
                    input.attack_held = smash;
                    self.cooldown = strike_rate;
                }
            }
        }

        // L-cancel: tap dodge just before an aerial lands so the lag is cut in half.
        if !me.body.grounded
            && matches!(
                me.action,
                Action::Attack { kind, .. } if kind.aerial_landing_lag().is_some()
            )
            && me.body.velocity.y < -1.5
            && near_landing(pos, stage)
        {
            let p = match diff {
                Difficulty::Chill => 0.0,
                Difficulty::Normal => 0.28,
                Difficulty::Rival => 0.72,
            };
            if self.rand01() < p {
                input.dodge = true;
            }
        }

        input
    }

    /// Passive Training-mode dummy: recovers safely if knocked off-stage and drifts back
    /// to `(2.2, 0)` without attacking so the player can test combos and spacing freely.
    pub fn decide_training(&mut self, me: &Fighter, stage: &StageGeometry, dt: f32) -> Input {
        self.tick(dt);
        let input = self.think_training(me, stage);
        self.hold_jump(input)
    }

    fn think_training(&mut self, me: &Fighter, stage: &StageGeometry) -> Input {
        if !me.is_alive() || matches!(me.action, Action::Hitstun { .. } | Action::Tumble { .. }) {
            return Input::default();
        }
        let mut input = Input::default();
        let pos = me.body.position;
        let floor = stage.main_floor;
        if pos.x < floor.min_x + 0.4 || pos.x > floor.max_x - 0.4 {
            input.move_x = if pos.x < 0.0 { 1.0 } else { -1.0 };
            if pos.y < 1.2 && me.body.velocity.y < 1.0 && self.jump_cooldown <= 0.0 {
                input.jump = true;
                self.jump_cooldown = 0.28;
            }
            return input;
        }
        let home_dx = 2.2 - pos.x;
        if home_dx.abs() > 0.65 && me.body.grounded {
            input.move_x = home_dx.signum() * 0.55;
        }
        input
    }
}

/// Stick direction to hold through the hit freeze: the one whose bent launch stays furthest
/// from every blast zone. Neutral unless steering buys real distance.
fn safest_di(me: &Fighter, stage: &StageGeometry) -> Vec2 {
    let stun = match me.action {
        Action::Hitstun { timer } | Action::Tumble { timer } => timer,
        _ => return Vec2::ZERO,
    };
    let margin = |stick: Vec2| {
        launch_margin(
            me.body.position,
            di_bend(me.body.velocity, stick),
            stun,
            me.spec.air_accel,
            stage,
        )
    };
    let mut best = (Vec2::ZERO, margin(Vec2::ZERO));
    for x in [-1.0, 0.0, 1.0] {
        for y in [-1.0, 0.0, 1.0] {
            let stick = Vec2::new(x, y);
            let m = margin(stick);
            // Any steer that survives beats one that does not, however narrowly.
            if m > best.1 + 0.3 || (best.1 <= 0.0 && m > 0.0) {
                best = (stick, m);
            }
        }
    }
    best.0
}

/// Whether a side special toward `dir` ends over the main floor. The dash keeps its speed
/// whether or not it connects, and one that leaves the stage ends too low to recover from.
fn dash_stays_on_stage(me: &Fighter, dir: f32, stage: &StageGeometry) -> bool {
    let data = MoveKind::SpecialS.data();
    // Full speed through startup and the active frames, then it bleeds off.
    let reach = me.spec.kit.dash_speed() * (data.startup + data.active + 0.12);
    let end = me.body.position.x + dir * reach;
    end > stage.main_floor.min_x + 0.6 && end < stage.main_floor.max_x - 0.6
}

/// Height above the CPU's feet that a ground jump plus a double jump still gets it to.
const CLIMB_REACH: f32 = 2.7;

/// Platform to climb first when the opponent stands higher than `CLIMB_REACH`: the nearest
/// one that is above `pos` and below the opponent.
fn stepping_platform(pos: Vec3, foe: Vec3, stage: &StageGeometry) -> Option<Platform> {
    stage
        .platforms
        .iter()
        .filter(|p| p.y > pos.y + 0.4 && p.y < foe.y - 0.4 && p.y - pos.y <= CLIMB_REACH)
        .min_by(|a, b| {
            let gap = |p: &Platform| (pos.x.clamp(p.min_x, p.max_x) - pos.x).abs();
            gap(a).total_cmp(&gap(b))
        })
        .copied()
}

/// Whether a falling fighter at `pos` is about to touch the floor or a platform.
fn near_landing(pos: Vec3, stage: &StageGeometry) -> bool {
    const REACH: f32 = 0.65;
    let floor = stage.main_floor;
    let ground = stage
        .solid
        .as_ref()
        .and_then(|solid| solid.top_at(pos.x))
        .or((pos.x >= floor.min_x && pos.x <= floor.max_x).then_some(floor.y));
    let over_ground = ground.is_some_and(|y| pos.y >= y - 0.1 && pos.y - y < REACH);
    over_ground
        || stage
            .platforms
            .iter()
            .any(|p| pos.x >= p.min_x && pos.x <= p.max_x && (pos.y - p.y).abs() < REACH)
}
