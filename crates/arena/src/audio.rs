//! Procedural Web Audio API synthesizer for arcade combat & UI sound effects.
//! Produces punchy hit impacts, meteor spikes, blast-zone explosions, jumps, dodges,
//! ledge snaps, countdown ticks, and victory chimes with zero external audio assets.
//! The battle loop is synthesized the same way: a 4-bar minor-key sequence scheduled
//! ahead of time on the Web Audio clock.

/// How loud the battle loop should be. The game sets this from the current screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MusicLevel {
    /// Silent (title, character select, victory).
    Off,
    /// Full battle loop (intro countdown and fighting).
    Battle,
    /// Pulled down while paused so the menu stays readable.
    Ducked,
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use super::MusicLevel;
    use web_sys::{
        AudioBuffer, AudioContext, AudioContextState, AudioNode, BiquadFilterType, GainNode,
        OscillatorType,
    };

    /// Tempo of the battle loop, in quarter notes per minute.
    const MUSIC_BPM: f64 = 140.0;
    /// One sixteenth note.
    const MUSIC_STEP: f64 = 60.0 / MUSIC_BPM / 4.0;
    /// One bar is 16 steps; the loop is 4 bars.
    const MUSIC_STEPS: usize = 64;
    /// How far ahead of the audio clock notes are queued.
    const MUSIC_LOOKAHEAD: f64 = 0.25;
    const MUSIC_BATTLE_GAIN: f32 = 0.5;
    const MUSIC_DUCKED_GAIN: f32 = 0.14;

    /// Bass root per bar (MIDI): A2, F2, C3, G2 for Am - F - C - G.
    const BASS: [u8; 4] = [45, 41, 48, 43];
    /// Pad chord per bar (MIDI): Am, F, C, G voicings.
    const CHORDS: [[u8; 3]; 4] = [[57, 60, 64], [53, 57, 60], [60, 64, 67], [55, 59, 62]];
    /// Lead melody per bar as (sixteenth position, MIDI note, length in sixteenths).
    const LEAD: [&[(u8, u8, u8)]; 4] = [
        &[(0, 69, 4), (4, 72, 4), (8, 76, 4), (12, 81, 4)],
        &[(0, 77, 4), (4, 76, 4), (8, 72, 4), (12, 69, 4)],
        &[(0, 67, 6), (6, 72, 2), (8, 76, 4), (12, 79, 4)],
        &[(0, 77, 4), (4, 76, 4), (8, 74, 4), (12, 71, 4)],
    ];

    fn midi_hz(note: u8) -> f32 {
        440.0 * 2f32.powf((note as f32 - 69.0) / 12.0)
    }

    pub struct SoundEngine {
        ctx: Option<AudioContext>,
        noise: Option<AudioBuffer>,
        muted: bool,
        /// Gain node all music goes through; its level handles fades and ducking.
        music_bus: Option<GainNode>,
        music_level: MusicLevel,
        /// Audio-clock time at which the next sixteenth note is queued.
        music_next: f64,
        music_step: usize,
    }

    impl SoundEngine {
        pub fn new() -> Self {
            Self {
                ctx: None,
                noise: None,
                muted: false,
                music_bus: None,
                music_level: MusicLevel::Off,
                music_next: 0.0,
                music_step: 0,
            }
        }

        /// Sets the battle loop level. Takes effect as the bus fades over ~0.25s.
        pub fn set_music(&mut self, level: MusicLevel) {
            self.music_level = level;
        }

        /// Queues upcoming battle-loop notes. Call once per frame.
        pub fn tick_music(&mut self) {
            let (Some(ctx), Some(bus)) = (self.ctx.as_ref(), self.music_bus.as_ref()) else {
                return;
            };
            let now = ctx.current_time();
            let target = match (self.muted, self.music_level) {
                (false, MusicLevel::Battle) => MUSIC_BATTLE_GAIN,
                (false, MusicLevel::Ducked) => MUSIC_DUCKED_GAIN,
                _ => 0.0,
            };
            let _ = bus.gain().set_target_at_time(target, now, 0.25);
            if target <= 0.0 {
                // Idle: restart the sequence cleanly on the next start.
                self.music_next = now;
                return;
            }
            if self.music_next < now {
                self.music_next = now + 0.05;
            }
            while self.music_next < now + MUSIC_LOOKAHEAD {
                schedule_music_step(
                    ctx,
                    bus,
                    self.noise.as_ref(),
                    self.music_step,
                    self.music_next,
                );
                self.music_next += MUSIC_STEP;
                self.music_step = (self.music_step + 1) % MUSIC_STEPS;
            }
        }

        pub fn is_muted(&self) -> bool {
            self.muted
        }

        pub fn toggle_mute(&mut self) -> bool {
            self.muted = !self.muted;
            if !self.muted {
                self.unlock();
            }
            self.muted
        }

        pub fn unlock(&mut self) {
            if self.muted {
                return;
            }
            if self.ctx.is_none() {
                if let Ok(ctx) = AudioContext::new() {
                    self.noise = build_noise_buffer(&ctx, 0.75);
                    self.music_bus = ctx.create_gain().ok().inspect(|bus| {
                        bus.gain().set_value(0.0);
                        let _ = bus.connect_with_audio_node(&ctx.destination());
                    });
                    self.ctx = Some(ctx);
                }
            }
            if let Some(ctx) = &self.ctx {
                if ctx.state() == AudioContextState::Suspended {
                    let _ = ctx.resume();
                }
            }
        }

        fn ensure_ctx(&mut self) -> Option<(&AudioContext, Option<&AudioBuffer>)> {
            if self.muted {
                return None;
            }
            if self.ctx.is_none() {
                self.unlock();
            }
            let ctx = self.ctx.as_ref()?;
            if ctx.state() == AudioContextState::Suspended {
                let _ = ctx.resume();
            }
            Some((ctx, self.noise.as_ref()))
        }

        pub fn play_ui(&mut self, confirm: bool) {
            let Some((ctx, _)) = self.ensure_ctx() else {
                return;
            };
            let t = ctx.current_time();
            if confirm {
                tone(ctx, OscillatorType::Triangle, 520.0, 780.0, t, 0.08, 0.09);
                tone(
                    ctx,
                    OscillatorType::Sine,
                    780.0,
                    1040.0,
                    t + 0.045,
                    0.10,
                    0.07,
                );
            } else {
                tone(ctx, OscillatorType::Sine, 440.0, 560.0, t, 0.055, 0.06);
            }
        }

        pub fn play_countdown(&mut self, go: bool) {
            let Some((ctx, _)) = self.ensure_ctx() else {
                return;
            };
            let t = ctx.current_time();
            if go {
                tone(ctx, OscillatorType::Sawtooth, 523.25, 1046.5, t, 0.24, 0.11);
                tone(ctx, OscillatorType::Triangle, 659.25, 987.77, t, 0.28, 0.09);
            } else {
                tone(ctx, OscillatorType::Triangle, 440.0, 440.0, t, 0.12, 0.08);
            }
        }

        pub fn play_jump(&mut self, double_jump: bool) {
            let Some((ctx, noise)) = self.ensure_ctx() else {
                return;
            };
            let t = ctx.current_time();
            if double_jump {
                tone(ctx, OscillatorType::Sine, 380.0, 920.0, t, 0.15, 0.09);
                tone(
                    ctx,
                    OscillatorType::Triangle,
                    560.0,
                    1180.0,
                    t + 0.02,
                    0.12,
                    0.06,
                );
                tone(ctx, OscillatorType::Sine, 220.0, 140.0, t, 0.08, 0.05);
            } else {
                tone(ctx, OscillatorType::Sine, 200.0, 520.0, t, 0.12, 0.08);
                tone(
                    ctx,
                    OscillatorType::Triangle,
                    320.0,
                    640.0,
                    t + 0.015,
                    0.09,
                    0.04,
                );
            }
            if let Some(buf) = noise {
                noise_burst(
                    ctx,
                    buf,
                    BiquadFilterType::Highpass,
                    900.0,
                    2400.0,
                    t,
                    0.06,
                    0.05,
                );
            }
        }

        pub fn play_dodge(&mut self) {
            let Some((ctx, noise)) = self.ensure_ctx() else {
                return;
            };
            let t = ctx.current_time();
            if let Some(buf) = noise {
                noise_burst(
                    ctx,
                    buf,
                    BiquadFilterType::Bandpass,
                    2200.0,
                    500.0,
                    t,
                    0.16,
                    0.14,
                );
                noise_burst(
                    ctx,
                    buf,
                    BiquadFilterType::Highpass,
                    2800.0,
                    900.0,
                    t,
                    0.08,
                    0.07,
                );
            }
            tone(ctx, OscillatorType::Sine, 720.0, 180.0, t, 0.11, 0.06);
            tone(
                ctx,
                OscillatorType::Triangle,
                980.0,
                420.0,
                t + 0.02,
                0.08,
                0.04,
            );
        }

        pub fn play_ledge(&mut self) {
            let Some((ctx, noise)) = self.ensure_ctx() else {
                return;
            };
            let t = ctx.current_time();
            tone(ctx, OscillatorType::Triangle, 420.0, 780.0, t, 0.10, 0.09);
            tone(ctx, OscillatorType::Sine, 180.0, 90.0, t, 0.08, 0.06);
            if let Some(buf) = noise {
                noise_burst(
                    ctx,
                    buf,
                    BiquadFilterType::Lowpass,
                    1600.0,
                    400.0,
                    t,
                    0.07,
                    0.07,
                );
            }
        }

        /// Soft thud when feet hit the stage after a fall.
        pub fn play_land(&mut self, heavy: bool) {
            let Some((ctx, noise)) = self.ensure_ctx() else {
                return;
            };
            let t = ctx.current_time();
            let (f0, vol, noise_vol) = if heavy {
                (140.0, 0.12, 0.14)
            } else {
                (190.0, 0.08, 0.09)
            };
            tone(ctx, OscillatorType::Sine, f0, f0 * 0.45, t, 0.10, vol);
            tone(
                ctx,
                OscillatorType::Triangle,
                f0 * 2.2,
                f0,
                t,
                0.07,
                vol * 0.55,
            );
            if let Some(buf) = noise {
                noise_burst(
                    ctx,
                    buf,
                    BiquadFilterType::Lowpass,
                    1800.0,
                    280.0,
                    t,
                    0.09,
                    noise_vol,
                );
            }
        }

        pub fn play_swing(&mut self, heavy: bool) {
            let Some((ctx, noise)) = self.ensure_ctx() else {
                return;
            };
            let t = ctx.current_time();
            if let Some(buf) = noise {
                let (f0, f1, dur, vol) = if heavy {
                    (1100.0, 220.0, 0.18, 0.14)
                } else {
                    (2100.0, 540.0, 0.10, 0.09)
                };
                noise_burst(ctx, buf, BiquadFilterType::Bandpass, f0, f1, t, dur, vol);
                noise_burst(
                    ctx,
                    buf,
                    BiquadFilterType::Highpass,
                    if heavy { 900.0 } else { 1600.0 },
                    400.0,
                    t,
                    dur * 0.7,
                    vol * 0.45,
                );
            }
            if heavy {
                tone(ctx, OscillatorType::Sine, 160.0, 70.0, t, 0.14, 0.07);
                tone(ctx, OscillatorType::Sawtooth, 90.0, 40.0, t, 0.12, 0.05);
            } else {
                tone(ctx, OscillatorType::Sine, 520.0, 180.0, t, 0.07, 0.035);
            }
        }

        /// Layer on top of the swing whoosh when a special starts. `voice` picks the timbre
        /// (0 blade, 1 fox, 2 sentinel, 3 striker).
        pub fn play_special(&mut self, voice: u8) {
            let Some((ctx, noise)) = self.ensure_ctx() else {
                return;
            };
            let t = ctx.current_time();
            let (kind, f0, f1, boom) = match voice {
                0 => (OscillatorType::Sine, 900.0, 2400.0, 130.0),
                1 => (OscillatorType::Sawtooth, 340.0, 820.0, 110.0),
                2 => (OscillatorType::Square, 220.0, 440.0, 80.0),
                _ => (OscillatorType::Triangle, 520.0, 1560.0, 100.0),
            };
            tone(ctx, kind, f0, f1, t, 0.22, 0.05);
            tone(
                ctx,
                OscillatorType::Sine,
                boom * 1.6,
                boom * 0.6,
                t,
                0.2,
                0.10,
            );
            if let Some(buf) = noise {
                noise_burst(
                    ctx,
                    buf,
                    BiquadFilterType::Bandpass,
                    600.0,
                    3200.0,
                    t,
                    0.2,
                    0.06,
                );
            }
        }

        /// A grab connecting: a short dull clap.
        pub fn play_grab(&mut self) {
            let Some((ctx, noise)) = self.ensure_ctx() else {
                return;
            };
            let t = ctx.current_time();
            tone(ctx, OscillatorType::Sine, 240.0, 90.0, t, 0.12, 0.11);
            tone(ctx, OscillatorType::Triangle, 380.0, 160.0, t, 0.09, 0.07);
            if let Some(buf) = noise {
                noise_burst(
                    ctx,
                    buf,
                    BiquadFilterType::Lowpass,
                    1600.0,
                    220.0,
                    t,
                    0.10,
                    0.11,
                );
            }
        }

        /// Throw release: whoosh + body impact.
        pub fn play_throw(&mut self) {
            let Some((ctx, noise)) = self.ensure_ctx() else {
                return;
            };
            let t = ctx.current_time();
            tone(ctx, OscillatorType::Sawtooth, 180.0, 70.0, t, 0.14, 0.10);
            tone(ctx, OscillatorType::Triangle, 640.0, 220.0, t, 0.11, 0.07);
            if let Some(buf) = noise {
                noise_burst(
                    ctx,
                    buf,
                    BiquadFilterType::Bandpass,
                    1400.0,
                    380.0,
                    t,
                    0.12,
                    0.12,
                );
            }
        }

        /// Shield absorbs a hit (soft) or shatters (broke).
        pub fn play_shield(&mut self, broke: bool) {
            let Some((ctx, noise)) = self.ensure_ctx() else {
                return;
            };
            let t = ctx.current_time();
            if broke {
                tone(ctx, OscillatorType::Sawtooth, 520.0, 90.0, t, 0.28, 0.16);
                tone(ctx, OscillatorType::Triangle, 1280.0, 240.0, t, 0.22, 0.12);
                tone(ctx, OscillatorType::Sine, 90.0, 40.0, t, 0.2, 0.14);
                if let Some(buf) = noise {
                    noise_burst(
                        ctx,
                        buf,
                        BiquadFilterType::Bandpass,
                        4200.0,
                        500.0,
                        t,
                        0.24,
                        0.2,
                    );
                }
            } else {
                tone(ctx, OscillatorType::Triangle, 880.0, 420.0, t, 0.09, 0.08);
                tone(ctx, OscillatorType::Sine, 1280.0, 760.0, t, 0.07, 0.05);
                if let Some(buf) = noise {
                    noise_burst(
                        ctx,
                        buf,
                        BiquadFilterType::Highpass,
                        2600.0,
                        900.0,
                        t,
                        0.07,
                        0.08,
                    );
                }
            }
        }

        /// Perfect shield: a bright two-note bell over a short glassy click.
        pub fn play_parry(&mut self) {
            let Some((ctx, noise)) = self.ensure_ctx() else {
                return;
            };
            let t = ctx.current_time();
            tone(ctx, OscillatorType::Sine, 1568.0, 1568.0, t, 0.26, 0.13);
            tone(
                ctx,
                OscillatorType::Sine,
                2349.0,
                2349.0,
                t + 0.045,
                0.30,
                0.11,
            );
            tone(ctx, OscillatorType::Triangle, 784.0, 1568.0, t, 0.08, 0.07);
            if let Some(buf) = noise {
                noise_burst(
                    ctx,
                    buf,
                    BiquadFilterType::Highpass,
                    5200.0,
                    2600.0,
                    t,
                    0.05,
                    0.09,
                );
            }
        }

        pub fn play_tech(&mut self) {
            let Some((ctx, noise)) = self.ensure_ctx() else {
                return;
            };
            let t = ctx.current_time();
            tone(ctx, OscillatorType::Triangle, 700.0, 1320.0, t, 0.12, 0.11);
            tone(
                ctx,
                OscillatorType::Sine,
                1040.0,
                1680.0,
                t + 0.03,
                0.11,
                0.08,
            );
            if let Some(buf) = noise {
                noise_burst(
                    ctx,
                    buf,
                    BiquadFilterType::Bandpass,
                    2400.0,
                    800.0,
                    t,
                    0.08,
                    0.08,
                );
            }
        }

        pub fn play_charge(&mut self) {
            let Some((ctx, _)) = self.ensure_ctx() else {
                return;
            };
            let t = ctx.current_time();
            tone(ctx, OscillatorType::Sine, 320.0, 860.0, t, 0.22, 0.075);
            tone(
                ctx,
                OscillatorType::Triangle,
                480.0,
                1160.0,
                t + 0.04,
                0.20,
                0.045,
            );
        }

        pub fn play_lethal_hit(&mut self) {
            let Some((ctx, noise)) = self.ensure_ctx() else {
                return;
            };
            let t = ctx.current_time();
            tone(ctx, OscillatorType::Sawtooth, 140.0, 34.0, t, 0.34, 0.24);
            tone(ctx, OscillatorType::Triangle, 980.0, 210.0, t, 0.22, 0.15);
            tone(
                ctx,
                OscillatorType::Sine,
                1560.0,
                620.0,
                t + 0.02,
                0.18,
                0.11,
            );
            if let Some(buf) = noise {
                noise_burst(
                    ctx,
                    buf,
                    BiquadFilterType::Lowpass,
                    4200.0,
                    280.0,
                    t,
                    0.28,
                    0.26,
                );
            }
        }

        pub fn play_clash(&mut self) {
            let Some((ctx, noise)) = self.ensure_ctx() else {
                return;
            };
            let t = ctx.current_time();
            tone(ctx, OscillatorType::Triangle, 1280.0, 760.0, t, 0.16, 0.13);
            tone(ctx, OscillatorType::Sine, 1920.0, 1140.0, t, 0.18, 0.09);
            if let Some(buf) = noise {
                noise_burst(
                    ctx,
                    buf,
                    BiquadFilterType::Bandpass,
                    3800.0,
                    1200.0,
                    t,
                    0.12,
                    0.16,
                );
            }
        }

        pub fn play_sudden_death(&mut self) {
            let Some((ctx, _)) = self.ensure_ctx() else {
                return;
            };
            let t = ctx.current_time();
            tone(ctx, OscillatorType::Sawtooth, 330.0, 660.0, t, 0.22, 0.11);
            tone(
                ctx,
                OscillatorType::Sawtooth,
                440.0,
                880.0,
                t + 0.14,
                0.30,
                0.12,
            );
        }

        pub fn play_hit(&mut self, heavy: bool, meteor: bool) {
            let Some((ctx, noise)) = self.ensure_ctx() else {
                return;
            };
            let t = ctx.current_time();
            if meteor {
                // Sharp downward meteor spike: sub punch + glass crunch + air rush.
                tone(ctx, OscillatorType::Sawtooth, 360.0, 48.0, t, 0.26, 0.20);
                tone(ctx, OscillatorType::Triangle, 980.0, 120.0, t, 0.18, 0.14);
                tone(ctx, OscillatorType::Sine, 80.0, 36.0, t, 0.22, 0.16);
                if let Some(buf) = noise {
                    noise_burst(
                        ctx,
                        buf,
                        BiquadFilterType::Lowpass,
                        4200.0,
                        320.0,
                        t,
                        0.22,
                        0.24,
                    );
                    noise_burst(
                        ctx,
                        buf,
                        BiquadFilterType::Highpass,
                        3200.0,
                        900.0,
                        t,
                        0.12,
                        0.12,
                    );
                }
            } else if heavy {
                // Smash: deep thud + mid crack + bright sparkle.
                tone(ctx, OscillatorType::Sine, 90.0, 40.0, t, 0.22, 0.18);
                tone(ctx, OscillatorType::Triangle, 210.0, 55.0, t, 0.18, 0.16);
                tone(ctx, OscillatorType::Square, 520.0, 140.0, t, 0.12, 0.09);
                tone(
                    ctx,
                    OscillatorType::Sine,
                    1680.0,
                    620.0,
                    t + 0.015,
                    0.10,
                    0.07,
                );
                if let Some(buf) = noise {
                    noise_burst(
                        ctx,
                        buf,
                        BiquadFilterType::Lowpass,
                        3400.0,
                        380.0,
                        t,
                        0.18,
                        0.22,
                    );
                    noise_burst(
                        ctx,
                        buf,
                        BiquadFilterType::Bandpass,
                        2800.0,
                        700.0,
                        t,
                        0.1,
                        0.12,
                    );
                }
            } else {
                // Light hit: snappy tick + body thump.
                tone(ctx, OscillatorType::Triangle, 280.0, 70.0, t, 0.11, 0.12);
                tone(ctx, OscillatorType::Sine, 140.0, 60.0, t, 0.09, 0.08);
                tone(ctx, OscillatorType::Sine, 1480.0, 720.0, t, 0.06, 0.05);
                if let Some(buf) = noise {
                    noise_burst(
                        ctx,
                        buf,
                        BiquadFilterType::Bandpass,
                        2600.0,
                        700.0,
                        t,
                        0.09,
                        0.14,
                    );
                }
            }
        }

        pub fn play_ko(&mut self) {
            let Some((ctx, noise)) = self.ensure_ctx() else {
                return;
            };
            let t = ctx.current_time();
            tone(ctx, OscillatorType::Sawtooth, 240.0, 38.0, t, 0.45, 0.20);
            tone(ctx, OscillatorType::Sine, 92.0, 30.0, t, 0.50, 0.22);
            tone(
                ctx,
                OscillatorType::Triangle,
                660.0,
                330.0,
                t + 0.04,
                0.28,
                0.09,
            );
            if let Some(buf) = noise {
                noise_burst(
                    ctx,
                    buf,
                    BiquadFilterType::Lowpass,
                    2200.0,
                    180.0,
                    t,
                    0.48,
                    0.26,
                );
            }
        }

        pub fn play_victory(&mut self) {
            let Some((ctx, _)) = self.ensure_ctx() else {
                return;
            };
            let t = ctx.current_time();
            for (i, freq) in [523.25_f32, 659.25, 783.99, 1046.50].iter().enumerate() {
                let start = t + i as f64 * 0.085;
                let dur = if i == 3 { 0.42 } else { 0.14 };
                tone(
                    ctx,
                    OscillatorType::Triangle,
                    *freq,
                    *freq * 1.005,
                    start,
                    dur,
                    0.11,
                );
            }
        }
    }

    fn tone(
        ctx: &AudioContext,
        kind: OscillatorType,
        f0: f32,
        f1: f32,
        start: f64,
        dur: f64,
        vol: f32,
    ) {
        tone_to(ctx, &ctx.destination(), kind, f0, f1, start, dur, vol);
    }

    #[allow(clippy::too_many_arguments)]
    fn tone_to(
        ctx: &AudioContext,
        out: &AudioNode,
        kind: OscillatorType,
        f0: f32,
        f1: f32,
        start: f64,
        dur: f64,
        vol: f32,
    ) {
        let Ok(osc) = ctx.create_oscillator() else {
            return;
        };
        let Ok(gain) = ctx.create_gain() else {
            return;
        };
        osc.set_type(kind);
        let _ = osc.frequency().set_value_at_time(f0.max(20.0), start);
        let _ = osc
            .frequency()
            .exponential_ramp_to_value_at_time(f1.max(20.0), start + dur);
        let _ = gain.gain().set_value_at_time(vol.max(0.001), start);
        let _ = gain
            .gain()
            .exponential_ramp_to_value_at_time(0.0005, start + dur);
        if osc.connect_with_audio_node(&gain).is_ok() && gain.connect_with_audio_node(out).is_ok() {
            let _ = osc.start_with_when(start);
            let _ = osc.stop_with_when(start + dur + 0.02);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn noise_burst(
        ctx: &AudioContext,
        buf: &AudioBuffer,
        filter_kind: BiquadFilterType,
        f0: f32,
        f1: f32,
        start: f64,
        dur: f64,
        vol: f32,
    ) {
        noise_to(
            ctx,
            &ctx.destination(),
            buf,
            filter_kind,
            f0,
            f1,
            start,
            dur,
            vol,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn noise_to(
        ctx: &AudioContext,
        out: &AudioNode,
        buf: &AudioBuffer,
        filter_kind: BiquadFilterType,
        f0: f32,
        f1: f32,
        start: f64,
        dur: f64,
        vol: f32,
    ) {
        let Ok(src) = ctx.create_buffer_source() else {
            return;
        };
        let Ok(filter) = ctx.create_biquad_filter() else {
            return;
        };
        let Ok(gain) = ctx.create_gain() else {
            return;
        };
        src.set_buffer(Some(buf));
        filter.set_type(filter_kind);
        let _ = filter.frequency().set_value_at_time(f0.max(40.0), start);
        let _ = filter
            .frequency()
            .exponential_ramp_to_value_at_time(f1.max(40.0), start + dur);
        let _ = gain.gain().set_value_at_time(vol.max(0.001), start);
        let _ = gain
            .gain()
            .exponential_ramp_to_value_at_time(0.0005, start + dur);
        if src.connect_with_audio_node(&filter).is_ok()
            && filter.connect_with_audio_node(&gain).is_ok()
            && gain.connect_with_audio_node(out).is_ok()
        {
            let _ = src.start_with_when_and_grain_offset_and_grain_duration(start, 0.0, dur + 0.02);
        }
    }

    /// Queues one sixteenth note of the battle loop at audio-clock time `t`.
    fn schedule_music_step(
        ctx: &AudioContext,
        bus: &GainNode,
        noise: Option<&AudioBuffer>,
        step: usize,
        t: f64,
    ) {
        let out: &AudioNode = bus;
        let bar = (step / 16) % 4;
        let pos = (step % 16) as u8;
        let dur = MUSIC_STEP;

        // Bass: eighth notes on the bar's root.
        if pos.is_multiple_of(2) {
            let f = midi_hz(BASS[bar]);
            tone_to(ctx, out, OscillatorType::Sawtooth, f, f, t, dur * 1.8, 0.05);
        }
        // Kick on every beat.
        if pos.is_multiple_of(4) {
            tone_to(ctx, out, OscillatorType::Sine, 150.0, 42.0, t, 0.26, 0.26);
        }
        if let Some(buf) = noise {
            // Snare on the backbeat and closed hats on the off-sixteenths.
            if pos == 4 || pos == 12 {
                noise_to(
                    ctx,
                    out,
                    buf,
                    BiquadFilterType::Bandpass,
                    2000.0,
                    900.0,
                    t,
                    0.16,
                    0.13,
                );
            }
            if pos % 2 == 1 {
                noise_to(
                    ctx,
                    out,
                    buf,
                    BiquadFilterType::Highpass,
                    7000.0,
                    6000.0,
                    t,
                    0.04,
                    0.03,
                );
            }
            // Cymbal crash at the top of the loop.
            if step == 0 {
                noise_to(
                    ctx,
                    out,
                    buf,
                    BiquadFilterType::Highpass,
                    3500.0,
                    2500.0,
                    t,
                    0.6,
                    0.10,
                );
            }
        }
        // Brass pad: one chord per bar.
        if pos == 0 {
            for note in CHORDS[bar] {
                brass_to(ctx, out, midi_hz(note), t, dur * 15.0, 0.02);
            }
        }
        // Lead melody.
        for &(p, note, len) in LEAD[bar] {
            if p == pos {
                brass_to(ctx, out, midi_hz(note), t, dur * f64::from(len), 0.05);
            }
        }
    }

    /// Detuned sawtooth pair through a lowpass that opens on attack: a brass-like swell.
    fn brass_to(ctx: &AudioContext, out: &AudioNode, freq: f32, start: f64, dur: f64, vol: f32) {
        let (Ok(a), Ok(b), Ok(filter), Ok(gain)) = (
            ctx.create_oscillator(),
            ctx.create_oscillator(),
            ctx.create_biquad_filter(),
            ctx.create_gain(),
        ) else {
            return;
        };
        a.set_type(OscillatorType::Sawtooth);
        b.set_type(OscillatorType::Sawtooth);
        a.frequency().set_value(freq);
        b.frequency().set_value(freq);
        b.detune().set_value(7.0);
        filter.set_type(BiquadFilterType::Lowpass);
        filter.q().set_value(0.8);
        let _ = filter.frequency().set_value_at_time(500.0, start);
        let _ = filter
            .frequency()
            .linear_ramp_to_value_at_time(2200.0, start + 0.09);
        let _ = filter
            .frequency()
            .exponential_ramp_to_value_at_time(1100.0, start + dur);
        let _ = gain.gain().set_value_at_time(0.0001, start);
        let _ = gain.gain().linear_ramp_to_value_at_time(vol, start + 0.05);
        let _ = gain
            .gain()
            .exponential_ramp_to_value_at_time(0.0005, start + dur);
        if a.connect_with_audio_node(&filter).is_ok()
            && b.connect_with_audio_node(&filter).is_ok()
            && filter.connect_with_audio_node(&gain).is_ok()
            && gain.connect_with_audio_node(out).is_ok()
        {
            let _ = a.start_with_when(start);
            let _ = b.start_with_when(start);
            let _ = a.stop_with_when(start + dur + 0.02);
            let _ = b.stop_with_when(start + dur + 0.02);
        }
    }

    fn build_noise_buffer(ctx: &AudioContext, secs: f32) -> Option<AudioBuffer> {
        let sr = ctx.sample_rate();
        let len = (sr * secs).max(256.0) as u32;
        let buf = ctx.create_buffer(1, len, sr).ok()?;
        let mut data = vec![0.0_f32; len as usize];
        let mut state = 0x6D2B_79F5_u32;
        for sample in &mut data {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            *sample = (state as f32 / u32::MAX as f32) * 2.0 - 1.0;
        }
        let _ = buf.copy_to_channel(&data, 0);
        Some(buf)
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use super::MusicLevel;

    pub struct SoundEngine {
        muted: bool,
    }

    impl SoundEngine {
        pub fn new() -> Self {
            Self { muted: false }
        }

        pub fn set_music(&mut self, _level: MusicLevel) {}
        pub fn tick_music(&mut self) {}

        pub fn is_muted(&self) -> bool {
            self.muted
        }

        pub fn toggle_mute(&mut self) -> bool {
            self.muted = !self.muted;
            self.muted
        }

        pub fn unlock(&mut self) {}
        pub fn play_ui(&mut self, _confirm: bool) {}
        pub fn play_countdown(&mut self, _go: bool) {}
        pub fn play_jump(&mut self, _double_jump: bool) {}
        pub fn play_dodge(&mut self) {}
        pub fn play_ledge(&mut self) {}
        pub fn play_land(&mut self, _heavy: bool) {}
        pub fn play_swing(&mut self, _heavy: bool) {}
        pub fn play_special(&mut self, _voice: u8) {}
        pub fn play_grab(&mut self) {}
        pub fn play_throw(&mut self) {}
        pub fn play_shield(&mut self, _broke: bool) {}
        pub fn play_parry(&mut self) {}
        pub fn play_tech(&mut self) {}
        pub fn play_charge(&mut self) {}
        pub fn play_lethal_hit(&mut self) {}
        pub fn play_clash(&mut self) {}
        pub fn play_sudden_death(&mut self) {}
        pub fn play_hit(&mut self, _heavy: bool, _meteor: bool) {}
        pub fn play_ko(&mut self) {}
        pub fn play_victory(&mut self) {}
    }
}

pub use imp::SoundEngine;

impl Default for SoundEngine {
    fn default() -> Self {
        Self::new()
    }
}
