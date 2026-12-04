use web_time::Instant;

/// Frame clock. Simulation time is the sum of the clamped steps, so a stalled window
/// neither teleports the camera nor makes the particles jump.
#[derive(Clone, Debug)]
pub struct Clock {
    last: Instant,
    time: f32,
}

impl Clock {
    pub fn new() -> Self {
        Self {
            last: Instant::now(),
            time: 0.0,
        }
    }

    /// Seconds since the previous tick, clamped to 50 ms.
    pub fn tick(&mut self) -> f32 {
        let now = Instant::now();
        let dt = (now - self.last).as_secs_f32().clamp(0.0, 0.05);
        self.last = now;
        self.time += dt;
        dt
    }

    /// Simulation seconds since the clock was created.
    pub fn time(&self) -> f32 {
        self.time
    }
}

impl Default for Clock {
    fn default() -> Self {
        Self::new()
    }
}
