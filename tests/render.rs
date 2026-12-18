//! Renders the whole synth offline, as a host would run it.

use ichos::params::Param;
use ichos::prelude::*;
use anemos::Anemos;

const SR: f64 = 48_000.0;

fn on(time: u32, key: u8) -> Event {
    Event::new(
        time,
        EventKind::NoteOn {
            channel: 0,
            key,
            velocity: 0.8,
            note_id: -1,
        },
    )
}
fn off(time: u32, key: u8) -> Event {
    Event::new(
        time,
        EventKind::NoteOff {
            channel: 0,
            key,
            velocity: 0.0,
            note_id: -1,
        },
    )
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0f32, |m, s| m.max(s.abs()))
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|s| s * s).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

/// A six-note chord held for two seconds, then released.
fn chord() -> Vec<Event> {
    let keys = [36, 48, 55, 60, 64, 67];
    let mut events: Vec<Event> = keys.iter().map(|k| on(0, *k)).collect();
    events.extend(keys.iter().map(|k| off(2 * SR as u32, *k)));
    events
}

#[test]
fn every_character_plays_a_chord_below_clipping() {
    for index in 0..6 {
        let mut synth = Anemos::default();
        let params = synth.params();
        params.character.set_normalized(index as f32 / 5.0);
        params.attack.set_plain(0.1);
        let out = ichos::render(&mut synth, SR, 256, 3 * SR as usize, &chord());
        let (l, r) = (&out[0], &out[1]);
        assert!(
            l.iter().chain(r).all(|s| s.is_finite()),
            "character {index}"
        );
        let p = peak(l).max(peak(r));
        let level = rms(&l[SR as usize / 2..2 * SR as usize]);
        println!("character {index}: peak {p:.3} rms {level:.3}");
        assert!(p > 0.05 && p < 1.0, "character {index}: peak {p}");
    }
}

#[test]
fn a_note_rings_out_through_the_reverb_then_stops() {
    let mut synth = Anemos::default();
    let params = synth.params();
    params.attack.set_plain(0.05);
    params.release.set_plain(0.5);
    params.reverb_decay.set_plain(2.0);
    let out = ichos::render(
        &mut synth,
        SR,
        128,
        6 * SR as usize,
        &[on(0, 60), off(SR as u32, 60)],
    );
    let held = rms(&out[0][SR as usize / 4..SR as usize]);
    assert!(held > 0.01 && held < 0.4, "rms {held}");
    // the reverb is still sounding just after the release has ended
    let ringing = rms(&out[0][(1.6 * SR) as usize..(1.8 * SR) as usize]);
    assert!(ringing > 1e-4, "ringing {ringing}");
    let tail = peak(&out[0][5 * SR as usize..]);
    assert!(tail < 1e-3, "tail {tail}");
}

#[test]
fn block_size_does_not_change_the_sound() {
    // events land on their exact frame and modulation runs in fixed blocks
    let render = |block| {
        let mut synth = Anemos::default();
        let params = synth.params();
        params.chorus.set_normalized(0.0);
        params.reverb.set_normalized(0.0);
        params.drift.set_normalized(0.0);
        params.lfo_depth.set_normalized(0.0);
        ichos::render(
            &mut synth,
            SR,
            block,
            SR as usize / 2,
            &[on(100, 60), on(3_333, 67), off(10_000, 60)],
        )
    };
    let a = render(64);
    let b = render(500);
    let diff = a[0]
        .iter()
        .zip(&b[0])
        .fold(0.0f32, |m, (x, y)| m.max((x - y).abs()));
    assert!(diff < 1e-4, "{diff}");
}

#[test]
fn every_factory_preset_loads_and_plays() {
    let presets = anemos::factory_presets();
    assert!(presets.len() >= 20);
    for preset in presets {
        let mut synth = Anemos::default();
        let params = synth.params();
        let values = preset.values(&*params).expect("all ids known");
        for (param, v) in ichos::params::Params::list(&*params)
            .into_iter()
            .zip(values)
        {
            param.set_normalized(v);
        }
        // two seconds: long enough for the slowest attack in the set to sound
        let out = ichos::render(&mut synth, SR, 256, 2 * SR as usize, &chord());
        let p = peak(&out[0]).max(peak(&out[1]));
        assert!(p > 0.02 && p < 1.0, "{}: peak {p}", preset.name);
    }
}
