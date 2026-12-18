//! The synth engine: voices and allocation. Everything here runs on the
//! audio thread and never allocates after `set_sample_rate`.

pub mod osc;
pub mod voice;

use ichos::dsp::AdsrSettings;
use osc::Character;
use voice::{Source, Voice};

/// Voices for played notes. Pads overlap a lot on long releases.
pub const KEY_VOICES: usize = 16;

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
}

/// Samples per control block: modulation is updated this often.
const BLOCK: usize = 32;

#[derive(Debug)]
pub struct Engine {
    sample_rate: f32,
    voices: Vec<Voice>,
    settings: Settings,
    clock: u64,
    scratch: [[f32; BLOCK]; 2],
}

impl Engine {
    pub fn new(sample_rate: f32) -> Self {
        let voices = (0..KEY_VOICES as u32)
            .map(|i| Voice::new(sample_rate, i + 1))
            .collect();
        Self {
            sample_rate,
            voices,
            settings: Settings::default(),
            clock: 0,
            scratch: [[0.0; BLOCK]; 2],
        }
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        for v in &mut self.voices {
            v.set_sample_rate(sample_rate);
        }
    }

    pub fn apply(&mut self, settings: &Settings) {
        self.settings.clone_from(settings);
    }

    /// Silences everything at once.
    pub fn reset(&mut self) {
        for v in &mut self.voices {
            v.kill();
        }
    }

    pub fn note_on(&mut self, note: u8, velocity: f32) {
        self.clock += 1;
        let now = self.clock;
        // the same key again retriggers its own voice
        let i = self
            .voices
            .iter()
            .position(|v| v.is_active() && v.note == note && v.source == Source::Key)
            .or_else(|| self.voices.iter().position(|v| !v.is_active()))
            // steal: the quietest released voice, else the oldest held one
            .or_else(|| {
                self.voices
                    .iter()
                    .enumerate()
                    .filter(|(_, v)| v.is_releasing())
                    .min_by(|a, b| a.1.level().total_cmp(&b.1.level()))
                    .map(|(i, _)| i)
            })
            .unwrap_or_else(|| {
                self.voices
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, v)| v.started)
                    .map_or(0, |(i, _)| i)
            });
        self.voices[i].start(note, velocity, Source::Key, now);
    }

    pub fn note_off(&mut self, note: u8) {
        for v in &mut self.voices {
            if v.note == note && v.source == Source::Key && v.is_held() {
                v.release();
            }
        }
    }

    pub fn all_notes_off(&mut self) {
        for v in &mut self.voices {
            if v.is_held() {
                v.release();
            }
        }
    }

    /// Whether a played key is sounding (not released).
    pub fn is_key_down(&self, note: u8) -> bool {
        self.voices.iter().any(|v| v.note == note && v.is_held())
    }

    pub fn is_active(&self) -> bool {
        self.voices.iter().any(Voice::is_active)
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
        let control = Control {
            sample_rate: self.sample_rate,
            cutoff_octaves: 0.0,
        };
        let [sl, sr] = &mut self.scratch;
        let (sl, sr) = (&mut sl[..frames], &mut sr[..frames]);
        sl.fill(0.0);
        sr.fill(0.0);
        for v in &mut self.voices {
            v.render(&self.settings, &control, sl, sr);
        }
        let gain = self.settings.volume;
        for i in 0..frames {
            left[i] = sl[i] * gain;
            right[i] = sr[i] * gain;
        }
    }
}
