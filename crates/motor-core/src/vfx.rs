use glam::Vec3;

/// A continuous particle source. The GPU owns the particles; this only describes them.
///
/// `count` particles live at once and each is reborn when it dies, so the emission rate
/// is `count / life` per second.
#[derive(Clone, Copy, Debug)]
pub struct Emitter {
    /// Center of the horizontal disc particles are born on.
    pub origin: Vec3,
    pub radius: f32,
    /// Velocity at birth, plus up to `speed_jitter` in a random direction.
    pub velocity: Vec3,
    pub speed_jitter: f32,
    /// Constant acceleration: gravity, buoyancy, wind.
    pub force: Vec3,
    /// Fraction of velocity lost per second, as an exponential rate.
    pub drag: f32,
    /// Seconds. Each particle varies it by ±30%.
    pub life: f32,
    /// Diameter in world units at birth and at death.
    pub size_start: f32,
    pub size_end: f32,
    /// 0 draws a round billboard. Above 0 the quad is stretched along the velocity
    /// by `speed * stretch` on each side.
    pub stretch: f32,
    /// Strength of the swirling force field.
    pub turbulence: f32,
    /// 0 is smoke: lit by the sun and blended over the scene. Above 0 the particle
    /// emits light (added to the scene) with this gain.
    pub emissive: f32,
    pub opacity: f32,
    /// For light particles: 0 is a clean round glow, 1 breaks it into wisps like a flame.
    /// Smoke is always broken up.
    pub breakup: f32,
    /// 0 lets particles fall through the ground. Above 0 they bounce on y = 0
    /// keeping this fraction of their vertical speed.
    pub bounce: f32,
    /// Linear color at birth and at death.
    pub color_start: Vec3,
    pub color_end: Vec3,
    pub count: u32,
}

impl Emitter {
    /// Flames: buoyant, turbulent, shrinking as they cool from yellow to red.
    pub fn fire(origin: Vec3, radius: f32) -> Self {
        Self {
            origin,
            radius,
            velocity: Vec3::new(0.0, 1.9, 0.0),
            speed_jitter: 0.5,
            force: Vec3::new(0.25, 1.2, 0.1),
            drag: 0.9,
            life: 1.1,
            size_start: 1.0,
            size_end: 0.4,
            stretch: 0.0,
            turbulence: 2.2,
            emissive: 1.2,
            opacity: 0.2,
            breakup: 1.0,
            bounce: 0.0,
            color_start: Vec3::new(1.0, 0.52, 0.13),
            color_end: Vec3::new(0.85, 0.09, 0.01),
            count: 420,
        }
    }

    /// Mystic cyan-violet brazier flame for arena torches.
    pub fn astral_fire(origin: Vec3, radius: f32, color_hot: Vec3, color_cool: Vec3) -> Self {
        Self {
            origin,
            radius,
            velocity: Vec3::new(0.0, 2.3, 0.0),
            speed_jitter: 0.55,
            force: Vec3::new(0.0, 1.4, 0.0),
            drag: 1.1,
            life: 0.95,
            size_start: 0.65,
            size_end: 0.18,
            stretch: 0.0,
            turbulence: 2.6,
            emissive: 2.4,
            opacity: 0.35,
            breakup: 1.0,
            bounce: 0.0,
            color_start: color_hot,
            color_end: color_cool,
            count: 90,
        }
    }

    /// Small bright sparks carried up by the fire, drawn as streaks.
    pub fn embers(origin: Vec3, radius: f32) -> Self {
        Self {
            origin,
            radius,
            velocity: Vec3::new(0.0, 3.2, 0.0),
            speed_jitter: 1.3,
            force: Vec3::new(0.5, 0.9, 0.2),
            drag: 0.5,
            life: 2.6,
            size_start: 0.05,
            size_end: 0.015,
            stretch: 0.05,
            turbulence: 3.5,
            emissive: 26.0,
            opacity: 1.0,
            breakup: 0.0,
            bounce: 0.0,
            color_start: Vec3::new(1.0, 0.50, 0.12),
            color_end: Vec3::new(1.0, 0.16, 0.03),
            count: 90,
        }
    }

    /// Smoke column: slow, growing, drifting with the wind, lit by the sun.
    pub fn smoke(origin: Vec3, radius: f32) -> Self {
        Self {
            origin,
            radius,
            velocity: Vec3::new(0.3, 1.9, 0.1),
            speed_jitter: 0.3,
            force: Vec3::new(0.55, 0.3, 0.2),
            drag: 0.25,
            life: 6.0,
            size_start: 1.1,
            size_end: 5.5,
            stretch: 0.0,
            turbulence: 0.5,
            emissive: 0.0,
            opacity: 0.2,
            breakup: 0.0,
            bounce: 0.0,
            color_start: Vec3::new(0.07, 0.055, 0.05),
            color_end: Vec3::new(0.30, 0.29, 0.28),
            count: 150,
        }
    }

    /// A fountain of heavy sparks that fall and bounce on the ground.
    pub fn sparks(origin: Vec3) -> Self {
        Self {
            origin,
            radius: 0.05,
            velocity: Vec3::new(0.0, 6.5, 0.0),
            speed_jitter: 2.8,
            force: Vec3::new(0.0, -9.8, 0.0),
            drag: 0.15,
            life: 1.5,
            size_start: 0.06,
            size_end: 0.02,
            stretch: 0.045,
            turbulence: 0.0,
            emissive: 34.0,
            opacity: 1.0,
            breakup: 0.0,
            bounce: 0.35,
            color_start: Vec3::new(1.0, 0.82, 0.48),
            color_end: Vec3::new(1.0, 0.25, 0.04),
            count: 360,
        }
    }

    /// A light that fades in and out in place, like an aircraft warning lamp.
    pub fn beacon(origin: Vec3) -> Self {
        Self {
            origin,
            radius: 0.0,
            velocity: Vec3::ZERO,
            speed_jitter: 0.0,
            force: Vec3::ZERO,
            drag: 0.0,
            life: 1.8,
            size_start: 1.5,
            size_end: 1.5,
            stretch: 0.0,
            turbulence: 0.0,
            emissive: 9.0,
            opacity: 1.0,
            breakup: 0.0,
            bounce: 0.0,
            color_start: Vec3::new(1.0, 0.06, 0.03),
            color_end: Vec3::new(1.0, 0.06, 0.03),
            count: 1,
        }
    }

    /// Gently floating ambient arena motes.
    pub fn motes(origin: Vec3, radius: f32, color: Vec3, count: u32) -> Self {
        Self {
            origin,
            radius,
            velocity: Vec3::new(0.0, 0.45, 0.0),
            speed_jitter: 0.35,
            force: Vec3::new(0.0, 0.12, 0.0),
            drag: 0.3,
            life: 5.5,
            size_start: 0.04,
            size_end: 0.08,
            stretch: 0.0,
            turbulence: 0.9,
            emissive: 10.0,
            opacity: 0.85,
            breakup: 0.0,
            bounce: 0.0,
            color_start: color,
            color_end: color * 0.4,
            count,
        }
    }
}

/// A one-shot dynamic burst of GPU particles (hit sparks, shockwaves, dust, KO blast).
/// Particles live once, respect gravity/drag/turbulence, and disappear when `life` expires.
#[derive(Clone, Copy, Debug)]
pub struct Burst {
    pub origin: Vec3,
    pub radius: f32,
    pub velocity: Vec3,
    pub speed_jitter: f32,
    pub force: Vec3,
    pub drag: f32,
    pub life: f32,
    pub size_start: f32,
    pub size_end: f32,
    pub stretch: f32,
    pub turbulence: f32,
    pub emissive: f32,
    pub opacity: f32,
    pub breakup: f32,
    pub bounce: f32,
    pub color_start: Vec3,
    pub color_end: Vec3,
    pub count: u32,
}

impl Burst {
    pub fn as_emitter(&self) -> Emitter {
        Emitter {
            origin: self.origin,
            radius: self.radius,
            velocity: self.velocity,
            speed_jitter: self.speed_jitter,
            force: self.force,
            drag: self.drag,
            life: self.life,
            size_start: self.size_start,
            size_end: self.size_end,
            stretch: self.stretch,
            turbulence: self.turbulence,
            emissive: self.emissive,
            opacity: self.opacity,
            breakup: self.breakup,
            bounce: self.bounce,
            color_start: self.color_start,
            color_end: self.color_end,
            count: self.count,
        }
    }

    /// Bright directional impact sparks when a strike lands.
    /// Smash Ultimate style: long yellow bolts along knockback, hot white tips.
    pub fn hit_sparks(origin: Vec3, dir: Vec3, power: f32, accent: Vec3) -> Self {
        let dir = dir.normalize_or_zero();
        let speed = 11.0 + power * 7.5;
        Self {
            origin,
            radius: 0.1,
            velocity: dir * speed,
            speed_jitter: 3.2 + power * 2.0,
            force: Vec3::new(0.0, -4.0, 0.0),
            drag: 2.6,
            life: 0.22 + power * 0.1,
            size_start: 0.1 + power * 0.05,
            size_end: 0.012,
            stretch: 0.16 + power * 0.05,
            turbulence: 0.9,
            emissive: 55.0,
            opacity: 1.0,
            breakup: 0.15,
            bounce: 0.0,
            color_start: Vec3::new(1.0, 1.0, 0.95).lerp(accent, 0.12),
            color_end: Vec3::new(1.0, 0.72, 0.08).lerp(accent, 0.25),
            count: (36.0 + power * 28.0) as u32,
        }
    }

    /// Crisp jagged flash halo on heavy smash / clash impacts (comic "POW" silhouette).
    pub fn shockwave_flash(origin: Vec3, color: Vec3, scale: f32) -> Self {
        Self {
            origin,
            radius: 0.04,
            velocity: Vec3::ZERO,
            speed_jitter: 0.85 * scale,
            force: Vec3::ZERO,
            drag: 4.2,
            life: 0.16,
            size_start: 0.35 * scale,
            size_end: 1.55 * scale,
            stretch: 0.0,
            turbulence: 0.0,
            emissive: 9.5,
            opacity: 0.78,
            breakup: 0.85,
            bounce: 0.0,
            color_start: Vec3::new(1.0, 0.98, 0.72),
            color_end: color.lerp(Vec3::new(1.0, 0.55, 0.05), 0.35),
            count: 5,
        }
    }

    /// Ground / jump / landing dust puff. Soft white clouds that hang behind the feet,
    /// in the style of Smash Bros. dash smoke. Keep `emissive` at 0 so they draw as
    /// opaque puffs instead of additive sparks.
    pub fn dust(origin: Vec3, dir_x: f32, count: u32, scale: f32) -> Self {
        Self {
            origin: origin + Vec3::new(0.0, 0.08, 0.0),
            radius: 0.32 * scale,
            velocity: Vec3::new(dir_x * 2.4, 1.35, 0.0),
            speed_jitter: 1.5 * scale,
            force: Vec3::new(0.0, 1.6, 0.0),
            drag: 2.4,
            life: 0.62,
            size_start: 0.45 * scale,
            size_end: 1.45 * scale,
            stretch: 0.0,
            turbulence: 1.8,
            emissive: 0.0,
            opacity: 0.72,
            breakup: 0.0,
            bounce: 0.0,
            color_start: Vec3::new(1.0, 1.0, 1.0),
            color_end: Vec3::new(0.82, 0.84, 0.88),
            count,
        }
    }

    /// Smoke & spark trail shed by a fighter launched in tumble.
    pub fn tumble_trail(origin: Vec3, color: Vec3) -> Self {
        Self {
            origin,
            radius: 0.18,
            velocity: Vec3::new(0.0, 0.3, 0.0),
            speed_jitter: 0.8,
            force: Vec3::new(0.0, 0.4, 0.0),
            drag: 2.5,
            life: 0.45,
            size_start: 0.35,
            size_end: 0.95,
            stretch: 0.0,
            turbulence: 1.6,
            emissive: 0.0,
            opacity: 0.32,
            breakup: 0.0,
            bounce: 0.0,
            color_start: color.lerp(Vec3::ONE, 0.45),
            color_end: Vec3::new(0.28, 0.27, 0.32),
            count: 3,
        }
    }

    /// Massive blast-zone KO explosion shooting inward from the death boundary.
    pub fn ko_explosion(origin: Vec3, inward_dir: Vec3, color: Vec3) -> Self {
        let dir = inward_dir.normalize_or_zero();
        Self {
            origin,
            radius: 0.6,
            velocity: dir * 13.0,
            speed_jitter: 6.5,
            force: Vec3::new(0.0, -2.0, 0.0),
            drag: 1.8,
            life: 0.85,
            size_start: 0.22,
            size_end: 0.04,
            stretch: 0.075,
            turbulence: 3.0,
            emissive: 44.0,
            opacity: 1.0,
            breakup: 0.15,
            bounce: 0.0,
            color_start: Vec3::new(1.0, 0.96, 0.85),
            color_end: color,
            count: 140,
        }
    }

    /// Glowing energy pillar/ring when a fighter spawns or enters the match.
    pub fn spawn_ring(origin: Vec3, color: Vec3) -> Self {
        Self {
            origin,
            radius: 0.45,
            velocity: Vec3::new(0.0, 3.6, 0.0),
            speed_jitter: 1.4,
            force: Vec3::new(0.0, 1.5, 0.0),
            drag: 2.0,
            life: 0.55,
            size_start: 0.14,
            size_end: 0.03,
            stretch: 0.04,
            turbulence: 2.2,
            emissive: 28.0,
            opacity: 1.0,
            breakup: 0.0,
            bounce: 0.0,
            color_start: Vec3::ONE,
            color_end: color,
            count: 42,
        }
    }
}
