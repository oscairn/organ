//! Cost benchmark: 64-frame blocks at 48 kHz, all drawbars out.
//!
//! Run with `cargo test --release -- --nocapture bench_64_block`.

use oscairn_organ::dsp::Engine;
use oscairn_organ::params::{Params, VOLUME};

fn bench(keys: u8) -> f64 {
    let mut engine = Engine::new();
    engine.activate(48000.0);
    let params = Params::new();
    for i in 0..9 {
        params.set(i, 8);
    }
    params.set(VOLUME, 1_000_000);
    for key in 60..60 + keys {
        engine.note_on(key, 1.0, 0);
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
    elapsed.as_secs_f64() * 1e6 / blocks as f64
}

fn bench_idle() -> f64 {
    let mut engine = Engine::new();
    engine.activate(48000.0);
    let params = Params::new();
    let mut left = [0.0f32; 64];
    let mut right = [0.0f32; 64];
    for _ in 0..100 {
        engine.render(&params, &mut left, &mut right);
    }
    let blocks = 2000;
    let start = std::time::Instant::now();
    for _ in 0..blocks {
        engine.render(&params, &mut left, &mut right);
    }
    let elapsed = start.elapsed();
    elapsed.as_secs_f64() * 1e6 / blocks as f64
}

#[test]
fn bench_64_block() {
    let ten = bench(10);
    println!("bench_64_block: {ten:.2} us/block (2000 blocks, 10 keys, 9 drawbars)");
    // A gross ceiling only; the number above is the result to compare.
    assert!(ten < 400.0, "too slow: {ten} us/block");
}

#[test]
fn bench_64_block_all_keys() {
    let all = bench(61);
    println!("bench_64_block_all_keys: {all:.2} us/block (2000 blocks, 61 keys, 9 drawbars)");
    assert!(all < 400.0, "too slow: {all} us/block");
}

#[test]
fn bench_64_block_idle() {
    let idle = bench_idle();
    println!("bench_64_block_idle: {idle:.4} us/block (2000 blocks, no keys)");
    assert!(idle < 400.0, "too slow: {idle} us/block");
}