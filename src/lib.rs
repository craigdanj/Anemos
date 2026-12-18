//! Nephele: a drone and pad synthesizer.
//!
//! The same code runs as a desktop app (`src/main.rs`) and as a CLAP, VST3,
//! LV2 and AU plugin; Ichos provides the formats, audio and MIDI.

pub mod dsp;
pub mod params;

use dsp::{Engine, Settings};
use ichos::dsp::AdsrSettings;
use ichos::prelude::*;
use params::SynthParams;

/// The mod wheel opens the filter.
const CC_MOD_WHEEL: u8 = 1;
const CC_ALL_SOUND_OFF: u8 = 120;
const CC_ALL_NOTES_OFF: u8 = 123;

#[derive(Debug)]
pub struct Nephele {
    params: Arc<SynthParams>,
    engine: Engine,
}

impl Default for Nephele {
    fn default() -> Self {
        Self {
            params: Arc::new(SynthParams::default()),
            engine: Engine::new(48_000.0),
        }
    }
}

impl Nephele {
    fn settings(&self) -> Settings {
        let p = &*self.params;
        Settings {
            character: p.character.value(),
            colour: p.colour.value(),
            unison: p.unison.value().clamp(1, 7) as usize,
            detune: p.detune.value(),
            spread: p.spread.value(),
            sub: p.sub.value(),
            noise: p.noise.value(),
            cutoff: p.cutoff.value(),
            resonance: p.resonance.value(),
            env_amount: p.env_amount.value(),
            adsr: AdsrSettings {
                attack: p.attack.value(),
                decay: p.decay.value(),
                sustain: p.sustain.value(),
                release: p.release.value(),
            },
            lfo_rate: p.lfo_rate.value(),
            lfo_depth: p.lfo_depth.value(),
            drift: p.drift.value(),
            latch: p.latch.value(),
            drone: p.drone.value(),
            drone_root: p.drone_root.value().clamp(0, 127) as u8,
            drone_chord: p.drone_chord.value(),
            drone_level: p.drone_level.value(),
            chorus: p.chorus.value(),
            reverb: p.reverb.value(),
            reverb_decay: p.reverb_decay.value(),
            volume: ichos::dsp::db_to_gain(p.volume.value()),
        }
    }

    fn handle(&mut self, kind: &EventKind) {
        match *kind {
            EventKind::NoteOn { key, velocity, .. } if velocity > 0.0 => {
                self.engine.note_on(key, velocity)
            }
            EventKind::NoteOn { key, .. } | EventKind::NoteOff { key, .. } => {
                self.engine.note_off(key)
            }
            EventKind::ControlChange { cc, value, .. } => match cc {
                CC_MOD_WHEEL => self.engine.set_mod_wheel(value),
                CC_ALL_SOUND_OFF => self.engine.reset(),
                CC_ALL_NOTES_OFF => self.engine.all_notes_off(),
                _ => {}
            },
            _ => {}
        }
    }
}

impl Plugin for Nephele {
    const INFO: PluginInfo = PluginInfo {
        name: "Nephele",
        vendor: "Nephele",
        id: "audio.nephele.synth",
        version: env!("CARGO_PKG_VERSION"),
        ..PluginInfo::instrument()
    };
    type Params = SynthParams;

    fn params(&self) -> Arc<SynthParams> {
        self.params.clone()
    }

    fn prepare(&mut self, config: &ProcessConfig) -> bool {
        self.engine.set_sample_rate(config.sample_rate as f32);
        true
    }

    fn reset(&mut self) {
        let s = self.settings();
        self.engine.apply(&s);
        self.engine.reset();
    }

    fn process(
        &mut self,
        buffer: &mut Buffer<'_, '_>,
        context: &mut ProcessContext<'_>,
    ) -> ProcessStatus {
        let s = self.settings();
        self.engine.apply(&s);

        let frames = buffer.frames();
        let mut channels = buffer.channels_mut();
        let (Some(left), Some(right)) = (channels.next(), channels.next()) else {
            return ProcessStatus::Error("Nephele needs a stereo output");
        };
        let (left, right) = (&mut left[..frames], &mut right[..frames]);
        // render up to each event, then apply it: sample-accurate notes
        let mut start = 0;
        for event in context.events {
            let at = (event.time as usize).min(frames);
            if at > start {
                self.engine
                    .render(&mut left[start..at], &mut right[start..at]);
                start = at;
            }
            self.handle(&event.kind);
        }
        if start < frames {
            self.engine.render(&mut left[start..], &mut right[start..]);
        }
        if self.engine.is_active() {
            ProcessStatus::Normal
        } else {
            ProcessStatus::Sleep
        }
    }
}

ichos::clap::export_clap!(Nephele);
ichos::vst3::export_vst3!(Nephele);
ichos::lv2::export_lv2!(Nephele);
