//! Cost benchmark: 64-frame blocks at 48 kHz, 10 keys held, all drawbars out.
//!
//! Run with `cargo test --release -- --nocapture bench_64_block`.

use organ_ernie::dsp::Engine;
use organ_ernie::params::{Params, VOLUME};

#[test]
fn bench_64_block() {
    let mut engine = Engine::new();
    engine.activate(48000.0);
    let params = Params::new();
    for i in 0..9 {
        params.set(i, 8);
    }
    params.set(VOLUME, 1_000_000);
    for key in 60..70u8 {
        engine.note_on(key, 1.0, &params);
    }
    let mut left = [0.0f32; 64];
    let mut right = [0.0f32; 64];

    // Warm up.
    for _ in 0..100 {
        engine.render(&params, &mut left, &mut right);
    }

    let blocks = 2000;
    let start = std::time::Instant::now();
    for _ in 0..blocks {
        engine.render(&params, &mut left, &mut right);
    }
    let elapsed = start.elapsed();
    let us_per_block = elapsed.as_secs_f64() * 1e6 / blocks as f64;
    println!("bench_64_block: {us_per_block:.2} us/block ({blocks} blocks, 10 keys, 9 drawbars)");
    // A gross ceiling only; the number above is the result to compare.
    assert!(us_per_block < 400.0, "too slow: {us_per_block} us/block");
}