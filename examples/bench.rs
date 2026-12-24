//! Registration benchmark for the A53 budget: 48 kHz, 128-frame blocks, the
//! B-3 model, all nine drawbars out, multi-trigger percussion and chorus C3
//! (the engine's whole signal path; rotary and overdrive are in
//! oscairn/effects). Three cases: idle; a held ten-key chord; and the heavy
//! case, two low (pedal-range) keys held under twenty keys that change every
//! 48 blocks at spread sample offsets.
//!
//! `cargo run --release --example bench`. Standalone (the model is built in),
//! so a static build runs on the unit as is.

use oscairn_organ::dsp::Engine;
use oscairn_organ::params::{Params, PERC_ENABLE, PERC_TRIGGER, VIBRATO, VOLUME};

const BLOCKS: usize = 4000;
/// The heavy case's pattern repeats every 192 blocks (four chords of 48).
const PERIOD: usize = 192;

/// Mean (best of five runs of `BLOCKS`) and worst block, in µs. The worst is
/// the slowest position in the `PERIOD`-block pattern, each position timed at
/// the best of its ~100 repeats: a plain maximum measures the scheduler on a
/// core shared with the host, not the engine.
fn run(mut play: impl FnMut(usize, &mut Engine)) -> (f64, f64) {
    let voicing = oscairn_organ::model::parse(include_str!(
        "../Models/hammond/Hammond B-3.ovoicing/voicing.json"
    ))
    .unwrap()
    .voicing;
    let mut engine = Engine::new();
    engine.activate(48000.0, &voicing);
    let params = Params::new();
    for i in 0..9 {
        params.set(i, 8);
    }
    params.set(VOLUME, 1_000_000);
    params.set(PERC_ENABLE, 1);
    params.set(PERC_TRIGGER, 1);
    params.set(VIBRATO, 6);
    let mut left = [0.0f32; 128];
    let mut right = [0.0f32; 128];
    let mut mean = f64::MAX;
    let mut worst = [f64::MAX; PERIOD];
    let mut block = 0usize;
    for _ in 0..5 {
        let start = std::time::Instant::now();
        for _ in 0..BLOCKS {
            play(block, &mut engine);
            block += 1;
            let t = std::time::Instant::now();
            engine.render(&params, &mut left, &mut right);
            let w = &mut worst[(block - 1) % PERIOD];
            *w = w.min(t.elapsed().as_secs_f64() * 1e6);
        }
        mean = mean.min(start.elapsed().as_secs_f64() * 1e6 / BLOCKS as f64);
    }
    (mean, worst.iter().copied().fold(0.0, f64::max))
}

fn main() {
    let idle = run(|_, _| {});
    let chord = run(|b, e| {
        if b == 0 {
            for k in 0..10 {
                e.note_on(60 + k * 2, 1.0, 0);
            }
        }
    });
    let heavy = run(|b, e| {
        if b == 0 {
            e.note_on(24, 1.0, 0);
            e.note_on(31, 1.0, 0);
        }
        if b.is_multiple_of(48) {
            let c = ((b / 48) % 4) as u8;
            let old = (c + 3) % 4;
            for k in 0..20 {
                if b > 0 {
                    e.note_off(43 + old * 2 + k * 2, (k * 5) as u32);
                }
                e.note_on(43 + c * 2 + k * 2, 1.0, (k * 5 + 2) as u32);
            }
        }
    });
    for (name, (mean, worst)) in [
        ("idle", idle),
        ("10-key chord", chord),
        ("heavy 20+2", heavy),
    ] {
        println!("{name:>13}: {mean:8.3} us/block mean, {worst:8.3} worst");
    }
}
