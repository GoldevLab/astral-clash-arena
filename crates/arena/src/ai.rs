//! Responsive CPU opponent AI with off-stage recovery, platform chasing, and attack mixups.

use crate::fighter::{Action, Fighter, Input};
use crate::stage::StageGeometry;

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

pub struct CpuBrain {
    cooldown: f32,
    jump_cooldown: f32,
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
            rng: 0x1357_9BDF,
        }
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
        self.cooldown = (self.cooldown - dt).max(0.0);
        self.jump_cooldown = (self.jump_cooldown - dt).max(0.0);

        if !me.is_alive() || matches!(me.action, Action::Hitstun { .. } | Action::Tumble { .. }) {
            return Input::default();
        }

        let mut input = Input::default();
        let pos = me.body.position;
        let floor = stage.main_floor;

        // Holding the opponent: pummel for a moment, then throw forward.
        if me.holding_timer > 0.0 {
            if me.holding_timer < 2.0 {
                input.move_x = if me.body.face_right { 1.0 } else { -1.0 };
            } else {
                input.attack = true;
            }
            return input;
        }

        // Ukemi / Tech when tumbling into the ground or a platform on Normal/Rival.
        if matches!(me.action, Action::Tumble { .. })
            && me.body.velocity.y < -2.0
            && (pos.y < 0.65
                || stage
                    .platforms
                    .iter()
                    .any(|p| pos.x >= p.min_x && pos.x <= p.max_x && (pos.y - p.y).abs() < 0.65))
        {
            let tech_p = match diff {
                Difficulty::Chill => 0.0,
                Difficulty::Normal => 0.35,
                Difficulty::Rival => 0.85,
            };
            if self.rand01() < tech_p {
                input.dodge = true;
                input.move_x = if pos.x > 0.0 { -1.0 } else { 1.0 };
                return input;
            }
        }

        // 1. Off-stage recovery priority!
        if pos.x < floor.min_x + 0.4 || pos.x > floor.max_x - 0.4 {
            input.move_x = if pos.x < 0.0 { 1.0 } else { -1.0 };
            if pos.y < 1.2 && me.body.velocity.y < 1.0 && self.jump_cooldown <= 0.0 {
                input.jump = true;
                self.jump_cooldown = 0.28;
            }
            // Out of jumps and sinking: use the up special to get back (once per airtime).
            if pos.y < -0.4
                && me.body.velocity.y < -1.0
                && me.body.air_jumps == 0
                && me.can_up_special()
            {
                input.special = true;
                input.up = true;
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
                } else if foe_dx.abs() < 3.2 && foe_dy.abs() < 1.8 && me.body.grounded {
                    // Side special off the ledge to catch recovering foes.
                    input.special = true;
                    input.move_x = foe_dx.signum();
                    self.cooldown = 0.7;
                }
            }
            return input;
        }

        let dx = foe.body.position.x - pos.x;
        let dy = foe.body.position.y - pos.y;
        let dist_x = dx.abs();

        // 2. Chase & spacing.
        let aggro = match diff {
            Difficulty::Chill => 0.65,
            Difficulty::Normal => 0.88,
            Difficulty::Rival => 1.0,
        };
        if dist_x > 1.05 {
            input.move_x = dx.signum() * aggro;
        } else if dist_x > 0.35 && self.cooldown > 0.0 {
            input.move_x = dx.signum() * 0.4;
        }

        // Jump up if opponent is on a higher platform (respecting stages with 0, 2, or 3 platforms).
        let plat_above = stage.platforms.iter().any(|p| {
            p.y > pos.y + 0.4 && (foe.body.position.x >= p.min_x && foe.body.position.x <= p.max_x)
        });
        if (dy > 1.3 || plat_above && dy > 0.8)
            && me.body.grounded
            && self.jump_cooldown <= 0.0
            && self.rand01() < 0.16
        {
            input.jump = true;
            self.jump_cooldown = 0.45;
        } else if !me.body.grounded && dy < -1.4 && me.body.velocity.y < 0.0 {
            input.down = true;
        }

        // 3. Dodge incoming close-range attacks on Normal/Rival or strike when in range.
        let dodge_chance = match diff {
            Difficulty::Chill => 0.04,
            Difficulty::Normal => 0.16,
            Difficulty::Rival => 0.32,
        };
        if matches!(foe.action, Action::Attack { .. })
            && dist_x < 1.9
            && dy.abs() < 1.3
            && self.cooldown <= 0.0
            && self.rand01() < dodge_chance
        {
            input.dodge = true;
            input.move_x = -dx.signum();
            self.cooldown = 0.48;
            return input;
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
            if dist_x > 1.8 && dist_x < 4.8 && dy.abs() < 1.1 && self.rand01() < spec_chance * 1.4 {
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
            if dist_x < 1.6
                && dy.abs() < 1.2
                && self.rand01() < spec_chance * 1.1
                && (matches!(foe.action, Action::Attack { .. }) || dist_x < 1.15)
            {
                input.special = true;
                input.down = true;
                input.move_x = 0.0;
                self.cooldown = 0.75;
                return input;
            }
            if foe.is_shielding() && dist_x < 1.3 && self.rand01() < 0.18 {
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
        if self.cooldown <= 0.0 && dist_x < 1.7 && dy.abs() < 1.55 {
            if !me.body.grounded {
                if dy < -0.45 && self.rand01() < 0.65 {
                    input.down = true;
                } else if dy > 0.45 && self.rand01() < 0.70 {
                    input.up = true;
                }
                input.attack = true;
                self.cooldown = strike_rate;
            } else if dist_x < 1.45 {
                let r = self.rand01();
                if r < 0.18 && self.jump_cooldown <= 0.0 {
                    input.jump = true;
                    self.jump_cooldown = 0.4;
                } else if dy > 0.45 && r < 0.48 {
                    input.up = true;
                    input.attack = true;
                    self.cooldown = strike_rate;
                } else if r < 0.65 && foe.percent < 55.0 {
                    input.down = true;
                    input.attack = true;
                    self.cooldown = strike_rate;
                } else {
                    input.move_x = dx.signum()
                        * if foe.percent > 65.0 || r < 0.85 {
                            1.0
                        } else {
                            0.0
                        };
                    input.attack = true;
                    self.cooldown = strike_rate;
                }
            }
        }
        input
    }

    /// Passive Training-mode dummy: recovers safely if knocked off-stage and drifts back
    /// to `(2.2, 0)` without attacking so the player can test combos and spacing freely.
    pub fn decide_training(&mut self, me: &Fighter, stage: &StageGeometry, dt: f32) -> Input {
        self.jump_cooldown = (self.jump_cooldown - dt).max(0.0);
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
