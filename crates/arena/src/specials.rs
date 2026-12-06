//! Fighter kits, special moves (R), projectiles, and grabs & throws (F).
//!
//! Every special has the same four slots, as in Smash 64: neutral (projectile), side (dash
//! attack), up (recovery) and down (counter or burst). Each kit tunes them differently.

use glam::Vec3;
use motor_core::{Avatar, Burst};
use serde::{Deserialize, Serialize};

use crate::combat::{capsules_overlap, smash_knockback};
use crate::fighter::{Capsule, Fighter, MoveKind, ShieldOutcome};
use crate::fx;

/// Seconds a grab holds before the opponent breaks free (and is thrown forward).
pub const GRAB_HOLD: f32 = 2.4;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kit {
    /// Balanced swordfighter: aether wave, dash slash, rising slash, counter.
    #[default]
    Blade,
    /// Light and fast: ember bolt, fox rush, fox leap, flame spin.
    Fox,
    /// Heavy tank: solar orb, shield bash, sun rise, solar guard (counter).
    Sentinel,
    /// Ranged striker: astral bolt, comet dash, star climb, gravity burst.
    Striker,
}

#[derive(Clone, Copy, Debug)]
pub struct ProjectileSpec {
    pub speed: f32,
    pub damage: f32,
    pub base_kb: f32,
    pub radius: f32,
    pub life: f32,
}

impl Kit {
    /// Name shown when a special starts.
    pub fn move_name(self, kind: MoveKind) -> &'static str {
        match (self, kind) {
            (_, MoveKind::Grab) => "GRAB",
            (Kit::Blade, MoveKind::SpecialN) => "AETHER WAVE",
            (Kit::Blade, MoveKind::SpecialS) => "DASH SLASH",
            (Kit::Blade, MoveKind::SpecialU) => "RISING SLASH",
            (Kit::Blade, MoveKind::SpecialD) => "COUNTER",
            (Kit::Fox, MoveKind::SpecialN) => "EMBER BOLT",
            (Kit::Fox, MoveKind::SpecialS) => "FOX RUSH",
            (Kit::Fox, MoveKind::SpecialU) => "FOX LEAP",
            (Kit::Fox, MoveKind::SpecialD) => "FLAME SPIN",
            (Kit::Sentinel, MoveKind::SpecialN) => "SOLAR ORB",
            (Kit::Sentinel, MoveKind::SpecialS) => "SHIELD BASH",
            (Kit::Sentinel, MoveKind::SpecialU) => "SUN RISE",
            (Kit::Sentinel, MoveKind::SpecialD) => "SOLAR GUARD",
            (Kit::Striker, MoveKind::SpecialN) => "ASTRAL BOLT",
            (Kit::Striker, MoveKind::SpecialS) => "COMET DASH",
            (Kit::Striker, MoveKind::SpecialU) => "STAR CLIMB",
            (Kit::Striker, MoveKind::SpecialD) => "GRAVITY BURST",
            _ => "",
        }
    }

    pub fn projectile(self) -> ProjectileSpec {
        match self {
            Kit::Blade => ProjectileSpec {
                speed: 11.0,
                damage: 7.0,
                base_kb: 5.5,
                radius: 0.36,
                life: 0.85,
            },
            Kit::Fox => ProjectileSpec {
                speed: 15.0,
                damage: 5.0,
                base_kb: 4.5,
                radius: 0.26,
                life: 0.6,
            },
            Kit::Sentinel => ProjectileSpec {
                speed: 6.0,
                damage: 12.0,
                base_kb: 7.5,
                radius: 0.58,
                life: 1.5,
            },
            Kit::Striker => ProjectileSpec {
                speed: 17.0,
                damage: 8.0,
                base_kb: 5.0,
                radius: 0.3,
                life: 1.1,
            },
        }
    }

    /// Horizontal speed of the side special while it is active.
    pub fn dash_speed(self) -> f32 {
        match self {
            Kit::Blade => 12.5,
            Kit::Fox => 15.5,
            Kit::Sentinel => 9.0,
            Kit::Striker => 14.5,
        }
    }

    /// Upward speed of the up special.
    pub fn up_speed(self) -> f32 {
        match self {
            Kit::Blade => 11.5,
            Kit::Fox => 12.5,
            Kit::Sentinel => 10.0,
            Kit::Striker => 11.8,
        }
    }

    /// Whether the down special is a counter stance instead of a burst.
    pub fn counters(self) -> bool {
        matches!(self, Kit::Blade | Kit::Sentinel)
    }

    /// Kit from a fighter id in `fighters.json`; unknown ids get the balanced kit.
    pub fn from_id(id: &str) -> Self {
        match id {
            "vexa" => Kit::Fox,
            "solaris" => Kit::Sentinel,
            "astryx" => Kit::Striker,
            _ => Kit::Blade,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThrowDir {
    Forward,
    Back,
    Up,
    Down,
}

#[derive(Clone, Debug)]
pub struct Projectile {
    pub owner: usize,
    pub pos: Vec3,
    pub vel: Vec3,
    pub radius: f32,
    pub damage: f32,
    pub base_kb: f32,
    pub life: f32,
    pub age: f32,
    pub color: Vec3,
    pub swing_id: u32,
}

impl Projectile {
    pub fn launch(owner: usize, fighter: &Fighter, spec: ProjectileSpec, swing_id: u32) -> Self {
        let dir = if fighter.body.face_right { 1.0 } else { -1.0 };
        Self {
            owner,
            pos: fighter.body.position + Vec3::new(dir * 0.7, 1.1, 0.0),
            vel: Vec3::new(dir * spec.speed, 0.0, 0.0),
            radius: spec.radius,
            damage: spec.damage * fighter.spec.power,
            base_kb: spec.base_kb,
            life: spec.life,
            age: 0.0,
            color: Vec3::from_array(fighter.spec.accent),
            swing_id,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ProjectileHit {
    pub owner: usize,
    pub contact: Vec3,
    pub damage: f32,
}

/// What the match loop needs to know about projectiles this step.
#[derive(Clone, Debug, Default)]
pub struct ProjectileReport {
    pub hits: Vec<ProjectileHit>,
    /// `(fighter, contact)` for each projectile sent back by a parry.
    pub parries: Vec<(usize, Vec3)>,
}

/// Moves projectiles, trails them with sparks, and resolves hits, shields, parries and counters.
pub fn step_projectiles(
    projectiles: &mut Vec<Projectile>,
    fighters: &mut [Fighter],
    avatars: &[&Avatar],
    dt: f32,
    bursts: &mut Vec<Burst>,
    teams: Option<&[u8]>,
) -> ProjectileReport {
    let n = fighters.len().min(avatars.len());
    let mut report = ProjectileReport::default();
    let mut i = 0;
    while i < projectiles.len() {
        let mut remove = false;
        {
            let p = &mut projectiles[i];
            p.pos += p.vel * dt;
            p.life -= dt;
            p.age += dt;
            let frame = (p.age * 60.0) as u32;
            let owner = p.owner.min(n.saturating_sub(1));
            fx::projectile(
                fighters[owner].spec.kit,
                p.pos,
                p.vel,
                p.radius,
                frame,
                bursts,
            );
            if p.life <= 0.0 || p.pos.x.abs() > 34.0 || p.pos.y.abs() > 34.0 {
                remove = true;
            }
        }
        if !remove {
            let owner = projectiles[i].owner.min(n.saturating_sub(1));
            let hitbox = Capsule {
                a: projectiles[i].pos,
                b: projectiles[i].pos,
                radius: projectiles[i].radius,
            };
            for def in 0..n {
                if def == owner {
                    continue;
                }
                if let Some(t) = teams {
                    if def < t.len() && owner < t.len() && t[def] == t[owner] {
                        continue;
                    }
                }
                if !fighters[def].is_alive() {
                    continue;
                }
                let hurt = fighters[def].hurtboxes(avatars[def]);
                let contact = hurt
                    .iter()
                    .copied()
                    .flatten()
                    .find_map(|hb| capsules_overlap(hitbox, hb));
                let Some(contact) = contact else {
                    continue;
                };
                let (damage, swing_id, vel, base_kb) = {
                    let p = &projectiles[i];
                    (p.damage, p.swing_id, p.vel, p.base_kb)
                };
                let dir_x = vel.x.signum();
                if fighters[def].is_countering() {
                    let p = &mut projectiles[i];
                    p.owner = def;
                    p.vel = -p.vel * 1.2;
                    p.damage *= 1.3;
                    p.life = p.life.max(0.8);
                    p.swing_id = p.swing_id.wrapping_add(1);
                    bursts.push(Burst::shockwave_flash(
                        contact,
                        Vec3::new(1.0, 0.9, 0.4),
                        1.2,
                    ));
                } else if fighters[def].is_dodging() || !fighters[def].is_vulnerable() {
                    // Passes through an invulnerable fighter.
                } else if fighters[def].can_parry() {
                    if fighters[def].parry(swing_id) {
                        let p = &mut projectiles[i];
                        p.owner = def;
                        p.vel = -p.vel;
                        p.life = p.life.max(0.8);
                        p.swing_id = p.swing_id.wrapping_add(1);
                        let gold = Vec3::new(1.0, 0.92, 0.55);
                        bursts.push(Burst::hit_sparks(contact, Vec3::Y, 1.0, gold));
                        bursts.push(Burst::shockwave_flash(contact, gold, 1.3));
                        report.parries.push((def, contact));
                    }
                } else if fighters[def].is_shielding() {
                    let outcome = fighters[def]
                        .absorb_shield_hit(swing_id, damage, dir_x)
                        .unwrap_or(ShieldOutcome::Blocked);
                    let broke = outcome == ShieldOutcome::Broke;
                    fighters[def].sfx_shield = Some(outcome);
                    crate::fx::shield_impact(
                        fighters[def].spec.kit,
                        contact,
                        Vec3::new(dir_x, 0.2, 0.0),
                        damage,
                        broke,
                        bursts,
                    );
                    remove = true;
                } else {
                    let new_pct = fighters[def].percent + damage;
                    let kb_speed =
                        smash_knockback(new_pct, damage, fighters[def].spec.weight, base_kb);
                    let rad = 32.0_f32.to_radians();
                    let kb_dir = Vec3::new(dir_x * rad.cos(), rad.sin(), 0.0);
                    let hitstun = (0.16 + kb_speed * 0.028).clamp(0.18, 0.72);
                    let tumble = kb_speed >= 11.5;
                    if fighters[def].apply_hit(
                        swing_id,
                        damage,
                        kb_dir * kb_speed,
                        0.08,
                        hitstun,
                        tumble,
                    ) {
                        fighters[def].last_hit_by = Some(owner);
                        fighters[owner].note_connecting_move(MoveKind::SpecialN);
                        fighters[owner].damage_dealt += damage;
                        fx::hit(
                            fighters[owner].spec.kit,
                            contact,
                            kb_dir,
                            1.0,
                            false,
                            bursts,
                        );
                        report.hits.push(ProjectileHit {
                            owner,
                            contact,
                            damage,
                        });
                    }
                    remove = true;
                }
                break;
            }
        }
        if remove {
            projectiles.swap_remove(i);
        } else {
            i += 1;
        }
    }
    report
}

/// Keeps a held fighter in the grabber's hands and carries out pummels and throws.
pub fn resolve_grabs(fighters: &mut [Fighter], bursts: &mut Vec<Burst>, dt: f32) {
    let n = fighters.len();
    for idx in 0..n {
        let partner = if n == 2 {
            1 - idx
        } else {
            // Grab partner is whoever is grabbed / holding opposite this slot.
            (0..n)
                .find(|&j| {
                    j != idx
                        && ((fighters[idx].grabbed_timer > 0.0 && fighters[j].holding_timer > 0.0)
                            || (fighters[idx].holding_timer > 0.0
                                && fighters[j].grabbed_timer > 0.0))
                })
                .unwrap_or(idx)
        };
        if fighters[idx].grabbed_timer > 0.0 && fighters[partner].holding_timer <= 0.0 {
            fighters[idx].release_grab();
        }
    }
    for att in 0..n {
        if fighters[att].holding_timer <= 0.0 {
            continue;
        }
        let def = (0..n)
            .find(|&j| j != att && fighters[j].grabbed_timer > 0.0)
            .unwrap_or(att);
        if def == att || fighters[def].grabbed_timer <= 0.0 || !fighters[def].is_alive() {
            fighters[att].holding_timer = 0.0;
            continue;
        }
        let dir = if fighters[att].body.face_right {
            1.0
        } else {
            -1.0
        };
        // Snap victim chest into the grabber's hand clinch (falls back to ~0.55m).
        let pin = fighters[att].clinch_pin();
        fighters[def].body.position.x = pin.x;
        fighters[def].body.position.y = fighters[att].body.position.y;
        fighters[def].body.position.z = 0.0;
        fighters[def].body.velocity = Vec3::ZERO;
        fighters[def].body.grounded = true;
        fighters[def].body.on_platform = fighters[att].body.on_platform;
        // Face the grabber so the struggle reads as a clinch.
        fighters[def].body.face_right = !fighters[att].body.face_right;
        let mash = std::mem::take(&mut fighters[def].mash_cut);
        fighters[att].holding_timer = (fighters[att].holding_timer - dt - mash).max(0.0);
        fighters[def].grabbed_timer = (fighters[def].grabbed_timer - dt).max(0.0);
        let accent = Vec3::from_array(fighters[att].spec.accent);

        if std::mem::take(&mut fighters[att].grab_pummel) {
            fighters[def].percent = (fighters[def].percent + 2.0).min(999.0);
            fighters[att].damage_dealt += 2.0;
            bursts.push(Burst::hit_sparks(
                pin + Vec3::Y,
                Vec3::new(dir, 0.3, 0.0),
                0.35,
                accent,
            ));
        }

        let throw = fighters[att]
            .grab_throw
            .take()
            .or(if fighters[att].holding_timer <= 0.0 {
                Some(ThrowDir::Forward)
            } else {
                None
            });
        let Some(throw) = throw else {
            continue;
        };
        fighters[att].holding_timer = 0.0;
        fighters[att].throw_anim = 0.48;
        fighters[att].throw_dir = Some(throw);
        fighters[def].release_grab();
        let (angle, base, damage, flip) = match throw {
            ThrowDir::Forward => (38.0_f32, 8.5, 6.0, 1.0),
            ThrowDir::Back => (38.0, 9.5, 7.0, -1.0),
            ThrowDir::Up => (86.0, 8.5, 5.0, 1.0),
            // Negative angle so the victim is spiked / buried toward the ground.
            ThrowDir::Down => (-55.0, 6.5, 5.0, 1.0),
        };
        let damage = damage * fighters[att].spec.power;
        let new_pct = fighters[def].percent + damage;
        let kb_speed = smash_knockback(new_pct, damage, fighters[def].spec.weight, base);
        let rad = angle.to_radians();
        let kb_dir = Vec3::new(dir * flip * rad.cos(), rad.sin(), 0.0);
        let hitstun = (0.16 + kb_speed * 0.028).clamp(0.18, 0.72);
        let swing = fighters[att].alloc_swing_id();
        if fighters[def].apply_hit(
            swing,
            damage,
            kb_dir * kb_speed,
            0.10,
            hitstun,
            kb_speed >= 11.5,
        ) {
            fighters[att].damage_dealt += damage;
            fighters[att].hitlag = 0.08;
            fighters[att].sfx_throw = true;
            bursts.push(Burst::hit_sparks(pin + Vec3::Y, kb_dir, 1.35, accent));
            bursts.push(Burst::shockwave_flash(pin + Vec3::Y, accent, 1.35));
            fx::hit(
                fighters[att].spec.kit,
                pin + Vec3::Y,
                kb_dir,
                1.1,
                true,
                bursts,
            );
        }
    }
}
