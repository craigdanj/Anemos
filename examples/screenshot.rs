//! Renders the front panel once and saves it, for checking the layout
//! without a host: `cargo run --release --example screenshot -- panel.ppm`.
//! Optionally loads a factory preset first: `-- panel.ppm "Deep Abyss"`.

use anemos::params::SynthParams;
use anemos::status::Status;
use anemos::ui::{Panel, SIZE};
use ichos::gui::egui;
use ichos::params::Params;
use std::sync::{Arc, Mutex};

fn main() -> eframe::Result {
    let mut args = std::env::args().skip(1);
    let path = args.next().unwrap_or_else(|| "panel.ppm".into());
    let preset = args.next();

    let params = Arc::new(SynthParams::default());
    if let Some(name) = preset {
        let p = anemos::factory_presets()
            .into_iter()
            .find(|p| p.name == name)
            .expect("no factory preset with that name");
        let values = p.values(&*params).expect("all ids known");
        for (param, v) in params.list().into_iter().zip(values) {
            param.set_normalized(v);
        }
    }
    let (tx, _rx) = ichos::event_queue(16);
    let library = ichos::PresetLibrary::new(
        &<anemos::Anemos as ichos::prelude::Plugin>::INFO,
        anemos::factory_presets(),
    );
    let mut panel = Panel::new(
        params,
        Arc::new(Status::default()),
        Arc::new(Mutex::new(tx)),
        library,
    );
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([SIZE.0 as f32, SIZE.1 as f32])
            .with_title("Anemos screenshot"),
        ..Default::default()
    };
    let mut frame = 0;
    eframe::run_ui_native("Anemos screenshot", options, move |ui, _| {
        frame += 1;
        panel.show(ui);
        if frame == 8 {
            let path = path.clone();
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Screenshot(
                egui::ScreenshotCallback::new(move |img| {
                    let [w, h] = img.resolution();
                    let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
                    for px in img.pixels() {
                        out.extend_from_slice(&[px.r(), px.g(), px.b()]);
                    }
                    std::fs::write(&path, out).expect("write screenshot");
                    std::process::exit(0);
                }),
            ));
        }
        ui.ctx().request_repaint();
    })
}
