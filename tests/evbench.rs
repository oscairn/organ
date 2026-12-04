//! Worst single block: 61 note events at 61 sample offsets (61 segments).
//! `cargo test --release --test evbench -- --nocapture`

use oscairn_organ::dsp::Engine;
use oscairn_organ::params::{Params, VOLUME};
#[test]
fn bench_event_storm() {
    let mut engine = Engine::new();
    engine.activate(48000.0, &oscairn_organ::voicing::Voicing::default());
    let params = Params::new();
    for i in 0..9 { params.set(i, 8); }
    params.set(VOLUME, 1_000_000);
    let mut l = [0.0f32; 128];
    let mut r = [0.0f32; 128];
    let mut best = f64::MAX;
    for round in 0..200 {
        // 61 note-ons at 61 offsets in one block, then 61 note-offs likewise.
        for k in 0..61u8 { if round % 2 == 0 { engine.note_on(36 + k, 1.0, 2 * k as u32); } else { engine.note_off(36 + k, 2 * k as u32); } }
        let t = std::time::Instant::now();
        engine.render(&params, &mut l, &mut r);
        best = best.min(t.elapsed().as_secs_f64() * 1e6);
        for _ in 0..8 { engine.render(&params, &mut l, &mut r); }
    }
    println!("bench event storm: {best:.3} us for the block");
}
