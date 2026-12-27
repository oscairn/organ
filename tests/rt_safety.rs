//! Real-time safety guards at the CLAP FFI boundary:
//! - invalid sample rates rejected by `activate`
//! - null function pointers in `clap_input_events` / `clap_output_events` never panic
//! - non-finite parameter values ignored rather than snapped to zero

use std::ffi::c_void;

use clap_sys::audio_buffer::clap_audio_buffer;
use clap_sys::events::*;
use clap_sys::ext::params::{clap_plugin_params, CLAP_EXT_PARAMS};
use clap_sys::factory::plugin_factory::{clap_plugin_factory, CLAP_PLUGIN_FACTORY_ID};
use clap_sys::plugin::clap_plugin;
use clap_sys::process::{clap_process, CLAP_PROCESS_CONTINUE, CLAP_PROCESS_SLEEP};

use oscairn_organ::clap::{clap_entry, PLUGIN_ID};
use oscairn_organ::params::VOLUME;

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
