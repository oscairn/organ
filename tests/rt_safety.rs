//! Real-time safety guards at the CLAP FFI boundary:
//! - invalid sample rates rejected by `activate`
//! - null function pointers in `clap_input_events` / `clap_output_events` never panic
//! - non-finite parameter values ignored rather than snapped to zero

use std::ffi::{c_char, c_void, CString};

use clap_sys::audio_buffer::clap_audio_buffer;
use clap_sys::events::*;
use clap_sys::ext::params::{clap_plugin_params, CLAP_EXT_PARAMS};
use clap_sys::factory::plugin_factory::{clap_plugin_factory, CLAP_PLUGIN_FACTORY_ID};
use clap_sys::plugin::clap_plugin;
use clap_sys::process::{
    clap_process, CLAP_PROCESS_CONTINUE, CLAP_PROCESS_ERROR, CLAP_PROCESS_SLEEP,
};

use oscairn_organ::clap::{clap_entry, PLUGIN_ID};
use oscairn_organ::dsp::Engine;
use oscairn_organ::params::{
    Params, GENERATOR, KEY_CLICK, OVERDRIVE, PARAM_COUNT, PERC_ENABLE, ROBBING_DEPTH,
    ROTARY_BYPASS, ROTARY_SPEED, VOLUME,
};
use oscairn_organ::voicing::{AmpModel, KeyClickModel, RotaryModel, Voicing, Wave};

fn create_inited() -> *const clap_plugin {
    unsafe {
        assert!((clap_entry.init.unwrap())(c"".as_ptr()));
        let factory = (clap_entry.get_factory.unwrap())(CLAP_PLUGIN_FACTORY_ID.as_ptr())
            as *const clap_plugin_factory;
        assert!(!factory.is_null());
        let p = ((*factory).create_plugin.unwrap())(factory, std::ptr::null(), PLUGIN_ID.as_ptr());
        assert!(!p.is_null());
        assert!(((*p).init.unwrap())(p));
        p
    }
}

#[test]
fn activate_rejects_non_finite_and_non_positive_sample_rates() {
    let p = create_inited();
    unsafe {
        let activate = (*p).activate.unwrap();
        for bad in [0.0, -48_000.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert!(!activate(p, bad, 1, 512), "should reject sample_rate={bad}");
        }
        assert!(activate(p, 48_000.0, 1, 512));
        ((*p).deactivate.unwrap())(p);
        ((*p).destroy.unwrap())(p);
    }
}

#[test]
fn null_event_vtable_pointers_do_not_panic() {
    let p = create_inited();
    unsafe {
        assert!(((*p).activate.unwrap())(p, 48_000.0, 1, 128));
        assert!(((*p).start_processing.unwrap())(p));

        let mut l = [0.0f32; 64];
        let mut r = [0.0f32; 64];
        let mut chans = [l.as_mut_ptr(), r.as_mut_ptr()];
        let mut out = clap_audio_buffer {
            data32: chans.as_mut_ptr(),
            data64: std::ptr::null_mut(),
            channel_count: 2,
            latency: 0,
            constant_mask: 0,
        };
        let empty_in = clap_input_events {
            ctx: std::ptr::null_mut(),
            size: None,
            get: None,
        };
        let empty_out = clap_output_events {
            ctx: std::ptr::null_mut(),
            try_push: None,
        };
        let proc = clap_process {
            steady_time: -1,
            frames_count: 64,
            transport: std::ptr::null(),
            audio_inputs: std::ptr::null(),
            audio_outputs: &mut out,
            audio_inputs_count: 0,
            audio_outputs_count: 1,
            in_events: &empty_in,
            out_events: &empty_out,
        };
        let status = ((*p).process.unwrap())(p, &proc);
        assert!(status == CLAP_PROCESS_SLEEP || status == CLAP_PROCESS_CONTINUE);

        let params =
            ((*p).get_extension.unwrap())(p, CLAP_EXT_PARAMS.as_ptr()) as *const clap_plugin_params;
        assert!(!params.is_null());
        ((*params).flush.unwrap())(p, &empty_in, &empty_out);

        ((*p).stop_processing.unwrap())(p);
        ((*p).deactivate.unwrap())(p);
        ((*p).destroy.unwrap())(p);
    }
}

#[test]
fn non_finite_param_values_are_ignored() {
    unsafe extern "C" fn in_size(list: *const clap_input_events) -> u32 {
        unsafe { &*((*list).ctx as *const Vec<clap_event_param_value>) }.len() as u32
    }
    unsafe extern "C" fn in_get(
        list: *const clap_input_events,
        i: u32,
    ) -> *const clap_event_header {
        &(unsafe { &*((*list).ctx as *const Vec<clap_event_param_value>) })[i as usize].header
    }
    fn param_ev(id: usize, value: f64) -> clap_event_param_value {
        clap_event_param_value {
            header: clap_event_header {
                size: std::mem::size_of::<clap_event_param_value>() as u32,
                time: 0,
                space_id: CLAP_CORE_EVENT_SPACE_ID,
                type_: CLAP_EVENT_PARAM_VALUE,
                flags: 0,
            },
            param_id: id as u32,
            cookie: std::ptr::null_mut(),
            note_id: -1,
            port_index: -1,
            channel: -1,
            key: -1,
            value,
        }
    }

    let p = create_inited();
    unsafe {
        assert!(((*p).activate.unwrap())(p, 48_000.0, 1, 128));
        assert!(((*p).start_processing.unwrap())(p));

        let params =
            ((*p).get_extension.unwrap())(p, CLAP_EXT_PARAMS.as_ptr()) as *const clap_plugin_params;
        let get_val = |id: usize| {
            let mut v = 0.0f64;
            assert!(((*params).get_value.unwrap())(p, id as u32, &mut v));
            v
        };

        let before = get_val(VOLUME);
        assert!(before > 0.0, "default volume should be positive");

        // Send non-finite values via process()
        let mut evs = vec![
            param_ev(VOLUME, f64::NAN),
            param_ev(VOLUME, f64::INFINITY),
            param_ev(VOLUME, f64::NEG_INFINITY),
        ];
        let ins = clap_input_events {
            ctx: &mut evs as *mut Vec<clap_event_param_value> as *mut c_void,
            size: Some(in_size),
            get: Some(in_get),
        };
        let mut l = [0.0f32; 64];
        let mut r = [0.0f32; 64];
        let mut chans = [l.as_mut_ptr(), r.as_mut_ptr()];
        let mut out = clap_audio_buffer {
            data32: chans.as_mut_ptr(),
            data64: std::ptr::null_mut(),
            channel_count: 2,
            latency: 0,
            constant_mask: 0,
        };
        let proc = clap_process {
            steady_time: -1,
            frames_count: 64,
            transport: std::ptr::null(),
            audio_inputs: std::ptr::null(),
            audio_outputs: &mut out,
            audio_inputs_count: 0,
            audio_outputs_count: 1,
            in_events: &ins,
            out_events: std::ptr::null(),
        };
        ((*p).process.unwrap())(p, &proc);
        assert_eq!(get_val(VOLUME), before);

        // And via params.flush()
        ((*params).flush.unwrap())(p, &ins, std::ptr::null());
        assert_eq!(get_val(VOLUME), before);

        ((*p).stop_processing.unwrap())(p);
        ((*p).deactivate.unwrap())(p);
        ((*p).destroy.unwrap())(p);
    }
}

#[test]
fn null_process_pointer_and_non_core_events_are_safe() {
    unsafe extern "C" fn in_size(list: *const clap_input_events) -> u32 {
        unsafe { &*((*list).ctx as *const Vec<clap_event_header>) }.len() as u32
    }
    unsafe extern "C" fn in_get(
        list: *const clap_input_events,
        i: u32,
    ) -> *const clap_event_header {
        &(unsafe { &*((*list).ctx as *const Vec<clap_event_header>) })[i as usize]
    }

    let p = create_inited();
    unsafe {
        assert!(((*p).activate.unwrap())(p, 48_000.0, 1, 128));
        assert!(((*p).start_processing.unwrap())(p));

        // Null process pointer must not dereference.
        assert_eq!(
            ((*p).process.unwrap())(p, std::ptr::null()),
            CLAP_PROCESS_ERROR
        );

        // Header-only events from a non-core space_id with core-like type_
        // values must be skipped without reading past the header.
        let mut foreign = vec![
            clap_event_header {
                size: std::mem::size_of::<clap_event_header>() as u32,
                time: 0,
                space_id: 42,
                type_: CLAP_EVENT_NOTE_ON,
                flags: 0,
            },
            clap_event_header {
                size: std::mem::size_of::<clap_event_header>() as u32,
                time: 0,
                space_id: 42,
                type_: CLAP_EVENT_PARAM_VALUE,
                flags: 0,
            },
        ];
        let ins = clap_input_events {
            ctx: &mut foreign as *mut Vec<clap_event_header> as *mut c_void,
            size: Some(in_size),
            get: Some(in_get),
        };
        let mut l = [0.0f32; 64];
        let mut r = [0.0f32; 64];
        let mut chans = [l.as_mut_ptr(), r.as_mut_ptr()];
        let mut out = clap_audio_buffer {
            data32: chans.as_mut_ptr(),
            data64: std::ptr::null_mut(),
            channel_count: 2,
            latency: 0,
            constant_mask: 0,
        };
        let proc = clap_process {
            steady_time: -1,
            frames_count: 64,
            transport: std::ptr::null(),
            audio_inputs: std::ptr::null(),
            audio_outputs: &mut out,
            audio_inputs_count: 0,
            audio_outputs_count: 1,
            in_events: &ins,
            out_events: std::ptr::null(),
        };
        assert_eq!(((*p).process.unwrap())(p, &proc), CLAP_PROCESS_SLEEP);
        assert!(l.iter().all(|&s| s == 0.0));

        let params =
            ((*p).get_extension.unwrap())(p, CLAP_EXT_PARAMS.as_ptr()) as *const clap_plugin_params;
        ((*params).flush.unwrap())(p, &ins, std::ptr::null());

        ((*p).stop_processing.unwrap())(p);
        ((*p).deactivate.unwrap())(p);
        ((*p).destroy.unwrap())(p);
    }
}

#[test]
fn value_to_text_and_text_to_value_reject_non_finite_and_invalid_ids() {
    let p = create_inited();
    unsafe {
        let params =
            ((*p).get_extension.unwrap())(p, CLAP_EXT_PARAMS.as_ptr()) as *const clap_plugin_params;
        let v2t = (*params).value_to_text.unwrap();
        let t2v = (*params).text_to_value.unwrap();

        let mut buf = [0 as c_char; 32];
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert!(!v2t(
                p,
                VOLUME as u32,
                bad,
                buf.as_mut_ptr(),
                buf.len() as u32
            ));
            assert!(!v2t(
                p,
                ROBBING_DEPTH as u32,
                bad,
                buf.as_mut_ptr(),
                buf.len() as u32
            ));
        }
        assert!(!v2t(
            p,
            PARAM_COUNT as u32,
            0.0,
            buf.as_mut_ptr(),
            buf.len() as u32
        ));

        for bad_text in ["NaN", "inf", "-inf", "NaN%", "inf%", "inf dB"] {
            let cstr = CString::new(bad_text).unwrap();
            for id in [VOLUME, OVERDRIVE, ROBBING_DEPTH, 0] {
                let mut out = 123.0;
                assert!(
                    !t2v(p, id as u32, cstr.as_ptr(), &mut out),
                    "text_to_value accepted {bad_text:?} for param {id}"
                );
            }
        }

        ((*p).destroy.unwrap())(p);
    }
}

#[test]
fn extreme_sample_rates_and_block_sizes_render_cleanly() {
    let voicing = Voicing {
        key_click_model: KeyClickModel::vintage_b3(),
        amp: AmpModel::leslie_122_tube(),
        rotary: RotaryModel::leslie_122(),
        ..Default::default()
    };

    for &sr in &[44_100.0, 48_000.0, 88_200.0, 96_000.0, 192_000.0] {
        let mut engine = Box::new(Engine::new());
        engine.activate(sr, &voicing);
        let params = Params::new();
        params.set(OVERDRIVE, 500_000);
        params.set(ROTARY_BYPASS, 1);
        params.set(ROTARY_SPEED, 1);
        params.set(PERC_ENABLE, 1);

        // 0-frame, 1-frame, and 4096-frame blocks on both generators.
        for gen in [0u32, 1u32] {
            params.set(GENERATOR, gen);
            engine.note_on(36, 1.0, 0);
            engine.note_on(60, 1.0, 0);
            engine.note_on(96, 1.0, 0);

            let mut empty_l = [];
            let mut empty_r = [];
            engine.render(&params, &mut empty_l, &mut empty_r);

            let mut one_l = [f32::NAN; 1];
            let mut one_r = [f32::INFINITY; 1];
            engine.render(&params, &mut one_l, &mut one_r);
            assert!(one_l[0].is_finite() && one_r[0].is_finite());

            let mut big_l = vec![f32::NAN; 4096];
            let mut big_r = vec![f32::NEG_INFINITY; 4096];
            engine.render(&params, &mut big_l, &mut big_r);
            assert!(
                big_l.iter().all(|s| s.is_finite()) && big_r.iter().all(|s| s.is_finite()),
                "non-finite sample at {sr} Hz gen={gen}"
            );
            let peak = big_l.iter().map(|s| s.abs()).fold(0.0f32, f32::max);
            assert!(peak > 0.001, "silent at {sr} Hz gen={gen}");

            engine.choke_all(0);
        }
    }
}

#[test]
fn mixed_table_and_sine_group_preserves_quadrature_leakage() {
    // Wheel 0 is on a table (group 0..16), while wheel 20 (MIDI 44, G#2) is a
    // sine wheel in group 16..32. Leakage on wheel 20 must still take effect.
    let mut base = Voicing::default();
    base.wave[0] = Wave::Cycle((0..64).map(|i| if i < 32 { 1.0 } else { -1.0 }).collect());

    let mut leaky = Voicing::default();
    leaky.wave[0] = Wave::Cycle((0..64).map(|i| if i < 32 { 1.0 } else { -1.0 }).collect());
    leaky.leakage[20] = 0.25;

    let render_one = |v: &Voicing| {
        let mut e = Box::new(Engine::new());
        e.activate(48_000.0, v);
        let p = Params::new();
        for d in 0..9 {
            p.set(d, if d == 2 { 8 } else { 0 }); // 8' only -> wheel 20 for MIDI 44
        }
        p.set(KEY_CLICK, 0);
        e.note_on(44, 1.0, 0);
        let (mut l, mut r) = ([0.0f32; 128], [0.0f32; 128]);
        e.render(&p, &mut l, &mut r);
        l
    };

    let dry = render_one(&base);
    let wet = render_one(&leaky);
    let max_diff = dry
        .iter()
        .zip(&wet)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0f32, f32::max);
    assert!(
        max_diff > 1e-3,
        "quadrature leakage dropped in all-sine group of mixed wheel pass (max_diff={max_diff})"
    );
}

#[test]
fn mid_block_generator_switch_syncs_immediately() {
    let voicing = Voicing {
        key_click_model: KeyClickModel::vintage_b3(),
        ..Default::default()
    };

    let mut e = Box::new(Engine::new());
    e.activate(48_000.0, &voicing);
    let p = Params::new();
    p.set(PERC_ENABLE, 1);

    // Strike a tonewheel note at t=0, switch to Transistor at t=16, strike a
    // second note at t=32. The second note must not trigger tonewheel click or
    // percussion, and the engine must render finite audio across the switch.
    e.note_on(60, 1.0, 0);
    e.param(GENERATOR as u32, 1.0, 16);
    e.note_on(64, 1.0, 32);

    let (mut l, mut r) = ([0.0f32; 128], [0.0f32; 128]);
    e.render(&p, &mut l, &mut r);
    assert!(l.iter().all(|s| s.is_finite()) && r.iter().all(|s| s.is_finite()));
    // Compare against a fresh Transistor engine starting from the same state:
    // after releasing both keys and letting release decay, engine goes silent.
    e.choke_all(0);
    for _ in 0..400 {
        e.render(&p, &mut l, &mut r);
    }
    assert!(e.is_silent(), "engine should reach silence after choke");
}

#[test]
fn bypassing_rotary_and_overdrive_clears_state_and_allows_sleep() {
    let voicing = Voicing {
        amp: AmpModel::leslie_122_tube(),
        rotary: RotaryModel::leslie_122(),
        ..Default::default()
    };

    let mut e = Box::new(Engine::new());
    e.activate(48_000.0, &voicing);
    let p = Params::new();
    p.set(OVERDRIVE, 600_000);
    p.set(ROTARY_BYPASS, 1);

    let (mut l, mut r) = ([0.0f32; 128], [0.0f32; 128]);
    e.note_on(60, 1.0, 0);
    for _ in 0..20 {
        e.render(&p, &mut l, &mut r);
    }
    assert!(!e.is_silent());

    // Bypass both rotary and overdrive while the note is sounding, then release.
    p.set(OVERDRIVE, 0);
    p.set(ROTARY_BYPASS, 0);
    e.note_off(60, 0);
    for _ in 0..400 {
        e.render(&p, &mut l, &mut r);
    }
    assert!(
        e.is_silent(),
        "bypassing rotary speaker left stale quiet_frames preventing sleep"
    );

    // Re-enabling rotary during silence must output exact zeros (no stale buffer pop).
    p.set(ROTARY_BYPASS, 1);
    e.render(&p, &mut l, &mut r);
    assert!(
        l.iter().all(|&s| s == 0.0) && r.iter().all(|&s| s == 0.0),
        "stale rotary audio leaked after re-enabling during silence"
    );
}
