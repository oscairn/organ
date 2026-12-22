//! Saved state compatibility tests: every `.state` file under `tests/states/`
//! must open cleanly through the CLAP plugin and render finite, non-silent audio.

use std::ffi::{c_char, c_void, CStr, CString};
use std::fs;
use std::path::{Path, PathBuf};

use clap_sys::audio_buffer::clap_audio_buffer;
use clap_sys::events::*;
use clap_sys::ext::state::*;
use clap_sys::factory::plugin_factory::*;
use clap_sys::host::clap_host;
use clap_sys::id::clap_id;
use clap_sys::plugin::clap_plugin;
use clap_sys::process::*;
use clap_sys::stream::{clap_istream, clap_ostream};
use clap_sys::version::CLAP_VERSION;

use oscairn_organ::clap::{
    clap_entry, OscairnItem, OscairnPluginItemChoice, OSCAIRN_EXT_ITEM_CHOICE, PLUGIN_ID,
    VOICING_PICKER_ID,
};
use oscairn_organ::model;
use oscairn_organ::params::*;

const SR: f64 = 48_000.0;
const BLOCK: usize = 128;

#[repr(C)]
struct OscairnHostAssets {
    resolve: *const c_void,
    library_root: *const c_void,
    create: *const c_void,
    resolve_sample: *const c_void,
    item_count: Option<unsafe extern "C" fn(*const clap_host, *const c_char, u32) -> u32>,
    item_get: Option<unsafe extern "C" fn(*const clap_host, u32, *mut OscairnItem) -> bool>,
}
unsafe impl Sync for OscairnHostAssets {}

/// The voicing items of this repository's part folders, as a host lists them:
/// (id, name, path), in folder order.
fn repo_items() -> Vec<(String, String, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut out = Vec::new();
    for part in ["Voicings", "Models/hammond", "Models/korg", "Models/roland"] {
        let mut dirs: Vec<_> = fs::read_dir(root.join(part))
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        dirs.sort();
        for dir in dirs {
            let doc = dir.join("voicing.json");
            let json: serde_json::Value =
                serde_json::from_str(&fs::read_to_string(&doc).unwrap()).unwrap();
            let info = &json["info"];
            out.push((
                info["id"].as_str().unwrap().to_string(),
                info["name"].as_str().unwrap().to_string(),
                doc.to_str().unwrap().to_string(),
            ));
        }
    }
    out
}

unsafe extern "C" fn assets_item_count(
    _host: *const clap_host,
    ty: *const c_char,
    _max_version: u32,
) -> u32 {
    if unsafe { CStr::from_ptr(ty) } != c"org.oscairn.organ.voicing" {
        return 0;
    }
    repo_items().len() as u32
}

unsafe extern "C" fn assets_item_get(
    _host: *const clap_host,
    index: u32,
    out: *mut OscairnItem,
) -> bool {
    let Some((id, name, path)) = repo_items().into_iter().nth(index as usize) else {
        return false;
    };
    let put = |field: &mut [c_char], text: &str| {
        for (o, b) in field.iter_mut().zip(text.bytes().chain([0])) {
            *o = b as c_char;
        }
    };
    let out = unsafe { &mut *out };
    put(&mut out.id, &id);
    put(&mut out.name, &name);
    put(&mut out.path, &path);
    put(&mut out.sha256, &format!("{:064x}", id.len()));
    out.version = 1;
    true
}

static HOST_ASSETS: OscairnHostAssets = OscairnHostAssets {
    resolve: std::ptr::null(),
    library_root: std::ptr::null(),
    create: std::ptr::null(),
    resolve_sample: std::ptr::null(),
    item_count: Some(assets_item_count),
    item_get: Some(assets_item_get),
};

unsafe extern "C" fn host_get_extension(
    _host: *const clap_host,
    ext_id: *const c_char,
) -> *const c_void {
    if !ext_id.is_null() && unsafe { CStr::from_ptr(ext_id) } == c"oscairn.assets/draft-5" {
        return &HOST_ASSETS as *const OscairnHostAssets as *const c_void;
    }
    std::ptr::null()
}

struct SyncHost(clap_host);
unsafe impl Sync for SyncHost {}

static ASSETS_HOST: SyncHost = SyncHost(clap_host {
    clap_version: CLAP_VERSION,
    host_data: std::ptr::null_mut(),
    name: c"states-test".as_ptr(),
    vendor: c"Oscairn".as_ptr(),
    url: c"".as_ptr(),
    version: c"0.1.0".as_ptr(),
    get_extension: Some(host_get_extension),
    request_restart: None,
    request_process: None,
    request_callback: None,
});

enum Ev {
    Note(clap_event_note),
    Param(clap_event_param_value),
}

impl Ev {
    fn header(&self) -> &clap_event_header {
        match self {
            Ev::Note(e) => &e.header,
            Ev::Param(e) => &e.header,
        }
    }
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

fn note_on(key: i16, time: u32) -> Ev {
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

fn param_ev(id: usize, value: f64) -> Ev {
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
    unsafe { &*((*list).ctx as *const Vec<Ev>) }.len() as u32
}

unsafe extern "C" fn in_get(list: *const clap_input_events, i: u32) -> *const clap_event_header {
    unsafe { (&*((*list).ctx as *const Vec<Ev>))[i as usize].header() }
}

unsafe extern "C" fn out_push(
    _list: *const clap_output_events,
    _e: *const clap_event_header,
) -> bool {
    true
}

struct Instance {
    p: *const clap_plugin,
}

impl Instance {
    fn new(host: *const clap_host) -> Self {
        unsafe {
            assert!((clap_entry.init.unwrap())(c"".as_ptr()));
            let factory = (clap_entry.get_factory.unwrap())(CLAP_PLUGIN_FACTORY_ID.as_ptr())
                as *const clap_plugin_factory;
            assert!(!factory.is_null());
            let p = ((*factory).create_plugin.unwrap())(factory, host, PLUGIN_ID.as_ptr());
            assert!(!p.is_null());
            assert!(((*p).init.unwrap())(p));
            assert!(((*p).activate.unwrap())(p, SR, 1, 4096));
            assert!(((*p).start_processing.unwrap())(p));
            Instance { p }
        }
    }

    fn state_ext(&self) -> *const clap_plugin_state {
        unsafe {
            ((*self.p).get_extension.unwrap())(self.p, CLAP_EXT_STATE.as_ptr())
                as *const clap_plugin_state
        }
    }

    fn item_choice_ext(&self) -> *const OscairnPluginItemChoice {
        unsafe {
            ((*self.p).get_extension.unwrap())(self.p, OSCAIRN_EXT_ITEM_CHOICE.as_ptr())
                as *const OscairnPluginItemChoice
        }
    }

    fn get_voicing_item(&self) -> Option<(String, String)> {
        let ext = unsafe { &*self.item_choice_ext() };
        let picker = CString::new(VOICING_PICKER_ID).unwrap();
        let mut id = [0 as c_char; 65];
        let mut sha = [0 as c_char; 65];
        let ok = unsafe {
            (ext.get_item.unwrap())(self.p, picker.as_ptr(), id.as_mut_ptr(), sha.as_mut_ptr())
        };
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

    #[allow(dead_code)]
    fn choose_voicing(&self, name: &str) {
        let (id, item_name, path) = repo_items()
            .into_iter()
            .find(|(_, n, _)| n == name)
            .unwrap_or_else(|| panic!("model {name:?} not found"));
        let put = |field: &mut [c_char], text: &str| {
            for (o, b) in field.iter_mut().zip(text.bytes().chain([0])) {
                *o = b as c_char;
            }
        };
        let mut item: OscairnItem = unsafe { std::mem::zeroed() };
        put(&mut item.type_, model::FORMAT);
        put(&mut item.id, &id);
        put(&mut item.name, &item_name);
        put(&mut item.sha256, &format!("{:064x}", id.len()));
        put(&mut item.path, &path);
        item.version = model::VERSION as u32;
        let ext = unsafe { &*self.item_choice_ext() };
        let picker = CString::new(VOICING_PICKER_ID).unwrap();
        let ty = CString::new(model::FORMAT).unwrap();
        let mut msg = [0 as c_char; 256];
        assert!(unsafe {
            (ext.set_item.unwrap())(
                self.p,
                picker.as_ptr(),
                ty.as_ptr(),
                &item,
                msg.as_mut_ptr(),
                msg.len() as u32,
            )
        });
    }

    fn load_state(&self, bytes: &[u8]) -> bool {
        unsafe extern "C" fn read(s: *const clap_istream, buf: *mut c_void, n: u64) -> i64 {
            let src = unsafe { &mut *((*s).ctx as *mut &[u8]) };
            let k = (n as usize).min(src.len());
            unsafe { std::ptr::copy_nonoverlapping(src.as_ptr(), buf as *mut u8, k) };
            *src = &src[k..];
            k as i64
        }
        let mut src = bytes;
        let stream = clap_istream {
            ctx: &mut src as *mut &[u8] as *mut c_void,
            read: Some(read),
        };
        let ext = self.state_ext();
        unsafe { ((*ext).load.unwrap())(self.p, &stream) }
    }

    fn save_state(&self) -> Vec<u8> {
        unsafe extern "C" fn write(s: *const clap_ostream, buf: *const c_void, n: u64) -> i64 {
            let out = unsafe { &mut *((*s).ctx as *mut Vec<u8>) };
            out.extend_from_slice(unsafe {
                std::slice::from_raw_parts(buf as *const u8, n as usize)
            });
            n as i64
        }
        let mut out = Vec::new();
        let stream = clap_ostream {
            ctx: &mut out as *mut Vec<u8> as *mut c_void,
            write: Some(write),
        };
        let ext = self.state_ext();
        assert!(unsafe { ((*ext).save.unwrap())(self.p, &stream) });
        out
    }

    fn process(&self, mut events: Vec<Ev>) -> (Vec<f32>, Vec<f32>) {
        let mut l = vec![0.0f32; BLOCK];
        let mut r = vec![0.0f32; BLOCK];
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
            ctx: std::ptr::null_mut(),
            try_push: Some(out_push),
        };
        let proc = clap_process {
            steady_time: -1,
            frames_count: BLOCK as u32,
            transport: std::ptr::null(),
            audio_inputs: std::ptr::null(),
            audio_outputs: &mut buf,
            audio_inputs_count: 0,
            audio_outputs_count: 1,
            in_events: &ins,
            out_events: &outs,
        };
        unsafe {
            let status = ((*self.p).process.unwrap())(self.p, &proc);
            assert!(
                status == CLAP_PROCESS_CONTINUE || status == CLAP_PROCESS_SLEEP,
                "unexpected clap_process_status: {status}"
            );
        }
        (l, r)
    }

    fn on_main_thread(&self) {
        unsafe {
            if let Some(cb) = (*self.p).on_main_thread {
                cb(self.p);
            }
        }
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        unsafe {
            ((*self.p).stop_processing.unwrap())(self.p);
            ((*self.p).deactivate.unwrap())(self.p);
            ((*self.p).destroy.unwrap())(self.p);
        }
    }
}

fn collect_states(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            collect_states(&path, out);
        } else if path.extension().and_then(|s| s.to_str()) == Some("state") {
            out.push(path);
        }
    }
}

fn verify_state(path: &Path, host: *const clap_host, expect_roundtrip: bool) {
    let bytes = fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let inst = Instance::new(host);
    assert!(
        inst.load_state(&bytes),
        "{}: state.load failed",
        path.display()
    );
    inst.on_main_thread();

    let saved = inst.save_state();
    assert!(
        !saved.is_empty(),
        "{}: state.save returned empty",
        path.display()
    );
    if expect_roundtrip {
        // A 0.1.x state is written with the older layout: the new one keeps its
        // parameters, and what it saves loads and saves again as it is.
        assert_eq!(saved[..4], bytes[..4], "{}: magic", path.display());
        // Exclude TONEWHEEL_MODEL (id 24): its index depends on the host's
        // installed-model order, while the saved model id is checked below.
        let params = |b: &[u8]| {
            (0..oscairn_organ::params::TONEWHEEL_MODEL)
                .map(|i| b[8 + 4 * i..12 + 4 * i].to_vec())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            params(&saved),
            params(&bytes),
            "{}: parameters",
            path.display()
        );
        let expected_id = match path.file_name().and_then(|s| s.to_str()) {
            Some("default.state") => None,
            Some("jazz-perc.state") => Some("org.oscairn.organ.hammond-b3"),
            Some("rock-drive.state") => Some("org.oscairn.organ.setbfree"),
            _ => None,
        };
        assert_eq!(
            inst.get_voicing_item().as_ref().map(|(id, _)| id.as_str()),
            expected_id,
            "{}: active voicing item",
            path.display()
        );
        let again = Instance::new(host);
        assert!(
            again.load_state(&saved),
            "{}: the saved state does not load",
            path.display()
        );
        again.on_main_thread();
        assert_eq!(
            again.save_state(),
            saved,
            "{}: state did not round-trip identically",
            path.display()
        );
        assert_eq!(
            again.get_voicing_item(),
            inst.get_voicing_item(),
            "{}: get_item did not round-trip",
            path.display()
        );
    }

    let mut peak = 0.0f32;
    for b in 0..32 {
        let evs = if b == 0 {
            vec![note_on(60, 0)]
        } else {
            Vec::new()
        };
        let (l, r) = inst.process(evs);
        for (&sl, &sr) in l.iter().zip(&r) {
            assert!(
                sl.is_finite() && sr.is_finite(),
                "{}: non-finite sample in block {b}",
                path.display()
            );
            peak = peak.max(sl.abs()).max(sr.abs());
        }
    }
    assert!(
        peak > 0.001,
        "{}: rendered audio is silent (peak={peak})",
        path.display()
    );
}

#[test]
fn every_saved_state_opens_and_renders() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/states");
    let mut files = Vec::new();
    collect_states(&root, &mut files);
    assert!(
        !files.is_empty(),
        "no .state files found under {}",
        root.display()
    );
    for path in &files {
        verify_state(path, &ASSETS_HOST.0, true);
        verify_state(path, std::ptr::null(), false);
    }
}

#[test]
#[ignore]
fn generate_0_1_0_states() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/states/0.1.0");
    fs::create_dir_all(&dir).unwrap();

    // default.state: fresh instance, nothing changed.
    {
        let inst = Instance::new(&ASSETS_HOST.0);
        fs::write(dir.join("default.state"), inst.save_state()).unwrap();
    }

    // jazz-perc.state: Hammond B-3 voicing, 888000000 drawbars, 3rd fast soft perc, C3 chorus, click 4.
    {
        let inst = Instance::new(&ASSETS_HOST.0);
        inst.choose_voicing("Hammond B-3");
        let mut evs = Vec::new();
        for (i, d) in [8, 8, 8, 0, 0, 0, 0, 0, 0].into_iter().enumerate() {
            evs.push(param_ev(DRAWBAR_BASE + i, d as f64));
        }
        evs.extend([
            param_ev(PERC_ENABLE, 1.0),
            param_ev(PERC_HARMONIC, 1.0),
            param_ev(PERC_DECAY, 0.0),
            param_ev(PERC_LEVEL, 0.0),
            param_ev(VIBRATO, 6.0),
            param_ev(KEY_CLICK, 4.0),
        ]);
        inst.process(evs);
        fs::write(dir.join("jazz-perc.state"), inst.save_state()).unwrap();
    }

    // rock-drive.state: setBfree voicing, full 888888888 drawbars, C1 chorus, click 6, volume 0.9, fold, -6 dB robbing.
    {
        let inst = Instance::new(&ASSETS_HOST.0);
        inst.choose_voicing("setBfree");
        let mut evs = Vec::new();
        for i in 0..9 {
            evs.push(param_ev(DRAWBAR_BASE + i, 8.0));
        }
        evs.extend([
            param_ev(PERC_ENABLE, 0.0),
            param_ev(VIBRATO, 4.0),
            param_ev(KEY_CLICK, 6.0),
            param_ev(VOLUME, 0.9),
            param_ev(OUT_OF_RANGE, 1.0),
            param_ev(ROBBING_DEPTH, -6.0),
        ]);
        inst.process(evs);
        fs::write(dir.join("rock-drive.state"), inst.save_state()).unwrap();
    }
}
