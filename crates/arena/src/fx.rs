//! Per-fighter visual effects. Hits share a Smash Ultimate vocabulary (white star core,
//! yellow comic blast, long KB bolts, blue/red chromatic shards, impact smoke), then each
//! kit paints its accent on top so a fight still reads at a glance:
//!
//! * **Blade** – razor cyan light: thin straight streaks, X-shaped slash cuts.
//! * **Fox** – living flame: licking fire wisps and rising crimson embers.
//! * **Sentinel** – solar gold: heavy bouncing sparks, big radiant halos.
//! * **Striker** – astral stardust: radial star bursts and lingering violet motes.

use glam::Vec3;
use motor_core::Burst;

use crate::fighter::MoveKind;
use crate::specials::Kit;

const WHITE: Vec3 = Vec3::ONE;

fn base(origin: Vec3) -> Burst {
    Burst {
        origin,
        radius: 0.1,
        velocity: Vec3::ZERO,
        speed_jitter: 1.0,
        force: Vec3::ZERO,
        drag: 1.0,
        life: 0.4,
        size_start: 0.1,
        size_end: 0.02,
        stretch: 0.0,
        turbulence: 0.0,
        emissive: 20.0,
        opacity: 1.0,
        breakup: 0.0,
        bounce: 0.0,
        color_start: WHITE,
        color_end: WHITE,
        count: 10,
    }
}

/// Rotates a vector in the fight plane (XY) by `deg` degrees.
fn rot(v: Vec3, deg: f32) -> Vec3 {
    let (s, c) = deg.to_radians().sin_cos();
    Vec3::new(v.x * c - v.y * s, v.x * s + v.y * c, 0.0)
}

fn flash(origin: Vec3, color: Vec3, scale: f32) -> Burst {
    let mut b = Burst::shockwave_flash(origin, color, scale * 1.15);
    b.color_start = color.lerp(WHITE, 0.45);
    b.emissive = 6.2;
    b.opacity = 0.72;
    b.count = 5;
    b
}

/// Smash Ultimate hit vocabulary shared by every kit:
/// white star core, yellow comic blast, long KB bolts, chromatic shards, smoke.
const ULT_YELLOW: Vec3 = Vec3::new(1.0, 0.86, 0.12);
const ULT_ORANGE: Vec3 = Vec3::new(1.0, 0.48, 0.05);
const ULT_BLUE: Vec3 = Vec3::new(0.25, 0.55, 1.0);
const ULT_RED: Vec3 = Vec3::new(1.0, 0.18, 0.22);

fn ultimate_hit_layers(
    contact: Vec3,
    dir: Vec3,
    power: f32,
    heavy: bool,
    accent: Vec3,
) -> Vec<Burst> {
    let scale = if heavy {
        1.35 + power * 0.55
    } else {
        0.85 + power * 0.35
    };
    let bolt_n = if heavy {
        28 + (power * 14.0) as u32
    } else {
        16 + (power * 10.0) as u32
    };
    let mut out = Vec::with_capacity(8);

    // 1. White multi-point star at the contact epicenter.
    out.push(Burst {
        radius: 0.04,
        speed_jitter: 7.5 + power * 3.0,
        drag: 3.8,
        life: 0.12 + if heavy { 0.05 } else { 0.0 },
        size_start: 0.16 * scale,
        size_end: 0.02,
        stretch: 0.04,
        emissive: 90.0,
        opacity: 1.0,
        breakup: 0.55,
        color_start: WHITE,
        color_end: WHITE.lerp(ULT_YELLOW, 0.35),
        count: if heavy { 42 } else { 26 },
        ..base(contact)
    });

    // 2. Large jagged yellow "POW" silhouette behind the fighters.
    out.push(Burst {
        radius: 0.06,
        speed_jitter: 1.1 * scale,
        drag: 4.5,
        life: 0.14,
        size_start: 0.55 * scale,
        size_end: 1.85 * scale,
        emissive: 8.5,
        opacity: 0.82,
        breakup: 0.95,
        color_start: WHITE.lerp(ULT_YELLOW, 0.55),
        color_end: ULT_ORANGE.lerp(accent, 0.2),
        count: if heavy { 7 } else { 4 },
        ..base(contact)
    });

    // 3. Long horizontal yellow bolts along knockback (the signature Ultimate streaks).
    out.push(Burst {
        radius: 0.05,
        velocity: dir * (14.0 + power * 8.0),
        speed_jitter: 2.4,
        force: Vec3::new(0.0, -2.5, 0.0),
        drag: 2.8,
        life: 0.18 + power * 0.06,
        size_start: 0.09 * scale,
        size_end: 0.01,
        stretch: 0.22 + power * 0.06,
        turbulence: 0.6,
        emissive: 70.0,
        opacity: 1.0,
        breakup: 0.2,
        color_start: WHITE,
        color_end: ULT_YELLOW.lerp(accent, 0.15),
        count: bolt_n,
        ..base(contact)
    });
    // Mirror bolts slightly opposite for the crossed-star read.
    out.push(Burst {
        radius: 0.04,
        velocity: -dir * (6.0 + power * 3.0) + Vec3::Y * 1.5,
        speed_jitter: 2.0,
        drag: 3.2,
        life: 0.14,
        size_start: 0.06 * scale,
        size_end: 0.01,
        stretch: 0.14,
        emissive: 48.0,
        color_start: WHITE.lerp(ULT_YELLOW, 0.3),
        color_end: ULT_ORANGE,
        count: bolt_n / 2,
        ..base(contact)
    });

    // 4. Chromatic aberration shards (electric blue + red) for violence/contrast.
    for (ang, col) in [
        (62.0, ULT_BLUE),
        (-58.0, ULT_RED),
        (118.0, ULT_BLUE),
        (-125.0, ULT_RED),
    ] {
        out.push(Burst {
            radius: 0.03,
            velocity: rot(dir, ang) * (9.0 + power * 4.0),
            speed_jitter: 1.4,
            drag: 3.6,
            life: 0.15,
            size_start: 0.045 * scale,
            size_end: 0.008,
            stretch: 0.15,
            emissive: 55.0,
            color_start: WHITE.lerp(col, 0.35),
            color_end: col,
            count: if heavy { 10 } else { 6 },
            ..base(contact)
        });
    }

    // 5. Soft smoke puffs displaced by the hit (non-emissive so they read as volume).
    out.push(Burst {
        origin: contact + Vec3::new(-dir.x * 0.15, -0.1, 0.0),
        radius: 0.28 * scale,
        velocity: Vec3::new(-dir.x * 1.8, 1.6, 0.0),
        speed_jitter: 1.2 * scale,
        force: Vec3::new(0.0, 1.2, 0.0),
        drag: 2.2,
        life: 0.55,
        size_start: 0.4 * scale,
        size_end: 1.15 * scale,
        stretch: 0.0,
        turbulence: 1.6,
        emissive: 0.0,
        opacity: if heavy { 0.7 } else { 0.5 },
        breakup: 0.0,
        bounce: 0.0,
        color_start: Vec3::new(0.95, 0.95, 0.97),
        color_end: Vec3::new(0.72, 0.74, 0.78),
        count: if heavy { 9 } else { 5 },
    });

    if heavy {
        // Extra secondary yellow blast for smash/lethal weight.
        out.push(flash(
            contact,
            ULT_YELLOW.lerp(accent, 0.25),
            1.7 + power * 0.35,
        ));
    }
    out
}

/// Colors of a kit: (hot core, cool tail, accent).
pub fn palette(kit: Kit) -> (Vec3, Vec3, Vec3) {
    match kit {
        Kit::Blade => (
            Vec3::new(0.45, 0.95, 1.0),
            Vec3::new(0.02, 0.45, 1.0),
            Vec3::new(0.25, 0.85, 1.0),
        ),
        Kit::Fox => (
            Vec3::new(1.0, 0.62, 0.16),
            Vec3::new(0.9, 0.04, 0.1),
            Vec3::new(1.0, 0.38, 0.62),
        ),
        Kit::Sentinel => (
            Vec3::new(1.0, 0.82, 0.3),
            Vec3::new(1.0, 0.42, 0.04),
            Vec3::new(1.0, 0.78, 0.2),
        ),
        Kit::Striker => (
            Vec3::new(0.78, 0.6, 1.0),
            Vec3::new(0.4, 0.12, 1.0),
            Vec3::new(0.78, 0.4, 1.0),
        ),
    }
}

/// Impact effect when a strike lands. `dir` is the knockback direction.
fn hit_raw(kit: Kit, contact: Vec3, dir: Vec3, power: f32, heavy: bool) -> Vec<Burst> {
    let (hot, cool, accent) = palette(kit);
    let dir = if dir.length_squared() > 1.0e-6 {
        dir.normalize()
    } else {
        Vec3::X
    };
    let n = (power * 14.0) as u32;
    // Kit accent first so kit identity still leads the burst list / tests.
    let mut out = Vec::new();
    match kit {
        Kit::Blade => {
            // Razor cyan X-cut over the Ultimate base.
            out.push(Burst {
                velocity: dir * (10.0 + power * 4.0),
                speed_jitter: 1.8,
                drag: 3.2,
                life: 0.2,
                size_start: 0.055,
                stretch: 0.14,
                emissive: 75.0,
                color_start: hot,
                color_end: cool,
                count: 18 + n,
                ..base(contact)
            });
            for ang in [48.0, -48.0] {
                out.push(Burst {
                    velocity: rot(dir, ang) * (9.0 + power * 3.0),
                    speed_jitter: 1.0,
                    drag: 4.0,
                    life: 0.18,
                    size_start: 0.045,
                    stretch: 0.15,
                    emissive: 80.0,
                    color_start: hot,
                    color_end: accent,
                    count: 10 + n / 2,
                    ..base(contact)
                });
            }
        }
        Kit::Fox => {
            // Embers riding the Ultimate blast.
            out.push(Burst {
                radius: 0.18,
                velocity: dir * 4.0 + Vec3::Y * 2.2,
                speed_jitter: 2.8,
                force: Vec3::new(0.0, 3.2, 0.0),
                drag: 1.4,
                life: 0.55 + power * 0.1,
                size_start: 0.28,
                size_end: 0.04,
                turbulence: 3.2,
                emissive: 10.0,
                opacity: 0.65,
                breakup: 1.0,
                color_start: hot,
                color_end: cool,
                count: 22 + n,
                ..base(contact)
            });
            out.push(Burst {
                velocity: dir * 7.0 + Vec3::Y * 2.0,
                speed_jitter: 3.5,
                force: Vec3::new(0.0, 2.0, 0.0),
                drag: 1.2,
                life: 0.7,
                size_start: 0.05,
                size_end: 0.012,
                stretch: 0.06,
                turbulence: 2.4,
                emissive: 42.0,
                color_start: hot,
                color_end: accent,
                count: 18 + n,
                ..base(contact)
            });
        }
        Kit::Sentinel => {
            // Heavy golden sparks that fall and bounce.
            out.push(Burst {
                radius: 0.14,
                velocity: dir * 5.0 + Vec3::Y * 5.5,
                speed_jitter: 3.6,
                force: Vec3::new(0.0, -15.0, 0.0),
                drag: 0.55,
                life: 0.9,
                size_start: 0.1,
                size_end: 0.03,
                stretch: 0.05,
                emissive: 52.0,
                bounce: 0.45,
                color_start: hot,
                color_end: cool,
                count: 24 + n,
                ..base(contact)
            });
        }
        Kit::Striker => {
            // Lingering violet motes after the Ultimate flash.
            out.push(Burst {
                speed_jitter: 5.5,
                drag: 1.5,
                life: 0.65,
                size_start: 0.08,
                size_end: 0.02,
                turbulence: 2.2,
                emissive: 36.0,
                color_start: hot,
                color_end: accent,
                count: 28 + n,
                ..base(contact)
            });
            out.push(Burst {
                radius: 0.3,
                velocity: dir * 1.6,
                speed_jitter: 1.8,
                drag: 0.35,
                life: 1.4,
                size_start: 0.06,
                size_end: 0.018,
                turbulence: 1.8,
                emissive: 22.0,
                color_start: accent,
                color_end: cool,
                count: 14 + n / 2,
                ..base(contact)
            });
        }
    }
    out.extend(ultimate_hit_layers(contact, dir, power, heavy, accent));
    out
}

fn afterimage_raw(kit: Kit, pos: Vec3, facing: f32) -> Vec<Burst> {
    let (hot, cool, accent) = palette(kit);
    let face = if facing.abs() > 0.01 {
        facing.signum()
    } else {
        1.0
    };
    vec![
        Burst {
            origin: pos + Vec3::new(-face * 0.15, 0.85, 0.0),
            radius: 0.12,
            velocity: Vec3::new(-face * 0.4, 0.2, 0.0),
            speed_jitter: 0.15,
            drag: 3.5,
            life: 0.28,
            size_start: 0.55,
            size_end: 0.08,
            stretch: 0.04,
            emissive: 6.5,
            opacity: 0.42,
            breakup: 0.35,
            color_start: accent.lerp(WHITE, 0.35),
            color_end: cool,
            count: 5,
            ..base(pos)
        },
        Burst {
            origin: pos + Vec3::new(-face * 0.05, 0.55, 0.0),
            radius: 0.08,
            velocity: Vec3::new(-face * 0.8, 0.1, 0.0),
            speed_jitter: 0.2,
            drag: 2.8,
            life: 0.22,
            size_start: 0.12,
            size_end: 0.02,
            stretch: 0.12,
            emissive: 28.0,
            color_start: hot,
            color_end: accent,
            count: 6,
            ..base(pos)
        },
    ]
}

fn swing_arc_raw(kit: Kit, pos: Vec3, facing: f32, heavy: bool) -> Vec<Burst> {
    let (hot, cool, accent) = palette(kit);
    let face = if facing.abs() > 0.01 {
        facing.signum()
    } else {
        1.0
    };
    let scale = if heavy { 1.35 } else { 1.0 };
    let mut out = Vec::with_capacity(3);
    out.push(Burst {
        origin: pos + Vec3::new(face * 0.35, 1.05, 0.0),
        radius: 0.08,
        velocity: Vec3::new(face * (10.0 + if heavy { 4.0 } else { 0.0 }), 1.5, 0.0),
        speed_jitter: 1.2,
        drag: 3.4,
        life: 0.14 + if heavy { 0.05 } else { 0.0 },
        size_start: 0.08 * scale,
        size_end: 0.015,
        stretch: 0.18 * scale,
        emissive: 55.0,
        color_start: WHITE,
        color_end: hot,
        count: if heavy { 18 } else { 12 },
        ..base(pos)
    });
    out.push(Burst {
        origin: pos + Vec3::new(face * 0.2, 0.85, 0.0),
        radius: 0.05,
        velocity: rot(Vec3::new(face, 0.0, 0.0), -35.0 * face) * 8.0,
        speed_jitter: 0.8,
        drag: 3.8,
        life: 0.12,
        size_start: 0.05 * scale,
        size_end: 0.01,
        stretch: 0.14,
        emissive: 40.0,
        color_start: accent,
        color_end: cool,
        count: if heavy { 10 } else { 7 },
        ..base(pos)
    });
    if heavy {
        out.push(flash(pos + Vec3::new(face * 0.5, 1.0, 0.0), accent, 1.1));
    }
    out
}

/// Movement trail shed while dashing, tumbling or using a mobility special.
fn trail_raw(kit: Kit, pos: Vec3) -> Vec<Burst> {
    let (hot, cool, accent) = palette(kit);
    match kit {
        Kit::Blade => vec![Burst {
            radius: 0.22,
            velocity: Vec3::ZERO,
            speed_jitter: 0.5,
            drag: 2.0,
            life: 0.3,
            size_start: 0.04,
            stretch: 0.09,
            emissive: 18.0,
            color_start: hot,
            color_end: cool,
            count: 4,
            ..base(pos)
        }],
        Kit::Fox => vec![Burst {
            radius: 0.2,
            velocity: Vec3::Y * 0.5,
            speed_jitter: 0.6,
            force: Vec3::new(0.0, 2.2, 0.0),
            drag: 1.8,
            life: 0.5,
            size_start: 0.34,
            size_end: 0.05,
            turbulence: 2.8,
            emissive: 4.0,
            opacity: 0.5,
            breakup: 1.0,
            color_start: hot,
            color_end: cool,
            count: 3,
            ..base(pos)
        }],
        Kit::Sentinel => vec![
            Burst {
                radius: 0.22,
                speed_jitter: 0.4,
                drag: 2.4,
                life: 0.45,
                size_start: 0.34,
                size_end: 0.75,
                emissive: 2.8,
                opacity: 0.35,
                breakup: 0.2,
                color_start: hot,
                color_end: cool,
                count: 2,
                ..base(pos)
            },
            Burst {
                radius: 0.25,
                velocity: Vec3::Y,
                speed_jitter: 1.2,
                force: Vec3::new(0.0, -6.0, 0.0),
                life: 0.6,
                size_start: 0.05,
                stretch: 0.03,
                emissive: 40.0,
                bounce: 0.3,
                color_start: hot,
                color_end: accent,
                count: 3,
                ..base(pos)
            },
        ],
        Kit::Striker => vec![Burst {
            radius: 0.25,
            speed_jitter: 0.7,
            drag: 0.6,
            life: 1.0,
            size_start: 0.06,
            size_end: 0.02,
            turbulence: 2.0,
            emissive: 28.0,
            color_start: hot,
            color_end: accent,
            count: 4,
            ..base(pos)
        }],
    }
}

/// Ring / pillar effect for double jumps, respawns and shield pulses.
fn ring_raw(kit: Kit, pos: Vec3) -> Vec<Burst> {
    let (hot, cool, accent) = palette(kit);
    match kit {
        Kit::Blade => vec![
            Burst::spawn_ring(pos, accent),
            Burst {
                radius: 0.1,
                velocity: Vec3::Y * 9.0,
                speed_jitter: 1.5,
                drag: 3.5,
                life: 0.35,
                size_start: 0.045,
                stretch: 0.14,
                emissive: 60.0,
                color_start: hot,
                color_end: cool,
                count: 18,
                ..base(pos)
            },
        ],
        Kit::Fox => vec![Burst {
            radius: 0.4,
            velocity: Vec3::Y * 3.0,
            speed_jitter: 1.4,
            force: Vec3::new(0.0, 3.4, 0.0),
            drag: 1.4,
            life: 0.7,
            size_start: 0.42,
            size_end: 0.06,
            turbulence: 3.0,
            emissive: 8.0,
            opacity: 0.6,
            breakup: 1.0,
            color_start: hot,
            color_end: cool,
            count: 34,
            ..base(pos)
        }],
        Kit::Sentinel => vec![Burst::spawn_ring(pos, accent), flash(pos, accent, 1.4)],
        Kit::Striker => vec![
            Burst {
                radius: 0.5,
                speed_jitter: 4.0,
                drag: 1.6,
                life: 0.8,
                size_start: 0.08,
                size_end: 0.02,
                turbulence: 2.5,
                emissive: 36.0,
                color_start: hot,
                color_end: accent,
                count: 40,
                ..base(pos)
            },
            flash(pos, accent, 0.9),
        ],
    }
}

/// A special move starting: a muzzle / burst flash in the move's direction.
fn cast_raw(kit: Kit, kind: MoveKind, pos: Vec3, facing: f32) -> Vec<Burst> {
    let chest = pos + Vec3::Y * 1.0;
    let dir = Vec3::new(facing, 0.0, 0.0);
    match kind {
        MoveKind::SpecialN => hit_raw(kit, chest + dir * 0.7, dir, 0.6, false),
        MoveKind::SpecialS => hit_raw(kit, chest - dir * 0.2, -dir, 0.9, false),
        MoveKind::SpecialU => ring_raw(kit, pos + Vec3::Y * 0.3),
        MoveKind::SpecialD => {
            let mut out = ring_raw(kit, pos + Vec3::Y * 0.2);
            out.push(flash(chest, palette(kit).2, 1.6));
            out
        }
        _ => Vec::new(),
    }
}

/// Trail and glow of a projectile in flight (call every frame).
fn projectile_raw(kit: Kit, pos: Vec3, vel: Vec3, radius: f32, frame: u32) -> Vec<Burst> {
    let (hot, cool, accent) = palette(kit);
    let back = -vel.normalize_or_zero();
    let mut out = Vec::new();
    match kit {
        Kit::Blade => {
            // A crescent of streaks swept behind the wave.
            out.push(Burst {
                radius: radius * 0.6,
                velocity: back * 4.0,
                speed_jitter: 1.0,
                drag: 2.5,
                life: 0.25,
                size_start: 0.05,
                stretch: 0.12,
                emissive: 50.0,
                color_start: hot,
                color_end: cool,
                count: 5,
                ..base(pos)
            });
            if frame.is_multiple_of(3) {
                out.push(flash(pos, accent, 0.5 + radius));
            }
        }
        Kit::Fox => {
            out.push(Burst {
                radius: radius * 0.7,
                velocity: back * 1.5 + Vec3::Y * 0.4,
                speed_jitter: 0.8,
                force: Vec3::new(0.0, 2.4, 0.0),
                drag: 1.6,
                life: 0.5,
                size_start: radius * 1.5,
                size_end: 0.05,
                turbulence: 3.0,
                emissive: 7.0,
                opacity: 0.6,
                breakup: 1.0,
                color_start: hot,
                color_end: cool,
                count: 5,
                ..base(pos)
            });
            if frame.is_multiple_of(2) {
                out.push(Burst {
                    radius,
                    velocity: back * 2.0,
                    speed_jitter: 1.6,
                    force: Vec3::new(0.0, 1.5, 0.0),
                    life: 0.7,
                    size_start: 0.05,
                    size_end: 0.015,
                    stretch: 0.05,
                    emissive: 40.0,
                    color_start: hot,
                    color_end: accent,
                    count: 2,
                    ..base(pos)
                });
            }
        }
        Kit::Sentinel => {
            out.push(Burst {
                radius: radius * 0.5,
                speed_jitter: 0.6,
                drag: 2.0,
                life: 0.4,
                size_start: radius * 1.6,
                size_end: radius * 0.6,
                emissive: 4.0,
                opacity: 0.45,
                breakup: 0.3,
                color_start: hot,
                color_end: cool,
                count: 3,
                ..base(pos)
            });
            if frame.is_multiple_of(2) {
                out.push(Burst {
                    radius,
                    velocity: back * 1.0 + Vec3::Y * 1.2,
                    speed_jitter: 1.4,
                    force: Vec3::new(0.0, -8.0, 0.0),
                    life: 0.6,
                    size_start: 0.06,
                    stretch: 0.03,
                    emissive: 45.0,
                    bounce: 0.3,
                    color_start: hot,
                    color_end: accent,
                    count: 2,
                    ..base(pos)
                });
            }
        }
        Kit::Striker => {
            // A comet: a long streak head and a tail of lingering stardust.
            out.push(Burst {
                radius: radius * 0.4,
                velocity: back * 6.0,
                speed_jitter: 0.6,
                drag: 3.0,
                life: 0.2,
                size_start: 0.07,
                stretch: 0.18,
                emissive: 60.0,
                color_start: hot,
                color_end: accent,
                count: 3,
                ..base(pos)
            });
            out.push(Burst {
                radius,
                velocity: back * 0.8,
                speed_jitter: 1.2,
                drag: 0.5,
                life: 1.1,
                size_start: 0.055,
                size_end: 0.015,
                turbulence: 2.0,
                emissive: 26.0,
                color_start: accent,
                color_end: cool,
                count: 3,
                ..base(pos)
            });
        }
    }
    out
}

/// Extra flair on a KO, on top of the standard blast.
fn ko_raw(kit: Kit, pos: Vec3, inward: Vec3) -> Vec<Burst> {
    let (hot, cool, accent) = palette(kit);
    let inward = inward.normalize_or_zero();
    match kit {
        Kit::Blade => [0.0_f32, 90.0, 45.0, -45.0]
            .iter()
            .map(|a| Burst {
                velocity: rot(inward, *a) * 16.0,
                speed_jitter: 1.5,
                drag: 1.4,
                life: 0.7,
                size_start: 0.07,
                stretch: 0.2,
                emissive: 70.0,
                color_start: hot,
                color_end: cool,
                count: 22,
                ..base(pos)
            })
            .collect(),
        Kit::Fox => vec![Burst {
            radius: 0.7,
            velocity: inward * 6.0,
            speed_jitter: 4.0,
            force: Vec3::new(0.0, 3.0, 0.0),
            drag: 1.2,
            life: 1.1,
            size_start: 0.9,
            size_end: 0.1,
            turbulence: 3.5,
            emissive: 9.0,
            opacity: 0.6,
            breakup: 1.0,
            color_start: hot,
            color_end: cool,
            count: 60,
            ..base(pos)
        }],
        Kit::Sentinel => vec![
            flash(pos, accent, 3.4),
            Burst {
                radius: 0.4,
                velocity: inward * 8.0,
                speed_jitter: 5.0,
                force: Vec3::new(0.0, -10.0, 0.0),
                life: 1.2,
                size_start: 0.1,
                stretch: 0.04,
                emissive: 50.0,
                bounce: 0.4,
                color_start: hot,
                color_end: cool,
                count: 70,
                ..base(pos)
            },
        ],
        Kit::Striker => vec![
            Burst {
                radius: 0.5,
                velocity: Vec3::ZERO,
                speed_jitter: 9.0,
                drag: 1.2,
                life: 1.4,
                size_start: 0.09,
                size_end: 0.02,
                turbulence: 3.0,
                emissive: 38.0,
                color_start: hot,
                color_end: accent,
                count: 90,
                ..base(pos)
            },
            flash(pos, accent, 3.0),
        ],
    }
}

/// A faint, constant aura so each fighter has a signature glow. Call every frame.
fn aura_raw(kit: Kit, pos: Vec3, tick: u32) -> Option<Burst> {
    if !tick.is_multiple_of(9) {
        return None;
    }
    let (hot, cool, accent) = palette(kit);
    // Deterministic wobble so motes come off different parts of the body.
    let a = tick as f32 * 0.37;
    let p = pos + Vec3::new(a.sin() * 0.28, 0.35 + (tick % 5) as f32 * 0.28, 0.0);
    Some(match kit {
        Kit::Blade => Burst {
            radius: 0.05,
            velocity: Vec3::Y * 0.6,
            speed_jitter: 0.2,
            life: 0.7,
            size_start: 0.03,
            size_end: 0.01,
            stretch: 0.05,
            emissive: 16.0,
            color_start: hot,
            color_end: accent,
            count: 1,
            ..base(p)
        },
        Kit::Fox => Burst {
            radius: 0.06,
            velocity: Vec3::Y * 0.9,
            speed_jitter: 0.3,
            force: Vec3::new(0.0, 1.2, 0.0),
            life: 0.8,
            size_start: 0.07,
            size_end: 0.015,
            turbulence: 1.8,
            emissive: 26.0,
            color_start: hot,
            color_end: cool,
            count: 1,
            ..base(p)
        },
        Kit::Sentinel => Burst {
            radius: 0.06,
            velocity: Vec3::Y * 0.4,
            speed_jitter: 0.2,
            life: 0.9,
            size_start: 0.045,
            size_end: 0.015,
            emissive: 22.0,
            color_start: hot,
            color_end: cool,
            count: 1,
            ..base(p)
        },
        Kit::Striker => Burst {
            radius: 0.08,
            velocity: Vec3::Y * 0.2,
            speed_jitter: 0.4,
            drag: 0.4,
            life: 1.4,
            size_start: 0.05,
            size_end: 0.015,
            turbulence: 1.5,
            emissive: 24.0,
            color_start: accent,
            color_end: cool,
            count: 1,
            ..base(p)
        },
    })
}

/// Smash Ultimate shield: perfect translucent sphere, hot white fresnel rim,
/// soap-film sheen, ground dust at the contact lip. Shrinks + reddens when worn.
/// `hit` (0..=1) expands and flashes white on impact.
fn shield_raw(kit: Kit, center: Vec3, fraction: f32, tick: u32, hit: f32) -> Vec<Burst> {
    let (_hot, cool, accent) = palette(kit);
    let f = fraction.clamp(0.0, 1.0);
    let hit = hit.clamp(0.0, 1.0);
    // Smash default is pink/magenta; kit accent tints it so fighters stay readable.
    let smash_pink = Vec3::new(1.0, 0.28, 0.62);
    let smash_violet = Vec3::new(0.55, 0.22, 1.0);
    let danger = Vec3::new(1.0, 0.12, 0.05);
    let healthy = smash_pink
        .lerp(smash_violet, 0.35)
        .lerp(accent, 0.22)
        .lerp(cool, 0.08);
    let fill = danger.lerp(healthy, (f * 1.2).min(1.0));
    let rim = WHITE
        .lerp(fill, 0.12 * (1.0 - hit))
        .lerp(danger, (1.0 - f) * 0.55)
        .lerp(WHITE, hit * 0.85);

    // Perfect sphere that fully wraps a crouched fighter; shrinks as HP falls.
    let breath = 1.0 + (tick as f32 * 0.09).sin() * 0.018;
    let r = (0.72 + 0.38 * f) * (1.0 + hit * 0.28) * breath;
    let mut out = Vec::with_capacity(120);

    // Soft glass core — character stays visible through the bubble.
    out.push(Burst {
        radius: r * 0.35,
        life: 0.1,
        size_start: r * 1.05,
        size_end: r * 1.05,
        emissive: 1.1 + hit * 3.5,
        opacity: 0.14 + hit * 0.18,
        color_start: fill.lerp(WHITE, 0.25 + hit * 0.4),
        color_end: fill,
        count: 6,
        ..base(center)
    });
    // Mid soap-film shell (slightly larger, thinner).
    out.push(Burst {
        radius: r * 0.55,
        life: 0.1,
        size_start: r * 1.22,
        size_end: r * 1.22,
        emissive: 1.8 + hit * 3.0,
        opacity: 0.11 + hit * 0.1,
        color_start: fill.lerp(accent, 0.25),
        color_end: fill,
        count: 5,
        ..base(center)
    });
    // Outer glass skin — denser near the rim so the fresnel reads.
    out.push(Burst {
        radius: r * 0.82,
        life: 0.1,
        size_start: r * 0.38,
        size_end: r * 0.38,
        emissive: 2.4 + hit * 2.5,
        opacity: 0.08 + f * 0.06,
        color_start: fill.lerp(WHITE, 0.4),
        color_end: fill,
        count: 8,
        ..base(center)
    });
    if hit > 0.02 {
        out.push(Burst {
            radius: r * 0.15,
            life: 0.08,
            size_start: r * 1.05,
            size_end: r * (1.4 + hit * 0.45),
            emissive: 7.0,
            opacity: 0.5 * hit,
            color_start: WHITE,
            color_end: rim,
            count: 4,
            ..base(center)
        });
    }

    // Bright spherical rim (white-hot fresnel edge).
    let spin = tick as f32 * 0.055;
    let rim_n = 36;
    for i in 0..rim_n {
        let a = spin + i as f32 / rim_n as f32 * std::f32::consts::TAU;
        let wobble = 1.0 + ((i as f32 * 2.1 + spin).sin() * 0.012);
        let p = center
            + Vec3::new(
                a.cos() * r * wobble,
                a.sin() * r * wobble,
                (a * 2.0).sin() * 0.03,
            );
        out.push(Burst {
            radius: 0.01,
            life: 0.1,
            size_start: 0.07 + hit * 0.05,
            size_end: 0.045,
            emissive: 12.0 + hit * 8.0,
            opacity: 0.95,
            color_start: rim,
            color_end: fill.lerp(WHITE, 0.55),
            count: 1,
            ..base(p)
        });
    }
    // Secondary sheen ring (soap-film highlight).
    let sheen_n = 20;
    for i in 0..sheen_n {
        let a = -spin * 0.7 + i as f32 / sheen_n as f32 * std::f32::consts::TAU;
        let p = center + Vec3::new(a.cos() * r * 0.78, a.sin() * r * 0.78, 0.02);
        out.push(Burst {
            radius: 0.01,
            life: 0.1,
            size_start: 0.038,
            size_end: 0.028,
            emissive: 7.5,
            opacity: 0.5 + f * 0.3,
            color_start: WHITE.lerp(fill, 0.25),
            color_end: fill,
            count: 1,
            ..base(p)
        });
    }

    // Ground dust where the bubble kisses the stage (Smash activation puff).
    let ground = Vec3::new(center.x, center.y - r * 0.92, center.z);
    let dust_n = 10;
    for i in 0..dust_n {
        let a = spin * 0.4 + i as f32 / dust_n as f32 * std::f32::consts::TAU;
        let rad = r * (0.55 + 0.2 * ((i as f32 * 0.7).sin() * 0.5 + 0.5));
        let p = ground + Vec3::new(a.cos() * rad, 0.02, a.sin() * rad * 0.15);
        out.push(Burst {
            radius: 0.04,
            life: 0.14,
            size_start: 0.09,
            size_end: 0.03,
            emissive: 0.8,
            opacity: 0.35 + f * 0.15,
            color_start: WHITE.lerp(fill, 0.15),
            color_end: Vec3::new(0.75, 0.75, 0.8),
            velocity: Vec3::new(a.cos() * 0.35, 0.15, 0.0),
            count: 1,
            ..base(p)
        });
    }
    out
}

/// Bloom turns very bright particles white, so compress the high end to keep the kit colors.
fn tone(mut b: Burst) -> Burst {
    if b.emissive > 8.0 {
        b.emissive = 8.0 + (b.emissive - 8.0) * 0.12;
    }
    b
}

/// Append toned bursts into a reused output buffer (`mem-reuse-collections`).
fn append_toned(out: &mut Vec<Burst>, raw: Vec<Burst>) {
    out.reserve(raw.len());
    out.extend(raw.into_iter().map(tone));
}

/// Impact effect when a strike lands. `dir` is the knockback direction.
pub fn hit(kit: Kit, contact: Vec3, dir: Vec3, power: f32, heavy: bool, out: &mut Vec<Burst>) {
    append_toned(out, hit_raw(kit, contact, dir, power, heavy));
}

/// Movement trail shed while dashing, tumbling or using a mobility special.
pub fn trail(kit: Kit, pos: Vec3, out: &mut Vec<Burst>) {
    append_toned(out, trail_raw(kit, pos));
}

/// Ghost silhouette left behind during dodge / special mobility (kit-colored afterimage).
pub fn afterimage(kit: Kit, pos: Vec3, facing: f32, out: &mut Vec<Burst>) {
    append_toned(out, afterimage_raw(kit, pos, facing));
}

/// Arc streak along a melee swing so the hit reads before contact particles land.
pub fn swing_arc(kit: Kit, pos: Vec3, facing: f32, heavy: bool, out: &mut Vec<Burst>) {
    append_toned(out, swing_arc_raw(kit, pos, facing, heavy));
}

/// Ring / pillar effect for double jumps, respawns and shield pulses.
pub fn ring(kit: Kit, pos: Vec3, out: &mut Vec<Burst>) {
    append_toned(out, ring_raw(kit, pos));
}

/// A special move starting: a muzzle / burst flash in the move's direction.
pub fn cast(kit: Kit, kind: MoveKind, pos: Vec3, facing: f32, out: &mut Vec<Burst>) {
    append_toned(out, cast_raw(kit, kind, pos, facing));
}

/// Trail and glow of a projectile in flight (call every frame).
pub fn projectile(kit: Kit, pos: Vec3, vel: Vec3, radius: f32, frame: u32, out: &mut Vec<Burst>) {
    append_toned(out, projectile_raw(kit, pos, vel, radius, frame));
}

/// Extra flair on a KO, on top of the standard blast.
pub fn ko(kit: Kit, pos: Vec3, inward: Vec3, out: &mut Vec<Burst>) {
    append_toned(out, ko_raw(kit, pos, inward));
}

/// Impact ripple when a strike lands on the bubble (`dir` ≈ attacker → defender).
pub fn shield_impact(
    kit: Kit,
    contact: Vec3,
    dir: Vec3,
    power: f32,
    broke: bool,
    out: &mut Vec<Burst>,
) {
    append_toned(out, shield_impact_raw(kit, contact, dir, power, broke));
}

fn shield_impact_raw(kit: Kit, contact: Vec3, dir: Vec3, power: f32, broke: bool) -> Vec<Burst> {
    let (hot, _cool, accent) = palette(kit);
    let dir = Vec3::new(dir.x, dir.y * 0.35, 0.0).normalize_or_zero();
    let scale = if broke { 1.55 } else { 0.85 + power * 0.04 };
    let mut out = Vec::with_capacity(4);
    // Expanding glass ring at the contact point.
    out.push(Burst {
        radius: 0.06,
        life: if broke { 0.28 } else { 0.16 },
        size_start: 0.18 * scale,
        size_end: 0.95 * scale,
        emissive: if broke { 7.0 } else { 5.2 },
        opacity: if broke { 0.7 } else { 0.55 },
        color_start: WHITE,
        color_end: accent.lerp(hot, 0.4),
        count: if broke { 5 } else { 3 },
        ..base(contact)
    });
    // Sparks glancing off the bubble surface.
    out.push(Burst {
        radius: 0.1,
        velocity: dir * (4.5 + power * 0.15) + Vec3::Y * 1.2,
        speed_jitter: 3.5,
        force: Vec3::new(0.0, -6.0, 0.0),
        drag: 2.2,
        life: 0.22 + power * 0.01,
        size_start: 0.07,
        size_end: 0.015,
        stretch: 0.05,
        turbulence: 1.2,
        emissive: 18.0,
        opacity: 1.0,
        color_start: WHITE.lerp(hot, 0.25),
        color_end: accent,
        count: if broke { 28 } else { 14 },
        ..base(contact)
    });
    if broke {
        out.push(Burst {
            radius: 0.2,
            velocity: Vec3::Y * 2.0,
            speed_jitter: 6.0,
            force: Vec3::new(0.0, -10.0, 0.0),
            drag: 1.4,
            life: 0.4,
            size_start: 0.1,
            size_end: 0.02,
            stretch: 0.04,
            turbulence: 2.0,
            emissive: 22.0,
            opacity: 1.0,
            color_start: WHITE,
            color_end: Vec3::new(1.0, 0.25, 0.08),
            count: 36,
            ..base(contact)
        });
    }
    out
}

/// Shield bubble drawn around a shielding fighter (call every frame while it is up).
/// `hit_flash` is seconds left on the impact reaction (0 = idle bubble).
pub fn shield(
    kit: Kit,
    center: Vec3,
    fraction: f32,
    tick: u32,
    hit_flash: f32,
    out: &mut Vec<Burst>,
) {
    let hit = (hit_flash / 0.22).clamp(0.0, 1.0);
    append_toned(out, shield_raw(kit, center, fraction, tick, hit));
}

/// A faint, constant aura so each fighter has a signature glow. Call every frame.
pub fn aura(kit: Kit, pos: Vec3, tick: u32) -> Option<Burst> {
    aura_raw(kit, pos, tick).map(tone)
}

#[cfg(test)]
mod tests {
    use super::*;

    const KITS: [Kit; 4] = [Kit::Blade, Kit::Fox, Kit::Sentinel, Kit::Striker];

    fn finite(b: &Burst) -> bool {
        [
            b.origin.x,
            b.velocity.x,
            b.life,
            b.size_start,
            b.emissive,
            b.color_start.x,
        ]
        .iter()
        .all(|v| v.is_finite())
            && b.life > 0.0
            && b.count > 0
    }

    #[test]
    fn every_kit_produces_valid_effects() {
        for kit in KITS {
            let mut all = Vec::new();
            hit(kit, Vec3::ZERO, Vec3::X, 1.0, true, &mut all);
            afterimage(kit, Vec3::ZERO, 1.0, &mut all);
            swing_arc(kit, Vec3::ZERO, 1.0, true, &mut all);
            trail(kit, Vec3::ZERO, &mut all);
            ring(kit, Vec3::ZERO, &mut all);
            ko(kit, Vec3::ZERO, Vec3::Y, &mut all);
            projectile(kit, Vec3::ZERO, Vec3::X * 10.0, 0.4, 3, &mut all);
            for kind in [
                MoveKind::SpecialN,
                MoveKind::SpecialS,
                MoveKind::SpecialU,
                MoveKind::SpecialD,
            ] {
                cast(kit, kind, Vec3::ZERO, 1.0, &mut all);
            }
            all.extend(aura(kit, Vec3::ZERO, 0));
            shield(kit, Vec3::ZERO, 1.0, 3, 0.0, &mut all);
            shield(kit, Vec3::ZERO, 0.35, 4, 0.2, &mut all);
            shield_impact(kit, Vec3::ZERO, Vec3::X, 8.0, false, &mut all);
            shield_impact(kit, Vec3::ZERO, Vec3::X, 18.0, true, &mut all);
            assert!(all.len() > 10);
            assert!(all.iter().all(finite), "{kit:?}");
        }
    }

    #[test]
    fn kits_look_different() {
        let sig = |kit| {
            let mut h = Vec::new();
            hit(kit, Vec3::ZERO, Vec3::X, 1.0, false, &mut h);
            (
                h.len(),
                h[0].color_end.to_array().map(|c| (c * 100.0) as i32),
            )
        };
        for (i, a) in KITS.iter().enumerate() {
            for b in &KITS[i + 1..] {
                assert_ne!(sig(*a), sig(*b));
            }
        }
    }

    #[test]
    fn aura_is_sparse() {
        let n = (0..90)
            .filter(|t| aura(Kit::Fox, Vec3::ZERO, *t).is_some())
            .count();
        assert_eq!(n, 10);
    }
}
