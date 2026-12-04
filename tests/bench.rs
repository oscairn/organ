//! Cost benchmark: 48 kHz, all drawbars out, scanner off unless stated.
//!
//! Run with `cargo test --release -- --nocapture bench`.
//! 128-frame blocks match the FANTOM worker; 64 is kept for older numbers.

use oscairn_organ::dsp::Engine;
use oscairn_organ::params::{Params, PERC_ENABLE, PERC_TRIGGER, VIBRATO, VOLUME};

const BLOCKS: usize = 4000;

fn setup() -> (Engine, Params) {
    let mut engine = Engine::new();
    engine.activate(48000.0);
    let params = Params::new();
    for i in 0..9 {
        params.set(i, 8);
    }
    params.set(VOLUME, 1_000_000);
    (engine, params)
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
        if block % 48 == 0 {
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

#[test]
fn bench_blocks() {
    let r = [
        ("10 keys, 64", bench(10, 64)),
        ("61 keys, 64", bench(61, 64)),
        ("10 keys, 128", bench(10, 128)),
        ("61 keys, 128", bench(61, 128)),
        ("playing, 128", bench_playing()),
        ("idle, 128", bench_idle()),
    ];
    for (name, us) in r {
        println!("bench {name}: {us:.3} us/block");
        assert!(us < 400.0, "too slow: {us} us/block");
    }
}
