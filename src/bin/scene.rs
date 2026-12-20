//! Render one held chord from a fresh engine (all wheels at phase 0), all
//! drawbars out, 2000 blocks of 64: `scene <out.bin> 60,64,67`. Two engines
//! started this way can be compared sample by sample (oscairn/organ#1).
use oscairn_organ::dsp::Engine;
use oscairn_organ::params::{Params, VOLUME};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let keys: Vec<u8> = a[2].split(',').map(|k| k.parse().unwrap()).collect();
    let mut e = Engine::new();
    e.activate(48000.0, &oscairn_organ::voicing::Voicing::default());
    let p = Params::new();
    for i in 0..9 {
        p.set(i, 8);
    }
    p.set(VOLUME, 1_000_000);
    for &k in &keys {
        e.note_on(k, 1.0, 0);
    }
    let mut out = Vec::new();
    let mut l = [0.0f32; 64];
    let mut r = [0.0f32; 64];
    for _ in 0..2000 {
        e.render(&p, &mut l, &mut r);
        for s in 0..64 {
            out.extend_from_slice(&l[s].to_le_bytes());
            out.extend_from_slice(&r[s].to_le_bytes());
        }
    }
    std::fs::write(&a[1], out).unwrap();
}
