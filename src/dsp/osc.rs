//! The oscillator behind every unison voice, and the six characters it can
//! take. Each character's *colour* control changes the one thing that
//! matters most for it (brightness, pulse width, partials, vowel…).

use ichos::dsp::edge_correction;
use std::f32::consts::{FRAC_PI_2, TAU};

/// The kind of sound a pad is built from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Character {
    /// Saw blended with triangle: the classic analogue string pad.
    #[default]
    Warm,
    /// Pulse wave whose width narrows with colour: reedy and hollow.
    Hollow,
    /// A stack of sine partials: glassy, bell-like, pure.
    Glass,
    /// Saw through three vowel formants: a wordless choir.
    Choir,
    /// Noise tuned by resonant bands at the pitch: wind and breath.
    Air,
    /// A folded triangle: low, dark and growling as colour rises.
    Dark,
}

impl Character {
    pub const ALL: [Character; 6] = [
        Character::Warm,
        Character::Hollow,
        Character::Glass,
        Character::Choir,
        Character::Air,
        Character::Dark,
    ];

    /// What the colour control does for this character.
    pub fn colour_name(self) -> &'static str {
        match self {
            Character::Warm => "BRIGHT",
            Character::Hollow => "WIDTH",
            Character::Glass => "SHIMMER",
            Character::Choir => "VOWEL",
            Character::Air => "FOCUS",
            Character::Dark => "FOLD",
        }
    }
}

/// A band-limited oscillator phase: `0.0..1.0`, one increment per sample.
#[derive(Debug, Clone, Copy, Default)]
pub struct Phasor {
    phase: f32,
    inc: f32,
}

#[inline]
fn saw(t: f32, dt: f32) -> f32 {
    2.0 * t - 1.0 + edge_correction(t, dt, -2.0, 0.0)
}

#[inline]
fn tri(t: f32, dt: f32) -> f32 {
    1.0 - 4.0 * (t - 0.5).abs()
        + edge_correction(t, dt, 0.0, 8.0 * dt)
        + edge_correction((t + 0.5).fract(), dt, 0.0, -8.0 * dt)
}

impl Phasor {
    #[inline]
    pub fn set_frequency(&mut self, hz: f32, sample_rate: f32) {
        self.inc = (hz / sample_rate).clamp(0.0, 0.49);
    }

    pub fn reset(&mut self, phase: f32) {
        self.phase = phase.rem_euclid(1.0);
    }

    #[inline]
    pub fn advance(&mut self) {
        self.phase += self.inc;
        if self.phase >= 1.0 {
            self.phase -= 1.0;
        }
    }

    /// A plain sine at the current phase.
    #[inline]
    pub fn sine(&self) -> f32 {
        (self.phase * TAU).sin()
    }

    /// The character's waveform at the current phase, roughly `-1..=1`.
    #[inline]
    pub fn shape(&self, character: Character, colour: f32) -> f32 {
        let (t, dt) = (self.phase, self.inc);
        match character {
            Character::Warm => {
                let tr = tri(t, dt);
                tr + (saw(t, dt) - tr) * colour
            }
            Character::Hollow => {
                let width = 0.5 - 0.44 * colour;
                0.5 * (saw(t, dt) - saw((t + width).fract(), dt))
            }
            Character::Glass => glass(t, dt, colour),
            Character::Choir => saw(t, dt),
            // Air's tone comes from tuned noise; the oscillator only adds a
            // faint sine core so the pitch stays clear.
            Character::Air => 0.35 * (t * TAU).sin(),
            Character::Dark => (tri(t, dt) * (1.0 + 2.5 * colour) * FRAC_PI_2).sin(),
        }
    }
}

/// Harmonics 1–5 from one sin/cos pair by angle addition. Colour brings in
/// the upper partials; any partial above ~0.45 of the sample rate is left
/// out so nothing aliases.
#[inline]
fn glass(t: f32, dt: f32, colour: f32) -> f32 {
    let (s1, c1) = (t * TAU).sin_cos();
    let (s2, c2) = (2.0 * s1 * c1, c1 * c1 - s1 * s1);
    let s3 = s2 * c1 + c2 * s1;
    let s4 = 2.0 * s2 * c2;
    let s5 = s4 * c1 + (c2 * c2 - s2 * s2) * s1;
    let c = colour;
    let partials = [
        (1.0, s1),
        (0.55 * c, s2),
        (0.25 * c, s3),
        (0.45 * c * c, s4),
        (0.2 * c * c, s5),
    ];
    let mut out = 0.0;
    for (k, (amp, s)) in partials.into_iter().enumerate() {
        if (k + 1) as f32 * dt < 0.45 {
            out += amp * s;
        }
    }
    out / (1.0 + 0.9 * c)
}

/// Formant centre frequencies (Hz) for A, E, I, O, U; colour morphs through them.
const VOWELS: [[f32; 3]; 5] = [
    [800.0, 1150.0, 2900.0],
    [400.0, 1700.0, 2600.0],
    [300.0, 2300.0, 3000.0],
    [450.0, 800.0, 2830.0],
    [325.0, 700.0, 2530.0],
];

/// The three formant frequencies at `colour` in `0..=1` (A → E → I → O → U).
pub fn formants(colour: f32) -> [f32; 3] {
    let x = colour.clamp(0.0, 1.0) * (VOWELS.len() - 1) as f32;
    let i = (x as usize).min(VOWELS.len() - 2);
    let f = x - i as f32;
    [0, 1, 2].map(|k| VOWELS[i][k] + (VOWELS[i + 1][k] - VOWELS[i][k]) * f)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_character_stays_in_range() {
        for ch in Character::ALL {
            for colour in [0.0, 0.5, 1.0] {
                let mut p = Phasor::default();
                p.set_frequency(220.0, 48_000.0);
                for _ in 0..48_000 {
                    let x = p.shape(ch, colour);
                    assert!(x.is_finite() && x.abs() < 1.6, "{ch:?} {colour}: {x}");
                    p.advance();
                }
            }
        }
    }

    #[test]
    fn formants_morph_between_vowels() {
        assert_eq!(formants(0.0), VOWELS[0]);
        assert_eq!(formants(1.0), VOWELS[4]);
    }
}
