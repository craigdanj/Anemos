# Anemos

A **drone and pad synthesizer**, as a desktop app for macOS, Windows and Linux
and a **CLAP, VST3, LV2 and AU plugin**. Audio, MIDI and plugin formats come
from **Ichos**. The front panel is drawn on the GPU with Ichos's Vello
widgets, in the sci-fi skin; where the GPU can't be used, or with
`ICHOS_GUI=egui`, a **crug** panel opens instead. The window is resizable:
drag its corner and the whole panel scales to fit, keeping its shape, down
to 75% of its full size.

![The Anemos front panel](docs/screenshot.jpg)

## Run

Anemos sits next to its two libraries:

```
projects/
├── Ichos/
├── crug/
└── Anemos/   ← this folder
```

```bash
cargo run --release                              # the desktop app on the default output
cargo run --release -- --list-devices            # list audio devices
cargo run --release -- --output "MacBook Pro Speakers" --buffer 128

cargo ichos bundle anemos --format all --release # .clap, .vst3, .component (macOS) in target/bundled
cargo ichos bundle anemos --format lv2 --release # .lv2
cargo ichos install anemos --release             # build them and copy them to your plugin folders
cargo ichos validate anemos --release            # run whichever validators are installed
cargo test

tools/bundle-macos.sh                            # target/bundle/Anemos.app with its icon
cargo test editor_snapshot -- --ignored         # draw the panel to target/anemos-editor.png
cargo run --release --example screenshot -- panel.ppm "Deep Abyss"   # the crug fallback panel, to an image
```

Play it with a MIDI keyboard, the on-screen keys, or the computer keyboard:
`A W S E D F T G Y H U J K O L P ;` play an octave and a half, and `Z` / `X`
shift the octave. The mod wheel (CC 1) opens the filter; pitch bend (±2
semitones), the sustain and sostenuto pedals and channel pressure work as on
any synth. Note handling comes from Ichos's `Voices`.

## The sound

Each note is a stack of up to seven detuned oscillators, spread across the
stereo field, through a resonant low-pass filter and a slow envelope. A shared
LFO sweeps the filter, and every voice drifts in pitch on its own, so a held
chord never sits still. A chorus and a long hall reverb finish it.

| Character | Sound | Colour knob |
|-----------|-------|-------------|
| **Warm**   | Triangle into saw: string machines and soft pads | BRIGHT, triangle to saw |
| **Hollow** | Pulse wave: reedy, organ-like | WIDTH, square to narrow pulse |
| **Glass**  | The first five harmonics: bells and glassy shimmer | SHIMMER, adds upper partials |
| **Choir**  | Saws through three formant filters | VOWEL, morphs A → E → I → O → U |
| **Air**    | Pink noise through tuned band-passes: breath and wind | FOCUS, from airy to pitched |
| **Dark**   | Wave-folded triangle: low, growling drones | FOLD, more folds |

**Drone** plays a chord on eight voices of its own, under whatever you play:
pick a root from C1 to C4 and a chord (root, fifth, octave, open fifth, sus,
minor or major). It holds until you turn it off and follows the pad's sound.

**Latch** holds each key you play until you press it again, so you can build
a chord one note at a time and take your hands off.

The twenty factory presets in [`presets/`](presets) cover every character:

| Category | Presets |
|----------|---------|
| Pad     | Warm Strings, Glass Shimmer, Cathedral Latch, Analog Brass, Frozen Lake, Endless Latch |
| Drone   | Hollow Drone, Deep Abyss, Tanpura Fifth, Sunrise, Organ of Fifths, Submarine |
| Choir   | Vowel Choir, Monk Chant, Angel Voices |
| Keys    | Soft Keys, Glass Harmonica |
| Texture | Breath of Wind, Nebula, Desert Wind |

They appear in the preset bar and in hosts' preset lists, and the editor saves
your own beside them.

## Layout

| Path | What it holds |
|------|---------------|
| `src/lib.rs`       | The plugin: MIDI, sample-accurate rendering, factory presets |
| `src/params.rs`    | Every parameter, its range and its id |
| `src/dsp/osc.rs`   | The six oscillator characters and the vowel formants |
| `src/dsp/voice.rs` | One voice: unison, sub, noise, filters, envelope, drift |
| `src/dsp/mod.rs`   | The engine: two Ichos voice pools, latch, drone, LFO, chorus, reverb |
| `src/status.rs`    | Levels, scope and held notes, shared lock-free with the panel |
| `src/ui/vello.rs`  | The front panel, drawn with Vello |
| `src/ui/mod.rs`    | The crug panel it falls back to |
| `src/icon.rs`      | The app icon, drawn in code (`docs/logo/` has the SVG) |
| `presets/`         | Factory presets, embedded at compile time |
| `tests/render.rs`  | Renders every character and preset offline and checks levels |

## Licence

MIT; see [LICENSE](LICENSE).
