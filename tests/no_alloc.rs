//! The render path allocates nothing (oscairn/organ#2): note events and
//! blocks with table wheels, sampled clicks and the transistor generator run
//! under a counting allocator.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use oscairn_organ::dsp::Engine;
use oscairn_organ::params::{Params, PERC_ENABLE, VOLUME};
use oscairn_organ::voicing::{MemoryClickBank, Voicing, Wave};

struct Counting;
static ALLOCS: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        ALLOCS.fetch_add(1, Ordering::Relaxed);
        System.alloc(l)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        System.dealloc(p, l)
    }
}

#[global_allocator]
static A: Counting = Counting;

#[test]
fn render_allocates_nothing() {
    let bank = MemoryClickBank {
        sample_rate: 44100.0,
        on: vec![vec![0.5; 300]; 128],
        off: vec![vec![-0.5; 200]; 128],
    };
    let mut v = Voicing::default();
    for wave in &mut v.wave[..12] {
        *wave = Wave::Cycle((0..64).map(|i| if i < 32 { 1.0 } else { -1.0 }).collect());
    }
    v.leakage[20] = 0.1;
    v.sample_click = 1.0;
    // The compartment crosstalk path (oscairn/organ#2) must not allocate
    // either: it rebuilds the per-wheel gains on the audio thread.
    v.compartment_crosstalk = 0.01;
    v.clicks = Some(&bank);
    let mut e = Box::new(Engine::new());
    e.activate(48000.0, &v);
    let p = Params::new();
    for d in 0..9 {
        p.set(d, 8);
    }
    p.set(VOLUME, 1_000_000);
    p.set(PERC_ENABLE, 1);
    let (mut l, mut r) = ([0.0f32; 128], [0.0f32; 128]);
    let before = ALLOCS.load(Ordering::Relaxed);
    for b in 0..400u32 {
        // The second half runs the transistor generator with its pitch vibrato.
        if b == 200 {
            p.set(oscairn_organ::params::GENERATOR, 1);
            p.set(oscairn_organ::params::VIBRATO, 7);
        }
        // The voicing choice is read in the render path and switches the
        // prepared voicings without allocating.
        if b == 250 {
            p.set(oscairn_organ::params::VOICING, 1);
        }
        if b == 300 {
            p.set(oscairn_organ::params::VOICING, 0);
        }
        // The out-of-range mode is read in the render path and rebuilds the
        // tap table without allocating.
        if b == 350 {
            p.set(oscairn_organ::params::OUT_OF_RANGE, 1);
        }
        if b == 375 {
            p.set(oscairn_organ::params::OUT_OF_RANGE, 0);
        }
        for k in 0..20u8 {
            if (b + k as u32).is_multiple_of(7) {
                e.note_on(36 + k * 3, 1.0, k as u32 * 5);
            }
            if (b + k as u32).is_multiple_of(11) {
                e.note_off(36 + k * 3, k as u32 * 3);
            }
        }
        e.render(&p, &mut l, &mut r);
    }
    assert_eq!(
        ALLOCS.load(Ordering::Relaxed) - before,
        0,
        "render or a note event allocated"
    );
}
