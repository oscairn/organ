//! Render tests through the CLAP entry points: parameters and notes go in as
//! host events through `process` (and `flush`), audio comes out of the
//! plugin's output buffer, as on the keyboard (oscairn/organ#1).

use super::*;
use crate::params::*;
use clap_sys::audio_buffer::clap_audio_buffer;

const SR: f64 = 48000.0;
const BLOCK: usize = 128;

enum Ev {
    Note(clap_event_note),
    Param(clap_event_param_value),
    Midi(clap_event_midi),
}

impl Ev {
    fn header(&self) -> &clap_event_header {
        match self {
            Ev::Note(e) => &e.header,
            Ev::Param(e) => &e.header,
            Ev::Midi(e) => &e.header,
        }
    }
}

fn choke(key: i16, time: u32) -> Ev {
    Ev::Note(clap_event_note {
        header: header(
            CLAP_EVENT_NOTE_CHOKE,
            std::mem::size_of::<clap_event_note>(),
            time,
        ),
        note_id: -1,
        port_index: 0,
        channel: 0,
        key,
        velocity: 0.0,
    })
}

fn midi_cc(cc: u8, val: u8, time: u32) -> Ev {
    Ev::Midi(clap_event_midi {
        header: header(
            CLAP_EVENT_MIDI,
            std::mem::size_of::<clap_event_midi>(),
            time,
        ),
        port_index: 0,
        data: [0xB0, cc, val],
    })
}

fn header(ty: u16, size: usize, time: u32) -> clap_event_header {
    clap_event_header {
        size: size as u32,
        time,
        space_id: CLAP_CORE_EVENT_SPACE_ID,
        type_: ty,
        flags: 0,
    }
}

fn on(key: i16, time: u32) -> Ev {
    Ev::Note(clap_event_note {
        header: header(
            CLAP_EVENT_NOTE_ON,
            std::mem::size_of::<clap_event_note>(),
            time,
        ),
        note_id: -1,
        port_index: 0,
        channel: 0,
        key,
        velocity: 1.0,
    })
}

fn off(key: i16, time: u32) -> Ev {
    match on(key, time) {
        Ev::Note(mut e) => {
            e.header.type_ = CLAP_EVENT_NOTE_OFF;
            Ev::Note(e)
        }
        _ => unreachable!(),
    }
}

fn param(id: usize, value: f64) -> Ev {
    Ev::Param(clap_event_param_value {
        header: header(
            CLAP_EVENT_PARAM_VALUE,
            std::mem::size_of::<clap_event_param_value>(),
            0,
        ),
        param_id: id as clap_id,
        cookie: std::ptr::null_mut(),
        note_id: -1,
        port_index: -1,
        channel: -1,
        key: -1,
        value,
    })
}

unsafe extern "C" fn in_size(list: *const clap_input_events) -> u32 {
    (&*((*list).ctx as *const Vec<Ev>)).len() as u32
}

unsafe extern "C" fn in_get(list: *const clap_input_events, i: u32) -> *const clap_event_header {
    (&*((*list).ctx as *const Vec<Ev>))[i as usize].header()
}

unsafe extern "C" fn out_push(
    _list: *const clap_output_events,
    _e: *const clap_event_header,
) -> bool {
    true
}

/// Takes every event and keeps the keys of the NOTE_ENDs in the `Vec` at `ctx`.
unsafe extern "C" fn out_ends(
    list: *const clap_output_events,
    e: *const clap_event_header,
) -> bool {
    if (*e).type_ == CLAP_EVENT_NOTE_END {
        (&mut *((*list).ctx as *mut Vec<i16>)).push((*(e as *const clap_event_note)).key);
    }
    true
}

/// One plugin made, activated and processing, as the host does.
struct Host {
    p: *const clap_plugin,
    sr: f64,
}

impl Host {
    fn new() -> Self {
        Self::at(SR)
    }

    /// The same host at another sample rate.
    fn at(sr: f64) -> Self {
        Self::with(std::ptr::null(), sr)
    }

    /// A plugin made with `host` (null: none) at `sr`.
    fn with(host: *const clap_host, sr: f64) -> Self {
        let p = unsafe { factory_create(&FACTORY, host, PLUGIN_ID.as_ptr()) };
        unsafe {
            assert!(plugin_init(p));
            assert!(plugin_activate(p, sr, 1, 4096));
            assert!(plugin_start_processing(p));
        }
        Host { p, sr }
    }

    /// Run one `process` call of `frames` with `events`; the left channel.
    fn block(&mut self, frames: usize, events: Vec<Ev>) -> Vec<f32> {
        self.block_ends(frames, events, &mut Vec::new())
    }

    /// The keys of every NOTE_END in `seconds` of audio with no input.
    fn ends(&mut self, seconds: f64) -> Vec<i16> {
        let mut ends = Vec::new();
        for _ in 0..(seconds * self.sr) as usize / BLOCK {
            self.block_ends(BLOCK, Vec::new(), &mut ends);
        }
        ends
    }

    /// `block`, with the key of every NOTE_END added to `ends`.
    fn block_ends(&mut self, frames: usize, mut events: Vec<Ev>, ends: &mut Vec<i16>) -> Vec<f32> {
        let mut l = vec![0.0f32; frames];
        let mut r = vec![0.0f32; frames];
        let mut chans = [l.as_mut_ptr(), r.as_mut_ptr()];
        let mut buf = clap_audio_buffer {
            data32: chans.as_mut_ptr(),
            data64: std::ptr::null_mut(),
            channel_count: 2,
            latency: 0,
            constant_mask: 0,
        };
        let ins = clap_input_events {
            ctx: &mut events as *mut Vec<Ev> as *mut c_void,
            size: Some(in_size),
            get: Some(in_get),
        };
        let outs = clap_output_events {
            ctx: ends as *mut Vec<i16> as *mut c_void,
            try_push: Some(out_ends),
        };
        let proc = clap_process {
            steady_time: -1,
            frames_count: frames as u32,
            transport: std::ptr::null(),
            audio_inputs: std::ptr::null(),
            audio_outputs: &mut buf,
            audio_inputs_count: 0,
            audio_outputs_count: 1,
            in_events: &ins,
            out_events: &outs,
        };
        unsafe { plugin_process(self.p, &proc) };
        l
    }

    /// Process `seconds` of audio, the events in the first block.
    fn run(&mut self, seconds: f64, events: Vec<Ev>) -> Vec<f32> {
        let total = (seconds * self.sr) as usize;
        let mut out = self.block(BLOCK.min(total), events);
        while out.len() < total {
            out.extend(self.block(BLOCK.min(total - out.len()), Vec::new()));
        }
        out
    }

    /// Set parameters through `flush`, as a host does while it is not processing.
    fn flush(&mut self, events: Vec<Ev>) {
        let mut events = events;
        let ins = clap_input_events {
            ctx: &mut events as *mut Vec<Ev> as *mut c_void,
            size: Some(in_size),
            get: Some(in_get),
        };
        let outs = clap_output_events {
            ctx: std::ptr::null_mut(),
            try_push: Some(out_push),
        };
        unsafe { params_flush(self.p, &ins, &outs) };
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        unsafe { plugin_destroy(self.p) };
    }
}

/// Drawbar settings as host events, from a registration string like "888000000".
fn drawbars(reg: &str) -> Vec<Ev> {
    reg.bytes()
        .enumerate()
        .map(|(i, b)| param(DRAWBAR_BASE + i, (b - b'0') as f64))
        .collect()
}

/// Amplitude of the component at `hz` in `x` (Goertzel, normalized).
fn tone(x: &[f32], hz: f64) -> f64 {
    tone_at(x, hz, SR)
}

/// The same at another sample rate.
fn tone_at(x: &[f32], hz: f64, sr: f64) -> f64 {
    let w = 2.0 * std::f64::consts::PI * hz / sr;
    let (mut s1, mut s2) = (0.0f64, 0.0f64);
    for &v in x {
        let s = v as f64 + 2.0 * w.cos() * s1 - s2;
        s2 = s1;
        s1 = s;
    }
    (s1 * s1 + s2 * s2 - 2.0 * w.cos() * s1 * s2).sqrt() * 2.0 / x.len() as f64
}

fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|&v| (v as f64) * (v as f64)).sum::<f64>() / x.len() as f64).sqrt()
}

fn peak(x: &[f32]) -> f64 {
    x.iter().fold(0.0f64, |m, &v| m.max(v.abs() as f64))
}

fn db(v: f64) -> f64 {
    20.0 * v.log10()
}

/// Window `[a, b)` seconds of `x`.
fn win(x: &[f32], a: f64, b: f64) -> &[f32] {
    win_at(x, a, b, SR)
}

/// The same at another sample rate.
fn win_at(x: &[f32], a: f64, b: f64, sr: f64) -> &[f32] {
    &x[(a * sr) as usize..(b * sr) as usize]
}

/// The 888000000 registration, no key click, the percussion `settings`, then
/// key 60 struck: alone, or (`legato`) while key 48 is held. Returns the
/// output from key 60's strike on.
fn perc_take(settings: &[(usize, f64)], legato: bool) -> Vec<f32> {
    let mut h = Host::new();
    let mut evs = drawbars("888000000");
    evs.push(param(KEY_CLICK, 0.0));
    for &(id, v) in settings {
        evs.push(param(id, v));
    }
    h.run(0.1, evs);
    if legato {
        // Key 48 held first; its own percussion (if any) is let die out.
        h.run(1.0, vec![on(48, 0)]);
    }
    h.run(1.5, vec![on(60, 0)])
}

// Key 60's percussion pitches: the second harmonic (4') and the third (2 2/3').
fn h2() -> f64 {
    crate::wheels::tap_freq(60, 3)
}
fn h3() -> f64 {
    crate::wheels::tap_freq(60, 4)
}

#[test]
fn percussion_on_adds_the_second_harmonic_and_off_does_not() {
    let off_ = perc_take(&[(PERC_ENABLE, 0.0)], false);
    let on_ = perc_take(&[(PERC_ENABLE, 1.0)], false);
    let (a, b) = (
        tone(win(&off_, 0.0, 0.2), h2()),
        tone(win(&on_, 0.0, 0.2), h2()),
    );
    assert!(a < 1e-3, "4' present with the percussion off: {a}");
    assert!(b > 0.01, "percussion on adds no 4': {b}");
}

#[test]
fn percussion_harmonic_picks_the_second_or_the_third() {
    let second = perc_take(&[(PERC_ENABLE, 1.0), (PERC_HARMONIC, 0.0)], false);
    let third = perc_take(&[(PERC_ENABLE, 1.0), (PERC_HARMONIC, 1.0)], false);
    let w = |x: &[f32]| (tone(win(x, 0.0, 0.2), h2()), tone(win(x, 0.0, 0.2), h3()));
    let (s2, s3) = w(&second);
    let (t2, t3) = w(&third);
    assert!(s2 > 10.0 * s3, "2nd: 4' {s2} vs 2 2/3' {s3}");
    assert!(t3 > 10.0 * t2, "3rd: 2 2/3' {t3} vs 4' {t2}");
}

#[test]
fn percussion_decay_slow_rings_longer_than_fast() {
    let fast = perc_take(&[(PERC_ENABLE, 1.0), (PERC_DECAY, 0.0)], false);
    let slow = perc_take(&[(PERC_ENABLE, 1.0), (PERC_DECAY, 1.0)], false);
    let late = |x: &[f32]| tone(win(x, 1.0, 1.4), h2()) / tone(win(x, 0.0, 0.1), h2());
    let (f, s) = (late(&fast), late(&slow));
    assert!(s > 1.5 * f, "slow {s} does not ring longer than fast {f}");
}

#[test]
fn percussion_level_normal_is_louder_than_soft() {
    let soft = perc_take(&[(PERC_ENABLE, 1.0), (PERC_LEVEL, 0.0)], false);
    let normal = perc_take(&[(PERC_ENABLE, 1.0), (PERC_LEVEL, 1.0)], false);
    let (s, n) = (
        tone(win(&soft, 0.0, 0.1), h2()),
        tone(win(&normal, 0.0, 0.1), h2()),
    );
    assert!(n > 1.5 * s, "normal {n} not louder than soft {s}");
}

#[test]
fn single_trigger_sounds_no_percussion_on_a_legato_note_and_multi_does() {
    let single = perc_take(&[(PERC_ENABLE, 1.0), (PERC_TRIGGER, 0.0)], true);
    let multi = perc_take(&[(PERC_ENABLE, 1.0), (PERC_TRIGGER, 1.0)], true);
    let (s, m) = (
        tone(win(&single, 0.0, 0.2), h2()),
        tone(win(&multi, 0.0, 0.2), h2()),
    );
    assert!(
        s < 1e-3,
        "single trigger: a legato note sounded percussion: {s}"
    );
    assert!(
        m > 0.01,
        "multi trigger: a legato note sounded no percussion: {m}"
    );
    // An isolated note sounds it under either trigger.
    let iso = perc_take(&[(PERC_ENABLE, 1.0), (PERC_TRIGGER, 0.0)], false);
    assert!(tone(win(&iso, 0.0, 0.2), h2()) > 0.01);
}

#[test]
fn percussion_on_cuts_the_1_foot_drawbar_on_every_key() {
    // Real B3: with the percussion on, the 1' drawbar is silent, also on a
    // legato note that sounds no percussion and after the percussion decays.
    let take = |perc: f64| {
        let mut h = Host::new();
        let mut evs = drawbars("000000008");
        evs.push(param(KEY_CLICK, 0.0));
        evs.push(param(PERC_ENABLE, perc));
        h.run(0.1, evs);
        h.run(1.0, vec![on(48, 0)]);
        h.run(0.5, vec![on(60, 0)])
    };
    let (off_, on_) = (take(0.0), take(1.0));
    let one_foot = crate::wheels::tap_freq(60, 8);
    let (a, b) = (
        tone(win(&off_, 0.1, 0.5), one_foot),
        tone(win(&on_, 0.1, 0.5), one_foot),
    );
    assert!(
        b < a / 100.0,
        "1' sounds with the percussion on: {b} vs {a} with it off"
    );
}

#[test]
fn parameters_set_through_flush_reach_the_sound() {
    let mut a = Host::new();
    a.flush(drawbars("008000000"));
    let x = a.run(0.3, vec![on(60, 0)]);
    let mut b = Host::new();
    b.flush(drawbars("000800000"));
    let y = b.run(0.3, vec![on(60, 0)]);
    let (f8, f4) = (crate::wheels::tap_freq(60, 2), h2());
    assert!(tone(win(&x, 0.1, 0.3), f8) > 10.0 * tone(win(&x, 0.1, 0.3), f4));
    assert!(tone(win(&y, 0.1, 0.3), f4) > 10.0 * tone(win(&y, 0.1, 0.3), f8));
}

#[test]
fn a_drawbar_moved_while_a_key_is_held_changes_the_sound() {
    let mut h = Host::new();
    h.run(0.05, drawbars("008000000"));
    let before = h.run(0.3, vec![on(60, 0)]);
    let mut evs = drawbars("000800000");
    evs.push(param(KEY_CLICK, 0.0));
    let after = h.run(0.3, evs);
    let f4 = h2();
    assert!(tone(win(&after, 0.1, 0.3), f4) > 100.0 * tone(win(&before, 0.1, 0.3), f4));
}

/// Strike `keys` at once with `reg`, Volume at its default, no click.
fn level_take(reg: &str, keys: &[i16], click: f64) -> Vec<f32> {
    let mut h = Host::new();
    let mut evs = drawbars(reg);
    evs.push(param(KEY_CLICK, click));
    h.run(0.05, evs);
    h.run(2.0, keys.iter().map(|&k| on(k, 0)).collect())
}

const CHORD3: [i16; 3] = [60, 64, 67];
const CHORD10: [i16; 10] = [36, 43, 48, 52, 55, 60, 64, 67, 72, 76];

#[test]
fn output_levels_are_calibrated() {
    let one = level_take("888000000", &[60], 0.0);
    let full3 = level_take("888888888", &CHORD3, 0.0);
    let full10 = level_take("888888888", &CHORD10, 0.0);
    let one_rms = db(rms(win(&one, 0.5, 2.0)));
    let full3_peak = db(peak(&full3));
    let full10_peak = db(peak(&full10));
    eprintln!("888000000 key 60: {one_rms:.1} dBFS RMS; full triad: {full3_peak:.1} dBFS peak; full 10-note: {full10_peak:.1} dBFS peak");
    // Linear summing cannot also put the single note at -18 dBFS RMS: that is
    // 15.6 dB more, and the 10-note chord would then peak near +14 dBFS. The
    // loudness robbing (oscairn/organ#2) is on by default at -9 dB, so the
    // 10-note chord's peak is lower than the -1.7 dBFS it was before: the
    // curve is -4.9998 dB at 10 keys (src/tonegen.c:1885-1914).
    assert!(
        full10_peak < -2.0 && full10_peak > -4.5,
        "10-note full chord: {full10_peak:.1} dBFS peak"
    );
    assert!(
        one_rms > -35.0,
        "single 888000000 note too quiet: {one_rms:.1} dBFS RMS"
    );
}

#[test]
fn key_click_follows_its_level_and_sits_under_the_tone_by_default() {
    // The click is noise in the first ~50 ms; the tone is measured once it has gone.
    let click = |level: f64| {
        let with = level_take("888000000", &[60], level);
        let without = level_take("888000000", &[60], 0.0);
        let d: Vec<f32> = with.iter().zip(&without).map(|(a, b)| a - b).collect();
        (peak(win(&d, 0.0, 0.05)), peak(win(&without, 0.5, 1.0)))
    };
    let (c0, _) = click(0.0);
    assert_eq!(c0, 0.0, "Key Click 0 still clicks");
    let default = INFO[KEY_CLICK].default as f64;
    let (cd, tone_peak) = click(default);
    let (cmax, _) = click(INFO[KEY_CLICK].max);
    eprintln!(
        "click peak at default {default}: {:.1} dB under the tone's peak; at max {:.1} dB",
        db(tone_peak / cd),
        db(tone_peak / cmax)
    );
    assert!(cd > 0.0 && cmax > 2.0 * cd);
    assert!(
        db(tone_peak / cd) > 12.0,
        "default click not well under the tone"
    );
}

#[test]
fn out_of_range_folds_a_key_below_the_manual_or_extends_it() {
    // oscairn/organ#2: MIDI 24 (C1) on the 8' drawbar. Fold plays it at C2's
    // (MIDI 36) pitch, Extend at its own, an octave lower.
    let take = |mode: f64, sr: f64| {
        let mut h = Host::at(sr);
        let mut evs = drawbars("002000000");
        evs.push(param(KEY_CLICK, 0.0));
        evs.push(param(OUT_OF_RANGE, mode));
        h.run(0.1, evs);
        h.run(1.0, vec![on(24, 0)])
    };
    let (f24, f36) = (
        crate::wheels::tap_freq(24, 2),
        crate::wheels::tap_freq(36, 2),
    );
    for sr in [44100.0, 48000.0, 96000.0] {
        let extended = take(0.0, sr);
        let folded = take(1.0, sr);
        let (e24, e36) = (
            tone_at(win_at(&extended, 0.2, 0.9, sr), f24, sr),
            tone_at(win_at(&extended, 0.2, 0.9, sr), f36, sr),
        );
        let (o24, o36) = (
            tone_at(win_at(&folded, 0.2, 0.9, sr), f24, sr),
            tone_at(win_at(&folded, 0.2, 0.9, sr), f36, sr),
        );
        assert!(
            e24 > 10.0 * e36,
            "{sr} Hz Extend: MIDI 24 at {e24} does not sound its own pitch over {e36}"
        );
        assert!(
            o36 > 10.0 * o24,
            "{sr} Hz Fold: MIDI 24 at {o36} does not sound MIDI 36's pitch over {o24}"
        );
    }
}

#[test]
fn a_key_held_through_an_out_of_range_change_still_ends() {
    // The change rebuilds the tap table while the key sounds; the key must
    // still reach silence and be reported ended.
    let mut h = Host::new();
    h.run(0.05, drawbars("888000000"));
    h.run(0.5, vec![on(24, 0)]);
    let mut evs = vec![param(KEY_CLICK, 0.0)];
    evs.push(param(OUT_OF_RANGE, 1.0));
    let during = h.run(0.1, evs);
    // The key is still sounding after the change: the tap table is rebuilt,
    // not the engine.
    assert!(
        peak(win(&during, 0.05, 0.1)) > 1e-4,
        "the change cut the held key"
    );
    h.run(0.1, vec![off(24, 0)]);
    let tail = h.run(2.0, Vec::new());
    let quiet = win(&tail, 1.5, 2.0);
    assert!(
        quiet.iter().all(|&v| v == 0.0),
        "a held key did not end after the change: peak {}",
        peak(quiet)
    );
}

#[test]
fn the_robbing_depth_parameter_reports_its_range_and_default_through_the_clap() {
    // The parameter is continuous with a negative range and a negative
    // default (oscairn/organ#2): the host must read -12..0 dB and -9 dB, not
    // 0..0 and 0, through the CLAP's param info and value text.
    let host = std::ptr::null();
    let p = unsafe { factory_create(&FACTORY, host, PLUGIN_ID.as_ptr()) };
    let id = crate::params::ROBBING_DEPTH as clap_id;
    let mut info = std::mem::MaybeUninit::<clap_param_info>::uninit();
    assert!(unsafe { params_get_info(p, id, info.as_mut_ptr()) });
    let info = unsafe { info.assume_init() };
    assert_eq!(info.id, id);
    assert_eq!(info.min_value, -12.0);
    assert_eq!(info.max_value, 0.0);
    assert_eq!(info.default_value, -9.0);
    assert_eq!(
        info.flags & CLAP_PARAM_IS_STEPPED,
        0,
        "Robbing Depth is continuous"
    );
    let mut value = 0.0f64;
    assert!(unsafe { params_get_value(p, id, &mut value) });
    assert_eq!(value, -9.0, "the stored default is not -9 dB");
    let mut buf = [0 as c_char; 32];
    for (v, text) in [
        (-12.0, "-12.0 dB"),
        (-9.0, "-9.0 dB"),
        (-4.5, "-4.5 dB"),
        (0.0, "0.0 dB"),
    ] {
        assert!(unsafe { params_value_to_text(p, id, v, buf.as_mut_ptr(), buf.len() as u32) });
        assert_eq!(
            unsafe { CStr::from_ptr(buf.as_ptr()) }.to_str().unwrap(),
            text,
            "value text at {v} dB"
        );
    }
    // A host value through `text_to_value` and a param event reaches the
    // engine: -4.5 dB is half the default depth, so a ten-note chord is about
    // 2.5 dB louder than at -9 dB (the curve is -4.9998 dB at 10 keys,
    // src/tonegen.c:1885-1914).
    for text in ["-4.5", "-4.5 dB", "-4.5dB"] {
        let text = std::ffi::CString::new(text).unwrap();
        let mut out = 0.0f64;
        assert!(unsafe { params_text_to_value(p, id, text.as_ptr(), &mut out) });
        assert_eq!(out, -4.5);
    }
    let level = |depth: f64| {
        let mut h = Host::new();
        let mut evs = drawbars("888888888");
        evs.push(param(KEY_CLICK, 0.0));
        evs.push(param(crate::params::ROBBING_DEPTH, depth));
        h.run(0.1, evs);
        // The steady state, not the attack (where the glide has only begun).
        let x = h.run(1.0, CHORD10.iter().map(|&k| on(k, 0)).collect());
        db(peak(win(&x, 0.5, 1.0)))
    };
    let (off, half) = (level(0.0), level(-4.5));
    assert!(
        off - half > 2.0 && off - half < 3.0,
        "depth 0: {off} dB, -4.5 dB: {half} dB"
    );
    // The value the host reads back is the stored default.
    let mut back = 0.0f64;
    assert!(unsafe { params_get_value(p, id, &mut back) });
    assert_eq!(back, -9.0);
    unsafe { plugin_destroy(p) };
}

/// The 1' drawbar alone, the percussion on at Soft level (so the drawbar drop
/// does not apply), key 48 held and key 60 struck, at `sr`. Returns the output
/// from key 60's strike on.
fn cancel_take(cancel: f64, sr: f64) -> Vec<f32> {
    let mut h = Host::at(sr);
    let mut evs = drawbars("000000008");
    evs.push(param(KEY_CLICK, 0.0));
    evs.push(param(PERC_ENABLE, 1.0));
    evs.push(param(PERC_LEVEL, 0.0));
    evs.push(param(PERC_CANCEL, cancel));
    h.run(0.1, evs);
    h.run(1.0, vec![on(48, 0)]);
    h.run(0.5, vec![on(60, 0)])
}

#[test]
fn cancel_off_lets_the_1_foot_drawbar_sound_with_the_percussion_on() {
    // oscairn/organ#2: the 1' cut is the XK-2's "Percussion Drawbar Cancel",
    // on by default (today's behavior); Off lets the 1' through. Both sample
    // rates, not only 48000.
    let one_foot = crate::wheels::tap_freq(60, 8);
    for sr in [44100.0, 96000.0] {
        let off_ = cancel_take(0.0, sr);
        let on_ = cancel_take(1.0, sr);
        let (a, b) = (
            tone_at(win_at(&off_, 0.1, 0.5, sr), one_foot, sr),
            tone_at(win_at(&on_, 0.1, 0.5, sr), one_foot, sr),
        );
        assert!(
            a > 100.0 * b,
            "{sr} Hz: 1' with Cancel Off {a} not over Cancel On {b}"
        );
        assert!(b < 1e-3, "{sr} Hz: 1' sounds with Cancel On: {b}");
    }
}

#[test]
fn the_drawbar_drop_lowers_the_drawbars_at_normal_and_not_at_soft_or_with_the_percussion_off() {
    // oscairn/organ#2: the drop is the XK-2's "Percussion Drawbar Level"
    // (-3 dB or 0 dB), continuous -6..0 dB here, and only at Normal.
    let take = |level: f64, perc: f64, drop: f64| {
        let mut h = Host::new();
        let mut evs = drawbars("008000000");
        evs.push(param(KEY_CLICK, 0.0));
        evs.push(param(PERC_ENABLE, perc));
        evs.push(param(PERC_LEVEL, level));
        evs.push(param(PERC_DROP, drop));
        h.run(0.1, evs);
        h.run(1.5, vec![on(60, 0)])
    };
    let f8 = crate::wheels::tap_freq(60, 2);
    let level = |x: &[f32]| tone(win(x, 0.5, 1.4), f8);
    let normal0 = level(&take(1.0, 1.0, 0.0));
    let normal3 = level(&take(1.0, 1.0, -3.0));
    assert!(
        (db(normal0 / normal3) - 3.0).abs() < 0.1,
        "Normal: 0 dB {normal0}, -3 dB {normal3}"
    );
    let soft0 = level(&take(0.0, 1.0, 0.0));
    let soft3 = level(&take(0.0, 1.0, -3.0));
    assert!(
        db(soft0 / soft3).abs() < 0.1,
        "Soft: 0 dB {soft0}, -3 dB {soft3}"
    );
    let off0 = level(&take(1.0, 0.0, 0.0));
    let off3 = level(&take(1.0, 0.0, -3.0));
    assert!(
        db(off0 / off3).abs() < 0.1,
        "Percussion off: 0 dB {off0}, -3 dB {off3}"
    );
}

#[test]
fn the_drawbar_drop_leaves_the_percussion_level_alone() {
    // The drop scales the drawbar taps, not the percussion. With no drawbar
    // out the whole take is bit for bit the same at 0 dB and at -6 dB; with
    // the 8' out the 8' falls 6 dB while the percussion's 4' does not move.
    let take = |drawbar: &str, drop: f64| {
        let mut h = Host::new();
        let mut evs = drawbars(drawbar);
        evs.push(param(KEY_CLICK, 0.0));
        evs.push(param(PERC_ENABLE, 1.0));
        evs.push(param(PERC_LEVEL, 1.0));
        evs.push(param(PERC_DROP, drop));
        h.run(0.1, evs);
        h.run(1.0, vec![on(60, 0)])
    };
    assert_eq!(
        take("000000000", 0.0),
        take("000000000", -6.0),
        "the drop changed the percussion's own level"
    );
    let (a, b) = (take("008000000", 0.0), take("008000000", -6.0));
    let (f8, f4) = (crate::wheels::tap_freq(60, 2), h2());
    let (a8, b8) = (tone(win(&a, 0.5, 1.0), f8), tone(win(&b, 0.5, 1.0), f8));
    let (a4, b4) = (tone(win(&a, 0.0, 0.1), f4), tone(win(&b, 0.0, 0.1), f4));
    assert!(
        (db(a8 / b8) - 6.0).abs() < 0.1,
        "the 8' went {a8} -> {b8}, not 6 dB down"
    );
    assert!(
        db(a4 / b4).abs() < 0.1,
        "the percussion's 4' went {a4} -> {b4} with the drop"
    );
}

#[test]
fn the_drop_moved_while_a_key_is_held_changes_that_key_without_cutting_it() {
    // The drop is applied where the 1' cut is, so it rebuilds the held keys'
    // taps as a drawbar move does: the held key gets quieter, it does not stop.
    let mut h = Host::new();
    let mut evs = drawbars("008000000");
    evs.push(param(KEY_CLICK, 0.0));
    evs.push(param(PERC_ENABLE, 1.0));
    evs.push(param(PERC_LEVEL, 1.0));
    evs.push(param(PERC_DROP, 0.0));
    h.run(0.1, evs);
    h.run(1.0, vec![on(60, 0)]);
    let before = h.run(0.5, Vec::new());
    let during = h.run(0.2, vec![param(PERC_DROP, -6.0)]);
    let after = h.run(0.5, Vec::new());
    let f8 = crate::wheels::tap_freq(60, 2);
    // The window is clear of the change's own step (the first 0.2 s after it).
    let (a, b) = (
        tone(win(&before, 0.2, 0.4), f8),
        tone(win(&after, 0.2, 0.4), f8),
    );
    assert!(
        (db(a / b) - 6.0).abs() < 0.1,
        "the held key went {a} -> {b}, not 6 dB down"
    );
    assert!(
        peak(win(&during, 0.1, 0.2)) > 1e-4,
        "the change cut the held key"
    );
    // The release path with the drop active: the key still ends.
    h.run(0.1, vec![off(60, 0)]);
    let tail = h.run(2.0, Vec::new());
    let quiet = win(&tail, 1.5, 2.0);
    assert!(
        quiet.iter().all(|&v| v == 0.0),
        "the held key did not end after the drop: peak {}",
        peak(quiet)
    );
}

#[test]
fn the_percussion_settings_report_their_range_and_default_through_the_clap() {
    // Both settings are new (oscairn/organ#2): the host must read the cancel
    // as a stepped Off/On switch at On, and the drop as a continuous -6..0 dB
    // at -3 dB, through the CLAP's param info and value text.
    let host = std::ptr::null();
    let p = unsafe { factory_create(&FACTORY, host, PLUGIN_ID.as_ptr()) };
    let mut buf = [0 as c_char; 32];
    let id = crate::params::PERC_CANCEL as clap_id;
    let mut info = std::mem::MaybeUninit::<clap_param_info>::uninit();
    assert!(unsafe { params_get_info(p, id, info.as_mut_ptr()) });
    let info = unsafe { info.assume_init() };
    assert_eq!(info.id, id);
    assert_eq!(info.min_value, 0.0);
    assert_eq!(info.max_value, 1.0);
    assert_eq!(info.default_value, 1.0);
    assert_ne!(
        info.flags & CLAP_PARAM_IS_STEPPED,
        0,
        "the cancel is a switch"
    );
    for (v, text) in [(0.0, "Off"), (1.0, "On")] {
        assert!(unsafe { params_value_to_text(p, id, v, buf.as_mut_ptr(), buf.len() as u32) });
        assert_eq!(
            unsafe { CStr::from_ptr(buf.as_ptr()) }.to_str().unwrap(),
            text,
            "cancel text at {v}"
        );
    }
    for (text, value) in [("Off", 0.0), ("off", 0.0), ("ON", 1.0), ("On", 1.0)] {
        let text = std::ffi::CString::new(text).unwrap();
        let mut out = 0.0f64;
        assert!(unsafe { params_text_to_value(p, id, text.as_ptr(), &mut out) });
        assert_eq!(out, value, "cancel text {text:?}");
    }
    let id = crate::params::PERC_DROP as clap_id;
    let mut info = std::mem::MaybeUninit::<clap_param_info>::uninit();
    assert!(unsafe { params_get_info(p, id, info.as_mut_ptr()) });
    let info = unsafe { info.assume_init() };
    assert_eq!(info.id, id);
    assert_eq!(info.min_value, -6.0);
    assert_eq!(info.max_value, 0.0);
    assert_eq!(info.default_value, -3.0);
    assert_eq!(
        info.flags & CLAP_PARAM_IS_STEPPED,
        0,
        "the drop is continuous"
    );
    let mut value = 0.0f64;
    assert!(unsafe { params_get_value(p, id, &mut value) });
    assert_eq!(value, -3.0, "the stored default is not -3 dB");
    for (v, text) in [
        (-6.0, "-6.0 dB"),
        (-3.0, "-3.0 dB"),
        (-1.5, "-1.5 dB"),
        (0.0, "0.0 dB"),
    ] {
        assert!(unsafe { params_value_to_text(p, id, v, buf.as_mut_ptr(), buf.len() as u32) });
        assert_eq!(
            unsafe { CStr::from_ptr(buf.as_ptr()) }.to_str().unwrap(),
            text,
            "drop text at {v} dB"
        );
    }
    let text = std::ffi::CString::new("-3").unwrap();
    let mut out = 0.0f64;
    assert!(unsafe { params_text_to_value(p, id, text.as_ptr(), &mut out) });
    assert_eq!(out, -3.0);
    unsafe { plugin_destroy(p) };
}

/// What the plugin asked of a `Recorder` host.
#[derive(Default)]
struct Recorder {
    rescans: Vec<clap_param_rescan_flags>,
    callbacks: u32,
    dirty: u32,
    logs: Vec<String>,
    /// The voicing items an `oscairn.assets/draft-5` host lists (id, name,
    /// sha256, document path); `None`: the host has no draft 5.
    items: Option<Vec<[String; 4]>>,
    /// The (type, max_version) of each `item_count` call, and the thread of each.
    counts: Vec<(String, u32)>,
    threads: Vec<std::thread::ThreadId>,
}

unsafe fn recorder<'a>(host: *const clap_host) -> &'a mut Recorder {
    &mut *((*host).host_data as *mut Recorder)
}
unsafe extern "C" fn rec_rescan(host: *const clap_host, flags: clap_param_rescan_flags) {
    recorder(host).rescans.push(flags);
}
unsafe extern "C" fn rec_clear(
    _host: *const clap_host,
    _id: clap_id,
    _flags: clap_param_clear_flags,
) {
}
unsafe extern "C" fn rec_flush(_host: *const clap_host) {}
unsafe extern "C" fn rec_log(
    host: *const clap_host,
    _severity: clap_log_severity,
    msg: *const c_char,
) {
    recorder(host)
        .logs
        .push(CStr::from_ptr(msg).to_string_lossy().into_owned());
}
unsafe extern "C" fn rec_callback(host: *const clap_host) {
    recorder(host).callbacks += 1;
}
unsafe extern "C" fn rec_mark_dirty(host: *const clap_host) {
    recorder(host).dirty += 1;
}
static REC_PARAMS: clap_host_params = clap_host_params {
    rescan: Some(rec_rescan),
    clear: Some(rec_clear),
    request_flush: Some(rec_flush),
};
static REC_STATE: clap_host_state = clap_host_state {
    mark_dirty: Some(rec_mark_dirty),
};
static REC_LOG: clap_host_log = clap_host_log { log: Some(rec_log) };
unsafe extern "C" fn rec_item_count(
    host: *const clap_host,
    ty: *const c_char,
    max_version: u32,
) -> u32 {
    let rec = recorder(host);
    rec.counts.push((
        CStr::from_ptr(ty).to_string_lossy().into_owned(),
        max_version,
    ));
    rec.threads.push(std::thread::current().id());
    rec.items.as_ref().map_or(0, |i| i.len() as u32)
}
fn put(field: &mut [c_char], text: &str) {
    for (o, b) in field.iter_mut().zip(text.bytes().chain([0])) {
        *o = b as c_char;
    }
}
unsafe extern "C" fn rec_item_get(
    host: *const clap_host,
    index: u32,
    out: *mut OscairnItem,
) -> bool {
    let Some([id, name, sha256, path]) = recorder(host)
        .items
        .as_ref()
        .and_then(|i| i.get(index as usize))
    else {
        return false;
    };
    let out = &mut *out;
    put(&mut out.type_, model::FORMAT);
    put(&mut out.id, id);
    put(&mut out.name, name);
    put(&mut out.sha256, sha256);
    put(&mut out.path, path);
    out.version = 1;
    true
}
struct SyncAssets(OscairnHostAssets);
unsafe impl Sync for SyncAssets {}
static REC_ASSETS: SyncAssets = SyncAssets(OscairnHostAssets {
    resolve: std::ptr::null(),
    library_root: std::ptr::null(),
    create: std::ptr::null(),
    resolve_sample: std::ptr::null(),
    item_count: Some(rec_item_count),
    item_get: Some(rec_item_get),
});
unsafe extern "C" fn rec_extension(host: *const clap_host, id: *const c_char) -> *const c_void {
    let id = CStr::from_ptr(id);
    if id == OSCAIRN_EXT_ASSETS {
        if recorder(host).items.is_some() {
            &REC_ASSETS.0 as *const OscairnHostAssets as *const c_void
        } else {
            std::ptr::null()
        }
    } else if id == CLAP_EXT_PARAMS {
        &REC_PARAMS as *const clap_host_params as *const c_void
    } else if id == CLAP_EXT_STATE {
        &REC_STATE as *const clap_host_state as *const c_void
    } else if id == CLAP_EXT_LOG {
        &REC_LOG as *const clap_host_log as *const c_void
    } else {
        std::ptr::null()
    }
}

/// A host with the params and log extensions that records into `rec`.
fn recording_host(rec: &mut Recorder) -> Box<clap_host> {
    Box::new(clap_host {
        clap_version: CLAP_VERSION,
        host_data: rec as *mut Recorder as *mut c_void,
        name: c"test".as_ptr(),
        vendor: c"".as_ptr(),
        url: c"".as_ptr(),
        version: c"".as_ptr(),
        get_extension: Some(rec_extension),
        request_restart: None,
        request_process: None,
        request_callback: Some(rec_callback),
    })
}

/// The folders of the shipped voicing items, one per part.
const PARTS: [&str; 5] = [
    "Voicings",
    "Models/hammond",
    "Models/korg",
    "Models/roland",
    "Models/nord",
];

/// A plugin with `host`, listing the models in `folders`.
fn with_models(host: &clap_host, folders: &[&str]) -> Host {
    let h = Host::with(host, SR);
    Instance::from_raw(h.p).list_models(
        &folders
            .iter()
            .map(std::path::PathBuf::from)
            .collect::<Vec<_>>(),
    );
    h
}

fn value(h: &Host, id: usize) -> f64 {
    let mut v = 0.0;
    assert!(unsafe { params_get_value(h.p, id as clap_id, &mut v) });
    v
}

fn default_of(h: &Host, id: usize) -> f64 {
    let mut info = std::mem::MaybeUninit::<clap_param_info>::uninit();
    assert!(unsafe { params_get_info(h.p, id as u32, info.as_mut_ptr()) });
    unsafe { info.assume_init() }.default_value
}

fn item_choice_ext(p: *const clap_plugin) -> &'static OscairnPluginItemChoice {
    let raw = unsafe { plugin_get_extension(p, OSCAIRN_EXT_ITEM_CHOICE.as_ptr()) }
        as *const OscairnPluginItemChoice;
    assert!(
        !raw.is_null(),
        "plugin did not answer oscairn.item-choice/draft-1"
    );
    unsafe { &*raw }
}

fn make_item(id: &str, name: &str, sha256: &str, path: &str, version: u32) -> OscairnItem {
    let mut item: OscairnItem = unsafe { std::mem::zeroed() };
    put(&mut item.type_, model::FORMAT);
    put(&mut item.id, id);
    put(&mut item.name, name);
    put(&mut item.sha256, sha256);
    put(&mut item.path, path);
    item.version = version;
    item
}

fn set_item(
    p: *const clap_plugin,
    picker: &str,
    ty: &str,
    item: Option<&OscairnItem>,
) -> Result<(), String> {
    let ext = item_choice_ext(p);
    let picker = CString::new(picker).unwrap();
    let ty = CString::new(ty).unwrap();
    let mut msg = [0 as c_char; 256];
    let ok = unsafe {
        (ext.set_item.unwrap())(
            p,
            picker.as_ptr(),
            ty.as_ptr(),
            item.map_or(std::ptr::null(), |i| i as *const OscairnItem),
            msg.as_mut_ptr(),
            msg.len() as u32,
        )
    };
    if ok {
        Ok(())
    } else {
        Err(unsafe { CStr::from_ptr(msg.as_ptr()) }
            .to_string_lossy()
            .into_owned())
    }
}

fn get_item(p: *const clap_plugin, picker: &str) -> Option<(String, String)> {
    let ext = item_choice_ext(p);
    let picker = CString::new(picker).unwrap();
    let mut id = [0 as c_char; 65];
    let mut sha = [0 as c_char; 65];
    let ok =
        unsafe { (ext.get_item.unwrap())(p, picker.as_ptr(), id.as_mut_ptr(), sha.as_mut_ptr()) };
    if ok {
        Some((
            unsafe { CStr::from_ptr(id.as_ptr()) }
                .to_string_lossy()
                .into_owned(),
            unsafe { CStr::from_ptr(sha.as_ptr()) }
                .to_string_lossy()
                .into_owned(),
        ))
    } else {
        None
    }
}

/// Choose a listed model by name through `oscairn.item-choice/draft-1`.
fn choose(h: &Host, name: &str) -> Result<(), String> {
    let item = {
        let inst = Instance::from_raw(h.p);
        let listed = inst
            .models
            .iter()
            .find(|m| m.name == name)
            .unwrap_or_else(|| panic!("{name:?} is not listed"));
        listed.path.as_ref().map(|path| {
            make_item(
                &listed.id,
                &listed.name,
                &listed.sha256,
                path.to_str().unwrap(),
                model::VERSION as u32,
            )
        })
    };
    set_item(h.p, VOICING_PICKER_ID, model::FORMAT, item.as_ref())
}

#[test]
fn a_model_load_sets_its_parameter_defaults_and_asks_for_a_rescan() {
    let mut rec = Recorder::default();
    let host = recording_host(&mut rec);
    let h = with_models(&host, &PARTS);
    let names: Vec<&str> = Instance::from_raw(h.p)
        .models
        .iter()
        .map(|m| m.name.as_str())
        .collect();
    assert_eq!(
        names,
        [
            "Oscairn",
            "60s Combo Organ",
            "setBfree",
            "1959 Vintage B-3 + Leslie 122",
            "Clean Studio A-100",
            "Hammond B-3",
            "Hammond C-3",
            "Hammond XK/SK",
            "Rock C-3 + Leslie 147",
            "Korg CX-3 Mellow",
            "Korg CX-3",
            "Roland VTW",
            "Nord C2D",
            "Nord Organ 3"
        ]
    );
    assert_eq!(unsafe { params_count(h.p) }, PARAM_COUNT as u32);
    assert_eq!(get_item(h.p, VOICING_PICKER_ID), None);
    assert_eq!(value(&h, PERC_DROP), -3.0);

    choose(&h, "setBfree").unwrap();
    let drop = (20.0 * 0.60512f64.log10()) as f32 as f64;
    assert!(
        (value(&h, PERC_DROP) - drop).abs() < 1e-6,
        "the drop is {}",
        value(&h, PERC_DROP)
    );
    assert!((default_of(&h, PERC_DROP) - drop).abs() < 1e-6);
    assert_eq!(
        (value(&h, ROBBING_DEPTH), default_of(&h, ROBBING_DEPTH)),
        (-9.0, -9.0)
    );
    assert_eq!(
        rec.rescans,
        [CLAP_PARAM_RESCAN_INFO | CLAP_PARAM_RESCAN_VALUES]
    );
    assert_eq!(rec.dirty, 1);
    assert_eq!(
        get_item(h.p, VOICING_PICKER_ID),
        Some(("org.oscairn.organ.setbfree".to_string(), String::new()))
    );

    // The Hammond XK/SK has no robbing.
    choose(&h, "Hammond XK/SK").unwrap();
    assert_eq!(
        (value(&h, ROBBING_DEPTH), default_of(&h, ROBBING_DEPTH)),
        (0.0, 0.0)
    );
    assert_eq!(value(&h, PERC_DROP), -3.0);
    assert_eq!(rec.rescans.len(), 2);
    assert_eq!(rec.dirty, 2);
    assert_eq!(
        get_item(h.p, VOICING_PICKER_ID),
        Some(("org.oscairn.organ.hammond-xk".to_string(), String::new()))
    );

    // NULL switches back to the built-in Oscairn model and is never refused.
    set_item(h.p, VOICING_PICKER_ID, model::FORMAT, None).unwrap();
    assert_eq!(get_item(h.p, VOICING_PICKER_ID), None);
    assert_eq!(value(&h, ROBBING_DEPTH), -9.0);
    assert_eq!(rec.dirty, 3);
}

#[test]
fn a_chosen_model_reaches_the_sound() {
    // Key 36 with the 8' drawbar alone: the B-3's taper there is -7 dB.
    let mut rec = Recorder::default();
    let host = recording_host(&mut rec);
    let mut h = with_models(&host, &PARTS);
    let mut evs = drawbars("008000000");
    evs.push(param(KEY_CLICK, 0.0));
    h.run(0.05, evs);
    let built_in = rms(win(&h.run(0.5, vec![on(36, 0)]), 0.2, 0.5));
    choose(&h, "Hammond B-3").unwrap();
    let b3 = rms(win(&h.run(0.5, Vec::new()), 0.2, 0.5));
    let change = db(b3 / built_in);
    // -7 dB of taper; the compartment crosstalk takes 0.09 dB more.
    assert!(
        (change + 7.09).abs() < 0.1,
        "the B-3 changed key 36 by {change} dB"
    );
    // Audio thread asked for on_main_thread to reclaim the retired engine.
    assert!(rec.callbacks >= 1);
    unsafe { plugin_on_main_thread(h.p) };
}

/// The state the plugin saves.
fn save_state(h: &Host) -> Vec<u8> {
    unsafe extern "C" fn write(s: *const clap_ostream, buf: *const c_void, n: u64) -> i64 {
        let out = &mut *((*s).ctx as *mut Vec<u8>);
        out.extend_from_slice(std::slice::from_raw_parts(buf as *const u8, n as usize));
        n as i64
    }
    let mut out = Vec::new();
    let stream = clap_ostream {
        ctx: &mut out as *mut Vec<u8> as *mut c_void,
        write: Some(write),
    };
    assert!(unsafe { state_save(h.p, &stream) });
    out
}

/// Load `bytes` as the plugin's state.
fn load_state(h: &Host, bytes: &[u8]) -> bool {
    unsafe extern "C" fn read(s: *const clap_istream, buf: *mut c_void, n: u64) -> i64 {
        let src = &mut *((*s).ctx as *mut &[u8]);
        let k = (n as usize).min(src.len());
        std::ptr::copy_nonoverlapping(src.as_ptr(), buf as *mut u8, k);
        *src = &src[k..];
        k as i64
    }
    let mut src = bytes;
    let stream = clap_istream {
        ctx: &mut src as *mut &[u8] as *mut c_void,
        read: Some(read),
    };
    unsafe { state_load(h.p, &stream) }
}

#[test]
fn a_saved_edit_survives_a_reload_and_the_model_comes_back() {
    let mut rec = Recorder::default();
    let host = recording_host(&mut rec);
    let mut h = with_models(&host, &PARTS);
    choose(&h, "setBfree").unwrap();
    h.block(BLOCK, vec![param(PERC_DROP, -1.0), param(PERC_CANCEL, 0.0)]);
    let saved = save_state(&h);

    let mut rec2 = Recorder::default();
    let host2 = recording_host(&mut rec2);
    let h2 = with_models(&host2, &PARTS);
    assert!(load_state(&h2, &saved));
    // The edited values, not the model's defaults; the model's defaults as defaults.
    assert_eq!(
        (value(&h2, PERC_DROP), value(&h2, PERC_CANCEL)),
        (-1.0, 0.0)
    );
    assert!((default_of(&h2, PERC_DROP) + 4.36317).abs() < 1e-5);
    assert_eq!(default_of(&h2, PERC_CANCEL), 1.0);
    assert_eq!(
        get_item(h2.p, VOICING_PICKER_ID),
        Some(("org.oscairn.organ.setbfree".to_string(), String::new()))
    );
    assert_eq!(
        rec2.rescans,
        [CLAP_PARAM_RESCAN_INFO | CLAP_PARAM_RESCAN_VALUES]
    );

    // A state naming a model this device lacks plays the built-in model,
    // keeps its values and says so.
    let mut missing = saved[..saved.len() - "org.oscairn.organ.setbfree".len() - 8].to_vec();
    let id = b"com.example.organ.missing";
    missing.extend((id.len() as u32).to_le_bytes());
    missing.extend(id);
    missing.extend(0u32.to_le_bytes());
    assert!(load_state(&h2, &missing));
    assert_eq!(get_item(h2.p, VOICING_PICKER_ID), None);
    assert_eq!(value(&h2, PERC_DROP), -1.0);
    assert!(
        rec2.logs
            .iter()
            .any(|l| l.contains("com.example.organ.missing")),
        "{:?}",
        rec2.logs
    );
}

/// A minimal voicing document with the id `x` and `extra` members.
fn item_text(extra: &str) -> String {
    let info = r#"{"id":"x","name":"X","description":"","tags":[],"color":"","revision":"","parent":"","hash":"","origin":null}"#;
    format!(
        r#"{{"format":"org.oscairn.organ.voicing","version":1,"info":{info}{}{extra}}}"#,
        if extra.is_empty() { "" } else { "," }
    )
}

#[test]
fn a_bad_model_file_is_refused() {
    let dir = std::env::temp_dir().join(format!("organ-models-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let item = |name: &str, text: &str| {
        std::fs::create_dir_all(dir.join(format!("{name}.ovoicing"))).unwrap();
        std::fs::write(dir.join(format!("{name}.ovoicing/voicing.json")), text).unwrap();
    };
    let good = dir.join("a-good.ovoicing/voicing.json");
    item(
        "a-good",
        &std::fs::read_to_string("Models/hammond/Hammond B-3.ovoicing/voicing.json").unwrap(),
    );
    item("b-range", &item_text(r#""robbing_depth_db": -20"#));
    item("c-broken", "{");
    // A flat file in the folder is not an item.
    std::fs::write(dir.join("d-flat.json"), item_text("")).unwrap();

    let mut rec = Recorder::default();
    let host = recording_host(&mut rec);
    let h = with_models(&host, &[dir.to_str().unwrap()]);
    let names: Vec<&str> = Instance::from_raw(h.p)
        .models
        .iter()
        .map(|m| m.name.as_str())
        .collect();
    assert_eq!(names, ["Oscairn", "Hammond B-3"]);
    assert!(
        rec.logs.iter().all(|l| !l.contains("d-flat")),
        "{:?}",
        rec.logs
    );
    assert!(
        rec.logs
            .iter()
            .any(|l| l.contains("b-range.ovoicing") && l.contains("-12 to 0")),
        "{:?}",
        rec.logs
    );
    assert!(
        rec.logs
            .iter()
            .any(|l| l.contains("c-broken.ovoicing") && l.contains("not valid JSON")),
        "{:?}",
        rec.logs
    );

    // A file that goes bad after it was listed is refused when chosen: the
    // loaded model and every value stay.
    std::fs::write(&good, "{}").unwrap();
    let err = choose(&h, "Hammond B-3").unwrap_err();
    assert!(!err.is_empty());
    assert_eq!(get_item(h.p, VOICING_PICKER_ID), None);
    assert_eq!(value(&h, PERC_DROP), -3.0);
    assert!(
        rec.logs.last().unwrap().contains("refused"),
        "{:?}",
        rec.logs
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The document path of a shipped item.
fn shipped(part: &str, name: &str) -> String {
    format!(
        "{}/{part}/{name}.ovoicing/voicing.json",
        env!("CARGO_MANIFEST_DIR")
    )
}

/// A host with draft 5 listing `items` (id, name, sha256, path).
fn draft5_host(rec: &mut Recorder, items: &[[&str; 4]]) -> Box<clap_host> {
    rec.items = Some(items.iter().map(|i| i.map(String::from)).collect());
    recording_host(rec)
}

#[test]
fn a_draft_5_host_lists_the_voicing_items_on_the_main_thread() {
    let b3 = shipped("Models/hammond", "Hammond B-3");
    let vtw = shipped("Models/roland", "Roland VTW");
    let mut rec = Recorder::default();
    let host = draft5_host(
        &mut rec,
        &[
            ["org.oscairn.organ.hammond-b3", "Hammond B-3", "aa", &b3],
            // Listed items that cannot be models: the built-in model's id, an old alias of it, no id.
            [model::BUILT_IN_ID, "Impostor", "bb", &b3],
            ["org.oscairn.organ.default", "Old impostor", "bb", &b3],
            ["", "No id", "bb", &b3],
            ["org.oscairn.organ.roland-vtw", "Roland VTW", "cc", &vtw],
        ],
    );
    let me = std::thread::current().id();
    let mut h = Host::with(&*host, SR);
    let names = |h: &Host| {
        Instance::from_raw(h.p)
            .models
            .iter()
            .map(|m| (m.name.clone(), m.sha256.clone()))
            .collect::<Vec<_>>()
    };
    let want = [("Oscairn", ""), ("Hammond B-3", "aa"), ("Roland VTW", "cc")]
        .map(|(n, s)| (n.to_string(), s.to_string()));
    assert_eq!(names(&h), want);
    assert_eq!(
        rec.counts,
        [(model::FORMAT.to_string(), 1)],
        "the type and the highest document version this organ reads"
    );
    assert_eq!(rec.threads, [me], "listed on the main thread, at init");
    // process() never lists.
    h.block(BLOCK, Vec::new());
    assert_eq!(rec.counts.len(), 1);
    // A listed item is chosen via item-choice and read from the path the host gave.
    let vtw_item = make_item("org.oscairn.organ.roland-vtw", "Roland VTW", "cc", &vtw, 1);
    set_item(h.p, VOICING_PICKER_ID, model::FORMAT, Some(&vtw_item)).unwrap();
    assert_eq!(
        get_item(h.p, VOICING_PICKER_ID),
        Some(("org.oscairn.organ.roland-vtw".to_string(), "cc".to_string()))
    );
    assert_eq!(
        value(&h, PERC_CANCEL),
        0.0,
        "the VTW never cancels the 1' drawbar"
    );
    // The state names the id and the host's hash.
    let saved = save_state(&h);
    assert!(
        saved.ends_with(
            &[
                b"org.oscairn.organ.roland-vtw".as_slice(),
                &2u32.to_le_bytes(),
                b"cc"
            ]
            .concat()
        ),
        "{saved:?}"
    );
}

#[test]
fn a_host_without_draft_5_lists_the_built_in_model_and_the_folders_beside_the_plugin() {
    // The test binary has no plugin path, so no folder is read: the built-in model only.
    let mut rec = Recorder::default();
    let host = recording_host(&mut rec);
    let h = Host::with(&*host, SR);
    assert_eq!(Instance::from_raw(h.p).models.len(), 1);
    assert!(rec.counts.is_empty());
}

#[test]
fn a_state_gets_the_exact_item_then_the_same_id_then_the_built_in_model() {
    let b3 = shipped("Models/hammond", "Hammond B-3");
    let mut rec = Recorder::default();
    let host = draft5_host(
        &mut rec,
        &[["org.oscairn.organ.hammond-b3", "Hammond B-3", "h1", &b3]],
    );
    let mut h = Host::with(&*host, SR);
    let b3_item = make_item("org.oscairn.organ.hammond-b3", "Hammond B-3", "h1", &b3, 1);
    set_item(h.p, VOICING_PICKER_ID, model::FORMAT, Some(&b3_item)).unwrap();
    h.block(BLOCK, vec![param(PERC_DROP, -1.0)]);
    let saved = save_state(&h);
    let saved_with = |id: &str, sha: &str| {
        let params = &saved[..8 + 4 * state::V10_PARAMS];
        [
            params,
            &(id.len() as u32).to_le_bytes(),
            id.as_bytes(),
            &(sha.len() as u32).to_le_bytes(),
            sha.as_bytes(),
        ]
        .concat()
    };
    assert_eq!(saved, saved_with("org.oscairn.organ.hammond-b3", "h1"));

    // The exact item: nothing reported.
    rec.logs.clear();
    assert!(load_state(&h, &saved));
    assert_eq!(
        get_item(h.p, VOICING_PICKER_ID),
        Some(("org.oscairn.organ.hammond-b3".to_string(), "h1".to_string()))
    );
    assert!(rec.logs.is_empty(), "{:?}", rec.logs);

    // The hash changed since the save: the installed item with the id plays, and says so.
    assert!(load_state(
        &h,
        &saved_with("org.oscairn.organ.hammond-b3", "old")
    ));
    assert_eq!(
        get_item(h.p, VOICING_PICKER_ID),
        Some(("org.oscairn.organ.hammond-b3".to_string(), "h1".to_string()))
    );
    assert_eq!(value(&h, PERC_DROP), -1.0, "the state's values stay");
    assert!(
        rec.logs
            .iter()
            .any(|l| l.contains("Hammond B-3") && l.contains("has changed")),
        "{:?}",
        rec.logs
    );

    // A state from 0.1.x names the id and no hash: the item, nothing reported.
    rec.logs.clear();
    let v8_id = b"org.oscairn.organ.hammond-b3";
    let mut v8 = [
        &saved[..8 + 4 * state::V8_PARAMS],
        &(v8_id.len() as u32).to_le_bytes(),
        v8_id.as_slice(),
    ]
    .concat();
    v8[4..8].copy_from_slice(&8u32.to_le_bytes());
    assert!(load_state(&h, &v8));
    assert_eq!(
        get_item(h.p, VOICING_PICKER_ID),
        Some(("org.oscairn.organ.hammond-b3".to_string(), "h1".to_string()))
    );
    assert!(rec.logs.is_empty(), "{:?}", rec.logs);

    // The model's part is not installed (the Hammond part is absent): the built-in
    // model plays, the values stay, and the log says it is missing.
    let mut rec2 = Recorder::default();
    let host2 = draft5_host(&mut rec2, &[]);
    let h2 = Host::with(&*host2, SR);
    assert!(load_state(&h2, &saved));
    assert_eq!(get_item(h2.p, VOICING_PICKER_ID), None);
    assert_eq!(value(&h2, PERC_DROP), -1.0);
    assert!(
        rec2.logs
            .iter()
            .any(|l| l.contains("org.oscairn.organ.hammond-b3") && l.contains("not installed")),
        "{:?}",
        rec2.logs
    );

    // Both names of the built-in model load it, quietly.
    rec2.logs.clear();
    for id in [model::BUILT_IN_ID, "org.oscairn.organ.default", ""] {
        assert!(load_state(&h2, &saved_with(id, "")));
        assert_eq!(get_item(h2.p, VOICING_PICKER_ID), None);
    }
    assert!(rec2.logs.is_empty(), "{:?}", rec2.logs);
}

#[test]
fn item_choice_extension_rejects_bad_inputs_and_preserves_state() {
    let b3 = shipped("Models/hammond", "Hammond B-3");
    let mut rec = Recorder::default();
    let host = recording_host(&mut rec);
    let h = Host::with(&*host, SR);

    // Start by choosing a valid item so we can prove refusals change nothing.
    let good = make_item(
        "org.oscairn.organ.hammond-b3",
        "Hammond B-3",
        "abcd",
        &b3,
        1,
    );
    set_item(h.p, VOICING_PICKER_ID, model::FORMAT, Some(&good)).unwrap();
    let dirty_before = rec.dirty;
    let drop_before = value(&h, PERC_DROP);

    // Unknown picker for both get_item and set_item.
    assert_eq!(get_item(h.p, "other"), None);
    let err = set_item(h.p, "other", model::FORMAT, None).unwrap_err();
    assert!(err.contains("unknown picker"), "{err}");

    // Unknown type.
    let err = set_item(
        h.p,
        VOICING_PICKER_ID,
        "org.oscairn.effects.rotary-model",
        None,
    )
    .unwrap_err();
    assert!(err.contains("unsupported item type"), "{err}");

    // Unsupported document version.
    let bad_ver = make_item(
        "org.oscairn.organ.hammond-b3",
        "Hammond B-3",
        "abcd",
        &b3,
        2,
    );
    let err = set_item(h.p, VOICING_PICKER_ID, model::FORMAT, Some(&bad_ver)).unwrap_err();
    assert!(err.contains("version 2"), "{err}");

    // Built-in or empty id in non-null item.
    for bad_id in ["", model::BUILT_IN_ID, "org.oscairn.organ.default"] {
        let bad = make_item(bad_id, "Bad", "abcd", &b3, 1);
        assert!(set_item(h.p, VOICING_PICKER_ID, model::FORMAT, Some(&bad)).is_err());
    }

    // Mismatched id vs document info.id.
    let wrong_id = make_item("org.oscairn.organ.wrong", "Hammond B-3", "abcd", &b3, 1);
    let err = set_item(h.p, VOICING_PICKER_ID, model::FORMAT, Some(&wrong_id)).unwrap_err();
    assert!(err.contains("expected org.oscairn.organ.wrong"), "{err}");

    // Missing file path.
    let missing = make_item(
        "org.oscairn.organ.missing",
        "Missing",
        "abcd",
        "/nonexistent/voicing.json",
        1,
    );
    assert!(set_item(h.p, VOICING_PICKER_ID, model::FORMAT, Some(&missing)).is_err());

    // Nothing changed on any refusal.
    assert_eq!(
        get_item(h.p, VOICING_PICKER_ID),
        Some((
            "org.oscairn.organ.hammond-b3".to_string(),
            "abcd".to_string()
        ))
    );
    assert_eq!(rec.dirty, dirty_before);
    assert_eq!(value(&h, PERC_DROP), drop_before);

    // Small message buffer truncates cleanly with NUL; null/zero capacity does not crash.
    let ext = item_choice_ext(h.p);
    let mut tiny = [0x7fi8 as c_char; 8];
    assert!(!unsafe {
        (ext.set_item.unwrap())(
            h.p,
            c"unknown".as_ptr(),
            c"org.oscairn.organ.voicing".as_ptr(),
            std::ptr::null(),
            tiny.as_mut_ptr(),
            tiny.len() as u32,
        )
    });
    assert_eq!(tiny[7], 0);
    assert!(!unsafe {
        (ext.set_item.unwrap())(
            h.p,
            c"unknown".as_ptr(),
            c"org.oscairn.organ.voicing".as_ptr(),
            std::ptr::null(),
            std::ptr::null_mut(),
            0,
        )
    });
}

#[test]
fn item_choice_works_while_inactive_and_persists_through_activate() {
    let b3 = shipped("Models/hammond", "Hammond B-3");
    let mut rec = Recorder::default();
    let host = recording_host(&mut rec);
    let p = unsafe { factory_create(&FACTORY, &*host, PLUGIN_ID.as_ptr()) };
    assert!(unsafe { plugin_init(p) });

    // Inactive: set_item swaps directly without needing process().
    let item = make_item(
        "org.oscairn.organ.hammond-b3",
        "Hammond B-3",
        "beef",
        &b3,
        1,
    );
    set_item(p, VOICING_PICKER_ID, model::FORMAT, Some(&item)).unwrap();
    assert_eq!(
        get_item(p, VOICING_PICKER_ID),
        Some((
            "org.oscairn.organ.hammond-b3".to_string(),
            "beef".to_string()
        ))
    );
    assert_eq!(rec.dirty, 1);

    // Activating picks up the chosen voicing.
    assert!(unsafe { plugin_activate(p, SR, 1, 4096) });
    assert!(unsafe { plugin_start_processing(p) });
    assert_eq!(
        get_item(p, VOICING_PICKER_ID),
        Some((
            "org.oscairn.organ.hammond-b3".to_string(),
            "beef".to_string()
        ))
    );
    unsafe {
        plugin_stop_processing(p);
        plugin_deactivate(p);
        plugin_destroy(p);
    }
}

#[test]
fn tonewheel_model_compat_param_is_hidden_readonly_and_preserves_legacy_states() {
    let h = Host::new();
    let mut info = unsafe { std::mem::zeroed::<clap_param_info>() };
    assert!(unsafe { params_get_info(h.p, TONEWHEEL_MODEL as u32, &mut info) });
    assert_eq!(info.id, TONEWHEEL_MODEL as u32);
    assert_eq!(
        info.flags,
        CLAP_PARAM_IS_HIDDEN | CLAP_PARAM_IS_STEPPED | CLAP_PARAM_IS_READONLY
    );
    assert_eq!(info.default_value, 0.0);
    assert_eq!(value(&h, TONEWHEEL_MODEL), 0.0);

    // Every 0.1.0 and 0.1.2 state file loads and reads param 24 as 0.0.
    for dir in ["tests/states/0.1.0", "tests/states/0.1.2"] {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().and_then(|e| e.to_str()) != Some("state") {
                continue;
            }
            let bytes = std::fs::read(&path).unwrap();
            assert!(load_state(&h, &bytes), "failed to load {}", path.display());
            assert_eq!(
                value(&h, TONEWHEEL_MODEL),
                0.0,
                "param 24 mismatch on {}",
                path.display()
            );
        }
    }

    // A legacy v8 state naming a missing model resolves to built-in (0.0),
    // matching 0.1.x behavior even if its saved slot 24 was non-zero.
    let mut raw = [0u32; PARAM_COUNT];
    raw[TONEWHEEL_MODEL] = 5;
    let mut v8 = state::save(&raw, "org.oscairn.organ.missing", "");
    v8.truncate(v8.len() - 4);
    v8[4..8].copy_from_slice(&8u32.to_le_bytes());
    assert!(load_state(&h, &v8));
    assert_eq!(value(&h, TONEWHEEL_MODEL), 0.0);
}

#[test]
fn the_tail_is_in_samples_and_covers_the_whole_release() {
    for sr in [44100.0, 48000.0, 96000.0] {
        for vibrato in [0.0, 6.0] {
            let mut h = Host::at(sr);
            let tail = unsafe { tail_get(h.p) } as usize;
            let mut events = drawbars("888888888");
            events.push(param(VIBRATO, vibrato));
            events.extend([36, 60, 96].map(|k| on(k, 0)));
            h.run(0.5, events);
            let out = h.run(1.0, [36, 60, 96].map(|k| off(k, 0)).into());
            let last = out.iter().rposition(|&x| x != 0.0).unwrap() + 1;
            assert!(last <= tail, "{sr} Hz: sounds {last} samples, tail {tail}");
            // Not a loose bound either: within the scanner line and two blocks.
            assert!(tail - last < 1024, "{sr} Hz: {last} samples, tail {tail}");
        }
    }
}

#[test]
fn a_pedal_lifted_under_every_key_ends_every_note() {
    // At most 32 NOTE_ENDs left a block; the other notes stayed held in the
    // host for good.
    let mut h = Host::new();
    let inst = Instance::from_raw(h.p);
    h.block(BLOCK, (0..128).map(|k| on(k, 0)).collect());
    inst.engine.sustain(true, 0);
    h.block(BLOCK, (0..128).map(|k| off(k, 0)).collect());
    let mut ends = h.ends(1.0);
    assert!(ends.is_empty(), "the pedal holds every note: {ends:?}");
    inst.engine.sustain(false, 0);
    ends = h.ends(1.0);
    ends.sort_unstable();
    assert_eq!(ends, (0..128).collect::<Vec<i16>>());
}

#[test]
fn an_event_past_the_block_does_not_hold_up_the_queue() {
    let mut h = Host::new();
    let inst = Instance::from_raw(h.p);
    // The second event is on time but queued behind the late one.
    h.block(BLOCK, vec![on(60, u32::MAX), on(64, 0)]);
    assert_eq!(inst.engine.held_count(), 2, "an event is still waiting");
    h.block(
        BLOCK,
        vec![off(60, BLOCK as u32), off(64, BLOCK as u32 - 1)],
    );
    assert_eq!(inst.engine.held_count(), 0, "a note-off is still waiting");
    // An empty block has no last sample; its events wait for the next one.
    h.block(0, vec![on(67, 5)]);
    h.block(BLOCK, Vec::new());
    assert_eq!(inst.engine.held_count(), 1);
}

#[test]
fn wildcard_note_choke_releases_sustain_and_ends_every_note() {
    // Regression test for oscairn#959: wildcard NOTE_CHOKE (key == -1) during
    // fast setlist switching must clear CC64 sustain and choke all voices.
    let mut h = Host::new();
    let inst = Instance::from_raw(h.p);
    h.block(
        BLOCK,
        vec![midi_cc(64, 127, 0), on(60, 0), on(64, 0), on(67, 0)],
    );
    // Note-offs while sustain is held leave all three keys sounding.
    h.block(BLOCK, vec![off(60, 0), off(64, 0), off(67, 0)]);
    assert_eq!(inst.engine.held_count(), 3);
    // Wildcard NOTE_CHOKE (key == -1) clears sustain and releases all keys.
    h.block(BLOCK, vec![choke(-1, 0)]);
    assert_eq!(inst.engine.held_count(), 0);
    let mut ends = h.ends(1.0);
    ends.sort_unstable();
    assert_eq!(ends, vec![60, 64, 67]);
    assert!(
        inst.engine.is_silent(),
        "engine must reach silence after choke"
    );
}

#[test]
fn per_key_note_choke_releases_key_even_under_sustain() {
    let mut h = Host::new();
    let inst = Instance::from_raw(h.p);
    h.block(BLOCK, vec![midi_cc(64, 127, 0), on(60, 0), on(64, 0)]);
    h.block(BLOCK, vec![off(60, 0), off(64, 0)]);
    assert_eq!(inst.engine.held_count(), 2);
    // Per-key NOTE_CHOKE releases key 60 even though CC64 sustain is down;
    // key 64 stays sustained.
    h.block(BLOCK, vec![choke(60, 0)]);
    assert_eq!(inst.engine.held_count(), 1);
    assert_eq!(h.ends(1.0), vec![60]);
    // Lifting sustain ends key 64.
    h.block(BLOCK, vec![midi_cc(64, 0, 0)]);
    assert_eq!(inst.engine.held_count(), 0);
    assert_eq!(h.ends(1.0), vec![64]);
}

#[test]
fn midi_cc_120_and_123_release_all_notes_even_under_sustain() {
    for cc in [120u8, 123u8] {
        let mut h = Host::new();
        let inst = Instance::from_raw(h.p);
        h.block(
            BLOCK,
            vec![midi_cc(64, 127, 0), on(48, 0), on(55, 0), on(60, 0)],
        );
        h.block(BLOCK, vec![off(48, 0)]);
        assert_eq!(inst.engine.held_count(), 3);
        h.block(BLOCK, vec![midi_cc(cc, 0, 0)]);
        assert_eq!(inst.engine.held_count(), 0, "CC {cc} left keys held");
        let mut ends = h.ends(1.0);
        ends.sort_unstable();
        assert_eq!(ends, vec![48, 55, 60], "CC {cc} missed NOTE_ENDs");
        assert!(inst.engine.is_silent(), "CC {cc} did not reach silence");
    }
}

#[test]
fn reset_clears_pending_note_ids_and_host_params() {
    let mut h = Host::new();
    let on_with_id = |key: i16, note_id: i32| {
        Ev::Note(clap_event_note {
            header: header(
                CLAP_EVENT_NOTE_ON,
                std::mem::size_of::<clap_event_note>(),
                0,
            ),
            note_id,
            port_index: 0,
            channel: 0,
            key,
            velocity: 1.0,
        })
    };
    h.block(BLOCK, vec![on_with_id(60, 11)]);
    unsafe { ((*h.p).reset.unwrap())(h.p) };
    h.block(BLOCK, vec![on_with_id(60, 99), off(60, 64)]);

    unsafe extern "C" fn collect_ids(
        list: *const clap_output_events,
        e: *const clap_event_header,
    ) -> bool {
        if (*e).type_ == CLAP_EVENT_NOTE_END {
            (&mut *((*list).ctx as *mut Vec<i32>)).push((*(e as *const clap_event_note)).note_id);
        }
        true
    }
    let mut ids: Vec<i32> = Vec::new();
    let mut left = [0.0f32; BLOCK];
    let mut right = [0.0f32; BLOCK];
    let empty: Vec<Ev> = Vec::new();
    let in_events = clap_input_events {
        ctx: &empty as *const _ as *mut c_void,
        size: Some(in_size),
        get: Some(in_get),
    };
    let out_events = clap_output_events {
        ctx: &mut ids as *mut _ as *mut c_void,
        try_push: Some(collect_ids),
    };
    for _ in 0..400 {
        let mut ptrs = [left.as_mut_ptr(), right.as_mut_ptr()];
        let mut out_buf = clap_audio_buffer {
            data32: ptrs.as_mut_ptr(),
            data64: std::ptr::null_mut(),
            channel_count: 2,
            latency: 0,
            constant_mask: 0,
        };
        let proc = clap_process {
            steady_time: -1,
            frames_count: BLOCK as u32,
            transport: std::ptr::null(),
            audio_inputs: std::ptr::null(),
            audio_outputs: &mut out_buf,
            audio_inputs_count: 0,
            audio_outputs_count: 1,
            in_events: &in_events,
            out_events: &out_events,
        };
        unsafe { ((*h.p).process.unwrap())(h.p, &proc) };
    }
    assert_eq!(
        ids,
        vec![99],
        "stale pre-reset note_id leaked into NOTE_END"
    );
}

#[test]
fn zero_frame_process_drains_events_and_syncs_params() {
    let mut h = Host::new();
    let inst = Instance::from_raw(h.p);
    h.block(0, vec![param(VOLUME, 0.25), on(60, 0)]);
    assert_eq!(
        inst.engine.held_count(),
        1,
        "zero-frame process must apply queued note-on"
    );
    assert_eq!(
        inst.host_params, 0,
        "zero-frame process must sync host_params"
    );
    let mut v = 0.0;
    unsafe {
        assert!(params_get_value(h.p, VOLUME as clap_id, &mut v));
    }
    assert!(
        (v - 0.25).abs() < 1e-4,
        "zero-frame param change not applied: {v}"
    );
}

#[test]
fn state_save_handles_partial_writes_and_state_load_rejects_stream_errors() {
    let h = Host::new();
    let mut saved: Vec<u8> = Vec::new();
    unsafe extern "C" fn chunked_write(
        stream: *const clap_ostream,
        buffer: *const c_void,
        size: u64,
    ) -> i64 {
        let out = &mut *((*stream).ctx as *mut Vec<u8>);
        let n = (size as usize).min(16);
        let slice = std::slice::from_raw_parts(buffer as *const u8, n);
        out.extend_from_slice(slice);
        n as i64
    }
    let ostream = clap_ostream {
        ctx: &mut saved as *mut _ as *mut c_void,
        write: Some(chunked_write),
    };
    assert!(
        unsafe { state_save(h.p, &ostream) },
        "state_save must handle partial writes"
    );
    assert!(crate::state::load(&saved).is_some());

    // Stream returning I/O error (-1) after a valid prefix must fail state_load.
    struct ErrStream {
        bytes: Vec<u8>,
        sent: bool,
    }
    unsafe extern "C" fn err_read(
        stream: *const clap_istream,
        buffer: *mut c_void,
        size: u64,
    ) -> i64 {
        let st = &mut *((*stream).ctx as *mut ErrStream);
        if !st.sent {
            st.sent = true;
            let n = st.bytes.len().min(size as usize);
            std::ptr::copy_nonoverlapping(st.bytes.as_ptr(), buffer as *mut u8, n);
            n as i64
        } else {
            -1
        }
    }
    let mut err_st = ErrStream {
        bytes: saved.clone(),
        sent: false,
    };
    let err_istream = clap_istream {
        ctx: &mut err_st as *mut _ as *mut c_void,
        read: Some(err_read),
    };
    assert!(
        !unsafe { state_load(h.p, &err_istream) },
        "state_load must fail on read error (< 0)"
    );

    // Buggy host returning more bytes than requested must fail without panicking.
    unsafe extern "C" fn overflow_read(
        _stream: *const clap_istream,
        _buffer: *mut c_void,
        size: u64,
    ) -> i64 {
        (size + 100) as i64
    }
    let ov_istream = clap_istream {
        ctx: std::ptr::null_mut(),
        read: Some(overflow_read),
    };
    assert!(
        !unsafe { state_load(h.p, &ov_istream) },
        "state_load must reject got > remaining"
    );
}

#[test]
fn tail_get_includes_leslie_early_reflections() {
    let mut h = Host::new();
    use crate::dsp::{DELAY_SIZE, MAX_SEG, RELEASE_S, SILENCE};
    use crate::realism::ER_BUF;
    let release = (RELEASE_S * -(SILENCE as f64).ln() * SR).ceil() as u32;
    let base = release + (MAX_SEG + DELAY_SIZE) as u32;
    assert_eq!(unsafe { tail_get(h.p) }, base);
    h.block(BLOCK, vec![param(ROTARY_BYPASS, 1.0)]);
    let got = unsafe { tail_get(h.p) };
    assert_eq!(
        got,
        base + ER_BUF as u32,
        "tail_get ({got}) must include Leslie ER_BUF when rotary is active"
    );
}
