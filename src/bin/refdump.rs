//! Temporary reference renderer (not committed).
use oscairn_organ::dsp::Engine;
use oscairn_organ::params::{Params, PERC_ENABLE, PERC_HARMONIC, PERC_TRIGGER, VIBRATO, VOLUME};

fn main() {
    let mut out: Vec<u32> = Vec::new();
    let mut e = Engine::new();
    e.activate(48000.0, &oscairn_organ::voicing::Voicing::default());
    let p = Params::new();
    for i in 0..9 {
        p.set(i, 8);
    }
    p.set(VOLUME, 1_000_000);
    p.set(PERC_ENABLE, 1);
    p.set(PERC_TRIGGER, 1);
    p.set(VIBRATO, 4);
    let mut l = [0.0f32; 64];
    let mut r = [0.0f32; 64];
    let mut push = |e: &mut Engine, n: usize, out: &mut Vec<u32>| {
        for _ in 0..n {
            e.render(&p, &mut l, &mut r);
            for s in 0..64 {
                out.push(l[s].to_bits());
                out.push(r[s].to_bits());
            }
        }
    };
    push(&mut e, 100, &mut out);
    for k in [36u8, 48, 52, 55, 60, 64, 67, 72, 76, 79] {
        e.note_on(k, 1.0, 0);
    }
    push(&mut e, 2000, &mut out);
    for k in [36u8, 48, 52, 55, 60, 64, 67, 72, 76, 79] {
        e.note_off(k, 0);
    }
    push(&mut e, 2000, &mut out);
    p.set(VIBRATO, 1);
    p.set(PERC_HARMONIC, 0);
    e.note_on(60, 1.0, 0);
    push(&mut e, 3000, &mut out);
    e.note_off(60, 0);
    push(&mut e, 3000, &mut out);
    p.set(VIBRATO, 0);
    p.set(PERC_ENABLE, 0);
    e.note_on(96, 1.0, 0);
    e.note_on(36, 1.0, 0);
    push(&mut e, 2000, &mut out);
    e.note_off(96, 0);
    e.note_off(36, 0);
    push(&mut e, 4000, &mut out);
    push(&mut e, 8000, &mut out);
    let path = std::env::args().nth(1).expect("path");
    let bytes: Vec<u8> = out.iter().flat_map(|v| v.to_le_bytes()).collect();
    std::fs::write(path, bytes).unwrap();
    eprintln!("wrote {} frames", out.len() / 2);
}
