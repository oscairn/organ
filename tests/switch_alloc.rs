//! A voicing model switch allocates nothing on the audio thread
//! (oscairn/organ#2): the main thread prepares the engine and offers it
//! through `VoicingSwap`; the audio thread's take and the blocks after it run
//! under a counting allocator. In its own test binary, so no other test's
//! allocations are counted.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use oscairn_organ::dsp::{Engine, VoicingSwap};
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
fn a_model_switch_mid_note_allocates_nothing_on_the_audio_thread() {
    // The new model has everything the swap moves: table wheels, leakage,
    // crosstalk, a taper and sampled clicks (a Vec, swapped by pointer).
    let bank = MemoryClickBank {
        sample_rate: 44100.0,
        on: vec![vec![0.5; 300]; 128],
        off: vec![vec![-0.5; 200]; 128],
    };
    let mut to = oscairn_organ::model::read(std::path::Path::new(
        "Models/hammond/Hammond B-3.ovoicing/voicing.json",
    ))
    .unwrap()
    .voicing;
    for wave in &mut to.wave[..12] {
        *wave = Wave::Cycle((0..64).map(|i| if i < 32 { 1.0 } else { -1.0 }).collect());
    }
    to.leakage[20] = 0.1;
    to.sample_click = 1.0;
    to.clicks = Some(&bank);
    let swap = VoicingSwap::new();
    let mut e = Box::new(Engine::new());
    e.activate(48000.0, &Voicing::default());
    let p = Params::new();
    p.set(VOLUME, 1_000_000);
    p.set(PERC_ENABLE, 1);
    let (mut l, mut r) = ([0.0f32; 128], [0.0f32; 128]);
    for k in [36, 48, 60, 64, 67] {
        e.note_on(k, 1.0, 0);
    }
    for _ in 0..20 {
        e.render(&p, &mut l, &mut r);
    }
    // Main thread: prepare and offer.
    let mut prepared = Box::new(Engine::new());
    prepared.activate(48000.0, &to);
    swap.publish(prepared);

    let before = ALLOCS.load(Ordering::Relaxed);
    // Audio thread: take it mid-note and keep playing, with note events.
    swap.take_into(&mut e);
    for b in 0..100u32 {
        if b == 10 {
            e.note_off(48, 0);
            e.note_on(72, 1.0, 5);
        }
        e.render(&p, &mut l, &mut r);
    }
    // A second take finds nothing.
    swap.take_into(&mut e);
    let after = ALLOCS.load(Ordering::Relaxed);
    assert_eq!(
        after - before,
        0,
        "the audio thread allocated {} times",
        after - before
    );
    // Main thread: the old voicing is dropped here, off the audio thread.
    swap.clear();
}
