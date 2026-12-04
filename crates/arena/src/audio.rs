//! Procedural Web Audio API synthesizer for arcade combat & UI sound effects.
//! Produces punchy hit impacts, meteor spikes, blast-zone explosions, jumps, dodges,
//! ledge snaps, countdown ticks, and victory chimes with zero external audio assets.

#[cfg(target_arch = "wasm32")]
mod imp {
    use web_sys::{AudioBuffer, AudioContext, AudioContextState, BiquadFilterType, OscillatorType};

    pub struct SoundEngine {
        ctx: Option<AudioContext>,
        noise: Option<AudioBuffer>,
        muted: bool,
    }

    impl SoundEngine {
        pub fn new() -> Self {
            Self {
                ctx: None,
                noise: None,
                muted: false,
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
            let Some((ctx, _)) = self.ensure_ctx() else {
                return;
            };
            let t = ctx.current_time();
            if double_jump {
                tone(ctx, OscillatorType::Sine, 360.0, 760.0, t, 0.14, 0.08);
                tone(
                    ctx,
                    OscillatorType::Triangle,
                    540.0,
                    980.0,
                    t + 0.02,
                    0.11,
                    0.05,
                );
            } else {
                tone(ctx, OscillatorType::Sine, 210.0, 460.0, t, 0.11, 0.07);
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
                    1800.0,
                    700.0,
                    t,
                    0.14,
                    0.12,
                );
            }
            tone(ctx, OscillatorType::Sine, 580.0, 260.0, t, 0.10, 0.05);
        }

        pub fn play_ledge(&mut self) {
            let Some((ctx, _)) = self.ensure_ctx() else {
                return;
            };
            let t = ctx.current_time();
            tone(ctx, OscillatorType::Triangle, 480.0, 720.0, t, 0.09, 0.08);
        }

        pub fn play_swing(&mut self, heavy: bool) {
            let Some((ctx, noise)) = self.ensure_ctx() else {
                return;
            };
            let t = ctx.current_time();
            if let Some(buf) = noise {
                let (f0, f1, dur, vol) = if heavy {
                    (950.0, 260.0, 0.15, 0.11)
                } else {
                    (1750.0, 620.0, 0.09, 0.075)
                };
                noise_burst(ctx, buf, BiquadFilterType::Bandpass, f0, f1, t, dur, vol);
            }
            if heavy {
                tone(ctx, OscillatorType::Sine, 190.0, 95.0, t, 0.11, 0.05);
            }
        }

        pub fn play_tech(&mut self) {
            let Some((ctx, _)) = self.ensure_ctx() else {
                return;
            };
            let t = ctx.current_time();
            tone(ctx, OscillatorType::Triangle, 660.0, 1180.0, t, 0.11, 0.10);
            tone(
                ctx,
                OscillatorType::Sine,
                990.0,
                1480.0,
                t + 0.03,
                0.10,
                0.07,
            );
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
                // Sharp downward meteor spike crunch + sub-bass punch.
                tone(ctx, OscillatorType::Sawtooth, 320.0, 52.0, t, 0.24, 0.18);
                tone(ctx, OscillatorType::Triangle, 880.0, 140.0, t, 0.16, 0.12);
                if let Some(buf) = noise {
                    noise_burst(
                        ctx,
                        buf,
                        BiquadFilterType::Lowpass,
                        3600.0,
                        420.0,
                        t,
                        0.20,
                        0.22,
                    );
                }
            } else if heavy {
                tone(ctx, OscillatorType::Triangle, 195.0, 48.0, t, 0.20, 0.20);
                tone(ctx, OscillatorType::Square, 420.0, 110.0, t, 0.11, 0.09);
                if let Some(buf) = noise {
                    noise_burst(
                        ctx,
                        buf,
                        BiquadFilterType::Lowpass,
                        3000.0,
                        480.0,
                        t,
                        0.16,
                        0.19,
                    );
                }
            } else {
                tone(ctx, OscillatorType::Triangle, 240.0, 78.0, t, 0.10, 0.13);
                if let Some(buf) = noise {
                    noise_burst(
                        ctx,
                        buf,
                        BiquadFilterType::Bandpass,
                        2400.0,
                        900.0,
                        t,
                        0.08,
                        0.13,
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
        if osc.connect_with_audio_node(&gain).is_ok()
            && gain.connect_with_audio_node(&ctx.destination()).is_ok()
        {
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
            && gain.connect_with_audio_node(&ctx.destination()).is_ok()
        {
            let _ = src.start_with_when_and_grain_offset_and_grain_duration(start, 0.0, dur + 0.02);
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
    pub struct SoundEngine {
        muted: bool,
    }

    impl SoundEngine {
        pub fn new() -> Self {
            Self { muted: false }
        }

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
        pub fn play_swing(&mut self, _heavy: bool) {}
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
