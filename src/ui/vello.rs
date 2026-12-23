//! The synth's front panel drawn with Vello: GPU vector graphics in the
//! Ichos sci-fi skin. The crug panel in [`super`] opens instead where Vello
//! can't run.

use crate::params::{SynthParams, note_name};
use crate::status::Status;
use ichos::gui::egui::{self, Key};
use ichos::gui::{PresetBar, undo_buttons};
use ichos::params::{Param, ParamEnum};
use ichos::prelude::*;
use ichos::vello::{
    Adsr, Align2, Chassis, Choice, Color32, EnvelopeEditor, Keyboard, Knob, LfoDisplay, LfoShape,
    Meter, Module, NoteEvent, PillButton, Pos2, Rect, Scope, Segmented, Switch, Theme, Ui, Vec2,
    VelloEditor, Wheel, WindowIcon, layout,
};
use ichos::{EventSender, PresetLibrary};
use std::sync::Mutex;

/// Window size (logical pixels).
pub const SIZE: (u32, u32) = super::SIZE;

/// The smallest the window can be scaled to, as a fraction of [`SIZE`].
const MIN_SCALE: f32 = 0.75;

/// Accents: the skin's cyan for the source, teal for motion, cobalt for the
/// filter and space, violet for the drone.
const CYAN: Color32 = Color32::from_rgb(0x00, 0xE5, 0xFF);
const TEAL: Color32 = Color32::from_rgb(0x00, 0xFF, 0xCC);
const COBALT: Color32 = Color32::from_rgb(0x00, 0xA6, 0xFF);
const VIOLET: Color32 = Color32::from_rgb(0x8A, 0x7D, 0xFF);

/// Lowest and highest key on the panel's 61-note keyboard.
const LOW_KEY: u8 = 36;
const HIGH_KEY: u8 = 96;

/// The computer keys that play notes, a semitone apart from C.
const PLAY_KEYS: [Key; 17] = [
    Key::A,
    Key::W,
    Key::S,
    Key::E,
    Key::D,
    Key::F,
    Key::T,
    Key::G,
    Key::Y,
    Key::H,
    Key::U,
    Key::J,
    Key::K,
    Key::O,
    Key::L,
    Key::P,
    Key::Semicolon,
];

/// The theme the panel is drawn in.
pub fn theme() -> Theme {
    Theme::scifi()
}

/// Everything the panel keeps between frames.
pub struct Panel {
    params: Arc<SynthParams>,
    status: Arc<Status>,
    tx: Arc<Mutex<EventSender>>,
    presets: PresetBar,
    /// Notes sounding from anywhere (MIDI, mouse, computer keys, latch, drone).
    held: Vec<u8>,
    latched: Vec<u8>,
    scope: Vec<f32>,
    /// Computer keys down, with the note each started.
    typing: Vec<(Key, u8)>,
    octave: i32,
    wheel: f32,
    meter: (f32, f32),
    /// The envelope graph is being dragged: its edits are one gesture.
    env_drag: bool,
}

impl std::fmt::Debug for Panel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Panel").finish_non_exhaustive()
    }
}

impl Panel {
    pub fn new(
        params: Arc<SynthParams>,
        status: Arc<Status>,
        tx: Arc<Mutex<EventSender>>,
        library: PresetLibrary,
    ) -> Self {
        Self {
            params,
            status,
            tx,
            presets: PresetBar::new(library),
            held: Vec::with_capacity(128),
            latched: Vec::with_capacity(128),
            scope: Vec::with_capacity(crate::status::SCOPE_LEN),
            typing: Vec::new(),
            octave: 0,
            wheel: 0.0,
            meter: (0.0, 0.0),
            env_drag: false,
        }
    }

    fn send(&self, kind: EventKind) {
        if let Ok(mut tx) = self.tx.lock() {
            tx.send(kind);
        }
    }

    fn note(&self, key: u8, velocity: Option<f32>) {
        self.send(match velocity {
            Some(velocity) => EventKind::NoteOn {
                channel: 0,
                key,
                velocity,
                note_id: -1,
            },
            None => EventKind::NoteOff {
                channel: 0,
                key,
                velocity: 0.0,
                note_id: -1,
            },
        });
    }

    /// Draws the whole panel; called every frame.
    pub fn show(&mut self, ui: &mut Ui<'_>) {
        self.computer_keys(ui);
        self.status.held(&mut self.held);
        self.status.latched(&mut self.latched);
        self.status.scope(&mut self.scope);
        let peaks = self.status.take_peaks();
        let fall = 0.9;
        self.meter = (
            peaks.0.max(self.meter.0 * fall),
            peaks.1.max(self.meter.1 * fall),
        );

        let inside = Chassis::new().show(ui, ui.rect());
        let (header, rest) = layout::split_top(inside, 30.0, 12.0);
        let (row1, rest) = layout::split_top(rest, 196.0, 12.0);
        let (row2, rest) = layout::split_top(rest, 216.0, 12.0);
        let (drone, keys) = layout::split_top(rest, 150.0, 12.0);
        self.header(ui, header);
        let [source, filter, output] = layout::columns_weighted(row1, &[5.4, 2.7, 3.3], 12.0)[..]
        else {
            return;
        };
        self.source(ui, source);
        self.filter(ui, filter);
        self.output(ui, output);
        let [envelope, motion, space] = layout::columns_weighted(row2, &[4.2, 3.6, 3.2], 12.0)[..]
        else {
            return;
        };
        self.envelope(ui, envelope);
        self.motion(ui, motion);
        self.space(ui, space);
        self.drone(ui, drone);
        self.keys(ui, keys);
    }

    fn header(&mut self, ui: &mut Ui<'_>, rect: Rect) {
        let theme = ui.theme().clone();
        let title = theme.typography.heading(1.5);
        // a soft glow under the lettering
        let mut p = ui.painter();
        let size = p.text_size("ANEMOS", &title);
        let at = rect.left_center();
        p.soft_rect(
            Rect::from_min_size(
                at - Vec2::new(0.0, size.y * 0.3),
                size * Vec2::new(1.0, 0.6),
            ),
            6.0,
            Color32::from_rgba_unmultiplied(0, 229, 255, 40),
            14.0,
        );
        let end = p.text(
            at,
            Align2::LEFT_CENTER,
            "ANEMOS",
            &title.color(Color32::from_rgb(0xE6, 0xFB, 0xFF)),
        );
        let dim = theme.typography.label().color(theme.palette.text_dim);
        let end = p.text(
            end.right_center() + Vec2::new(14.0, 1.0),
            Align2::LEFT_CENTER,
            "DRONE & PAD SYNTHESIZER",
            &dim,
        );
        let (rest, undo) = layout::split_right(rect, 70.0, 8.0);
        let presets = Rect::from_min_max(Pos2::new(end.right() + 24.0, rest.top()), rest.max);
        let presets = Rect::from_min_size(
            presets.min,
            Vec2::new(presets.width().min(420.0), presets.height()),
        );
        let (params, bar) = (&self.params, &mut self.presets);
        ui.egui_in("presets", presets, |ui| bar.show(ui, &**params, None));
        ui.egui_in("undo", undo, |ui| undo_buttons(ui, &**params));
    }

    fn source(&mut self, ui: &mut Ui<'_>, rect: Rect) {
        let p = self.params.clone();
        let module = Module::new("SOURCE").show(ui, rect);
        let (choice, knobs) = layout::split_top(module.body, 30.0, 12.0);
        segmented_param(
            ui,
            &p.character,
            &["WARM", "HOLLOW", "GLASS", "CHOIR", "AIR", "DARK"],
            choice,
            CYAN,
        );
        ui.tooltip(choice, "The kind of oscillator each voice starts from");
        let cells = layout::columns(knobs, 6, 4.0);
        knob(
            ui,
            &p.colour,
            p.character.value().colour_name(),
            "Shapes the sound the way the chosen character suggests: its name changes with the character",
            CYAN,
            cells[0],
        );
        Knob::new(&p.unison)
            .arc(true)
            .accent(CYAN)
            .label("VOICES")
            .tooltip("How many detuned copies of each note play together")
            .formatter(|n| format!("{:.0}", n))
            .show_labelled(ui, cells[1]);
        knob(ui, &p.detune, "DETUNE", "How far apart in pitch the unison voices are", CYAN, cells[2]);
        knob(ui, &p.spread, "SPREAD", "How widely the unison voices spread across the stereo field", CYAN, cells[3]);
        knob(ui, &p.sub, "SUB", "An extra tone an octave below each note", CYAN, cells[4]);
        knob(ui, &p.noise, "BREATH", "Breath noise mixed under the tone", CYAN, cells[5]);
    }

    fn filter(&mut self, ui: &mut Ui<'_>, rect: Rect) {
        let p = self.params.clone();
        let module = Module::new("FILTER").show(ui, rect);
        let (knobs, hint) = layout::split_bottom(module.body, 16.0, 6.0);
        let cells = layout::columns(knobs, 3, 4.0);
        knob(ui, &p.cutoff, "CUTOFF", "Where the filter starts to darken the sound", COBALT, cells[0]);
        knob(ui, &p.resonance, "RESO", "A ringing peak at the cutoff", COBALT, cells[1]);
        Knob::new(&p.env_amount)
            .arc(true)
            .bipolar()
            .accent(COBALT)
            .label("ENV")
            .tooltip("How far the envelope opens the filter with each note (left closes it instead)")
            .formatter(|v| format!("{:+.0}%", v * 100.0))
            .show_labelled(ui, cells[2]);
        hint_text(ui, hint, "Mod wheel opens the filter");
    }

    fn output(&mut self, ui: &mut Ui<'_>, rect: Rect) {
        let p = self.params.clone();
        let module = Module::new("OUTPUT").show(ui, rect);
        let (rest, meters) = layout::split_right(module.body, 30.0, 10.0);
        let (scope, volume) = layout::split_right(rest, 74.0, 10.0);
        // scale the trace up so quiet pads still draw a shape
        let gain = 1.0 / self.scope.iter().fold(0.05f32, |m, x| m.max(x.abs()));
        let trace: Vec<f32> = self.scope.iter().map(|x| x * gain * 0.9).collect();
        Scope::new(&trace).bars(false).tint(CYAN).show(ui, scope);
        knob(ui, &p.volume, "VOLUME", "Output level", CYAN, volume);
        let bars = layout::columns(meters, 2, 4.0);
        let db = |x: f32| 20.0 * x.max(1e-6).log10();
        Meter::db(db(self.meter.0), -48.0)
            .segments(18)
            .show(ui, bars[0]);
        Meter::db(db(self.meter.1), -48.0)
            .segments(18)
            .show(ui, bars[1]);
    }

    fn envelope(&mut self, ui: &mut Ui<'_>, rect: Rect) {
        let p = self.params.clone();
        let module = Module::new("ENVELOPE").show(ui, rect);
        let (graph, knobs) = layout::split_top(module.body, 74.0, 8.0);
        let mut env = Adsr {
            attack: p.attack.value(),
            decay: p.decay.value(),
            sustain: p.sustain.value(),
            release: p.release.value(),
        };
        let response = EnvelopeEditor::new(&mut env)
            .max_time(20.0)
            .accent(CYAN)
            .show(ui, graph);
        // a drag of the graph is one gesture on all four parameters
        let stages: [(&FloatParam, f32); 4] = [
            (&p.attack, env.attack),
            (&p.decay, env.decay),
            (&p.sustain, env.sustain),
            (&p.release, env.release),
        ];
        let host = ui.host();
        if response.dragged && !self.env_drag {
            for (param, _) in stages {
                host.begin_edit(param);
            }
        }
        if response.changed {
            for (param, v) in stages {
                if (param.value() - v).abs() > f32::EPSILON {
                    if !response.dragged && !self.env_drag {
                        host.begin_edit(param);
                        host.set_param(param, param.normalized_of(v));
                        host.end_edit(param);
                    } else {
                        host.set_param(param, param.normalized_of(v));
                    }
                }
            }
        }
        if !response.dragged && self.env_drag {
            for (param, _) in stages {
                host.end_edit(param);
            }
        }
        self.env_drag = response.dragged;

        let cells = layout::columns(knobs, 4, 4.0);
        knob(ui, &p.attack, "ATTACK", "How slowly each note swells in", CYAN, cells[0]);
        knob(ui, &p.decay, "DECAY", "How long it takes to fall to the sustain level", CYAN, cells[1]);
        knob(ui, &p.sustain, "SUSTAIN", "The level held while a key is down", CYAN, cells[2]);
        knob(ui, &p.release, "RELEASE", "How long notes take to fade after the key comes up", CYAN, cells[3]);
    }

    fn motion(&mut self, ui: &mut Ui<'_>, rect: Rect) {
        let p = self.params.clone();
        let module = Module::new("MOTION").show(ui, rect);
        let (graph, knobs) = layout::split_top(module.body, 74.0, 8.0);
        LfoDisplay::new(LfoShape::Sine, self.status.lfo())
            .amount(0.15 + 0.85 * p.lfo_depth.value())
            .cycles(1.0)
            .accent(TEAL)
            .show(ui, graph);
        let cells = layout::columns(knobs, 3, 4.0);
        knob(ui, &p.lfo_rate, "RATE", "How fast the LFO sweeps the filter", TEAL, cells[0]);
        knob(ui, &p.lfo_depth, "DEPTH", "How far the LFO sweeps the filter", TEAL, cells[1]);
        knob(ui, &p.drift, "DRIFT", "Slow wandering in pitch, like an old analogue synth", TEAL, cells[2]);
    }

    fn space(&mut self, ui: &mut Ui<'_>, rect: Rect) {
        let p = self.params.clone();
        let module = Module::new("SPACE").show(ui, rect);
        let cells = layout::columns(module.body, 3, 4.0);
        knob(ui, &p.reverb, "REVERB", "How much reverb you hear", COBALT, cells[0]);
        knob(ui, &p.reverb_decay, "DECAY", "How long the reverb rings on", COBALT, cells[1]);
        knob(ui, &p.chorus, "CHORUS", "A slow, wide shimmer over the sound", COBALT, cells[2]);
    }

    fn drone(&mut self, ui: &mut Ui<'_>, rect: Rect) {
        let p = self.params.clone();
        let module = Module::new("DRONE").show(ui, rect);
        // the drone's on/off switch sits at the right of the header
        let size = Vec2::new(44.0, 22.0);
        let at = Pos2::new(
            module.header.right() - size.x,
            module.header.center().y - size.y / 2.0,
        );
        Switch::new(&p.drone)
            .no_label()
            .size(size)
            .accent(VIOLET)
            .tooltip("Turns the drone on: a held chord that plays under you")
            .show(ui, at);

        let [root, chord, level, latch] =
            layout::columns_weighted(module.body, &[1.5, 6.0, 1.5, 2.6], 16.0)[..]
        else {
            return;
        };
        Knob::new(&p.drone_root)
            .arc(true)
            .accent(VIOLET)
            .label("ROOT")
            .tooltip("The drone's lowest note")
            .formatter(|n| note_name(n.round() as i32))
            .show_labelled(ui, root);
        let (choice, hint) = layout::split_top(chord, 30.0, 8.0);
        segmented_param(
            ui,
            &p.drone_chord,
            &["ROOT", "FIFTH", "OCTAVE", "OPEN", "SUS", "MINOR", "MAJOR"],
            choice,
            VIOLET,
        );
        ui.tooltip(choice, "The chord the drone holds over its root");
        hint_text(
            ui,
            Rect::from_min_size(hint.min, Vec2::new(hint.width(), 16.0)),
            "The drone holds its chord on voices of its own, with the pad's sound",
        );
        knob(ui, &p.drone_level, "LEVEL", "The drone's level under what you play", VIOLET, level);
        PillButton::toggle("LATCH", &p.latch)
            .accent(TEAL)
            .size(Vec2::new(92.0, 30.0))
            .tooltip("Keys keep sounding after you let go, until pressed again")
            .show(ui, latch.min);
        let text = if p.latch.value() {
            format!("{} held: press a key again to let go", self.latched.len())
        } else {
            "Keys hold until pressed again".to_string()
        };
        hint_text(
            ui,
            Rect::from_min_size(
                latch.min + Vec2::new(0.0, 38.0),
                Vec2::new(latch.width(), 16.0),
            ),
            &text,
        );
    }

    fn keys(&mut self, ui: &mut Ui<'_>, rect: Rect) {
        let module = Module::new("").show(ui, rect);
        let (body, hint) =
            layout::split_bottom(module.rect.shrink2(Vec2::new(16.0, 12.0)), 16.0, 8.0);
        let (wheel, keyboard) = layout::split_left(body, 44.0, 14.0);
        let before = self.wheel;
        Wheel::modulation(&mut self.wheel)
            .label("MOD")
            .accent(COBALT)
            .show(ui, wheel);
        ui.tooltip(wheel, "The mod wheel: opens the filter (sends CC 1)");
        if self.wheel != before {
            self.send(EventKind::ControlChange {
                channel: 0,
                cc: 1,
                value: self.wheel,
            });
        }
        let (_, events) = Keyboard::new(LOW_KEY..=HIGH_KEY)
            .held(&self.held)
            .highlight_color(CYAN)
            .show(ui, keyboard);
        for e in events {
            match e {
                NoteEvent::On { note, velocity } => self.note(note, Some(velocity)),
                NoteEvent::Off { note } => self.note(note, None),
            }
        }
        let octave = if self.octave == 0 {
            String::new()
        } else {
            format!("  (octave {:+})", self.octave)
        };
        let theme = ui.theme().clone();
        let dim = theme.typography.label().color(theme.palette.text_dim);
        ui.text_in(
            hint,
            Align2::CENTER_CENTER,
            &format!(
                "Play with a MIDI keyboard, the mouse, or A W S E D F T G Y H U J K O L P ;  —  Z / X change octave{octave}"
            ),
            &dim,
        );
    }

    /// Plays notes from the computer keyboard (A W S E D … ;), Z and X
    /// changing octave. Not while a text field has the keyboard.
    fn computer_keys(&mut self, ui: &mut Ui<'_>) {
        let ctx = ui.egui().clone();
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let (events, focused) = ctx.input(|i| (i.events.clone(), i.focused));
        for e in events {
            let egui::Event::Key {
                key,
                pressed,
                repeat,
                modifiers,
                ..
            } = e
            else {
                continue;
            };
            if repeat || modifiers.command || modifiers.ctrl || modifiers.alt {
                continue;
            }
            if pressed {
                match key {
                    Key::Z => self.octave = (self.octave - 1).max(-3),
                    Key::X => self.octave = (self.octave + 1).min(3),
                    _ => {
                        if let Some(i) = PLAY_KEYS.iter().position(|k| *k == key) {
                            let note = (60 + 12 * self.octave + i as i32).clamp(0, 127) as u8;
                            if !self.typing.iter().any(|(k, _)| *k == key) {
                                self.typing.push((key, note));
                                self.note(note, Some(0.8));
                            }
                        }
                    }
                }
            } else if let Some(i) = self.typing.iter().position(|(k, _)| *k == key) {
                let (_, note) = self.typing.swap_remove(i);
                self.note(note, None);
            }
        }
        // the window lost focus with keys down: let them go
        if !focused {
            for (_, note) in std::mem::take(&mut self.typing) {
                self.note(note, None);
            }
        }
    }
}

/// A labelled knob with a value arc.
fn knob(ui: &mut Ui<'_>, param: &FloatParam, label: &str, tip: &str, accent: Color32, cell: Rect) {
    Knob::new(param as &dyn Param)
        .arc(true)
        .accent(accent)
        .label(label)
        .tooltip(tip)
        .show_labelled(ui, cell);
}

/// A segmented switch for a choice parameter, with our own short labels;
/// a click is one edit for the host and undo.
fn segmented_param<E: ParamEnum + Copy>(
    ui: &mut Ui<'_>,
    param: &EnumParam<E>,
    labels: &[&str],
    rect: Rect,
    accent: Color32,
) {
    let mut i = param.value().index();
    let response = Segmented::new(Choice::index(&mut i, labels))
        .accent(accent)
        .show(ui, rect);
    if response.changed {
        let steps = (E::NAMES.len() - 1).max(1) as f32;
        let host = ui.host();
        host.begin_edit(param);
        host.set_param(param, i as f32 / steps);
        host.end_edit(param);
    }
}

fn hint_text(ui: &mut Ui<'_>, rect: Rect, text: &str) {
    let theme = ui.theme().clone();
    let dim = theme.typography.label().color(theme.palette.text_dim);
    ui.text_in(rect, Align2::LEFT_CENTER, text, &dim);
}

/// The editor: the Vello panel, with the crug panel as its fallback.
pub fn editor(panel: Panel, fallback: Box<dyn Editor>) -> Box<dyn Editor> {
    VelloEditor::new(SIZE, panel, |ui, panel| panel.show(ui))
        .with_theme(theme())
        // Drag the window's corner to scale the whole panel, down to 75%.
        .with_scaling(MIN_SCALE)
        .with_icon(WindowIcon {
            rgba: crate::icon::rgba(256),
            width: 256,
            height: 256,
        })
        .with_fallback(fallback)
        .boxed()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Draws the panel without a window, to `target/anemos-editor.png`
    /// (egui's preset bar and undo buttons aren't drawn).
    #[test]
    #[ignore = "renders on the GPU; run by hand to look at the panel"]
    fn editor_snapshot() {
        let anemos = crate::Anemos::default();
        let (tx, _rx) = ichos::event_queue(16);
        let status = Arc::new(Status::default());
        status.set_notes(|n| matches!(n, 48 | 55 | 64), |_| false);
        // a few cycles of a soft pad wave, as the scope would show one
        let n = crate::status::SCOPE_LEN * crate::status::SCOPE_STRIDE;
        let wave: Vec<f32> = (0..n)
            .map(|i| {
                let t = std::f32::consts::TAU * 3.0 * i as f32 / n as f32;
                0.4 * t.sin() + 0.15 * (2.0 * t + 0.7).sin() + 0.06 * (5.0 * t).sin()
            })
            .collect();
        status.record(&wave, &wave);
        status.set_lfo(0.3);
        // the preset the README's screenshot shows
        let params = anemos.params();
        let preset = crate::factory_presets()
            .into_iter()
            .find(|p| p.name == "Deep Abyss")
            .expect("factory preset");
        let values = preset.values(&*params).expect("all ids known");
        for (param, v) in params.list().into_iter().zip(values) {
            param.set_normalized(v);
        }
        let library = PresetLibrary::new(&crate::Anemos::INFO, Vec::new());
        let mut panel = Panel::new(anemos.params(), status, Arc::new(Mutex::new(tx)), library);
        let shot = ichos::vello::offscreen::render(SIZE, 2.0, theme(), |ui| panel.show(ui));
        if let Some(shot) = shot {
            let path =
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/anemos-editor.png");
            shot.save_png(&path).unwrap();
        }
    }
}
