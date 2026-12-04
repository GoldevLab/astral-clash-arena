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

        // 1. Off-stage recovery priority!
        if pos.x < floor.min_x + 0.4 || pos.x > floor.max_x - 0.4 {
            input.move_x = if pos.x < 0.0 { 1.0 } else { -1.0 };
            if pos.y < 1.2 && me.body.velocity.y < 1.0 && self.jump_cooldown <= 0.0 {
                input.jump = true;
                self.jump_cooldown = 0.28;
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

        // Jump up if opponent is on a higher platform.
        if dy > 1.3 && me.body.grounded && self.jump_cooldown <= 0.0 && self.rand01() < 0.12 {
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
}
