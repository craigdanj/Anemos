//! Every automatable control of the synth.

use crate::dsp::DroneChord;
use crate::dsp::osc::Character;
use ichos::prelude::*;

impl ParamEnum for Character {
    const NAMES: &'static [&'static str] = &["Warm", "Hollow", "Glass", "Choir", "Air", "Dark"];
    fn from_index(index: usize) -> Self {
        Character::ALL[index.min(Character::ALL.len() - 1)]
    }
    fn index(self) -> usize {
        self as usize
    }
}

impl ParamEnum for DroneChord {
    const NAMES: &'static [&'static str] =
        &["Root", "Fifth", "Octave", "Open", "Sus", "Minor", "Major"];
    fn from_index(index: usize) -> Self {
        DroneChord::ALL[index.min(DroneChord::ALL.len() - 1)]
    }
    fn index(self) -> usize {
        self as usize
    }
}

/// Note names for the drone root.
pub fn note_name(note: i32) -> String {
    const NAMES: [&str; 12] = [
        "C", "C♯", "D", "D♯", "E", "F", "F♯", "G", "G♯", "A", "A♯", "B",
    ];
    format!(
        "{}{}",
        NAMES[note.rem_euclid(12) as usize],
        note.div_euclid(12) - 1
    )
}

#[derive(Debug, Params)]
pub struct SynthParams {
    pub character: EnumParam<Character>,
    pub colour: FloatParam,
    pub unison: IntParam,
    pub detune: FloatParam,
    pub spread: FloatParam,
    pub sub: FloatParam,
    pub noise: FloatParam,

    pub cutoff: FloatParam,
    pub resonance: FloatParam,
    pub env_amount: FloatParam,

    pub attack: FloatParam,
    pub decay: FloatParam,
    pub sustain: FloatParam,
    pub release: FloatParam,

    pub lfo_rate: FloatParam,
    pub lfo_depth: FloatParam,
    pub drift: FloatParam,

    pub latch: BoolParam,
    pub drone: BoolParam,
    pub drone_root: IntParam,
    pub drone_chord: EnumParam<DroneChord>,
    pub drone_level: FloatParam,

    pub chorus: FloatParam,
    pub reverb: FloatParam,
    pub reverb_decay: FloatParam,

    pub volume: FloatParam,
}

pub(crate) fn percent(id: &'static str, name: &'static str, default: f32) -> FloatParam {
    FloatParam::new(id, name, default, FloatRange::Linear { min: 0.0, max: 1.0 })
}

pub(crate) fn seconds(
    id: &'static str,
    name: &'static str,
    default: f32,
    min: f32,
    max: f32,
    centre: f32,
) -> FloatParam {
    FloatParam::new(
        id,
        name,
        default,
        FloatRange::skewed_around(min, max, centre),
    )
    .with_unit(" s")
    .with_decimals(2)
}

impl Default for SynthParams {
    fn default() -> Self {
        Self {
            character: EnumParam::new("character", "Character", Character::Warm),
            colour: percent("colour", "Colour", 0.5),
            unison: IntParam::new("unison", "Unison Voices", 5, 1..=7),
            detune: percent("detune", "Detune", 0.4),
            spread: percent("spread", "Stereo Spread", 0.7),
            sub: percent("sub", "Sub Octave", 0.0),
            noise: percent("noise", "Breath Noise", 0.0),

            cutoff: FloatParam::new(
                "cutoff",
                "Cutoff",
                2_000.0,
                FloatRange::skewed_around(40.0, 18_000.0, 1_500.0),
            )
            .with_unit(" Hz")
            .with_decimals(0),
            resonance: percent("resonance", "Resonance", 0.1),
            env_amount: FloatParam::new(
                "env_amount",
                "Filter Envelope",
                0.2,
                FloatRange::Linear {
                    min: -1.0,
                    max: 1.0,
                },
            ),

            attack: seconds("attack", "Attack", 1.5, 0.005, 20.0, 1.5),
            decay: seconds("decay", "Decay", 2.0, 0.01, 20.0, 2.0),
            sustain: percent("sustain", "Sustain", 0.8),
            release: seconds("release", "Release", 3.0, 0.01, 30.0, 3.0),

            lfo_rate: FloatParam::new(
                "lfo_rate",
                "LFO Rate",
                0.15,
                FloatRange::skewed_around(0.01, 8.0, 0.4),
            )
            .with_unit(" Hz")
            .with_decimals(2),
            lfo_depth: percent("lfo_depth", "LFO Depth", 0.2),
            drift: percent("drift", "Drift", 0.3),

            latch: BoolParam::new("latch", "Latch", false),
            drone: BoolParam::new("drone", "Drone", false),
            drone_root: IntParam::new("drone_root", "Drone Root", 36, 24..=60),
            drone_chord: EnumParam::new("drone_chord", "Drone Chord", DroneChord::Open),
            drone_level: percent("drone_level", "Drone Level", 0.7),

            chorus: percent("chorus", "Chorus", 0.3),
            reverb: percent("reverb", "Reverb", 0.35),
            reverb_decay: seconds("reverb_decay", "Reverb Decay", 6.0, 0.5, 15.0, 4.0),

            volume: FloatParam::new(
                "volume",
                "Volume",
                -6.0,
                FloatRange::Linear {
                    min: -40.0,
                    max: 6.0,
                },
            )
            .with_unit(" dB")
            .with_decimals(1),
        }
    }
}
