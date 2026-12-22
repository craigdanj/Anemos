//! The synth's front panel built with crug's sci-fi skin, opened where the
//! Vello panel in [`vello`] can't run (no usable GPU, or `ICHOS_GUI=egui`).

pub mod controls;
pub mod vello;

use crate::params::{SynthParams, note_name};
use crate::status::Status;
use controls::{int_knob, knob, knob_with, pill, segmented, send, switch};
use crug::prelude::*;
use ichos::gui::egui::{self, Align2, Color32, FontId, Key, Pos2, Ui, Vec2};
use ichos::gui::{EguiEditor, PresetBar, undo_buttons};
use ichos::params::Param;
use ichos::prelude::*;
use ichos::{EventSender, PresetLibrary};
use std::sync::Mutex;

/// Window size.
pub const SIZE: (u32, u32) = (1120, 860);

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

    /// Plays notes from the computer keyboard (A W S E D … ;), Z and X
    /// changing octave. Not while a text field has the keyboard.
    fn computer_keys(&mut self, ui: &Ui) {
        if ui.ctx().egui_wants_keyboard_input() {
            return;
        }
        let events = ui.input(|i| i.events.clone());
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
    }

    pub fn show(&mut self, ui: &mut Ui) {
        let theme = Theme::scifi();
        theme.apply_to_egui(ui.ctx());
        crug::set_theme(ui.ctx(), theme.clone());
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
        // the scope, meters and LFO move continuously
        ui.ctx().request_repaint();

        let rect = ui.max_rect();
        ui.painter()
            .rect_filled(rect, 0.0, theme.palette.background);
        ui.spacing_mut().item_spacing = Vec2::new(12.0, 12.0);

        Chassis::new().margin(16).radius(18.0).show(ui, |ui| {
            ui.set_width(ui.available_width() - 4.0);
            self.header(ui);
            ui.horizontal_top(|ui| {
                self.source(ui);
                self.filter(ui);
                self.output(ui);
            });
            ui.horizontal_top(|ui| {
                self.envelope(ui);
                self.motion(ui);
                self.space(ui);
            });
            self.drone(ui);
            self.keys(ui);
        });
    }

    fn dim(ui: &Ui, text: &str) -> egui::RichText {
        egui::RichText::new(text)
            .size(10.5)
            .color(crug::theme(ui.ctx()).palette.text_dim)
    }

    fn header(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::new(170.0, 30.0), egui::Sense::hover());
            let p = ui.painter();
            let font = FontId::proportional(25.0);
            // a soft glow under the lettering
            for (offset, alpha) in [(2.5, 30), (1.2, 60)] {
                for d in [
                    Vec2::new(offset, 0.0),
                    Vec2::new(-offset, 0.0),
                    Vec2::new(0.0, offset),
                ] {
                    p.text(
                        r.left_center() + d,
                        Align2::LEFT_CENTER,
                        "ANEMOS",
                        font.clone(),
                        Color32::from_rgba_unmultiplied(0, 229, 255, alpha),
                    );
                }
            }
            p.text(
                r.left_center(),
                Align2::LEFT_CENTER,
                "ANEMOS",
                font,
                Color32::from_rgb(0xE6, 0xFB, 0xFF),
            );
            ui.label(Self::dim(ui, "DRONE & PAD SYNTHESIZER").size(11.0));
            ui.add_space(16.0);
            self.presets.show(ui, &*self.params, None);
            ui.add_space((ui.available_width() - 64.0).max(0.0));
            undo_buttons(ui, &*self.params);
        });
    }

    fn source(&mut self, ui: &mut Ui) {
        let p = self.params.clone();
        let character = p.character.value();
        Module::new("SOURCE").show(ui, |ui| {
            segmented(
                ui,
                &p.character,
                &["WARM", "HOLLOW", "GLASS", "CHOIR", "AIR", "DARK"],
                CYAN,
                66.0,
            );
            ui.horizontal(|ui| {
                knob(ui, &p.colour, character.colour_name(), CYAN, false);
                int_knob(ui, &p.unison, (1, 7), "VOICES", CYAN, &|n| n.to_string());
                knob(ui, &p.detune, "DETUNE", CYAN, false);
                knob(ui, &p.spread, "SPREAD", CYAN, false);
                knob(ui, &p.sub, "SUB", CYAN, false);
                knob(ui, &p.noise, "BREATH", CYAN, false);
            });
        });
    }

    fn filter(&mut self, ui: &mut Ui) {
        let p = self.params.clone();
        Module::new("FILTER").show(ui, |ui| {
            ui.horizontal(|ui| {
                knob(ui, &p.cutoff, "CUTOFF", COBALT, true);
                knob(ui, &p.resonance, "RESO", COBALT, false);
                let bipolar = |v: f32| format!("{:+.0}%", v * 100.0);
                knob_with(ui, &p.env_amount, "ENV", COBALT, false, Some(&bipolar));
            });
            ui.label(Self::dim(ui, "Mod wheel opens the filter"));
        });
    }

    fn output(&mut self, ui: &mut Ui) {
        let p = self.params.clone();
        let (l, r) = self.meter;
        Module::new("OUTPUT").show(ui, |ui| {
            ui.horizontal_top(|ui| {
                let w = (ui.available_width() - 96.0).max(140.0);
                // scale the trace up so quiet pads still draw a shape
                let gain = 1.0 / self.scope.iter().fold(0.05f32, |m, x| m.max(x.abs()));
                let trace: Vec<f32> = self.scope.iter().map(|x| x * gain * 0.9).collect();
                ui.add(
                    Scope::new(&trace)
                        .bars(false)
                        .tint(CYAN)
                        .size(Vec2::new(w, 104.0)),
                );
                ui.vertical(|ui| {
                    knob(ui, &p.volume, "VOLUME", CYAN, false);
                });
                let to_meter =
                    |x: f32| ((20.0 * x.max(1e-6).log10() + 48.0) / 54.0).clamp(0.0, 1.0);
                let h = Vec2::new(10.0, 104.0);
                ui.add(Meter::new(to_meter(l)).size(h).segments(18));
                ui.add(Meter::new(to_meter(r)).size(h).segments(18));
            });
        });
    }

    fn envelope(&mut self, ui: &mut Ui) {
        let p = self.params.clone();
        Module::new("ENVELOPE").show(ui, |ui| {
            let mut env = crug::Adsr {
                attack: p.attack.value(),
                decay: p.decay.value(),
                sustain: p.sustain.value(),
                release: p.release.value(),
            };
            let response = ui.add(
                EnvelopeEditor::new(&mut env)
                    .max_time(20.0)
                    .accent(CYAN)
                    .size(Vec2::new(300.0, 92.0)),
            );
            send(ui, &response, &p.attack, p.attack.normalized_of(env.attack));
            send(ui, &response, &p.decay, p.decay.normalized_of(env.decay));
            send(
                ui,
                &response,
                &p.sustain,
                p.sustain.normalized_of(env.sustain),
            );
            send(
                ui,
                &response,
                &p.release,
                p.release.normalized_of(env.release),
            );
            ui.horizontal(|ui| {
                knob(ui, &p.attack, "ATTACK", CYAN, true);
                knob(ui, &p.decay, "DECAY", CYAN, true);
                knob(ui, &p.sustain, "SUSTAIN", CYAN, false);
                knob(ui, &p.release, "RELEASE", CYAN, true);
            });
        });
    }

    fn motion(&mut self, ui: &mut Ui) {
        let p = self.params.clone();
        let phase = self.status.lfo();
        Module::new("MOTION").show(ui, |ui| {
            ui.add(
                LfoDisplay::new(LfoShape::Sine, phase)
                    .amount(0.15 + 0.85 * p.lfo_depth.value())
                    .cycles(1.0)
                    .accent(TEAL)
                    .size(Vec2::new(200.0, 92.0)),
            );
            ui.horizontal(|ui| {
                knob(ui, &p.lfo_rate, "RATE", TEAL, true);
                knob(ui, &p.lfo_depth, "DEPTH", TEAL, false);
                knob(ui, &p.drift, "DRIFT", TEAL, false);
            });
        });
    }

    fn space(&mut self, ui: &mut Ui) {
        let p = self.params.clone();
        Module::new("SPACE").show(ui, |ui| {
            ui.set_min_width(ui.available_width() - 4.0);
            egui::Grid::new("space")
                .spacing(Vec2::new(14.0, 10.0))
                .show(ui, |ui| {
                    knob(ui, &p.reverb, "REVERB", COBALT, false);
                    knob(ui, &p.reverb_decay, "DECAY", COBALT, true);
                    knob(ui, &p.chorus, "CHORUS", COBALT, false);
                    ui.end_row();
                });
        });
    }

    fn drone(&mut self, ui: &mut Ui) {
        let p = self.params.clone();
        Module::new("DRONE")
            .header(|ui| {
                switch(ui, &p.drone, VIOLET);
            })
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width() - 4.0);
                ui.horizontal(|ui| {
                    int_knob(ui, &p.drone_root, (24, 60), "ROOT", VIOLET, &|n| {
                        note_name(n)
                    });
                    ui.vertical(|ui| {
                        ui.add_space(6.0);
                        segmented(
                            ui,
                            &p.drone_chord,
                            &["ROOT", "FIFTH", "OCTAVE", "OPEN", "SUS", "MINOR", "MAJOR"],
                            VIOLET,
                            62.0,
                        );
                        ui.label(Self::dim(
                            ui,
                            "The drone holds its chord on voices of its own, with the pad's sound",
                        ));
                    });
                    knob(ui, &p.drone_level, "LEVEL", VIOLET, false);
                    ui.add_space(24.0);
                    ui.vertical(|ui| {
                        ui.add_space(6.0);
                        pill(ui, &p.latch, "LATCH", TEAL, Vec2::new(92.0, 30.0));
                        let text = if p.latch.value() {
                            format!("{} held: press a key again to let go", self.latched.len())
                        } else {
                            "Keys hold until pressed again".to_string()
                        };
                        ui.label(Self::dim(ui, &text));
                    });
                });
            });
    }

    fn keys(&mut self, ui: &mut Ui) {
        Module::new("")
            .margin(egui::Margin::symmetric(16, 12))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width() - 4.0);
                ui.horizontal_top(|ui| {
                    let before = self.wheel;
                    ui.add(
                        Wheel::modulation(&mut self.wheel)
                            .label("MOD")
                            .size(Vec2::new(28.0, 84.0))
                            .accent(COBALT),
                    );
                    if self.wheel != before {
                        self.send(EventKind::ControlChange {
                            channel: 0,
                            cc: 1,
                            value: self.wheel,
                        });
                    }
                    let width = ui.available_width();
                    let whites = (LOW_KEY..=HIGH_KEY).filter(|n| !crug::is_black(*n)).count() as f32;
                    let (_, events) = Keyboard::new(LOW_KEY..=HIGH_KEY)
                        .held(&self.held)
                        .key_width((width / whites).floor())
                        .height(100.0)
                        .highlight_color(CYAN)
                        .show(ui);
                    for e in events {
                        match e {
                            NoteEvent::On { note, velocity } => self.note(note, Some(velocity)),
                            NoteEvent::Off { note } => self.note(note, None),
                        }
                    }
                });
                let octave = if self.octave == 0 {
                    String::new()
                } else {
                    format!("  (octave {:+})", self.octave)
                };
                let hint = format!(
                    "Play with a MIDI keyboard, the mouse, or A W S E D F T G Y H U J K O L P ;  —  Z / X change octave{octave}"
                );
                let p = ui.painter();
                let at = Pos2::new(ui.min_rect().center().x, ui.cursor().top() + 2.0);
                p.text(
                    at,
                    Align2::CENTER_TOP,
                    hint,
                    FontId::proportional(10.5),
                    crug::theme(ui.ctx()).palette.text_dim,
                );
                ui.add_space(14.0);
            });
    }
}

/// The editor: the panel in a window or a host's plugin view.
pub fn editor(panel: Panel) -> Box<dyn Editor> {
    let icon = egui::IconData {
        rgba: crate::icon::rgba(256),
        width: 256,
        height: 256,
    };
    EguiEditor::new(SIZE, panel, |ui, panel| panel.show(ui))
        .with_icon(icon)
        .boxed()
}
