//! The synth engine: voices and allocation. Everything here runs on the
//! audio thread and never allocates after `set_sample_rate`.

pub mod osc;
pub mod voice;

use ichos::dsp::{AdsrSettings, Chorus, Reverb};
use osc::Character;
use voice::{Source, Voice};

/// Voices for played notes. Pads overlap a lot on long releases.
pub const KEY_VOICES: usize = 16;
/// Voices for the drone: room for a four-note chord and the one fading out.
pub const DRONE_VOICES: usize = 8;

/// The notes the drone holds, as intervals above its root.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DroneChord {
    Root,
    Fifth,
    Octave,
    #[default]
    Open,
    Sus,
    Minor,
    Major,
}

impl DroneChord {
    pub const ALL: [DroneChord; 7] = [
        DroneChord::Root,
        DroneChord::Fifth,
        DroneChord::Octave,
        DroneChord::Open,
        DroneChord::Sus,
        DroneChord::Minor,
        DroneChord::Major,
    ];

    pub fn intervals(self) -> &'static [u8] {
        match self {
            DroneChord::Root => &[0],
            DroneChord::Fifth => &[0, 7],
            DroneChord::Octave => &[0, 12],
            DroneChord::Open => &[0, 7, 12],
            DroneChord::Sus => &[0, 5, 7, 12],
            DroneChord::Minor => &[0, 3, 7, 12],
            DroneChord::Major => &[0, 4, 7, 12],
        }
    }
}

/// Parameters, as plain values, applied once per block.
#[derive(Debug, Clone)]
pub struct Settings {
    pub character: Character,
    pub colour: f32,
    pub unison: usize,
    pub detune: f32,
    pub spread: f32,
    pub sub: f32,
    pub noise: f32,
    pub cutoff: f32,
    pub resonance: f32,
    pub env_amount: f32,
    pub adsr: AdsrSettings,
    /// LFO rate (Hz) and how far it sweeps the filter (0..1 = up to ±2 octaves).
    pub lfo_rate: f32,
    pub lfo_depth: f32,
    /// How far each oscillator wanders in pitch, 0..1.
    pub drift: f32,
    /// Played notes keep sounding until their key is pressed again.
    pub latch: bool,
    pub drone: bool,
    pub drone_root: u8,
    pub drone_chord: DroneChord,
    pub drone_level: f32,
    /// Chorus and reverb mix, 0..1, and the reverb's decay in seconds.
    pub chorus: f32,
    pub reverb: f32,
    pub reverb_decay: f32,
    pub volume: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            character: Character::Warm,
            colour: 0.5,
            unison: 5,
            detune: 0.4,
            spread: 0.7,
            sub: 0.0,
            noise: 0.0,
            cutoff: 2_000.0,
            resonance: 0.1,
            env_amount: 0.2,
            adsr: AdsrSettings {
                attack: 1.5,
                decay: 2.0,
                sustain: 0.8,
                release: 3.0,
            },
            lfo_rate: 0.15,
            lfo_depth: 0.2,
            drift: 0.3,
            latch: false,
            drone: false,
            drone_root: 36,
            drone_chord: DroneChord::Open,
            drone_level: 0.7,
            chorus: 0.3,
            reverb: 0.35,
            reverb_decay: 6.0,
            volume: 0.5,
        }
    }
}

/// What every voice shares within one control block.
#[derive(Debug, Clone, Copy)]
pub struct Control {
    pub sample_rate: f32,
    /// Added to every voice's filter cutoff, in octaves.
    pub cutoff_octaves: f32,
    /// Length of this block, in seconds.
    pub seconds: f32,
}

/// Samples per control block: modulation is updated this often.
const BLOCK: usize = 32;

#[derive(Debug)]
pub struct Engine {
    sample_rate: f32,
    voices: Vec<Voice>,
    drones: Vec<Voice>,
    settings: Settings,
    clock: u64,
    /// Keys physically down, and keys the latch is holding.
    down: [bool; 128],
    latched: [bool; 128],
    /// LFO position in cycles, 0..1.
    lfo_phase: f32,
    /// Mod wheel, 0..1: as set, and smoothed.
    wheel: f32,
    wheel_smooth: f32,
    chorus: Chorus,
    reverb: Reverb,
    /// Samples of reverb tail still to play once every voice is silent.
    tail: usize,
    scratch: [[f32; BLOCK]; 2],
}

impl Engine {
    pub fn new(sample_rate: f32) -> Self {
        let voices = (0..KEY_VOICES as u32)
            .map(|i| Voice::new(sample_rate, i + 1))
            .collect();
        let drones = (0..DRONE_VOICES as u32)
            .map(|i| Voice::new(sample_rate, 1000 + i))
            .collect();
        Self {
            sample_rate,
            voices,
            drones,
            settings: Settings::default(),
            clock: 0,
            down: [false; 128],
            latched: [false; 128],
            lfo_phase: 0.0,
            wheel: 0.0,
            wheel_smooth: 0.0,
            chorus: Chorus::default(),
            reverb: Reverb::default(),
            tail: 0,
            scratch: [[0.0; BLOCK]; 2],
        }
        .prepared(sample_rate)
    }

    fn prepared(mut self, sample_rate: f32) -> Self {
        self.set_sample_rate(sample_rate);
        self
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        for v in self.voices.iter_mut().chain(&mut self.drones) {
            v.set_sample_rate(sample_rate);
        }
        self.chorus.prepare(sample_rate as f64, 2);
        self.reverb.prepare(sample_rate as f64, 2);
        // a slow, wide chorus: three voices drifting around 18 ms
        let _ = self.chorus.set_voices(3);
        let _ = self.chorus.set_character(18.0, 0.0);
    }

    pub fn apply(&mut self, settings: &Settings) {
        let unlatched = self.settings.latch && !settings.latch;
        self.settings.clone_from(settings);
        let s = &self.settings;
        // values come from parameters whose ranges sit inside these
        let _ = self.chorus.set(0.23, 5.0, s.chorus.clamp(0.0, 1.0));
        let _ = self.reverb.set(
            s.reverb_decay.clamp(0.1, 15.0),
            s.reverb.clamp(0.0, 1.0),
            7_000.0,
            25.0,
            0.85,
            0.6,
        );
        if unlatched {
            // keys the latch was holding stop, unless they're still down
            for note in 0..128u8 {
                if self.latched[note as usize] && !self.down[note as usize] {
                    release(&mut self.voices, note);
                }
            }
            self.latched = [false; 128];
        }
        self.update_drone();
    }

    /// Starts and releases drone voices so they hold exactly the chord asked for.
    fn update_drone(&mut self) {
        let s = &self.settings;
        let mut wanted = [None; 4];
        if s.drone {
            for (w, i) in wanted.iter_mut().zip(s.drone_chord.intervals()) {
                *w = Some(s.drone_root.saturating_add(*i).min(127));
            }
        }
        for v in &mut self.drones {
            v.gain = s.drone_level;
            if v.is_held() && !wanted.contains(&Some(v.note)) {
                v.release();
            }
        }
        for note in wanted.into_iter().flatten() {
            if !self.drones.iter().any(|v| v.is_held() && v.note == note) {
                self.clock += 1;
                let i = allocate(&self.drones, note);
                self.drones[i].start(note, 0.8, Source::Drone, self.clock);
            }
        }
    }

    /// Silences everything at once.
    pub fn reset(&mut self) {
        for v in self.voices.iter_mut().chain(&mut self.drones) {
            v.kill();
        }
        self.down = [false; 128];
        self.latched = [false; 128];
        self.wheel_smooth = self.wheel;
        self.chorus.reset();
        self.reverb.reset();
        self.tail = 0;
    }

    pub fn note_on(&mut self, note: u8, velocity: f32) {
        let n = note as usize & 127;
        self.down[n] = true;
        if self.settings.latch {
            if self.latched[n] {
                // pressing a latched key again lets it go
                self.latched[n] = false;
                release(&mut self.voices, note);
                return;
            }
            self.latched[n] = true;
        }
        self.clock += 1;
        let i = allocate(&self.voices, note);
        self.voices[i].start(note, velocity, Source::Key, self.clock);
    }

    pub fn note_off(&mut self, note: u8) {
        let n = note as usize & 127;
        self.down[n] = false;
        if !self.latched[n] {
            release(&mut self.voices, note);
        }
    }

    /// Releases every played and latched note. The drone keeps going: it
    /// follows its own switch.
    pub fn all_notes_off(&mut self) {
        for v in &mut self.voices {
            if v.is_held() {
                v.release();
            }
        }
        self.down = [false; 128];
        self.latched = [false; 128];
    }

    /// Whether a note is sounding and not released, from a key, the latch or the drone.
    pub fn is_key_down(&self, note: u8) -> bool {
        self.voices
            .iter()
            .chain(&self.drones)
            .any(|v| v.note == note && v.is_held())
    }

    /// The mod wheel, 0..1: opens the filter by up to three octaves.
    pub fn set_mod_wheel(&mut self, value: f32) {
        self.wheel = value.clamp(0.0, 1.0);
    }

    /// The LFO's position in cycles, 0..1, for the panel.
    pub fn lfo_phase(&self) -> f32 {
        self.lfo_phase
    }

    /// Whether the latch is holding this key.
    pub fn is_latched(&self, note: u8) -> bool {
        self.latched[note as usize & 127]
    }

    fn voices_active(&self) -> bool {
        self.voices.iter().chain(&self.drones).any(Voice::is_active)
    }

    /// Whether anything is still sounding, the reverb tail included.
    pub fn is_active(&self) -> bool {
        self.tail > 0 || self.voices_active()
    }

    pub fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        let mut start = 0;
        while start < left.len() {
            let end = (start + BLOCK).min(left.len());
            self.render_block(&mut left[start..end], &mut right[start..end]);
            start = end;
        }
    }

    fn render_block(&mut self, left: &mut [f32], right: &mut [f32]) {
        let frames = left.len();
        let seconds = frames as f32 / self.sample_rate;
        let s = &self.settings;
        self.lfo_phase = (self.lfo_phase + s.lfo_rate * seconds).fract();
        let lfo = (self.lfo_phase * std::f32::consts::TAU).sin();
        // ~30 ms to follow the wheel, so it never zippers
        self.wheel_smooth += (self.wheel - self.wheel_smooth) * (seconds / 0.03).min(1.0);
        let control = Control {
            sample_rate: self.sample_rate,
            cutoff_octaves: lfo * s.lfo_depth * 2.0 + self.wheel_smooth * 3.0,
            seconds,
        };
        let [sl, sr] = &mut self.scratch;
        let (sl, sr) = (&mut sl[..frames], &mut sr[..frames]);
        sl.fill(0.0);
        sr.fill(0.0);
        for v in self.voices.iter_mut().chain(&mut self.drones) {
            v.render(&self.settings, &control, sl, sr);
        }
        let active = self.voices.iter().chain(&self.drones).any(Voice::is_active);
        if active {
            let decay = self.settings.reverb_decay + 0.5;
            self.tail = (decay * self.sample_rate) as usize;
        } else {
            self.tail = self.tail.saturating_sub(frames);
        }
        let gain = self.settings.volume;
        for i in 0..frames {
            let mut frame = [sl[i], sr[i]];
            self.chorus.process_frame(&mut frame);
            self.reverb.process_frame(&mut frame);
            left[i] = ceiling(frame[0] * gain);
            right[i] = ceiling(frame[1] * gain);
        }
    }
}

/// Leaves the signal alone up to 0.8, then rounds it off so it never passes 1.
#[inline]
fn ceiling(x: f32) -> f32 {
    let a = x.abs();
    if a <= 0.8 {
        x
    } else {
        x.signum() * (0.8 + 0.2 * ((a - 0.8) / 0.2).tanh())
    }
}

fn release(pool: &mut [Voice], note: u8) {
    for v in pool {
        if v.note == note && v.is_held() {
            v.release();
        }
    }
}

/// Picks the voice for a new note: the one already playing it, else a free
/// one, else the quietest released one, else the oldest.
fn allocate(pool: &[Voice], note: u8) -> usize {
    pool.iter()
        .position(|v| v.is_active() && v.note == note)
        .or_else(|| pool.iter().position(|v| !v.is_active()))
        .or_else(|| {
            pool.iter()
                .enumerate()
                .filter(|(_, v)| v.is_releasing())
                .min_by(|a, b| a.1.level().total_cmp(&b.1.level()))
                .map(|(i, _)| i)
        })
        .unwrap_or_else(|| {
            pool.iter()
                .enumerate()
                .min_by_key(|(_, v)| v.started)
                .map_or(0, |(i, _)| i)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(engine: &mut Engine, frames: usize) {
        let mut l = vec![0.0; frames];
        let mut r = vec![0.0; frames];
        engine.render(&mut l, &mut r);
    }

    #[test]
    fn latch_holds_keys_until_pressed_again() {
        let mut e = Engine::new(48_000.0);
        let mut s = Settings {
            latch: true,
            ..Settings::default()
        };
        e.apply(&s);
        e.note_on(60, 0.8);
        e.note_off(60);
        run(&mut e, 256);
        assert!(e.is_key_down(60));
        e.note_on(60, 0.8);
        e.note_off(60);
        assert!(!e.is_key_down(60));

        // turning the latch off lets go of everything it held
        e.note_on(64, 0.8);
        e.note_off(64);
        assert!(e.is_key_down(64));
        s.latch = false;
        e.apply(&s);
        assert!(!e.is_key_down(64));
    }

    #[test]
    fn the_drone_holds_its_chord_and_follows_changes() {
        let mut e = Engine::new(48_000.0);
        let mut s = Settings {
            drone: true,
            drone_root: 38,
            drone_chord: DroneChord::Fifth,
            ..Settings::default()
        };
        e.apply(&s);
        assert!(e.is_key_down(38) && e.is_key_down(45));
        s.drone_chord = DroneChord::Minor;
        e.apply(&s);
        e.apply(&s); // applying twice changes nothing
        let held = (0..128).filter(|n| e.is_key_down(*n)).collect::<Vec<_>>();
        assert_eq!(held, vec![38, 41, 45, 50]);
        s.drone = false;
        e.apply(&s);
        assert!((0..128).all(|n| !e.is_key_down(n)));
    }
}
