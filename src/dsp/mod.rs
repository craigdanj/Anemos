//! The synth engine: the latch, the drone, motion and effects around two
//! pools of voices. Ichos's [`Voices`] does the note handling: allocation and
//! stealing, pitch bend, the sustain and sostenuto pedals, and reporting note
//! ends to the host. Everything here runs on the audio thread and never
//! allocates after [`Engine::new`].

pub mod osc;
pub mod voice;

use ichos::dsp::{AdsrSettings, Chorus, Reverb};
use ichos::voices::{Stealing, VoiceConfig, Voices};
use ichos::{EventKind, EventOutput};
use osc::Character;
use voice::Voice;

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
    /// Played notes, and the drone's own voices: it feeds them its chord as
    /// note events, so bend and pedals never touch it.
    keys: Voices<Voice>,
    drones: Voices<Voice>,
    settings: Settings,
    /// Keys physically down, and keys the latch is holding.
    down: [bool; 128],
    latched: [bool; 128],
    /// Notes the drone is holding.
    drone_notes: [bool; 128],
    /// Notes sounding and not released, from keys, pedals, latch or drone.
    held: [bool; 128],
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
        let pool = |polyphony: usize, seed: u32| {
            let config = VoiceConfig {
                polyphony,
                // released voices are always taken first, then the oldest:
                // with slow attacks the quietest is the note just played
                stealing: Stealing::Oldest,
                ..VoiceConfig::default()
            };
            Voices::new(config, sample_rate as f64, |i| {
                Voice::new(sample_rate, seed + i as u32)
            })
        };
        Self {
            sample_rate,
            keys: pool(KEY_VOICES, 1),
            drones: pool(DRONE_VOICES, 1000),
            settings: Settings::default(),
            down: [false; 128],
            latched: [false; 128],
            drone_notes: [false; 128],
            held: [false; 128],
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
        for pool in [&mut self.keys, &mut self.drones] {
            pool.set_sample_rate(sample_rate as f64);
            pool.voices_mut().for_each(|v| v.set_sample_rate(sample_rate));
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
            for key in 0..128u8 {
                if self.latched[key as usize] && !self.down[key as usize] {
                    self.keys.handle(&note_off(key));
                }
            }
            self.latched = [false; 128];
        }
        self.update_drone();
        self.refresh_held();
    }

    /// Starts and releases drone voices so they hold exactly the chord asked for.
    fn update_drone(&mut self) {
        let s = &self.settings;
        let mut wanted = [false; 128];
        if s.drone {
            for i in s.drone_chord.intervals() {
                wanted[s.drone_root.saturating_add(*i).min(127) as usize] = true;
            }
        }
        let level = s.drone_level;
        self.drones.voices_mut().for_each(|v| v.gain = level);
        for key in 0..128u8 {
            let k = key as usize;
            if self.drone_notes[k] != wanted[k] {
                self.drone_notes[k] = wanted[k];
                self.drones.handle(&if wanted[k] {
                    note_on(key, 0.8)
                } else {
                    note_off(key)
                });
            }
        }
    }

    /// Silences everything at once.
    pub fn reset(&mut self) {
        self.keys.reset();
        self.drones.reset();
        self.down = [false; 128];
        self.latched = [false; 128];
        // the drone starts again at the next `apply`, if it's on
        self.drone_notes = [false; 128];
        self.held = [false; 128];
        self.wheel_smooth = self.wheel;
        self.chorus.reset();
        self.reverb.reset();
        self.tail = 0;
    }

    /// Handles a note, controller, bend or expression event.
    pub fn handle(&mut self, event: &EventKind) {
        match *event {
            EventKind::NoteOn { key, velocity, .. } if velocity > 0.0 => {
                let k = key as usize & 127;
                self.down[k] = true;
                if self.settings.latch {
                    if self.latched[k] {
                        // pressing a latched key again lets it go
                        self.latched[k] = false;
                        self.keys.handle(&release_of(event));
                        self.refresh_held();
                        return;
                    }
                    self.latched[k] = true;
                }
                self.keys.handle(event);
            }
            EventKind::NoteOn { key, .. } | EventKind::NoteOff { key, .. } => {
                let k = key as usize & 127;
                self.down[k] = false;
                if !self.latched[k] {
                    self.keys.handle(&release_of(event));
                }
            }
            EventKind::ControlChange { cc: CC_MOD_WHEEL, value, .. } => {
                self.wheel = value.clamp(0.0, 1.0);
            }
            EventKind::ControlChange { cc: CC_ALL_SOUND_OFF, .. } => self.reset(),
            EventKind::ControlChange { cc: CC_ALL_NOTES_OFF, .. } => self.all_notes_off(),
            // pitch bend, pedals, pressure, note expressions, host modulation
            _ => {
                self.keys.handle(event);
            }
        }
        self.refresh_held();
    }

    /// Plays a key on MIDI channel 1.
    pub fn note_on(&mut self, key: u8, velocity: f32) {
        self.handle(&note_on(key, velocity));
    }

    /// Releases a key on MIDI channel 1.
    pub fn note_off(&mut self, key: u8) {
        self.handle(&note_off(key));
    }

    /// Releases every played and latched note on every channel. The drone
    /// keeps going: it follows its own switch.
    pub fn all_notes_off(&mut self) {
        for channel in 0..16 {
            self.keys.handle(&EventKind::ControlChange {
                channel,
                cc: CC_ALL_NOTES_OFF,
                value: 0.0,
            });
        }
        self.down = [false; 128];
        self.latched = [false; 128];
        self.refresh_held();
    }

    /// Notes that ended since the last call, for the host.
    pub fn take_note_ends(&mut self, out: &mut EventOutput, time: u32) {
        self.keys.take_note_ends(out, time);
    }

    fn refresh_held(&mut self) {
        self.held = [false; 128];
        for v in self.keys.voices_mut().chain(self.drones.voices_mut()) {
            if v.is_held() {
                self.held[v.note as usize & 127] = true;
            }
        }
    }

    /// Whether a note is sounding and not released, from a key, a pedal, the
    /// latch or the drone.
    pub fn is_key_down(&self, note: u8) -> bool {
        self.held[note as usize & 127]
    }

    /// The LFO's position in cycles, 0..1, for the panel.
    pub fn lfo_phase(&self) -> f32 {
        self.lfo_phase
    }

    /// Whether the latch is holding this key.
    pub fn is_latched(&self, note: u8) -> bool {
        self.latched[note as usize & 127]
    }

    /// Whether anything is still sounding, the reverb tail included.
    pub fn is_active(&self) -> bool {
        self.tail > 0 || self.keys.is_active() || self.drones.is_active()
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
        for pool in [&mut self.keys, &mut self.drones] {
            for (v, note) in pool.active_mut() {
                v.pitch = note.pitch();
                v.render(&self.settings, &control, sl, sr);
            }
            // moves glides on and frees voices that have gone quiet
            pool.advance(frames as u32);
        }
        let active = self.keys.is_active() || self.drones.is_active();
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
        self.refresh_held();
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

/// The mod wheel opens the filter by up to three octaves.
pub const CC_MOD_WHEEL: u8 = 1;
pub const CC_ALL_SOUND_OFF: u8 = 120;
pub const CC_ALL_NOTES_OFF: u8 = 123;

fn note_on(key: u8, velocity: f32) -> EventKind {
    EventKind::NoteOn {
        channel: 0,
        key,
        velocity,
        note_id: -1,
    }
}

fn note_off(key: u8) -> EventKind {
    EventKind::NoteOff {
        channel: 0,
        key,
        velocity: 0.0,
        note_id: -1,
    }
}

/// The note-off that ends the note `event` starts or stops: same channel,
/// key and note ID. A note-on with velocity 0 is a note-off.
fn release_of(event: &EventKind) -> EventKind {
    match *event {
        EventKind::NoteOn {
            channel,
            key,
            note_id,
            ..
        } => EventKind::NoteOff {
            channel,
            key,
            velocity: 0.0,
            note_id,
        },
        other => other,
    }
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

    #[test]
    fn the_sustain_pedal_holds_released_keys() {
        let mut e = Engine::new(48_000.0);
        e.apply(&Settings::default());
        let pedal = |value| EventKind::ControlChange {
            channel: 0,
            cc: 64,
            value,
        };
        e.note_on(60, 0.8);
        e.handle(&pedal(1.0));
        e.note_off(60);
        run(&mut e, 256);
        assert!(e.is_key_down(60));
        e.handle(&pedal(0.0));
        assert!(!e.is_key_down(60));
    }

    #[test]
    fn pitch_bend_moves_played_notes_but_not_the_drone() {
        let mut e = Engine::new(48_000.0);
        e.apply(&Settings {
            drone: true,
            drone_root: 36,
            drone_chord: DroneChord::Root,
            ..Settings::default()
        });
        e.note_on(60, 0.8);
        // full bend up: the default range is two semitones
        e.handle(&EventKind::PitchBend {
            channel: 0,
            value: 1.0,
        });
        run(&mut e, 64);
        let keys: Vec<f32> = e.keys.active_mut().map(|(v, _)| v.pitch).collect();
        let drones: Vec<f32> = e.drones.active_mut().map(|(v, _)| v.pitch).collect();
        assert_eq!(keys, vec![62.0]);
        assert_eq!(drones, vec![36.0]);
    }

    #[test]
    fn a_new_note_steals_the_oldest_held_voice_not_the_newest() {
        let mut e = Engine::new(48_000.0);
        e.apply(&Settings::default()); // a 1.5 s attack: newer notes are quieter
        for i in 0..KEY_VOICES as u8 {
            e.note_on(40 + i, 0.8);
            run(&mut e, 480);
        }
        e.note_on(80, 0.8);
        assert!(!e.is_key_down(40), "the oldest note makes way");
        assert!(e.is_key_down(40 + KEY_VOICES as u8 - 1), "the newest note keeps playing");
        assert!(e.is_key_down(80));
    }
}
