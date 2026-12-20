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
    // Both checks run sequentially in this single test so no other test thread
    // (or the test harness reporting another test) can increment ALLOCS while
    // the audio thread is measured.
    check_voicing_swap_alloc();
    check_clap_item_choice_alloc();
}

fn check_voicing_swap_alloc() {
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

fn check_clap_item_choice_alloc() {
    use std::ffi::{c_char, CString};

    use clap_sys::audio_buffer::clap_audio_buffer;
    use clap_sys::events::{clap_event_header, clap_input_events, clap_output_events};
    use clap_sys::factory::plugin_factory::clap_plugin_factory;
    use clap_sys::factory::plugin_factory::CLAP_PLUGIN_FACTORY_ID;
    use clap_sys::process::clap_process;
    use oscairn_organ::clap::{
        clap_entry, OscairnItem, OscairnPluginItemChoice, OSCAIRN_EXT_ITEM_CHOICE, PLUGIN_ID,
        VOICING_PICKER_ID,
    };
    use oscairn_organ::model;

    unsafe extern "C" fn empty_size(_: *const clap_input_events) -> u32 {
        0
    }
    unsafe extern "C" fn empty_get(
        _: *const clap_input_events,
        _: u32,
    ) -> *const clap_event_header {
        std::ptr::null()
    }
    unsafe extern "C" fn drop_push(
        _: *const clap_output_events,
        _: *const clap_event_header,
    ) -> bool {
        true
    }

    unsafe {
        assert!((clap_entry.init.unwrap())(c"".as_ptr()));
        let factory = (clap_entry.get_factory.unwrap())(CLAP_PLUGIN_FACTORY_ID.as_ptr())
            as *const clap_plugin_factory;
        let p = ((*factory).create_plugin.unwrap())(factory, std::ptr::null(), PLUGIN_ID.as_ptr());
        assert!(((*p).init.unwrap())(p));
        assert!(((*p).activate.unwrap())(p, 48000.0, 1, 128));
        assert!(((*p).start_processing.unwrap())(p));

        let ext = &*(((*p).get_extension.unwrap())(p, OSCAIRN_EXT_ITEM_CHOICE.as_ptr())
            as *const OscairnPluginItemChoice);
        let put = |field: &mut [c_char], text: &str| {
            for (o, b) in field.iter_mut().zip(text.bytes().chain([0])) {
                *o = b as c_char;
            }
        };
        let mut item: OscairnItem = std::mem::zeroed();
        put(&mut item.type_, model::FORMAT);
        put(&mut item.id, "org.oscairn.organ.hammond-b3");
        put(&mut item.name, "Hammond B-3");
        put(&mut item.sha256, "aa");
        put(
            &mut item.path,
            "Models/hammond/Hammond B-3.ovoicing/voicing.json",
        );
        item.version = model::VERSION as u32;

        let picker = CString::new(VOICING_PICKER_ID).unwrap();
        let ty = CString::new(model::FORMAT).unwrap();
        let mut msg = [0 as c_char; 128];
        // Main thread: set_item reads the file and publishes the prepared engine.
        assert!((ext.set_item.unwrap())(
            p,
            picker.as_ptr(),
            ty.as_ptr(),
            &item,
            msg.as_mut_ptr(),
            msg.len() as u32,
        ));

        let (mut l, mut r) = ([0.0f32; 128], [0.0f32; 128]);
        let mut chans = [l.as_mut_ptr(), r.as_mut_ptr()];
        let mut buf = clap_audio_buffer {
            data32: chans.as_mut_ptr(),
            data64: std::ptr::null_mut(),
            channel_count: 2,
            latency: 0,
            constant_mask: 0,
        };
        let ins = clap_input_events {
            ctx: std::ptr::null_mut(),
            size: Some(empty_size),
            get: Some(empty_get),
        };
        let outs = clap_output_events {
            ctx: std::ptr::null_mut(),
            try_push: Some(drop_push),
        };
        let proc = clap_process {
            steady_time: -1,
            frames_count: 128,
            transport: std::ptr::null(),
            audio_inputs: std::ptr::null(),
            audio_outputs: &mut buf,
            audio_inputs_count: 0,
            audio_outputs_count: 1,
            in_events: &ins,
            out_events: &outs,
        };

        // Audio thread: process() takes the swapped engine and renders blocks with zero allocations.
        let before = ALLOCS.load(Ordering::Relaxed);
        for _ in 0..16 {
            ((*p).process.unwrap())(p, &proc);
        }
        let after = ALLOCS.load(Ordering::Relaxed);
        assert_eq!(
            after - before,
            0,
            "audio thread allocated {} times during item-choice process",
            after - before
        );

        // Main thread: reclaim retired engine and switch back to built-in Oscairn.
        ((*p).on_main_thread.unwrap())(p);
        assert!((ext.set_item.unwrap())(
            p,
            picker.as_ptr(),
            ty.as_ptr(),
            std::ptr::null(),
            msg.as_mut_ptr(),
            msg.len() as u32,
        ));
        let before2 = ALLOCS.load(Ordering::Relaxed);
        for _ in 0..8 {
            ((*p).process.unwrap())(p, &proc);
        }
        let after2 = ALLOCS.load(Ordering::Relaxed);
        assert_eq!(
            after2 - before2,
            0,
            "audio thread allocated {} times switching back to built-in",
            after2 - before2
        );

        ((*p).on_main_thread.unwrap())(p);
        ((*p).stop_processing.unwrap())(p);
        ((*p).deactivate.unwrap())(p);
        ((*p).destroy.unwrap())(p);
    }
}
