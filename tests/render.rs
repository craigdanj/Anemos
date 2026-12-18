//! Renders the whole synth offline, as a host would run it.

use ichos::params::Param;
use ichos::prelude::*;
use nephele::Nephele;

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
        let mut synth = Nephele::default();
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
