//! Combat resolution: 3D capsule-capsule overlap, Smash knockback scaling, hitlag,
//! blast-zone KOs, and combat VFX burst generation.

use glam::Vec3;
use motor_core::{Avatar, Burst};

use crate::fighter::{
    Action, Capsule, Fighter, MoveKind, ShieldOutcome, GRAVITY, STEP, STUN_AIR_DRAG,
};
use crate::fx;
use crate::specials::GRAB_HOLD;
use crate::stage::StageGeometry;

#[derive(Clone, Debug)]
pub enum CombatEvent {
    Hit {
        attacker: usize,
        defender: usize,
        kind: MoveKind,
        contact: Vec3,
        kb_dir: Vec3,
        damage: f32,
        charge: f32,
        heavy: bool,
        meteor: bool,
        lethal: bool,
    },
    Shield {
        contact: Vec3,
        broke: bool,
    },
    /// A hit landed right after the shield was released: no damage, and the attacker is
    /// frozen long enough to be punished.
    Parry {
        defender: usize,
        contact: Vec3,
    },
    Evade {
        evader: usize,
        pos: Vec3,
    },
    Clash {
        pos: Vec3,
    },
    Ko {
        victim: usize,
        killer: usize,
        pos: Vec3,
        inward_dir: Vec3,
        color: Vec3,
    },
}

/// Seconds a parried attacker stays frozen, which is the opening the defender gets.
/// Attacker freeze on a Perfect Shield so the defender gets a clear punish window.
pub(crate) const PARRY_FREEZE: f32 = 0.30;

/// How fast knockback grows with damage. With the blast zones about 12 m up and 15 m out
/// and gravity 28, a mid-weight survives centre-stage smashes into the ~140%s and up-airs
/// into the ~120%s; jabs and tilts never finish a stock on their own.
const KB_GROWTH: f32 = 0.24;

/// Smash-style knockback magnitude used by melee, projectiles and throws.
pub(crate) fn smash_knockback(new_pct: f32, damage: f32, weight: f32, base: f32) -> f32 {
    (new_pct / 10.0 + new_pct * damage / 22.0) * (200.0 / (weight.max(40.0) + 100.0)) * KB_GROWTH
        + base
}

/// Whether a launch from `pos` at `vel` carries a fighter past a blast zone before they can
/// do anything about it.
pub(crate) fn launch_is_lethal(
    pos: Vec3,
    vel: Vec3,
    hitstun: f32,
    air_accel: f32,
    stage: &StageGeometry,
) -> bool {
    launch_margin(pos, vel, hitstun, air_accel, stage) <= 0.0
}

/// Closest a launched fighter gets to a blast zone, in metres; zero or less when they are
/// carried out. The flight is followed through `hitstun` with stun drag, then with the
/// fighter steering against it, until they land or start falling under control.
pub(crate) fn launch_margin(
    pos: Vec3,
    vel: Vec3,
    hitstun: f32,
    air_accel: f32,
    stage: &StageGeometry,
) -> f32 {
    let (mut pos, mut vel) = (pos, vel);
    let blast = stage.blast;
    let floor = stage.main_floor;
    let mut margin = f32::MAX;
    let mut t = 0.0;
    while t < 3.0 {
        let stunned = t < hitstun;
        let drag = if stunned { STUN_AIR_DRAG } else { air_accel };
        vel.x *= (-drag * STEP).exp();
        vel.y -= GRAVITY * STEP;
        let prev_y = pos.y;
        pos += vel * STEP;
        t += STEP;
        margin = margin
            .min(pos.x - blast.left)
            .min(blast.right - pos.x)
            .min(pos.y - blast.bottom)
            .min(blast.top - pos.y);
        if margin <= 0.0 {
            break;
        }
        if vel.y <= 0.0 {
            if !stunned {
                // In control and no longer rising: from here it is a recovery, not a KO.
                break;
            }
            let ground = match stage.solid.as_ref() {
                Some(solid) => solid.top_at(pos.x),
                None => (pos.x >= floor.min_x && pos.x <= floor.max_x).then_some(floor.y),
            };
            if ground.is_some_and(|y| prev_y >= y && pos.y <= y) {
                break;
            }
        }
    }
    margin
}

/// Squared minimum distance between two 3D line segments `[p1, q1]` and `[p2, q2]`.
pub fn segment_distance_sq(p1: Vec3, q1: Vec3, p2: Vec3, q2: Vec3) -> f32 {
    let d1 = q1 - p1;
    let d2 = q2 - p2;
    let r = p1 - p2;
    let a = d1.dot(d1);
    let e = d2.dot(d2);
    let f = d2.dot(r);

    let (s, t) = if a <= 1.0e-6 && e <= 1.0e-6 {
        (0.0, 0.0)
    } else if a <= 1.0e-6 {
        (0.0, (f / e).clamp(0.0, 1.0))
    } else {
        let c = d1.dot(r);
        if e <= 1.0e-6 {
            ((-c / a).clamp(0.0, 1.0), 0.0)
        } else {
            let b = d1.dot(d2);
            let denom = a * e - b * b;
            let mut s = if denom != 0.0 {
                ((b * f - c * e) / denom).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let mut t = (b * s + f) / e;
            if t < 0.0 {
                t = 0.0;
                s = (-c / a).clamp(0.0, 1.0);
            } else if t > 1.0 {
                t = 1.0;
                s = ((b - c) / a).clamp(0.0, 1.0);
            }
            (s, t)
        }
    };
    let c1 = p1 + d1 * s;
    let c2 = p2 + d2 * t;
    c1.distance_squared(c2)
}

pub fn capsules_overlap(a: Capsule, b: Capsule) -> Option<Vec3> {
    // Arena is a 2.5D fighter: skeleton capsules keep exact X/Y bone positions,
    // but depth (Z) from shoulder width / stance must not invent misses or hits.
    let flat = |p: Vec3| Vec3::new(p.x, p.y, 0.0);
    let r = a.radius + b.radius;
    if segment_distance_sq(flat(a.a), flat(a.b), flat(b.a), flat(b.b)) <= r * r {
        Some((a.a + a.b + b.a + b.b) * 0.25)
    } else {
        None
    }
}

fn same_team(teams: Option<&[u8]>, a: usize, b: usize) -> bool {
    match teams {
        Some(t) if a < t.len() && b < t.len() => t[a] == t[b],
        _ => false,
    }
}

pub fn resolve_combat(
    fighters: &mut [Fighter],
    avatars: &[&Avatar],
    stage: &StageGeometry,
    events: &mut Vec<CombatEvent>,
    bursts: &mut Vec<Burst>,
    teams: Option<&[u8]>,
) {
    let n = fighters.len().min(avatars.len());
    debug_assert!(n >= 2);

    // 0. Hitbox-vs-hitbox clashes between opposing fighters.
    for a in 0..n {
        for b in (a + 1)..n {
            if same_team(teams, a, b) || !fighters[a].is_alive() || !fighters[b].is_alive() {
                continue;
            }
            let (Some((k0, _s0, hb0)), Some((k1, _s1, hb1))) = (
                fighters[a].active_hitboxes(avatars[a]),
                fighters[b].active_hitboxes(avatars[b]),
            ) else {
                continue;
            };
            let mut clash_pos = None;
            for c0 in hb0.into_iter().flatten() {
                for c1 in hb1.into_iter().flatten() {
                    if let Some(p) = capsules_overlap(c0, c1) {
                        clash_pos = Some(p);
                        break;
                    }
                }
                if clash_pos.is_some() {
                    break;
                }
            }
            let heavy0 = matches!(
                k0,
                MoveKind::Smash
                    | MoveKind::UpSmash
                    | MoveKind::DownSmash
                    | MoveKind::Dair
                    | MoveKind::Dive
                    | MoveKind::Slide
            );
            let heavy1 = matches!(
                k1,
                MoveKind::Smash
                    | MoveKind::UpSmash
                    | MoveKind::DownSmash
                    | MoveKind::Dair
                    | MoveKind::Dive
                    | MoveKind::Slide
            );
            if let Some(pos) = clash_pos {
                if heavy0 == heavy1 && k0 != MoveKind::Grab && k1 != MoveKind::Grab {
                    let dir0 = if fighters[a].body.position.x <= fighters[b].body.position.x {
                        -1.0
                    } else {
                        1.0
                    };
                    fighters[a].apply_clash(dir0, 0.13);
                    fighters[b].apply_clash(-dir0, 0.13);
                    let gold = Vec3::new(1.0, 0.86, 0.28);
                    bursts.push(Burst::hit_sparks(pos, Vec3::Y, 1.5, gold));
                    bursts.push(Burst::shockwave_flash(pos, gold, 1.7));
                    events.push(CombatEvent::Clash { pos });
                }
            }
        }
    }

    // 1. Collect hits across all opposing pairs before applying knockback.
    let mut hits: Vec<(usize, usize, MoveKind, u32, Vec3)> = Vec::with_capacity(16);
    for att in 0..n {
        if !fighters[att].is_alive() {
            continue;
        }
        let Some((kind, swing_id, hitboxes)) = fighters[att].active_hitboxes(avatars[att]) else {
            continue;
        };
        for def in 0..n {
            if att == def || same_team(teams, att, def) || !fighters[def].is_alive() {
                continue;
            }
            let hurtboxes = fighters[def].hurtboxes(avatars[def]);
            let mut first_overlap = None;
            for hitbox in hitboxes.iter().copied().flatten() {
                for hb in hurtboxes.iter().copied().flatten() {
                    if let Some(contact) = capsules_overlap(hitbox, hb) {
                        first_overlap = Some(contact);
                        break;
                    }
                }
                if first_overlap.is_some() {
                    break;
                }
            }
            if fighters[def].is_dodging() {
                if fighters[def].last_evaded_swing != swing_id && first_overlap.is_some() {
                    fighters[def].last_evaded_swing = swing_id;
                    fighters[def].invuln = fighters[def].invuln.max(0.14);
                    let contact = fighters[def].body.position + Vec3::Y * 0.95;
                    bursts.push(Burst::spawn_ring(contact, Vec3::new(0.24, 0.94, 1.0)));
                    events.push(CombatEvent::Evade {
                        evader: def,
                        pos: contact,
                    });
                }
                continue;
            }
            let dive_pops_hang = matches!(kind, MoveKind::Dive)
                && matches!(fighters[def].action, Action::LedgeHang { .. });
            if !fighters[def].is_vulnerable() && !dive_pops_hang {
                continue;
            }
            if let Some(contact) = first_overlap {
                hits.push((att, def, kind, swing_id, contact));
            }
        }
    }

    for (att, def, kind, swing_id, contact) in hits {
        if kind == MoveKind::Grab {
            // A grab beats the shield, and never damages by itself.
            // Mutual grabs in the same frame: the first resolved grab wins; the other is ignored.
            if fighters[att].holding_timer <= 0.0
                && fighters[att].grabbed_timer <= 0.0
                && fighters[def].holding_timer <= 0.0
                && fighters[def].grabbed_timer <= 0.0
            {
                fighters[att].start_holding(GRAB_HOLD);
                fighters[def].get_grabbed(GRAB_HOLD);
                let accent = Vec3::from_array(fighters[att].spec.accent);
                bursts.push(Burst::spawn_ring(contact, accent));
            }
            continue;
        }
        if fighters[def].is_countering() {
            // The counter stance negates the hit and punishes the attacker.
            let counter_dmg = (kind.data_ex(fighters[att].is_dash_attack).damage * 0.6 + 7.0)
                * fighters[def].spec.power;
            let new_pct = fighters[att].percent + counter_dmg;
            let kb_speed =
                smash_knockback(new_pct, counter_dmg, fighters[att].spec.weight, 8.0) * 1.1;
            let away = if fighters[att].body.position.x >= fighters[def].body.position.x {
                1.0
            } else {
                -1.0
            };
            let rad = 40.0_f32.to_radians();
            let kb_vel = Vec3::new(away * rad.cos(), rad.sin(), 0.0) * kb_speed;
            let swing = fighters[def].alloc_swing_id();
            let hitstun = (0.16 + kb_speed * 0.028).clamp(0.18, 0.72);
            if fighters[att].apply_hit(swing, counter_dmg, kb_vel, 0.14, hitstun, kb_speed >= 11.5)
            {
                fighters[att].last_hit_by = Some(def);
                fighters[def].hitlag = 0.12;
                fighters[def].damage_dealt += counter_dmg;
                let gold = Vec3::new(1.0, 0.86, 0.35);
                bursts.push(Burst::hit_sparks(contact, kb_vel.normalize(), 1.4, gold));
                bursts.push(Burst::shockwave_flash(contact, gold, 1.7));
            }
            continue;
        }
        if fighters[def].can_parry() {
            if fighters[def].parry(swing_id) {
                // Freeze the attacker in their swing; defender is nearly free to punish.
                fighters[att].hitlag = fighters[att].hitlag.max(PARRY_FREEZE);
                let gold = Vec3::new(1.0, 0.95, 0.55);
                bursts.push(Burst::hit_sparks(contact, Vec3::Y, 1.35, gold));
                bursts.push(Burst::shockwave_flash(contact, gold, 1.85));
                bursts.push(Burst::shockwave_flash(contact, Vec3::ONE, 1.15));
                events.push(CombatEvent::Parry {
                    defender: def,
                    contact,
                });
            }
            continue;
        }
        if fighters[def].is_shielding() {
            // Push away from the attacker (handles cross-ups), not by facing alone.
            let push =
                if (fighters[def].body.position.x - fighters[att].body.position.x).abs() > 0.02 {
                    (fighters[def].body.position.x - fighters[att].body.position.x).signum()
                } else if fighters[att].body.face_right {
                    1.0
                } else {
                    -1.0
                };
            let shield_damage =
                kind.data_ex(fighters[att].is_dash_attack).damage * fighters[att].spec.power;
            // The same swing overlaps the shield for several frames; only its first
            // contact wears the shield and plays effects.
            let Some(outcome) = fighters[def].absorb_shield_hit(swing_id, shield_damage, push)
            else {
                continue;
            };
            // Matching freeze on the attacker so a blocked hit feels like a trade of frames.
            fighters[att].hitlag = fighters[att]
                .hitlag
                .max((0.04 + shield_damage * 0.004).clamp(0.04, 0.16));
            let broke = outcome == ShieldOutcome::Broke;
            let impact_dir = Vec3::new(push, 0.25, 0.0);
            fx::shield_impact(
                fighters[def].spec.kit,
                contact,
                impact_dir,
                shield_damage,
                broke,
                bursts,
            );
            events.push(CombatEvent::Shield { contact, broke });
            continue;
        }
        let data = kind.data_ex(fighters[att].is_dash_attack);
        let charge = if matches!(
            kind,
            MoveKind::Smash | MoveKind::UpSmash | MoveKind::DownSmash
        ) && !fighters[att].is_dash_attack
        {
            fighters[att].attack_charge
        } else {
            0.0
        };
        let charge_mult = 1.0 + charge * 0.42;
        let power = fighters[att].spec.power;
        let stale = fighters[att].stale_mult(kind);
        let jab_mult = if kind == MoveKind::Jab {
            fighters[att].jab_finisher_mult()
        } else {
            1.0
        };
        let damage = data.damage * power * charge_mult * stale * jab_mult;
        let weight = fighters[def].spec.weight.max(40.0);
        let new_pct = fighters[def].percent + damage;

        // Authentic Smash knockback scaling tuned for our ~15m stage & gravity=28.
        let kb_speed = smash_knockback(new_pct, damage, weight, data.base_kb * jab_mult)
            * (1.0 + data.kb_scale * 0.45)
            * (1.0 + charge * 0.24)
            * stale;

        let dir_x = if fighters[att].body.face_right {
            1.0
        } else {
            -1.0
        };
        // Meteor spike (`Dair`) spikes opponents downward in mid-air, or bounces them up off the ground.
        let launch_angle = if kind == MoveKind::Jab {
            fighters[att].jab_combo_launch_angle(data.angle_deg)
        } else {
            data.angle_deg
        };
        let eff_angle = if launch_angle < 0.0 && fighters[def].body.grounded {
            68.0
        } else {
            launch_angle
        };
        let rad = eff_angle.to_radians();
        let kb_dir = Vec3::new(dir_x * rad.cos(), rad.sin(), 0.0).normalize();
        let kb_vel = kb_dir * kb_speed;
        let tumble = kb_speed >= 11.5 || matches!(kind, MoveKind::Dair | MoveKind::Dive);
        let meteor = matches!(kind, MoveKind::Dair | MoveKind::Dive)
            && data.angle_deg < 0.0
            && eff_angle < 0.0;
        let hitstun = (0.16 + kb_speed * 0.028).clamp(0.18, 0.72);
        // The finishing freeze, flash and sound are kept for hits that really end the stock.
        let lethal = launch_is_lethal(
            fighters[def].body.position,
            kb_vel,
            hitstun,
            fighters[def].spec.air_accel,
            stage,
        );
        let hitlag = if lethal {
            data.hitlag.max(0.24)
        } else {
            data.hitlag
        };

        if fighters[def].apply_hit(swing_id, damage, kb_vel, hitlag, hitstun, tumble) {
            fighters[def].last_hit_by = Some(att);
            fighters[att].note_connecting_move(kind);
            fighters[att].hitlag = if lethal { hitlag } else { hitlag * 0.85 };
            fighters[att].damage_dealt += damage;
            if fighters[att].combo_timer > 0.0 {
                fighters[att].combo_hits = fighters[att].combo_hits.saturating_add(1);
                fighters[att].combo_damage += damage;
            } else {
                fighters[att].combo_hits = 1;
                fighters[att].combo_damage = damage;
            }
            fighters[att].combo_timer = 1.65;
            fighters[def].combo_hits = 0;
            fighters[def].combo_damage = 0.0;
            fighters[def].combo_timer = 0.0;
            let heavy = matches!(
                kind,
                MoveKind::Smash
                    | MoveKind::UpSmash
                    | MoveKind::DownSmash
                    | MoveKind::Fair
                    | MoveKind::Bair
                    | MoveKind::Dair
                    | MoveKind::Dive
                    | MoveKind::Slide
            ) || kb_speed >= 13.5;
            let accent = Vec3::from_array(fighters[att].spec.accent);
            let power = if lethal {
                2.0
            } else if heavy {
                1.4
            } else {
                0.75
            };
            // Ultimate-style layered hit lives in fx::hit; heavy/lethal only add weight.
            fx::hit(
                fighters[att].spec.kit,
                contact,
                kb_dir,
                power,
                heavy || lethal,
                bursts,
            );
            if heavy || lethal {
                bursts.push(Burst::hit_sparks(contact, kb_dir, power, accent));
            }
            if lethal {
                bursts.push(Burst::shockwave_flash(
                    contact,
                    Vec3::new(1.0, 0.22, 0.18),
                    2.35,
                ));
                bursts.push(Burst::shockwave_flash(
                    contact,
                    Vec3::new(1.0, 0.88, 0.2),
                    1.75,
                ));
            }
            events.push(CombatEvent::Hit {
                attacker: att,
                defender: def,
                kind,
                contact,
                kb_dir,
                damage,
                charge,
                heavy,
                meteor,
                lethal,
            });
        }
    }

    // 2. Consume movement dust/ring/tumble bursts + check blast zones.
    for idx in 0..n {
        let color = Vec3::from_array(fighters[idx].spec.accent);
        if let Some((pos, dir_x, count)) = fighters[idx].burst_dust.take() {
            // Bigger clouds for dash starts / skids (count >= 5); quieter trail puffs otherwise.
            let scale = if count >= 5 { 1.35 } else { 0.85 };
            bursts.push(Burst::dust(pos, dir_x, count, scale));
        }
        let kit = fighters[idx].spec.kit;
        if let Some(pos) = fighters[idx].burst_ring.take() {
            fx::ring(kit, pos, bursts);
        }
        if fighters[idx].burst_trail {
            fighters[idx].burst_trail = false;
            fx::trail(kit, fighters[idx].body.position + Vec3::Y * 0.85, bursts);
        }
        if fighters[idx].is_alive() {
            let tick = fighters[idx].fx_tick;
            bursts.extend(fx::aura(kit, fighters[idx].body.position, tick));
            if fighters[idx].is_shielding() {
                // Crouch-brace pose sits lower — center the Smash sphere on the torso.
                fx::shield(
                    kit,
                    fighters[idx].body.position + Vec3::Y * 0.78,
                    fighters[idx].shield_fraction(),
                    tick,
                    fighters[idx].shield_hit_flash(),
                    bursts,
                );
            }
        }

        if !fighters[idx].is_alive() {
            continue;
        }
        let p = fighters[idx].body.position;
        let b = stage.blast;
        let ko_dir = if p.x < b.left {
            Some(Vec3::X)
        } else if p.x > b.right {
            Some(Vec3::NEG_X)
        } else if p.y < b.bottom {
            Some(Vec3::Y)
        } else if p.y > b.top {
            Some(Vec3::NEG_Y)
        } else {
            None
        };
        if let Some(inward_dir) = ko_dir {
            fighters[idx].stocks = fighters[idx].stocks.saturating_sub(1);
            fighters[idx].action = Action::RespawnWait { timer: 0.75 };
            fighters[idx].body.velocity = Vec3::ZERO;
            fighters[idx].combo_hits = 0;
            fighters[idx].combo_damage = 0.0;
            fighters[idx].combo_timer = 0.0;
            // Credit the last real hitter; otherwise it's a self-destruct.
            let killer = fighters[idx]
                .last_hit_by
                .filter(|&k| k < n && k != idx && !same_team(teams, k, idx))
                .unwrap_or(idx);
            if killer < n && killer != idx {
                fighters[killer].kos += 1;
            }
            fighters[idx].last_hit_by = None;
            let ko_pos = Vec3::new(
                p.x.clamp(b.left + 0.4, b.right - 0.4),
                p.y.clamp(b.bottom + 0.4, b.top - 0.4),
                0.0,
            );
            bursts.push(Burst::ko_explosion(ko_pos, inward_dir, color));
            fx::ko(fighters[idx].spec.kit, ko_pos, inward_dir, bursts);
            bursts.push(Burst::shockwave_flash(ko_pos, color, 2.2));
            events.push(CombatEvent::Ko {
                victim: idx,
                killer,
                pos: ko_pos,
                inward_dir,
                color,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knockback_puts_kos_near_a_hundred_percent() {
        let stage = StageGeometry::default();
        let mid = Vec3::ZERO;
        let soft = smash_knockback(60.0, 17.5, 100.0, 8.5) * (1.0 + 0.125 * 0.45);
        let soft_v = Vec3::new(36f32.to_radians().cos(), 36f32.to_radians().sin(), 0.0) * soft;
        assert!(
            !launch_is_lethal(mid, soft_v, 0.72, 8.2, &stage),
            "60% smash must not kill from centre (speed {soft})"
        );
        let hard = smash_knockback(150.0, 17.5, 100.0, 8.5) * (1.0 + 0.125 * 0.45);
        let hard_v = Vec3::new(36f32.to_radians().cos(), 36f32.to_radians().sin(), 0.0) * hard;
        assert!(
            launch_is_lethal(mid, hard_v, 0.72, 8.2, &stage),
            "150% smash must kill from centre (speed {hard})"
        );
        // Up-airs leave through the top sooner than smashes leave through the side.
        let uair = smash_knockback(125.0, 12.5, 100.0, 7.0) * (1.0 + 0.095 * 0.45);
        let uair_v = Vec3::new(84f32.to_radians().cos(), 84f32.to_radians().sin(), 0.0) * uair;
        assert!(
            launch_is_lethal(mid, uair_v, 0.72, 8.2, &stage),
            "125% up-air must kill from centre (speed {uair})"
        );
    }

    #[test]
    fn segment_distance_catches_crossing_and_parallel_capsules() {
        let d0 = segment_distance_sq(
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.5, -0.5, 0.0),
            Vec3::new(0.5, 0.5, 0.0),
        );
        assert!(
            d0 < 1.0e-5,
            "crossing segments should have 0 distance: {d0}"
        );
        let overlap = capsules_overlap(
            Capsule {
                a: Vec3::ZERO,
                b: Vec3::Y,
                radius: 0.25,
            },
            Capsule {
                a: Vec3::new(0.4, 0.5, 0.0),
                b: Vec3::new(0.9, 0.5, 0.0),
                radius: 0.25,
            },
        );
        assert!(overlap.is_some());
    }
}
