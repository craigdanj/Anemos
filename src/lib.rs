//! Anemos: a drone and pad synthesizer.
//!
//! The same code runs as a desktop app (`src/main.rs`) and as a CLAP, VST3,
//! LV2 and AU plugin; Ichos provides the formats, audio and MIDI.

pub mod dsp;
pub mod icon;
pub mod params;
pub mod status;
pub mod ui;

use dsp::{Engine, Settings};
use ichos::dsp::AdsrSettings;
use ichos::prelude::*;
use ichos::{EventReceiver, EventSender, event_queue};
use params::SynthParams;
use status::Status;
use std::sync::Mutex;

/// The mod wheel opens the filter.
const CC_MOD_WHEEL: u8 = 1;
const CC_ALL_SOUND_OFF: u8 = 120;
const CC_ALL_NOTES_OFF: u8 = 123;

/// Presets that ship with the synth, embedded at compile time.
const FACTORY_PRESETS: [&str; 20] = [
    include_str!("../presets/warm-strings.ichospreset"),
    include_str!("../presets/hollow-organ-drone.ichospreset"),
    include_str!("../presets/glass-shimmer.ichospreset"),
    include_str!("../presets/vowel-choir.ichospreset"),
    include_str!("../presets/breath-of-wind.ichospreset"),
    include_str!("../presets/deep-abyss.ichospreset"),
    include_str!("../presets/tanpura-fifth.ichospreset"),
    include_str!("../presets/latched-cathedral.ichospreset"),
    include_str!("../presets/sunrise-major.ichospreset"),
    include_str!("../presets/nebula.ichospreset"),
    include_str!("../presets/analog-brass-pad.ichospreset"),
    include_str!("../presets/soft-felt-keys.ichospreset"),
    include_str!("../presets/frozen-lake.ichospreset"),
    include_str!("../presets/monk-chant.ichospreset"),
    include_str!("../presets/angel-voices.ichospreset"),
    include_str!("../presets/desert-wind.ichospreset"),
    include_str!("../presets/organ-of-fifths.ichospreset"),
    include_str!("../presets/submarine.ichospreset"),
    include_str!("../presets/glass-harmonica.ichospreset"),
    include_str!("../presets/endless-latch.ichospreset"),
];

/// The factory presets, parsed.
pub fn factory_presets() -> Vec<ichos::Preset> {
    FACTORY_PRESETS
        .iter()
        .map(|text| ichos::Preset::parse(text).expect("factory presets are valid"))
        .collect()
}

#[derive(Debug)]
pub struct Anemos {
    params: Arc<SynthParams>,
    engine: Engine,
    /// Notes from the on-screen keyboard. The GUI end is shared because hosts
    /// may close and reopen the editor; only the GUI thread locks it.
    keyboard_tx: Arc<Mutex<EventSender>>,
    keyboard_rx: EventReceiver,
    /// Levels, the scope, the LFO and held notes for the panel.
    status: Arc<Status>,
}

impl Default for Anemos {
    fn default() -> Self {
        let (tx, rx) = event_queue(512);
        Self {
            params: Arc::new(SynthParams::default()),
            engine: Engine::new(48_000.0),
            keyboard_tx: Arc::new(Mutex::new(tx)),
            keyboard_rx: rx,
            status: Arc::new(Status::default()),
        }
    }
}

impl Anemos {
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

impl Plugin for Anemos {
    const INFO: PluginInfo = PluginInfo {
        name: "Anemos",
        vendor: "Anemos",
        id: "audio.anemos.synth",
        version: env!("CARGO_PKG_VERSION"),
        ..PluginInfo::instrument()
    };
    type Params = SynthParams;

    fn params(&self) -> Arc<SynthParams> {
        self.params.clone()
    }

    fn factory_presets() -> Vec<ichos::Preset> {
        factory_presets()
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
        while let Some(kind) = self.keyboard_rx.try_recv() {
            self.handle(&kind);
        }
        let s = self.settings();
        self.engine.apply(&s);

        let frames = buffer.frames();
        let mut channels = buffer.channels_mut();
        let (Some(left), Some(right)) = (channels.next(), channels.next()) else {
            return ProcessStatus::Error("Anemos needs a stereo output");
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
        self.status.record(left, right);
        self.status.set_lfo(self.engine.lfo_phase());
        let engine = &self.engine;
        self.status
            .set_notes(|n| engine.is_key_down(n), |n| engine.is_latched(n));
        if self.engine.is_active() {
            ProcessStatus::Normal
        } else {
            ProcessStatus::Sleep
        }
    }

    fn editor(&mut self) -> Option<Box<dyn Editor>> {
        let library = ichos::PresetLibrary::new(&Self::INFO, Self::factory_presets());
        Some(ui::editor(ui::Panel::new(
            self.params.clone(),
            self.status.clone(),
            self.keyboard_tx.clone(),
            library,
        )))
    }
}

ichos::clap::export_clap!(Anemos);
ichos::vst3::export_vst3!(Anemos);
ichos::lv2::export_lv2!(Anemos);
