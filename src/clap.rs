//! CLAP plugin wrapper.
//!
//! The C ABI is the only thing in this file; the engine, parameters and state
//! live in their own modules. The host owns the `clap_plugin` struct: it is
//! boxed whole at `create_plugin`, `plugin_data` points at the `Instance` data
//! beside it, and `destroy` frees the box.

use std::ffi::{c_char, c_void, CStr, CString};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::OnceLock;

use clap_sys::events::*;
use clap_sys::ext::audio_ports::*;
use clap_sys::ext::log::*;
use clap_sys::ext::note_ports::*;
use clap_sys::ext::params::*;
use clap_sys::ext::render::*;
use clap_sys::ext::state::*;
use clap_sys::ext::tail::*;
use clap_sys::factory::plugin_factory::*;
use clap_sys::host::clap_host;
use clap_sys::id::{clap_id, CLAP_INVALID_ID};
use clap_sys::plugin::*;
use clap_sys::plugin_features::*;
use clap_sys::process::*;
use clap_sys::stream::*;
use clap_sys::string_sizes::{CLAP_NAME_SIZE, CLAP_PATH_SIZE};
use clap_sys::version::CLAP_VERSION;

use crate::dsp::{Engine, VoicingSwap};
use crate::model::{self, Listed, Model, MAX_MODELS};
use crate::params::{Params, INFO, PARAM_COUNT, TONEWHEEL_MODEL};
use crate::state;
use crate::voicing::Voicing;

pub const PLUGIN_ID: &CStr = c"org.oscairn.organ";
pub const PLUGIN_NAME: &CStr = c"Oscairn Organ";
// The descriptor's version is the crate's (tools/release/version.py reads it there).
const VERSION: &CStr =
    match CStr::from_bytes_with_nul(concat!(env!("CARGO_PKG_VERSION"), "\0").as_bytes()) {
        Ok(v) => v,
        Err(_) => panic!("crate version"),
    };

static DESCRIPTOR: clap_plugin_descriptor = clap_plugin_descriptor {
    clap_version: CLAP_VERSION,
    id: PLUGIN_ID.as_ptr(),
    name: PLUGIN_NAME.as_ptr(),
    vendor: c"Oscairn".as_ptr(),
    url: c"".as_ptr(),
    manual_url: c"".as_ptr(),
    support_url: c"".as_ptr(),
    version: VERSION.as_ptr(),
    description: c"Tonewheel organ".as_ptr(),
    features: FEATURES.0.as_ptr(),
};

struct Features([*const c_char; 3]);
unsafe impl Sync for Features {}
static FEATURES: Features = Features([
    CLAP_PLUGIN_FEATURE_INSTRUMENT.as_ptr(),
    CLAP_PLUGIN_FEATURE_SYNTHESIZER.as_ptr(),
    std::ptr::null(),
]);

/// The plugin file's path, from `clap_entry.init`: the organ's own models are
/// beside it under a host without Oscairn's assets extension.
static PLUGIN_PATH: OnceLock<PathBuf> = OnceLock::new();

/// Oscairn's host assets extension, `oscairn.assets/draft-5` (oscairn-clap
/// `assets.h`). The members before `item_count` are drafts 1 to 4's, which
/// the organ does not call: `resolve`, `library_root`, `create` and
/// `resolve_sample`.
#[repr(C)]
struct OscairnHostAssets {
    resolve: *const c_void,
    library_root: *const c_void,
    create: *const c_void,
    resolve_sample: *const c_void,
    item_count: Option<unsafe extern "C" fn(*const clap_host, *const c_char, u32) -> u32>,
    item_get: Option<unsafe extern "C" fn(*const clap_host, u32, *mut OscairnItem) -> bool>,
}
/// Only draft 5 has the members the organ calls: a host that answers an
/// older id has a shorter table, so no older id is asked for.
const OSCAIRN_EXT_ASSETS: &CStr = c"oscairn.assets/draft-5";
/// `OSCAIRN_ITEMS_MAX` of `assets.h`: the most items a snapshot holds.
const OSCAIRN_ITEMS_MAX: u32 = 1024;
/// `oscairn_item_t` of `assets.h`.
#[repr(C)]
pub struct OscairnItem {
    pub type_: [c_char; 129],
    pub id: [c_char; 65],
    pub name: [c_char; 257],
    pub sha256: [c_char; 65],
    pub library: [c_char; 65],
    pub path: [c_char; 1024],
    pub version: u32,
}
/// Oscairn's plugin item-choice extension, `oscairn.item-choice/draft-1`
/// (oscairn-clap `assets.h`, RFC 0052).
pub const OSCAIRN_EXT_ITEM_CHOICE: &CStr = c"oscairn.item-choice/draft-1";
/// The `item-picker` element's id in `Layouts/organ.json` and
/// `Layouts/organ-compact.json`.
pub const VOICING_PICKER_ID: &str = "voicing";
/// `oscairn_plugin_item_choice_t` of `assets.h`.
#[repr(C)]
pub struct OscairnPluginItemChoice {
    pub set_item: Option<
        unsafe extern "C" fn(
            plugin: *const clap_plugin,
            picker: *const c_char,
            type_: *const c_char,
            item: *const OscairnItem,
            message: *mut c_char,
            message_capacity: u32,
        ) -> bool,
    >,
    pub get_item: Option<
        unsafe extern "C" fn(
            plugin: *const clap_plugin,
            picker: *const c_char,
            id: *mut c_char,
            sha256: *mut c_char,
        ) -> bool,
    >,
}

// repr(C): the host is handed a pointer to the Instance as a clap_plugin, so `api` must be at offset 0.
#[repr(C)]
struct Instance {
    api: clap_plugin,
    engine: Engine,
    params: Params,
    processing: bool,
    host: *const clap_host,
    /// The host's params, state and log extensions, from `init`; null without them.
    host_params_ext: *const clap_host_params,
    host_state: *const clap_host_state,
    host_log: *const clap_host_log,
    /// Main thread: the models this instance lists (the built-in one first) for
    /// resolving saved states, the active item (`None` for built-in Oscairn),
    /// its voicing and the parameter defaults it gives.
    models: Vec<Listed>,
    active_item: Option<(String, String)>,
    voicing: Voicing<'static>,
    defaults: [u32; PARAM_COUNT],
    /// The sample rate of the last `activate` (`0` when inactive), atomic so
    /// audio-thread `tail_get` never races with main-thread `activate`/`deactivate`.
    active_rate: AtomicU64,
    /// A model's prepared engine, on its way to the audio thread.
    swap: VoicingSwap,
    /// Last value sent to the host in a parameter flush output (atomic so
    /// main-thread `state_load`/`params_flush` never races with audio-thread `process`).
    last_flushed: [AtomicU32; PARAM_COUNT],
    /// Bit i set while parameter i was set by the host and the engine has not
    /// applied it yet; the value is recorded as reported after the render.
    host_params: u32,
    /// The note-on addresses (note_id, port, channel) a key is still holding,
    /// oldest first, and how many. A key struck again keeps both: the host
    /// matches NOTE_END by note id, so each note-on must be answered. The
    /// last field is the note-on's sample offset in this block (0 once the
    /// block is over).
    note_pending: [[(i32, i16, i16, u32); 4]; 128],
    note_pending_count: [u8; 128],
}

impl Instance {
    fn note_on(&mut self, key: u8, velocity: f64, time: u32, addr: (i32, i16, i16)) {
        let key = key & 0x7F;
        let pending = &mut self.note_pending[key as usize];
        let count = self.note_pending_count[key as usize] as usize;
        if count == pending.len() {
            // A fifth note-on on one key drops the oldest address.
            pending.copy_within(1.., 0);
            self.note_pending_count[key as usize] = pending.len() as u8 - 1;
        }
        let count = self.note_pending_count[key as usize] as usize;
        pending[count] = (addr.0, addr.1, addr.2, time);
        self.note_pending_count[key as usize] = count as u8 + 1;
        // Every MIDI note is one of the organ's keys (oscairn/organ#2).
        self.engine.note_on(key, velocity, time);
    }

    fn note_end(addr: (i32, i16, i16), time: u32, key: u8) -> clap_event_note {
        let (note_id, port_index, channel) = addr;
        clap_event_note {
            header: clap_event_header {
                size: std::mem::size_of::<clap_event_note>() as u32,
                time,
                space_id: CLAP_CORE_EVENT_SPACE_ID,
                type_: CLAP_EVENT_NOTE_END,
                flags: 0,
            },
            note_id,
            port_index,
            channel,
            key: key as i16,
            velocity: 0.0,
        }
    }

    /// Report every key whose release reached silence as NOTE_END events. A
    /// key struck more than once gets one NOTE_END per note-on, oldest first.
    fn for_each_note_end(&mut self, mut f: impl FnMut(clap_event_note)) {
        let ended = self.engine.take_ended();
        for &(time, k) in ended.iter() {
            // The engine reports the key index; the pending note-ons are
            // indexed by MIDI key.
            let key = k + crate::dsp::KEY_LOW;
            // A note-on after the silence in the same block started a new
            // sound: it stays pending until that one ends.
            let count = self.note_pending_count[key as usize] as usize;
            let before = self.note_pending[key as usize][..count]
                .iter()
                .filter(|a| a.3 <= time)
                .count();
            for _ in 0..before {
                let addr =
                    Self::pending_pop(&mut self.note_pending, &mut self.note_pending_count, key);
                f(Self::note_end(addr, time, key));
            }
        }
        // The next block's offsets start again at 0: every pending note-on
        // is now before them.
        for (pending, &count) in self.note_pending.iter_mut().zip(&self.note_pending_count) {
            for a in &mut pending[..count as usize] {
                a.3 = 0;
            }
        }
    }

    /// Remove and return the oldest note-on address a key is still holding.
    /// `(-1, -1, -1)` when the key holds none (more than four note-ons of one
    /// key in a block: the oldest was dropped).
    fn pending_pop(
        pending: &mut [[(i32, i16, i16, u32); 4]; 128],
        counts: &mut [u8; 128],
        key: u8,
    ) -> (i32, i16, i16) {
        let count = counts[key as usize] as usize;
        if count == 0 {
            return (-1, -1, -1);
        }
        let (id, port, channel, _) = pending[key as usize][0];
        pending[key as usize].copy_within(1..count, 0);
        counts[key as usize] = (count - 1) as u8;
        (id, port, channel)
    }

    fn active_rate(&self) -> Option<f64> {
        let bits = self.active_rate.load(Ordering::Relaxed);
        (bits != 0).then(|| f64::from_bits(bits))
    }

    fn set_active_rate(&self, rate: Option<f64>) {
        self.active_rate
            .store(rate.map_or(0, f64::to_bits), Ordering::Relaxed);
    }

    /// The value to report to the host for parameter `i`, or `None` when the
    /// stored value is the one the host last set. Host events and a state load
    /// record their values as reported, so the plugin reports nothing today;
    /// the path is for a value the engine changes on its own. `last_flushed`
    /// starts at the defaults, so the first block reports nothing.
    fn take_param_change(&self, i: usize) -> Option<f64> {
        let raw = self.params.get(i);
        if raw == self.last_flushed[i].load(Ordering::Relaxed) {
            return None;
        }
        self.last_flushed[i].store(raw, Ordering::Relaxed);
        Some(crate::params::raw_value(i, raw))
    }

    /// A parameter value from the host: the engine applies it at its sample
    /// offset. The value is recorded as reported once the engine has applied
    /// it, so it is not echoed back.
    fn host_param(&mut self, id: clap_id, value: f64, time: u32) {
        if !value.is_finite() {
            return;
        }
        // The host-parameter bitmask is a u32 (`1u32 << id`), so an id of 32
        // or more would wrap the shift; `PARAM_COUNT` stays below 32
        // (src/params.rs, `parameter_ids_do_not_move`).
        if id < PARAM_COUNT as u32 && id != TONEWHEEL_MODEL as u32 {
            self.host_params |= 1u32 << id;
            self.engine.param(id, value, time);
        }
    }

    /// Record the parameters the host set in this block as reported. The
    /// engine applies its events during `render`, so by now the stored value
    /// is the host's.
    fn sync_host_params(&mut self) {
        let mut bits = self.host_params;
        self.host_params = 0;
        while bits != 0 {
            let i = bits.trailing_zeros() as usize;
            bits &= bits - 1;
            self.last_flushed[i].store(self.params.get(i), Ordering::Relaxed);
        }
    }
}

impl Instance {
    /// A message for the user: through the host's log, or stderr without one.
    fn log(&self, severity: clap_log_severity, msg: &str) {
        let log = unsafe { self.host_log.as_ref() }.and_then(|l| l.log);
        match (log, CString::new(msg)) {
            (Some(log), Ok(text)) => unsafe { log(self.host, severity, text.as_ptr()) },
            _ => eprintln!("Oscairn Organ: {msg}"),
        }
    }

    /// Ask the host to call `on_main_thread` (e.g. to reclaim a retired engine).
    fn request_callback(&self) {
        if let Some(callback) = unsafe { self.host.as_ref() }.and_then(|h| h.request_callback) {
            unsafe { callback(self.host) };
        }
    }

    /// Tell the host that the plugin's state changed (`clap_host_state.mark_dirty`).
    fn mark_dirty(&self) {
        if let Some(mark) = unsafe { self.host_state.as_ref() }.and_then(|s| s.mark_dirty) {
            unsafe { mark(self.host) };
        }
    }

    /// Ask the host to read the parameters again.
    fn rescan(&self, flags: clap_param_rescan_flags) {
        if let Some(rescan) = unsafe { self.host_params_ext.as_ref() }.and_then(|h| h.rescan) {
            unsafe { rescan(self.host, flags) };
        }
    }

    /// Main thread: list the models again: the host's voicing items (draft 5)
    /// or, without them, the folders beside the plugin.
    fn refresh_models(&mut self) {
        if !self.refresh_host_items() {
            self.list_models(&model_folders());
        }
    }

    /// Main thread: list the host's voicing items again; false (the models
    /// are left as they were) when the host has no draft 5.
    fn refresh_host_items(&mut self) -> bool {
        let Some(items) = host_items(self.host) else {
            return false;
        };
        self.models = std::iter::once(Listed::built_in()).chain(items).collect();
        true
    }

    /// Main thread: list the models in `folders` (and the built-in one).
    fn list_models(&mut self, folders: &[PathBuf]) {
        let mut refused = Vec::new();
        self.models = model::list(folders, &mut refused);
        for reason in refused {
            self.log(
                CLAP_LOG_WARNING,
                &format!("voicing model refused: {reason}"),
            );
        }
    }

    /// Main thread: install a validated `Model` and hand it to the engine
    /// without a lock or an allocation on the audio thread. The parameters it
    /// has a field for take its values as their defaults; with `set_values`
    /// (the user chose the model via `set_item`) they are set to them too,
    /// while a state load keeps the values it saved. The host is asked to read
    /// the parameters' info and values again.
    fn apply_model(&mut self, m: Model, active_item: Option<(String, String)>, set_values: bool) {
        self.defaults = model::parameter_defaults(&m.voicing);
        if set_values {
            for &i in &model::MODEL_PARAMETERS {
                self.params.set(i, self.defaults[i]);
            }
        }
        self.active_item = active_item;
        if let Some(rate) = self.active_rate() {
            let mut prepared = Box::new(Engine::new());
            prepared.activate(rate, &m.voicing);
            self.swap.publish(prepared);
        }
        self.voicing = m.voicing;
        self.rescan(CLAP_PARAM_RESCAN_INFO | CLAP_PARAM_RESCAN_VALUES);
    }

    /// Main thread: load listed model `index` for a state load (keeping the
    /// saved parameter values). A model that cannot be read is refused and
    /// logged.
    fn select_listed(&mut self, index: usize) -> Result<(), String> {
        let (read, active_item) = match self.models.get(index) {
            None => (Err(format!("there is no voicing model {index}")), None),
            Some(Listed { path: None, .. }) => (Ok(Model::built_in()), None),
            Some(Listed {
                path: Some(path),
                id,
                sha256,
                ..
            }) => {
                let id = id.clone();
                let sha256 = sha256.clone();
                let res = model::read(path).and_then(|m| {
                    if m.id == id {
                        Ok(m)
                    } else {
                        Err(format!(
                            "{}: its id changed to {} since it was listed",
                            path.display(),
                            m.id
                        ))
                    }
                });
                (res, Some((id, sha256)))
            }
        };
        let m = match read {
            Ok(m) => m,
            Err(e) => {
                self.log(CLAP_LOG_ERROR, &format!("voicing model refused: {e}"));
                return Err(e);
            }
        };
        self.apply_model(m, active_item, false);
        Ok(())
    }

    fn from_raw(plugin: *const clap_plugin) -> &'static mut Instance {
        // The clap_plugin is the first field of the box; plugin_data points at
        // the Instance itself.
        unsafe {
            let data = (*plugin).plugin_data as *mut Instance;
            &mut *data
        }
    }
}

unsafe extern "C" fn entry_init(path: *const c_char) -> bool {
    if !path.is_null() {
        if let Ok(p) = unsafe { CStr::from_ptr(path) }.to_str() {
            let _ = PLUGIN_PATH.set(PathBuf::from(p));
        }
    }
    true
}

/// A NUL-terminated field of an `oscairn_item_t` as text; `None` when it is
/// not UTF-8 or has no NUL.
fn item_text(field: &[c_char]) -> Option<String> {
    let bytes: Vec<u8> = field
        .iter()
        .take_while(|&&c| c != 0)
        .map(|&c| c as _)
        .collect();
    (bytes.len() < field.len())
        .then(|| String::from_utf8(bytes).ok())
        .flatten()
}

/// Main thread: the installed voicing items the host lists (oscairn.assets
/// draft 5), in its order, at most `MAX_MODELS` less the built-in model. `None`
/// when the host has no draft 5 (or lists nothing to this instance), so the
/// folders beside the plugin are read instead.
fn host_items(host: *const clap_host) -> Option<Vec<Listed>> {
    let get = unsafe { host.as_ref() }.and_then(|h| h.get_extension)?;
    let assets = unsafe { get(host, OSCAIRN_EXT_ASSETS.as_ptr()) } as *const OscairnHostAssets;
    let assets = unsafe { assets.as_ref() }?;
    let (item_count, item_get) = (assets.item_count?, assets.item_get?);
    let ty = std::ffi::CString::new(model::FORMAT).ok()?;
    let count =
        unsafe { item_count(host, ty.as_ptr(), model::VERSION as u32) }.min(OSCAIRN_ITEMS_MAX);
    let mut out = Vec::new();
    for index in 0..count {
        if out.len() + 1 == MAX_MODELS {
            break;
        }
        // Zeroed: every text field is a NUL-terminated array until the host fills it.
        let mut item: OscairnItem = unsafe { std::mem::zeroed() };
        if !unsafe { item_get(host, index, &mut item) } {
            break;
        }
        // The host's listing is data: an entry with an unreadable id, name or
        // path, or that takes the built-in model's id, is left out.
        let (Some(id), Some(name), Some(path), Some(sha256)) = (
            item_text(&item.id),
            item_text(&item.name),
            item_text(&item.path),
            item_text(&item.sha256),
        ) else {
            continue;
        };
        if id.is_empty()
            || model::BUILT_IN_ID == id
            || model::BUILT_IN_ALIASES.contains(&id.as_str())
        {
            continue;
        }
        out.push(Listed {
            id,
            name,
            sha256,
            path: Some(PathBuf::from(path)),
        });
    }
    Some(out)
}

/// The folders the organ's models are in on a host without draft 5
/// (docs/models.md, "Installing"): `Voicings` and each `Voicings-<Maker>`
/// beside the plugin file, under `Oscairn Organ`, in name order.
fn model_folders() -> Vec<PathBuf> {
    let Some(root) = PLUGIN_PATH
        .get()
        .and_then(|p| p.parent())
        .map(|d| d.join("Oscairn Organ"))
    else {
        return Vec::new();
    };
    let mut folders: Vec<PathBuf> = std::fs::read_dir(&root)
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n == "Voicings" || n.starts_with("Voicings-"))
        })
        .collect();
    folders.sort();
    folders
}

unsafe extern "C" fn entry_deinit() {}

unsafe extern "C" fn entry_get_factory(id: *const c_char) -> *const c_void {
    if id.is_null() {
        return std::ptr::null();
    }
    let id = unsafe { CStr::from_ptr(id) };
    if id == CLAP_PLUGIN_FACTORY_ID {
        return &FACTORY as *const clap_plugin_factory as *const c_void;
    }
    std::ptr::null()
}

static FACTORY: clap_plugin_factory = clap_plugin_factory {
    get_plugin_count: Some(factory_count),
    get_plugin_descriptor: Some(factory_descriptor),
    create_plugin: Some(factory_create),
};

unsafe extern "C" fn factory_count(_f: *const clap_plugin_factory) -> u32 {
    1
}

unsafe extern "C" fn factory_descriptor(
    _f: *const clap_plugin_factory,
    index: u32,
) -> *const clap_plugin_descriptor {
    if index == 0 {
        &DESCRIPTOR
    } else {
        std::ptr::null()
    }
}

unsafe extern "C" fn factory_create(
    _f: *const clap_plugin_factory,
    host: *const clap_host,
    id: *const c_char,
) -> *const clap_plugin {
    if id.is_null() || CStr::from_ptr(id) != PLUGIN_ID {
        return std::ptr::null();
    }
    let params = Params::new();
    // The host's values are the starting point: the first block must not
    // report every default as a change.
    let last_flushed = std::array::from_fn(|i| AtomicU32::new(params.get(i)));
    let instance = Box::new(Instance {
        api: clap_plugin {
            desc: &DESCRIPTOR,
            plugin_data: std::ptr::null_mut(),
            init: Some(plugin_init),
            destroy: Some(plugin_destroy),
            activate: Some(plugin_activate),
            deactivate: Some(plugin_deactivate),
            start_processing: Some(plugin_start_processing),
            stop_processing: Some(plugin_stop_processing),
            reset: Some(plugin_reset),
            process: Some(plugin_process),
            get_extension: Some(plugin_get_extension),
            on_main_thread: Some(plugin_on_main_thread),
        },
        engine: Engine::new(),
        params,
        processing: false,
        host,
        host_params_ext: std::ptr::null(),
        host_state: std::ptr::null(),
        host_log: std::ptr::null(),
        models: model::list(&[], &mut Vec::new()),
        active_item: None,
        voicing: Voicing::default(),
        defaults: INFO.map(|info| info.default),
        active_rate: AtomicU64::new(0),
        swap: VoicingSwap::new(),
        last_flushed,
        host_params: 0,
        note_pending: [[(-1, -1, -1, 0); 4]; 128],
        note_pending_count: [0; 128],
    });
    let mut instance = instance;
    instance.api.plugin_data = &mut *instance as *mut Instance as *mut c_void;
    Box::into_raw(instance) as *const clap_plugin
}

unsafe extern "C" fn plugin_init(p: *const clap_plugin) -> bool {
    let inst = Instance::from_raw(p);
    if let Some(get) = unsafe { inst.host.as_ref() }.and_then(|h| h.get_extension) {
        inst.host_params_ext =
            unsafe { get(inst.host, CLAP_EXT_PARAMS.as_ptr()) } as *const clap_host_params;
        inst.host_state =
            unsafe { get(inst.host, CLAP_EXT_STATE.as_ptr()) } as *const clap_host_state;
        inst.host_log = unsafe { get(inst.host, CLAP_EXT_LOG.as_ptr()) } as *const clap_host_log;
    }
    inst.refresh_models();
    true
}

unsafe extern "C" fn plugin_destroy(p: *const clap_plugin) {
    if !p.is_null() {
        drop(Box::from_raw(p as *mut Instance));
    }
}

unsafe extern "C" fn plugin_activate(
    p: *const clap_plugin,
    sample_rate: f64,
    _min: u32,
    _max: u32,
) -> bool {
    if !sample_rate.is_finite() || sample_rate <= 0.0 {
        return false;
    }
    let inst = Instance::from_raw(p);
    // Not processing: a model prepared for the old rate is dropped, and the
    // engine is built with the loaded model.
    inst.swap.clear();
    inst.engine.activate(sample_rate, &inst.voicing);
    inst.set_active_rate(Some(sample_rate));
    true
}

unsafe extern "C" fn plugin_deactivate(p: *const clap_plugin) {
    Instance::from_raw(p).set_active_rate(None);
}

unsafe extern "C" fn plugin_start_processing(p: *const clap_plugin) -> bool {
    Instance::from_raw(p).processing = true;
    true
}

unsafe extern "C" fn plugin_stop_processing(p: *const clap_plugin) {
    Instance::from_raw(p).processing = false;
}

unsafe extern "C" fn plugin_reset(p: *const clap_plugin) {
    let inst = Instance::from_raw(p);
    inst.engine.reset();
    inst.note_pending_count.fill(0);
    inst.host_params = 0;
}

unsafe extern "C" fn plugin_on_main_thread(p: *const clap_plugin) {
    let inst = Instance::from_raw(p);
    inst.swap.reclaim();
}

unsafe extern "C" fn plugin_process(
    p: *const clap_plugin,
    process: *const clap_process,
) -> clap_process_status {
    if p.is_null() || process.is_null() {
        return CLAP_PROCESS_ERROR;
    }
    let inst = Instance::from_raw(p);
    if !inst.processing {
        return CLAP_PROCESS_SLEEP;
    }
    let proc = unsafe { &*process };
    let frames = proc.frames_count as usize;
    let out_ptrs = if frames > 0 {
        let outputs = proc.audio_outputs;
        if outputs.is_null() || proc.audio_outputs_count == 0 {
            return CLAP_PROCESS_SLEEP;
        }
        let out = unsafe { &*outputs };
        if out.channel_count < 2 || out.data32.is_null() {
            return CLAP_PROCESS_SLEEP;
        }
        let left = unsafe { *out.data32.add(0) };
        let right = unsafe { *out.data32.add(1) };
        if left.is_null() || right.is_null() {
            return CLAP_PROCESS_SLEEP;
        }
        Some((left, right))
    } else {
        None
    };

    // A model the main thread prepared takes over before this block's events.
    if inst.swap.take_into(&mut inst.engine) {
        inst.request_callback();
    }
    let events = proc.in_events;
    if !events.is_null() {
        let in_events = unsafe { &*events };
        if let (Some(size), Some(get)) = (in_events.size, in_events.get) {
            let count = size(events);
            for i in 0..count {
                let header = get(events, i);
                if header.is_null() || unsafe { (*header).space_id } != CLAP_CORE_EVENT_SPACE_ID {
                    continue;
                }
                // Every event carries its sample offset; the engine applies it at
                // that offset, not at the start of the block.
                // An offset past the block (against the CLAP spec) is the block's
                // last sample: left as it is, it would hold up every event after it.
                let time = unsafe { (*header).time }.min(proc.frames_count.saturating_sub(1));
                let ty = unsafe { (*header).type_ };
                if ty == CLAP_EVENT_NOTE_ON {
                    let e = unsafe { &*(header as *const clap_event_note) };
                    if (0..128).contains(&e.key) {
                        inst.note_on(
                            e.key as u8,
                            e.velocity,
                            time,
                            (e.note_id, e.port_index, e.channel),
                        );
                    }
                } else if ty == CLAP_EVENT_NOTE_OFF {
                    let e = unsafe { &*(header as *const clap_event_note) };
                    if (0..128).contains(&e.key) {
                        inst.engine.note_off(e.key as u8, time);
                    }
                } else if ty == CLAP_EVENT_NOTE_CHOKE {
                    let e = unsafe { &*(header as *const clap_event_note) };
                    if e.key == -1 {
                        inst.engine.choke_all(time);
                    } else if (0..128).contains(&e.key) {
                        inst.engine.note_choke(e.key as u8, time);
                    }
                } else if ty == CLAP_EVENT_PARAM_VALUE {
                    let e = unsafe { &*(header as *const clap_event_param_value) };
                    inst.host_param(e.param_id, e.value, time);
                } else if ty == CLAP_EVENT_MIDI {
                    let e = unsafe { &*(header as *const clap_event_midi) };
                    let status = e.data[0] & 0xF0;
                    let key = e.data[1] & 0x7F;
                    if status == 0x90 && e.data[2] > 0 {
                        let addr = (-1, e.port_index as i16, (e.data[0] & 0x0F) as i16);
                        inst.note_on(key, e.data[2] as f64 / 127.0, time, addr);
                    } else if status == 0x80 || (status == 0x90 && e.data[2] == 0) {
                        inst.engine.note_off(key, time);
                    } else if status == 0xB0 {
                        match e.data[1] {
                            64 => inst.engine.sustain(e.data[2] >= 64, time),
                            120 | 123 => inst.engine.choke_all(time),
                            _ => {}
                        }
                    }
                }
            }
        }
    }

    if let Some((left, right)) = out_ptrs {
        let left = unsafe { std::slice::from_raw_parts_mut(left, frames) };
        let right = unsafe { std::slice::from_raw_parts_mut(right, frames) };
        inst.engine.render(&inst.params, left, right);
    } else {
        inst.engine.drain_events(&inst.params);
    }
    inst.sync_host_params();

    // Parameter flush output: a parameter whose stored value is not the one
    // the host last set is reported once.
    if !proc.out_events.is_null() {
        let out_events = unsafe { &*proc.out_events };
        if let Some(try_push) = out_events.try_push {
            for i in 0..PARAM_COUNT {
                if let Some(value) = inst.take_param_change(i) {
                    let ev = clap_event_param_value {
                        header: clap_event_header {
                            size: std::mem::size_of::<clap_event_param_value>() as u32,
                            time: 0,
                            space_id: CLAP_CORE_EVENT_SPACE_ID,
                            type_: CLAP_EVENT_PARAM_VALUE,
                            flags: 0,
                        },
                        param_id: i as clap_id,
                        cookie: std::ptr::null_mut(),
                        note_id: -1,
                        port_index: -1,
                        channel: -1,
                        key: -1,
                        value,
                    };
                    let _ = try_push(out_events, &ev.header as *const clap_event_header);
                }
            }
            // NOTE_END: every note-on that has ended is reported, including each
            // note-on of a key that was struck more than once.
            inst.for_each_note_end(|ev| {
                let _ = try_push(out_events, &ev.header as *const clap_event_header);
            });
        }
    }
    // Nothing held, nothing releasing, an empty delay line: let the host sleep
    // the plugin until the next event.
    if inst.engine.is_silent() {
        CLAP_PROCESS_SLEEP
    } else {
        CLAP_PROCESS_CONTINUE
    }
}

fn set_param(inst: &mut Instance, id: clap_id, value: f64) {
    if !value.is_finite() {
        return;
    }
    if id < PARAM_COUNT as u32 && id != TONEWHEEL_MODEL as u32 {
        let raw = crate::params::clamp_raw(id as usize, value);
        inst.params.set(id as usize, raw);
        // The host set this value; do not echo it back.
        inst.last_flushed[id as usize].store(raw, Ordering::Relaxed);
    }
}

unsafe extern "C" fn plugin_get_extension(
    p: *const clap_plugin,
    id: *const c_char,
) -> *const c_void {
    if id.is_null() {
        return std::ptr::null();
    }
    let id = unsafe { CStr::from_ptr(id) };
    if id == CLAP_EXT_PARAMS {
        return &PARAMS_EXT as *const clap_plugin_params as *const c_void;
    }
    if id == CLAP_EXT_STATE {
        return &STATE_EXT as *const clap_plugin_state as *const c_void;
    }
    if id == CLAP_EXT_AUDIO_PORTS {
        return &AUDIO_PORTS_EXT as *const clap_plugin_audio_ports as *const c_void;
    }
    if id == CLAP_EXT_NOTE_PORTS {
        return &NOTE_PORTS_EXT as *const clap_plugin_note_ports as *const c_void;
    }
    if id == CLAP_EXT_TAIL {
        return &TAIL_EXT as *const clap_plugin_tail as *const c_void;
    }
    if id == CLAP_EXT_RENDER {
        return &RENDER_EXT as *const clap_plugin_render as *const c_void;
    }
    if id == OSCAIRN_EXT_ITEM_CHOICE {
        return &ITEM_CHOICE_EXT as *const OscairnPluginItemChoice as *const c_void;
    }
    let _ = p;
    std::ptr::null()
}

static PARAMS_EXT: clap_plugin_params = clap_plugin_params {
    count: Some(params_count),
    get_info: Some(params_get_info),
    get_value: Some(params_get_value),
    value_to_text: Some(params_value_to_text),
    text_to_value: Some(params_text_to_value),
    flush: Some(params_flush),
};

unsafe extern "C" fn params_count(_p: *const clap_plugin) -> u32 {
    PARAM_COUNT as u32
}

unsafe extern "C" fn params_get_info(
    p: *const clap_plugin,
    index: u32,
    out: *mut clap_param_info,
) -> bool {
    if out.is_null() || index as usize >= PARAM_COUNT {
        return false;
    }
    let info = &INFO[index as usize];
    let inst = Instance::from_raw(p);
    let default = inst.defaults[index as usize];
    unsafe {
        (*out).id = info.id;
        (*out).flags = if index as usize == TONEWHEEL_MODEL {
            CLAP_PARAM_IS_HIDDEN | CLAP_PARAM_IS_STEPPED | CLAP_PARAM_IS_READONLY
        } else if info.stepped {
            CLAP_PARAM_IS_STEPPED | CLAP_PARAM_IS_AUTOMATABLE
        } else {
            CLAP_PARAM_IS_AUTOMATABLE
        };
        (*out).cookie = std::ptr::null_mut();
        let name = info.name.as_bytes();
        let n = name.len().min(CLAP_NAME_SIZE - 1);
        for (i, &b) in name[..n].iter().enumerate() {
            (*out).name[i] = b as c_char;
        }
        (*out).name[n] = 0;
        for i in 0..CLAP_PATH_SIZE {
            (*out).module[i] = 0;
        }
        (*out).min_value = info.min;
        (*out).max_value = info.max;
        (*out).default_value = crate::params::raw_value(info.id as usize, default);
    }
    true
}

unsafe extern "C" fn params_get_value(p: *const clap_plugin, id: clap_id, out: *mut f64) -> bool {
    if out.is_null() || id as usize >= PARAM_COUNT {
        return false;
    }
    let inst = Instance::from_raw(p);
    let raw = inst.params.get(id as usize);
    let value = crate::params::raw_value(id as usize, raw);
    unsafe { *out = value };
    true
}

/// The two value names of a two-way percussion switch. The percussion on/off
/// switch (id 9) is not one of them: it shows as a number.
fn choice_names(id: clap_id) -> Option<[&'static str; 2]> {
    use crate::params::*;
    Some(match id as usize {
        PERC_HARMONIC => ["2nd", "3rd"],
        PERC_DECAY => ["Fast", "Slow"],
        PERC_LEVEL => ["Soft", "Normal"],
        PERC_TRIGGER => ["Single", "Multi"],
        PERC_SOURCE => ["Wheel", "Oscillator"],
        GENERATOR => ["Tonewheel", "Transistor"],
        VOICING => ["Vox Continental", "Farfisa Compact"],
        OUT_OF_RANGE => ["Extend", "Fold"],
        PERC_CANCEL => ["Off", "On"],
        ROTARY_BYPASS => ["Off", "On"],
        _ => return None,
    })
}

unsafe extern "C" fn params_value_to_text(
    _p: *const clap_plugin,
    id: clap_id,
    value: f64,
    out: *mut c_char,
    cap: u32,
) -> bool {
    if out.is_null() || cap == 0 || id as usize >= PARAM_COUNT || !value.is_finite() {
        return false;
    }
    let text = if id == crate::params::VOLUME as u32 || id == crate::params::OVERDRIVE as u32 {
        format!("{:.0}%", value * 100.0)
    } else if let Some(names) = choice_names(id) {
        names[(value.round() as usize).min(1)].to_string()
    } else if id == crate::params::VIBRATO as u32 {
        ["Off", "V1", "V2", "V3", "C1", "C2", "C3", "Pitch"][(value.round() as usize).min(7)]
            .to_string()
    } else if id == crate::params::ROTARY_SPEED as u32 {
        ["Slow", "Fast", "Brake"][(value.round() as usize).min(2)].to_string()
    } else if (id as usize) < PARAM_COUNT && !crate::params::INFO[id as usize].stepped {
        // The continuous parameters past Volume are levels in dB.
        format!("{value:.1} dB")
    } else {
        format!("{}", value.round() as i32)
    };
    let bytes = text.as_bytes();
    let n = bytes.len().min(cap as usize - 1);
    unsafe {
        for (i, &b) in bytes[..n].iter().enumerate() {
            *out.add(i) = b as c_char;
        }
        *out.add(n) = 0;
    }
    true
}

unsafe extern "C" fn params_text_to_value(
    _p: *const clap_plugin,
    id: clap_id,
    text: *const c_char,
    out: *mut f64,
) -> bool {
    if out.is_null() || text.is_null() || id as usize >= PARAM_COUNT {
        return false;
    }
    let Ok(text) = unsafe { CStr::from_ptr(text) }.to_str() else {
        return false;
    };
    let text = text.trim();
    let value = if id == crate::params::VOLUME as u32 || id == crate::params::OVERDRIVE as u32 {
        // "70%", "70", "0.7" are all accepted; a bare number is a fraction.
        let Some(rest) = text.strip_suffix('%') else {
            return text
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .map(|v| {
                    unsafe { *out = v.clamp(0.0, 1.0) };
                    true
                })
                .unwrap_or(false);
        };
        match rest.trim().parse::<f64>() {
            Ok(p) if p.is_finite() => p.clamp(0.0, 100.0) / 100.0,
            _ => return false,
        }
    } else if let Some(names) = choice_names(id) {
        match names.iter().position(|n| n.eq_ignore_ascii_case(text)) {
            Some(i) => i as f64,
            None => return false,
        }
    } else if id == crate::params::VIBRATO as u32 {
        let lower = text.to_ascii_lowercase();
        match ["off", "v1", "v2", "v3", "c1", "c2", "c3", "pitch"]
            .iter()
            .position(|n| *n == lower)
        {
            Some(i) => i as f64,
            None => return false,
        }
    } else if id == crate::params::ROTARY_SPEED as u32 {
        let lower = text.to_ascii_lowercase();
        match ["slow", "fast", "brake"].iter().position(|n| *n == lower) {
            Some(i) => i as f64,
            None => return false,
        }
    } else {
        match text
            .strip_suffix("dB")
            .map_or(text, str::trim)
            .parse::<f64>()
        {
            Ok(v) if v.is_finite() => v,
            _ => return false,
        }
    };
    unsafe { *out = value };
    true
}

unsafe extern "C" fn params_flush(
    p: *const clap_plugin,
    in_: *const clap_input_events,
    out: *const clap_output_events,
) {
    let inst = Instance::from_raw(p);
    if !in_.is_null() {
        let in_events = unsafe { &*in_ };
        if let (Some(size), Some(get)) = (in_events.size, in_events.get) {
            let count = size(in_);
            for i in 0..count {
                let header = get(in_, i);
                if !header.is_null()
                    && unsafe { (*header).space_id } == CLAP_CORE_EVENT_SPACE_ID
                    && unsafe { (*header).type_ } == CLAP_EVENT_PARAM_VALUE
                {
                    let e = unsafe { &*(header as *const clap_event_param_value) };
                    set_param(inst, e.param_id, e.value);
                }
            }
        }
    }
    // Parameter flush output: the host learns the current value of every
    // parameter that changed while the plugin was not processing.
    if out.is_null() {
        return;
    }
    let out_events = unsafe { &*out };
    let Some(try_push) = out_events.try_push else {
        return;
    };
    for i in 0..PARAM_COUNT {
        if let Some(value) = inst.take_param_change(i) {
            let ev = clap_event_param_value {
                header: clap_event_header {
                    size: std::mem::size_of::<clap_event_param_value>() as u32,
                    time: 0,
                    space_id: CLAP_CORE_EVENT_SPACE_ID,
                    type_: CLAP_EVENT_PARAM_VALUE,
                    flags: 0,
                },
                param_id: i as clap_id,
                cookie: std::ptr::null_mut(),
                note_id: -1,
                port_index: -1,
                channel: -1,
                key: -1,
                value,
            };
            let _ = try_push(out_events, &ev.header as *const clap_event_header);
        }
    }
}

static STATE_EXT: clap_plugin_state = clap_plugin_state {
    save: Some(state_save),
    load: Some(state_load),
};

unsafe extern "C" fn state_save(p: *const clap_plugin, stream: *const clap_ostream) -> bool {
    if stream.is_null() {
        return false;
    }
    let inst = Instance::from_raw(p);
    let mut raw = [0u32; PARAM_COUNT];
    for (i, r) in raw.iter_mut().enumerate() {
        *r = inst.params.get(i);
    }
    let (model_id, model_sha) = match &inst.active_item {
        Some((id, sha)) => (id.as_str(), sha.as_str()),
        None => (model::BUILT_IN_ID, ""),
    };
    let buf = state::save(&raw, model_id, model_sha);
    let out = unsafe { &*stream };
    let Some(write) = out.write else {
        return false;
    };
    let mut written = 0usize;
    while written < buf.len() {
        let remaining = buf.len() - written;
        let n = unsafe {
            write(
                stream,
                buf[written..].as_ptr() as *const c_void,
                remaining as u64,
            )
        };
        if n <= 0 || (n as usize) > remaining {
            return false;
        }
        written += n as usize;
    }
    true
}

unsafe extern "C" fn state_load(p: *const clap_plugin, stream: *const clap_istream) -> bool {
    if stream.is_null() {
        return false;
    }
    let inst = Instance::from_raw(p);
    let mut buf = [0u8; state::MAX_STATE_SIZE];
    let in_ = unsafe { &*stream };
    let Some(read) = in_.read else {
        return false;
    };
    // An older state is shorter; a stream may also return less than asked.
    let mut len = 0usize;
    while len < buf.len() {
        let remaining = buf.len() - len;
        let got = unsafe {
            read(
                stream,
                buf[len..].as_mut_ptr() as *mut c_void,
                remaining as u64,
            )
        };
        if got == 0 {
            break;
        }
        if got < 0 || (got as usize) > remaining {
            return false;
        }
        len += got as usize;
    }
    let Some((raw, saved)) = state::load(&buf[..len]) else {
        return false;
    };
    // The installed items may have changed since this instance listed them.
    inst.refresh_host_items();
    for (i, &v) in raw.iter().enumerate() {
        // A state file is untrusted input: clamp every value on load. A
        // continuous parameter's word is millionths, signed, so it is read
        // back as its value before it is clamped.
        let clamped = crate::params::clamp_raw(i, crate::params::raw_value(i, v));
        inst.params.set(i, clamped);
        inst.last_flushed[i].store(clamped, Ordering::Relaxed);
    }
    // The saved model (RFC 0052, "Which item a state gets"): a state from
    // before models were saved is the built-in model. Its values stay the
    // state's; only the defaults move.
    let index = match saved {
        None => 0,
        Some((id, sha256)) => match model::resolve(&inst.models, &id, &sha256) {
            model::Resolved::Same(i) => i,
            model::Resolved::Changed(i) => {
                let name = inst.models[i].name.clone();
                inst.log(CLAP_LOG_WARNING, &format!("the voicing model '{name}' ({id}) has changed since this was saved; the installed one plays"));
                i
            }
            model::Resolved::Missing => {
                inst.log(CLAP_LOG_ERROR, &format!("the voicing model {id} is not installed; the built-in Oscairn model plays instead"));
                0
            }
        },
    };
    let resolved = if inst.select_listed(index).is_err() {
        inst.apply_model(Model::built_in(), None, false);
        0
    } else {
        index
    };
    let compat = crate::params::clamp_raw(TONEWHEEL_MODEL, resolved as f64);
    inst.params.set(TONEWHEEL_MODEL, compat);
    inst.last_flushed[TONEWHEEL_MODEL].store(compat, Ordering::Relaxed);
    true
}

static AUDIO_PORTS_EXT: clap_plugin_audio_ports = clap_plugin_audio_ports {
    count: Some(audio_ports_count),
    get: Some(audio_ports_get),
};

unsafe extern "C" fn audio_ports_count(_p: *const clap_plugin, is_input: bool) -> u32 {
    if is_input {
        0
    } else {
        1
    }
}

unsafe extern "C" fn audio_ports_get(
    _p: *const clap_plugin,
    index: u32,
    is_input: bool,
    out: *mut clap_audio_port_info,
) -> bool {
    if is_input || index != 0 || out.is_null() {
        return false;
    }
    unsafe {
        *out = clap_audio_port_info {
            id: 0,
            name: [0; CLAP_NAME_SIZE],
            flags: CLAP_AUDIO_PORT_IS_MAIN,
            channel_count: 2,
            port_type: CLAP_PORT_STEREO.as_ptr(),
            in_place_pair: CLAP_INVALID_ID,
        };
        let name = b"Main";
        for (i, &b) in name.iter().enumerate() {
            (*out).name[i] = b as c_char;
        }
    }
    true
}

static NOTE_PORTS_EXT: clap_plugin_note_ports = clap_plugin_note_ports {
    count: Some(note_ports_count),
    get: Some(note_ports_get),
};

unsafe extern "C" fn note_ports_count(_p: *const clap_plugin, is_input: bool) -> u32 {
    if is_input {
        1
    } else {
        0
    }
}

unsafe extern "C" fn note_ports_get(
    _p: *const clap_plugin,
    index: u32,
    is_input: bool,
    out: *mut clap_note_port_info,
) -> bool {
    if !is_input || index != 0 || out.is_null() {
        return false;
    }
    unsafe {
        *out = clap_note_port_info {
            id: 0,
            supported_dialects: CLAP_NOTE_DIALECT_CLAP | CLAP_NOTE_DIALECT_MIDI,
            preferred_dialect: CLAP_NOTE_DIALECT_CLAP,
            name: [0; CLAP_NAME_SIZE],
        };
        let name = b"Notes";
        for (i, &b) in name.iter().enumerate() {
            (*out).name[i] = b as c_char;
        }
    }
    true
}

static TAIL_EXT: clap_plugin_tail = clap_plugin_tail {
    get: Some(tail_get),
};

unsafe extern "C" fn tail_get(p: *const clap_plugin) -> u32 {
    // In samples. The release to its cutoff (`RELEASE_S` is its time constant,
    // so 0.41 s), the segment it ends in, the scanner delay line, and (when
    // the built-in Leslie rotary speaker is active) its early-reflection buffer
    // must be allowed to finish after the last key is released.
    use crate::dsp::{DELAY_SIZE, MAX_SEG, RELEASE_S, SILENCE};
    use crate::params::ROTARY_BYPASS;
    use crate::realism::ER_BUF;
    let inst = Instance::from_raw(p);
    let rate = inst.active_rate().unwrap_or(48000.0);
    let release = RELEASE_S * -(SILENCE as f64).ln() * rate;
    let rotary = if inst.params.get(ROTARY_BYPASS) != 0 {
        ER_BUF
    } else {
        0
    };
    release.ceil() as u32 + (MAX_SEG + DELAY_SIZE + rotary) as u32
}

static RENDER_EXT: clap_plugin_render = clap_plugin_render {
    has_hard_realtime_requirement: Some(render_hard_realtime),
    set: Some(render_set),
};

unsafe extern "C" fn render_hard_realtime(_p: *const clap_plugin) -> bool {
    false
}

unsafe extern "C" fn render_set(p: *const clap_plugin, _mode: clap_plugin_render_mode) -> bool {
    let _ = Instance::from_raw(p);
    true
}

/// Copy `text` into a C buffer of `cap` bytes, NUL-terminated and truncated at
/// a UTF-8 character boundary if needed. Does nothing when `dst` is null or
/// `cap` is 0.
unsafe fn write_c_str(dst: *mut c_char, cap: usize, text: &str) {
    if dst.is_null() || cap == 0 {
        return;
    }
    let mut n = text.len().min(cap - 1);
    while !text.is_char_boundary(n) {
        n -= 1;
    }
    for (i, &b) in text.as_bytes()[..n].iter().enumerate() {
        *dst.add(i) = b as c_char;
    }
    *dst.add(n) = 0;
}

static ITEM_CHOICE_EXT: OscairnPluginItemChoice = OscairnPluginItemChoice {
    set_item: Some(item_choice_set),
    get_item: Some(item_choice_get),
};

unsafe extern "C" fn item_choice_set(
    p: *const clap_plugin,
    picker: *const c_char,
    type_: *const c_char,
    item: *const OscairnItem,
    message: *mut c_char,
    message_capacity: u32,
) -> bool {
    let refuse = |reason: &str| {
        unsafe { write_c_str(message, message_capacity as usize, reason) };
        false
    };
    if p.is_null() {
        return refuse("null plugin");
    }
    if picker.is_null() {
        return refuse("missing picker id");
    }
    let Ok(picker) = unsafe { CStr::from_ptr(picker) }.to_str() else {
        return refuse("invalid picker id");
    };
    if picker != VOICING_PICKER_ID {
        return refuse(&format!("unknown picker '{picker}'"));
    }
    if type_.is_null() {
        return refuse("missing item type");
    }
    let Ok(type_) = unsafe { CStr::from_ptr(type_) }.to_str() else {
        return refuse("invalid item type");
    };
    if type_ != model::FORMAT {
        return refuse(&format!("unsupported item type '{type_}'"));
    }
    let inst = Instance::from_raw(p);
    if item.is_null() {
        inst.apply_model(Model::built_in(), None, true);
        inst.mark_dirty();
        return true;
    }
    let item = unsafe { &*item };
    if item.type_[0] != 0 {
        match item_text(&item.type_) {
            Some(ref t) if t == model::FORMAT => {}
            _ => return refuse("item type does not match org.oscairn.organ.voicing"),
        }
    }
    if item.version > model::VERSION as u32 {
        return refuse(&format!(
            "unsupported voicing version {}: this organ reads version {}",
            item.version,
            model::VERSION
        ));
    }
    let Some(id) = item_text(&item.id) else {
        return refuse("invalid voicing item id");
    };
    if id.is_empty() || id == model::BUILT_IN_ID || model::BUILT_IN_ALIASES.contains(&id.as_str()) {
        return refuse("invalid voicing item id");
    }
    let Some(sha256) = item_text(&item.sha256) else {
        return refuse("invalid voicing item sha256");
    };
    let Some(path) = item_text(&item.path) else {
        return refuse("invalid voicing item path");
    };
    if path.is_empty() {
        return refuse("empty voicing item path");
    }
    let m = match model::read(std::path::Path::new(&path)) {
        Ok(m) if m.id == id => m,
        Ok(m) => {
            let e = format!("{path}: its id is {}, expected {id}", m.id);
            inst.log(CLAP_LOG_ERROR, &format!("voicing model refused: {e}"));
            return refuse(&e);
        }
        Err(e) => {
            inst.log(CLAP_LOG_ERROR, &format!("voicing model refused: {e}"));
            return refuse(&e);
        }
    };
    inst.apply_model(m, Some((id, sha256)), true);
    inst.mark_dirty();
    true
}

unsafe extern "C" fn item_choice_get(
    p: *const clap_plugin,
    picker: *const c_char,
    id: *mut c_char,
    sha256: *mut c_char,
) -> bool {
    if p.is_null() || picker.is_null() || id.is_null() || sha256.is_null() {
        return false;
    }
    let Ok(picker) = unsafe { CStr::from_ptr(picker) }.to_str() else {
        return false;
    };
    if picker != VOICING_PICKER_ID {
        return false;
    }
    let inst = Instance::from_raw(p);
    let Some((ref item_id, ref item_sha)) = inst.active_item else {
        return false;
    };
    unsafe {
        write_c_str(id, 65, item_id);
        write_c_str(sha256, 65, item_sha);
    }
    true
}

#[no_mangle]
pub static clap_entry: clap_sys::entry::clap_plugin_entry = clap_sys::entry::clap_plugin_entry {
    clap_version: CLAP_VERSION,
    init: Some(entry_init),
    deinit: Some(entry_deinit),
    get_factory: Some(entry_get_factory),
};
#[cfg(test)]
#[path = "clap_tests.rs"]
mod render_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instance_is_its_clap_plugin_and_note_end_echoes_the_note_on() {
        let host = std::ptr::null();
        let p = unsafe { factory_create(&FACTORY, host, PLUGIN_ID.as_ptr()) };
        assert_eq!(unsafe { CStr::from_ptr((*(*p).desc).id) }, PLUGIN_ID);
        let inst = Instance::from_raw(p);
        inst.note_on(60, 1.0, 3, (77, 0, 5));
        inst.note_on(10, 1.0, 4, (78, 0, 5)); // below the manual: it plays
        assert_eq!(inst.note_pending_count[10], 1);
        let e = Instance::note_end((77, 0, 5), 9, 60);
        assert_eq!(
            (e.note_id, e.port_index, e.channel, e.key, e.header.time),
            (77, 0, 5, 60, 9)
        );
        unsafe { plugin_destroy(p) };
    }

    #[test]
    fn no_parameter_is_reported_before_the_host_sets_one() {
        let host = std::ptr::null();
        let p = unsafe { factory_create(&FACTORY, host, PLUGIN_ID.as_ptr()) };
        let inst = Instance::from_raw(p);
        // The first block reported every default, because `last_flushed`
        // started at 0.
        for i in 0..PARAM_COUNT {
            assert!(
                inst.take_param_change(i).is_none(),
                "parameter {i} reported before the host set it"
            );
        }
        // A host value is not echoed back: the engine applies it during the
        // render, and the value is recorded as reported afterwards.
        inst.host_param(crate::params::VOLUME as clap_id, 0.5, 0);
        let mut l = [0.0f32; 64];
        let mut r = [0.0f32; 64];
        inst.engine.render(&inst.params, &mut l, &mut r);
        inst.sync_host_params();
        assert!(
            inst.take_param_change(crate::params::VOLUME).is_none(),
            "host value echoed"
        );
        // A value the plugin changed itself is reported once.
        inst.params.set(0, 3);
        assert_eq!(inst.take_param_change(0), Some(3.0));
        assert!(inst.take_param_change(0).is_none());
        unsafe { plugin_destroy(p) };
    }

    #[test]
    fn a_key_struck_twice_gets_one_note_end_per_note_on() {
        // The first note-on's id was overwritten by the second, so only one
        // NOTE_END was ever sent.
        let host = std::ptr::null();
        let p = unsafe { factory_create(&FACTORY, host, PLUGIN_ID.as_ptr()) };
        let inst = Instance::from_raw(p);
        inst.note_on(60, 1.0, 0, (11, 0, 0));
        inst.note_on(60, 1.0, 0, (12, 0, 0));
        inst.engine.note_off(60, 0);
        let params = Params::new();
        let mut l = [0.0f32; 64];
        let mut r = [0.0f32; 64];
        // The release is 30 ms to the 1e-6 cutoff, 0.41 s; 1 s is enough.
        // The ended list is drained every block, as `process` does.
        let mut ends = Vec::new();
        for _ in 0..(48000 / 64) {
            inst.engine.render(&params, &mut l, &mut r);
            inst.for_each_note_end(|ev| ends.push((ev.note_id, ev.key)));
        }
        assert_eq!(ends, [(11, 60), (12, 60)]);
        // The second pass reports nothing: every note-on was answered once.
        let mut again = Vec::new();
        inst.for_each_note_end(|ev| again.push((ev.note_id, ev.key)));
        assert!(again.is_empty(), "NOTE_END reported twice: {again:?}");
        unsafe { plugin_destroy(p) };
    }

    #[test]
    fn a_key_struck_again_after_its_release_ended_in_the_same_block_keeps_its_note_end() {
        // The release reached silence early in a block and the key was struck
        // again later in it: both note-ons were answered with the first
        // sound's NOTE_END, so the new note was reported ended while it sounded.
        let params = Params::new();
        let mut l = [0.0f32; 64];
        let mut r = [0.0f32; 64];
        // A reference engine finds the 32-sample block in which the release ends.
        let mut probe = Engine::new();
        probe.activate(48000.0, &crate::voicing::Voicing::default());
        probe.note_on(60, 1.0, 0);
        probe.note_off(60, 0);
        let mut blocks = 0;
        loop {
            probe.render(&params, &mut l[..32], &mut r[..32]);
            if !probe.take_ended().is_empty() {
                break;
            }
            blocks += 1;
        }
        let host = std::ptr::null();
        let p = unsafe { factory_create(&FACTORY, host, PLUGIN_ID.as_ptr()) };
        let inst = Instance::from_raw(p);
        inst.engine
            .activate(48000.0, &crate::voicing::Voicing::default());
        inst.note_on(60, 1.0, 0, (11, 0, 0));
        inst.engine.note_off(60, 0);
        let mut ends = Vec::new();
        for _ in 0..blocks {
            inst.engine.render(&params, &mut l[..32], &mut r[..32]);
            inst.for_each_note_end(|ev| ends.push(ev.note_id));
        }
        assert!(ends.is_empty());
        // The same 32 samples end the release; the key is struck at 32.
        inst.note_on(60, 1.0, 32, (12, 0, 0));
        inst.engine.render(&params, &mut l, &mut r);
        inst.for_each_note_end(|ev| ends.push(ev.note_id));
        assert_eq!(ends, [11], "the new note-on was ended with the old sound");
        assert!(inst.engine.held_count() == 1);
        // It is answered when its own sound ends.
        inst.engine.note_off(60, 0);
        for _ in 0..(48000 / 64) {
            inst.engine.render(&params, &mut l, &mut r);
            inst.for_each_note_end(|ev| ends.push(ev.note_id));
        }
        assert_eq!(ends, [11, 12]);
        unsafe { plugin_destroy(p) };
    }

    #[test]
    fn the_voicing_text_round_trips() {
        let id = crate::params::VOICING as clap_id;
        for (text, value) in [("Vox Continental", 0.0), ("Farfisa Compact", 1.0)] {
            let text = std::ffi::CString::new(text).unwrap();
            let mut out = 0.0f64;
            assert!(unsafe { params_text_to_value(std::ptr::null(), id, text.as_ptr(), &mut out) });
            assert_eq!(out, value);
            let mut buf = [0 as c_char; 32];
            assert!(unsafe {
                params_value_to_text(
                    std::ptr::null(),
                    id,
                    value,
                    buf.as_mut_ptr(),
                    buf.len() as u32,
                )
            });
            let got = unsafe { CStr::from_ptr(buf.as_ptr()) }.to_str().unwrap();
            assert_eq!(got, text.to_str().unwrap());
        }
    }

    #[test]
    fn percussion_source_text_round_trips() {
        let id = crate::params::PERC_SOURCE as clap_id;
        for (text, value) in [("Wheel", 0.0), ("Oscillator", 1.0)] {
            let text = std::ffi::CString::new(text).unwrap();
            let mut out = 0.0f64;
            assert!(unsafe { params_text_to_value(std::ptr::null(), id, text.as_ptr(), &mut out) });
            assert_eq!(out, value);
            let mut buf = [0 as c_char; 32];
            assert!(unsafe {
                params_value_to_text(
                    std::ptr::null(),
                    id,
                    value,
                    buf.as_mut_ptr(),
                    buf.len() as u32,
                )
            });
            let got = unsafe { CStr::from_ptr(buf.as_ptr()) }.to_str().unwrap();
            assert_eq!(got, text.to_str().unwrap());
        }
        // The percussion on/off switch was inside the name table's range and
        // indexed it at id - 10, which wrapped: a panic across the C boundary.
        let mut buf = [0 as c_char; 32];
        let on = crate::params::PERC_ENABLE as clap_id;
        assert!(unsafe {
            params_value_to_text(
                std::ptr::null(),
                on,
                1.0,
                buf.as_mut_ptr(),
                buf.len() as u32,
            )
        });
        assert_eq!(
            unsafe { CStr::from_ptr(buf.as_ptr()) }.to_str().unwrap(),
            "1"
        );
    }
}
