//! Cost benchmark: 48 kHz, all drawbars out, scanner off unless stated.
//!
//! Run with `cargo test --release -- --nocapture bench`.
//! 128-frame blocks match the FANTOM worker; 64 is kept for older numbers.

use oscairn_organ::dsp::Engine;
use oscairn_organ::params::{Params, PERC_ENABLE, PERC_TRIGGER, VIBRATO, VOLUME};

const BLOCKS: usize = 4000;

fn setup() -> (Engine, Params) {
    setup_voicing(&oscairn_organ::voicing::Voicing::default())
}

fn setup_voicing(voicing: &oscairn_organ::voicing::Voicing<'_>) -> (Engine, Params) {
    let mut engine = Engine::new();
    engine.activate(48000.0, voicing);
    let params = Params::new();
    for i in 0..9 {
        params.set(i, 8);
    }
    params.set(VOLUME, 1_000_000);
    (engine, params)
}

/// A voicing with the lowest `n` wheels on a table (a sine cycle).
fn low_wheels_on_tables(n: usize) -> oscairn_organ::voicing::Voicing<'static> {
    let mut v = oscairn_organ::voicing::Voicing::default();
    let cycle: Vec<f32> = (0..256)
        .map(|i| (2.0 * std::f64::consts::PI * i as f64 / 256.0).sin() as f32)
        .collect();
    for wave in &mut v.wave[..n] {
        *wave = oscairn_organ::voicing::Wave::Cycle(cycle.clone());
    }
    v
}

/// A voicing with every wheel on a table (a sine cycle).
fn all_wheels_on_tables() -> oscairn_organ::voicing::Voicing<'static> {
    low_wheels_on_tables(oscairn_organ::wheels::WHEEL_COUNT)
}

fn bench_voicing(keys: u8, frames: usize, voicing: &oscairn_organ::voicing::Voicing<'_>) -> f64 {
    let (mut engine, params) = setup_voicing(voicing);
    let low = if keys > 36 { 36 } else { 60 };
    for key in low..low + keys {
        engine.note_on(key, 1.0, 0);
    }
    let mut left = vec![0.0f32; frames];
    let mut right = vec![0.0f32; frames];
    for _ in 0..(24000 / frames) {
        engine.render(&params, &mut left, &mut right);
    }
    time(|| engine.render(&params, &mut left, &mut right))
}

/// Best of five runs, in microseconds per block.
fn time(mut f: impl FnMut()) -> f64 {
    let mut best = f64::MAX;
    for _ in 0..5 {
        let start = std::time::Instant::now();
        for _ in 0..BLOCKS {
            f();
        }
        best = best.min(start.elapsed().as_secs_f64() * 1e6 / BLOCKS as f64);
    }
    best
}

fn bench(keys: u8, frames: usize) -> f64 {
    let (mut engine, params) = setup();
    let low = if keys > 36 { 36 } else { 60 };
    for key in low..low + keys {
        engine.note_on(key, 1.0, 0);
    }
    let mut left = vec![0.0f32; frames];
    let mut right = vec![0.0f32; frames];
    // Warm up past the key click.
    for _ in 0..(24000 / frames) {
        engine.render(&params, &mut left, &mut right);
    }
    time(|| engine.render(&params, &mut left, &mut right))
}

/// Ten-key chords changing every 48 blocks of 128 (128 ms), multi-trigger
/// percussion and chorus C3: clicks, releases and percussion always sounding.
fn bench_playing() -> f64 {
    let (mut engine, params) = setup();
    params.set(PERC_ENABLE, 1);
    params.set(PERC_TRIGGER, 1);
    params.set(VIBRATO, 6);
    let mut left = [0.0f32; 128];
    let mut right = [0.0f32; 128];
    let mut block = 0usize;
    let mut chord = 0u8;
    time(|| {
        if block.is_multiple_of(48) {
            for k in 0..10 {
                engine.note_off(48 + chord * 3 + k * 2, 0);
            }
            chord = (chord + 1) % 4;
            for k in 0..10 {
                engine.note_on(48 + chord * 3 + k * 2, 1.0, (k * 7) as u32);
            }
        }
        block += 1;
        engine.render(&params, &mut left, &mut right);
    })
}

/// The playing bench with a sampled click on every key.
fn bench_playing_sampled() -> f64 {
    let on: Vec<Vec<f32>> = (0..128).map(|_| vec![1.0; 64]).collect();
    let off: Vec<Vec<f32>> = (0..128).map(|_| vec![1.0; 64]).collect();
    let bank = oscairn_organ::voicing::MemoryClickBank {
        sample_rate: 48000.0,
        on,
        off,
    };
    let voicing = oscairn_organ::voicing::Voicing {
        sample_click: 1.0,
        clicks: Some(&bank),
        ..Default::default()
    };
    let (mut engine, params) = setup_voicing(&voicing);
    params.set(PERC_ENABLE, 1);
    params.set(PERC_TRIGGER, 1);
    params.set(VIBRATO, 6);
    let mut left = [0.0f32; 128];
    let mut right = [0.0f32; 128];
    let mut block = 0usize;
    let mut chord = 0u8;
    time(|| {
        if block.is_multiple_of(48) {
            for k in 0..10 {
                engine.note_off(48 + chord * 3 + k * 2, 0);
            }
            chord = (chord + 1) % 4;
            for k in 0..10 {
                engine.note_on(48 + chord * 3 + k * 2, 1.0, (k * 7) as u32);
            }
        }
        block += 1;
        engine.render(&params, &mut left, &mut right);
    })
}

fn bench_idle() -> f64 {
    let (mut engine, params) = setup();
    let mut left = [0.0f32; 128];
    let mut right = [0.0f32; 128];
    time(|| engine.render(&params, &mut left, &mut right))
}

/// The transistor generator, every footage drawbar out, in voicing `voicing`
/// (0 = Vox Continental: two pulse widths, 1 = Farfisa Compact: one).
fn bench_transistor(keys: u8, voicing: u32) -> f64 {
    let (mut engine, params) = setup();
    params.set(oscairn_organ::params::GENERATOR, 1);
    params.set(oscairn_organ::params::VOICING, voicing);
    let low = if keys > 36 { 36 } else { 60 };
    for key in low..low + keys {
        engine.note_on(key, 1.0, 0);
    }
    let mut left = [0.0f32; 128];
    let mut right = [0.0f32; 128];
    for _ in 0..(24000 / 128) {
        engine.render(&params, &mut left, &mut right);
    }
    time(|| engine.render(&params, &mut left, &mut right))
}

/// The playing bench on the transistor generator with its pitch vibrato.
fn bench_transistor_playing() -> f64 {
    let (mut engine, params) = setup();
    params.set(oscairn_organ::params::GENERATOR, 1);
    params.set(VIBRATO, 7);
    let mut left = [0.0f32; 128];
    let mut right = [0.0f32; 128];
    let mut block = 0usize;
    let mut chord = 0u8;
    time(|| {
        if block.is_multiple_of(48) {
            for k in 0..10 {
                engine.note_off(48 + chord * 3 + k * 2, 0);
            }
            chord = (chord + 1) % 4;
            for k in 0..10 {
                engine.note_on(48 + chord * 3 + k * 2, 1.0, (k * 7) as u32);
            }
        }
        block += 1;
        engine.render(&params, &mut left, &mut right);
    })
}

#[test]
fn bench_blocks() {
    let r = [
        ("10 keys, 64", bench(10, 64)),
        ("61 keys, 64", bench(61, 64)),
        ("10 keys, 128", bench(10, 128)),
        ("61 keys, 128", bench(61, 128)),
        ("playing, 128", bench_playing()),
        ("idle, 128", bench_idle()),
        (
            "10 keys, 128, low 12 on tables",
            bench_voicing(10, 128, &low_wheels_on_tables(12)),
        ),
        (
            "61 keys, 128, low 12 on tables",
            bench_voicing(61, 128, &low_wheels_on_tables(12)),
        ),
        (
            "10 keys, 128, all on tables",
            bench_voicing(10, 128, &all_wheels_on_tables()),
        ),
        (
            "61 keys, 128, all on tables",
            bench_voicing(61, 128, &all_wheels_on_tables()),
        ),
        ("playing, 128, sampled clicks", bench_playing_sampled()),
        ("10 keys, 128, transistor Vox", bench_transistor(10, 0)),
        ("61 keys, 128, transistor Vox", bench_transistor(61, 0)),
        ("10 keys, 128, transistor Farfisa", bench_transistor(10, 1)),
        ("61 keys, 128, transistor Farfisa", bench_transistor(61, 1)),
        (
            "playing, 128, transistor, pitch vibrato",
            bench_transistor_playing(),
        ),
        (
            "61 keys, 128, B3 crosstalk",
            bench_voicing(
                61,
                128,
                &oscairn_organ::model::read(std::path::Path::new(
                    "Models/hammond/Hammond B-3.ovoicing/voicing.json",
                ))
                .unwrap()
                .voicing,
            ),
        ),
    ];
    for (name, us) in r {
        println!("bench {name}: {us:.3} us/block");
        assert!(us < 400.0, "too slow: {us} us/block");
    }
}
