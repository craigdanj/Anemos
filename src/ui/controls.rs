//! crug controls bound to Ichos parameters.
//!
//! crug widgets edit plain values; these read the parameter, show the
//! widget, and send any change through the editor's host as an automation
//! gesture (begin, set…, end), so DAWs record it and undo sees one step per
//! drag. Right-click offers MIDI learn.

use crug::prelude::*;
use ichos::gui::egui::{self, Color32, Response, Ui};
use ichos::gui::{gui_host, midi_learn_menu};
use ichos::params::{BoolParam, EnumParam, FloatParam, IntParam, Param, ParamEnum};

/// Knob diameter across the panel.
const KNOB: f32 = 44.0;

/// Sends a drag as one gesture, or a click, wheel step or reset as a whole
/// gesture of its own.
pub fn send(ui: &Ui, response: &Response, param: &dyn Param, normalized: f32) {
    let host = gui_host(ui.ctx());
    if response.drag_started() {
        host.begin_edit(param);
        host.set_param(param, normalized);
    } else if response.drag_stopped() {
        host.set_param(param, normalized);
        host.end_edit(param);
    } else if response.dragged() {
        if response.changed() {
            host.set_param(param, normalized);
        }
    } else if response.changed() {
        host.begin_edit(param);
        host.set_param(param, normalized);
        host.end_edit(param);
    }
}

/// A knob for a float parameter.
pub fn knob(ui: &mut Ui, param: &FloatParam, label: &str, accent: Color32, log: bool) -> Response {
    knob_with(ui, param, label, accent, log, None)
}

/// A knob with a custom value readout.
pub fn knob_with(
    ui: &mut Ui,
    param: &FloatParam,
    label: &str,
    accent: Color32,
    log: bool,
    fmt: Option<&dyn Fn(f32) -> String>,
) -> Response {
    let range = param.range();
    let mut v = param.value();
    let unit = param.unit().trim().to_string();
    let mut k = Knob::new(&mut v, range.min()..=range.max())
        .diameter(KNOB)
        .label(label)
        .accent(accent)
        .default_value(param.default_value());
    if log {
        k = k.logarithmic();
    }
    k = match fmt {
        Some(f) => k.formatter(f),
        None => k.formatter(move |x| {
            let n = param.normalized_of(x);
            format!("{} {unit}", param.format_normalized(n))
                .trim()
                .to_string()
        }),
    };
    let response = ui.add(k);
    send(ui, &response, param, param.normalized_of(v));
    midi_learn_menu(ui, &response, param);
    response
}

/// A lit push-button for an on/off parameter.
pub fn pill(
    ui: &mut Ui,
    param: &BoolParam,
    text: &str,
    accent: Color32,
    size: egui::Vec2,
) -> Response {
    let mut on = param.value();
    let response = ui.add(PillButton::toggle(text, &mut on).accent(accent).size(size));
    send(ui, &response, param, if on { 1.0 } else { 0.0 });
    midi_learn_menu(ui, &response, param);
    response
}

/// A slide switch for an on/off parameter.
pub fn switch(ui: &mut Ui, param: &BoolParam, accent: Color32) -> Response {
    let mut on = param.value();
    // upright bat-handle toggle: up = on
    let response = ui.add(
        Switch::new(&mut on)
            .accent(accent)
            .size(egui::Vec2::new(26.0, 42.0)),
    );
    send(ui, &response, param, if on { 1.0 } else { 0.0 });
    midi_learn_menu(ui, &response, param);
    response
}

/// A segmented switch for a choice parameter.
pub fn segmented<E: ParamEnum + Copy>(
    ui: &mut Ui,
    param: &EnumParam<E>,
    labels: &[&str],
    accent: Color32,
    width: f32,
) -> Response {
    let mut i = param.value().index();
    let response = ui.add(
        Segmented::new(&mut i, labels)
            .accent(accent)
            .segment_width(width)
            .height(28.0),
    );
    let steps = (E::NAMES.len() - 1).max(1) as f32;
    send(ui, &response, param, i as f32 / steps);
    midi_learn_menu(ui, &response, param);
    response
}

/// A knob for a whole-number parameter, with a custom readout.
/// `range` must match the parameter's own.
pub fn int_knob(
    ui: &mut Ui,
    param: &IntParam,
    range: (i32, i32),
    label: &str,
    accent: Color32,
    fmt: &dyn Fn(i32) -> String,
) -> Response {
    let (min, max) = (range.0 as f32, range.1 as f32);
    let mut v = param.value() as f32;
    let default = min + param.default_normalized() * (max - min);
    let response = ui.add(
        Knob::new(&mut v, min..=max)
            .diameter(KNOB)
            .label(label)
            .accent(accent)
            .default_value(default)
            .formatter(move |x| fmt(x.round() as i32)),
    );
    let normalized = (v.round() - min) / (max - min);
    send(ui, &response, param, normalized);
    midi_learn_menu(ui, &response, param);
    response
}
