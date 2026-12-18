//! Nephele: a drone and pad synthesizer.
//!
//! The same code runs as a desktop app (`src/main.rs`) and as a CLAP, VST3,
//! LV2 and AU plugin; Ichos provides the formats, audio and MIDI.

use ichos::prelude::*;

#[derive(Debug, Params)]
pub struct SynthParams {
    pub volume: FloatParam,
}

impl Default for SynthParams {
    fn default() -> Self {
        Self {
            volume: FloatParam::new(
                "volume",
                "Volume",
                -6.0,
                FloatRange::Linear { min: -40.0, max: 6.0 },
            )
            .with_unit(" dB")
            .with_decimals(1),
        }
    }
}

#[derive(Debug, Default)]
pub struct Nephele {
    params: Arc<SynthParams>,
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

    fn process(&mut self, buffer: &mut Buffer<'_, '_>, _: &mut ProcessContext<'_>) -> ProcessStatus {
        for channel in buffer.channels_mut() {
            channel.fill(0.0);
        }
        ProcessStatus::Sleep
    }
}

ichos::clap::export_clap!(Nephele);
ichos::vst3::export_vst3!(Nephele);
ichos::lv2::export_lv2!(Nephele);
