//! One note of the pad: a cloud of detuned oscillators spread across the
//! stereo field, a sub, breath noise, a filter per side and an envelope.

use super::osc::{Character, Phasor, formants};
use super::{Control, Settings};
use ichos::dsp::{Adsr, FilterMode, Noise, NoiseColor, Svf, note_to_hz};

/// The most oscillators one note can stack.
pub const MAX_UNISON: usize = 7;

/// Where a voice's note came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Key,
    Drone,
}

#[derive(Debug)]
pub struct Voice {
    pub note: u8,
    pub source: Source,
    velocity: f32,
    /// When the note started, for choosing which voice to steal.
    pub started: u64,
    /// Extra gain (the drone level, for drone voices).
    pub gain: f32,
    oscs: [Phasor; MAX_UNISON],
    sub: Phasor,
    env: Adsr,
    level: f32,
    released: bool,
    filter: [Svf; 2],
    formant: [[Svf; 3]; 2],
    bands: [[Svf; 2]; 2],
    noise: [Noise; 2],
    pan: [(f32, f32); MAX_UNISON],
    /// Each oscillator's slow pitch wander: where it is, where it's heading
    /// and how long until it picks a new goal.
    drift: [(f32, f32, f32); MAX_UNISON],
    rng: u32,
}

impl Voice {
    pub fn new(sample_rate: f32, seed: u32) -> Self {
        let sr = sample_rate as f64;
        let mut noise = [
            Noise::new(NoiseColor::Pink, sr),
            Noise::new(NoiseColor::Pink, sr),
        ];
        noise[0].seed(seed.wrapping_mul(2) + 1);
        noise[1].seed(seed.wrapping_mul(2) + 2);
        Self {
            note: 0,
            source: Source::Key,
            velocity: 0.0,
            started: 0,
            gain: 1.0,
            oscs: [Phasor::default(); MAX_UNISON],
            sub: Phasor::default(),
            env: Adsr::new(sr),
            level: 0.0,
            released: true,
            filter: [Svf::new(FilterMode::LowPass), Svf::new(FilterMode::LowPass)],
            formant: std::array::from_fn(|_| {
                std::array::from_fn(|_| Svf::new(FilterMode::BandPass))
            }),
            bands: std::array::from_fn(|_| std::array::from_fn(|_| Svf::new(FilterMode::BandPass))),
            noise,
            pan: [(0.0, 0.0); MAX_UNISON],
            drift: [(0.0, 0.0, 0.0); MAX_UNISON],
            rng: seed.wrapping_mul(747_796_405).wrapping_add(2_891_336_453) | 1,
        }
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        let sr = sample_rate as f64;
        self.env.set_sample_rate(sr);
        for n in &mut self.noise {
            n.set_sample_rate(sr);
        }
    }

    fn random(&mut self) -> f32 {
        // xorshift32, in 0..1
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        (self.rng >> 8) as f32 / (1u32 << 24) as f32
    }

    /// Starts a note. A voice that is still sounding glides into it from its
    /// current level rather than clicking.
    pub fn start(&mut self, note: u8, velocity: f32, source: Source, now: u64) {
        let was_silent = !self.env.is_active();
        self.note = note;
        self.velocity = velocity;
        self.source = source;
        self.started = now;
        self.released = false;
        if was_silent {
            // free-running phases: every note starts from a different place,
            // so stacked unison never begins with a phasey sweep
            for i in 0..MAX_UNISON {
                let p = self.random();
                self.oscs[i].reset(p);
            }
            for f in self
                .filter
                .iter_mut()
                .chain(self.formant.iter_mut().flatten())
            {
                f.reset();
            }
            for f in self.bands.iter_mut().flatten() {
                f.reset();
            }
        }
        self.env.note_on();
    }

    pub fn release(&mut self) {
        self.released = true;
        self.env.note_off();
    }

    pub fn kill(&mut self) {
        self.env.reset();
        self.level = 0.0;
        self.released = true;
    }

    pub fn is_active(&self) -> bool {
        self.env.is_active()
    }

    /// Whether the key is still down (or the drone still wants it).
    pub fn is_held(&self) -> bool {
        self.env.is_active() && !self.is_releasing()
    }

    pub fn is_releasing(&self) -> bool {
        self.released
    }

    /// The envelope level after the last block.
    pub fn level(&self) -> f32 {
        self.level
    }

    /// Moves oscillator `i`'s drift on by one block; returns it, -1..1.
    fn wander(&mut self, i: usize, seconds: f32) -> f32 {
        let (mut value, mut target, mut timer) = self.drift[i];
        timer -= seconds;
        if timer <= 0.0 {
            target = self.random() * 2.0 - 1.0;
            timer = 0.4 + 1.6 * self.random();
        }
        value += (target - value) * (seconds / 0.8).min(1.0);
        self.drift[i] = (value, target, timer);
        value
    }

    /// Adds this voice into `left` and `right` (one control block).
    pub fn render(&mut self, s: &Settings, c: &Control, left: &mut [f32], right: &mut [f32]) {
        if !self.env.is_active() {
            return;
        }
        let sr = c.sample_rate;
        self.env.set(s.adsr);

        // unison: symmetric detune and pan positions
        let n = s.unison.clamp(1, MAX_UNISON);
        let norm = 1.0 / (n as f32).sqrt();
        let detune_cents = 40.0 * s.detune * s.detune;
        for i in 0..n {
            let pos = if n == 1 {
                0.0
            } else {
                i as f32 / (n - 1) as f32 * 2.0 - 1.0
            };
            let wander = self.wander(i, c.seconds);
            let cents = pos * detune_cents + wander * s.drift * 18.0;
            let hz = note_to_hz(self.note as f32 + cents / 100.0);
            self.oscs[i].set_frequency(hz, sr);
            let angle = (0.5 + 0.5 * pos * s.spread) * std::f32::consts::FRAC_PI_2;
            self.pan[i] = (angle.cos() * norm, angle.sin() * norm);
        }
        self.sub
            .set_frequency(note_to_hz(self.note as f32 - 12.0), sr);

        // filter: cutoff follows the envelope and, gently, the key
        let octaves = s.env_amount * self.level * 6.0
            + (self.note as f32 - 60.0) / 12.0 * 0.4
            + c.cutoff_octaves;
        let cutoff = (s.cutoff * octaves.exp2()).clamp(30.0, 0.45 * sr);
        let q = 0.6 + 12.0 * s.resonance * s.resonance;
        for f in &mut self.filter {
            f.set(cutoff, q, sr as f64);
        }
        let ch = s.character;
        let colour = s.colour;
        if ch == Character::Choir {
            let fs = formants(colour);
            for side in &mut self.formant {
                for (k, f) in side.iter_mut().enumerate() {
                    f.set(fs[k], [7.0, 9.0, 11.0][k], sr as f64);
                }
            }
        }
        let band_q = 6.0 + 70.0 * colour * colour;
        if ch == Character::Air {
            let f0 = note_to_hz(self.note as f32);
            for side in &mut self.bands {
                side[0].set(f0.min(0.45 * sr), band_q, sr as f64);
                side[1].set((2.0 * f0).min(0.45 * sr), band_q, sr as f64);
            }
        }
        let band_gain = 3.0 / band_q.sqrt();

        let mut env = self.level;
        let amp = self.gain * (0.55 + 0.45 * self.velocity) * 0.22;
        for (l_out, r_out) in left.iter_mut().zip(right.iter_mut()) {
            env = self.env.next_sample();
            let (mut l, mut r) = (0.0, 0.0);
            for i in 0..n {
                let x = self.oscs[i].shape(ch, colour);
                self.oscs[i].advance();
                l += x * self.pan[i].0;
                r += x * self.pan[i].1;
            }
            let (nl, nr) = (self.noise[0].next_sample(), self.noise[1].next_sample());
            match ch {
                Character::Choir => {
                    let formant = |side: &mut [Svf; 3], x: f32| {
                        0.36 * side[0].process(x)
                            + 0.24 * side[1].process(x)
                            + 0.13 * side[2].process(x)
                    };
                    l = formant(&mut self.formant[0], l);
                    r = formant(&mut self.formant[1], r);
                }
                Character::Air => {
                    let [bl, br] = &mut self.bands;
                    l += band_gain * (bl[0].process(nl) + 0.5 * bl[1].process(nl));
                    r += band_gain * (br[0].process(nr) + 0.5 * br[1].process(nr));
                }
                _ => {}
            }
            let sub = self.sub.sine() * s.sub;
            self.sub.advance();
            l += sub + nl * s.noise * 0.5;
            r += sub + nr * s.noise * 0.5;
            l = self.filter[0].process(l);
            r = self.filter[1].process(r);
            *l_out += l * env * amp;
            *r_out += r * env * amp;
        }
        self.level = env;
    }
}
