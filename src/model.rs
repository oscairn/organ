//! The voicing model: a library item of type `org.oscairn.organ.voicing`, the
//! document `voicing.json` of a `<name>.ovoicing` folder, version 1
//! (oscairn/organ#2, #37; oscairn RFC 0052).
//!
//! A model document is one JSON object. `docs/models.md` describes it and
//! `docs/voicing.schema.json` is its schema. A file is untrusted input, so the
//! reader checks everything before the engine sees it: the kind and version,
//! every field's type, range and size, and it refuses a field it does not
//! know, as the host's file readers do. A field the file leaves out takes the
//! built-in model's value (`Voicing::default()`), so a file written before a
//! field existed still loads.

use std::io::Read;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::params::{
    clamp_raw, INFO, OUT_OF_RANGE, OVERDRIVE, PARAM_COUNT, PERC_CANCEL, PERC_DROP, ROBBING_DEPTH,
    ROTARY_BYPASS,
};
use crate::voicing::{
    AmpModel, ComboVoicing, FilterShape, KeyClickModel, RotaryModel, Voicing, Wave, FOOTAGES,
};
use crate::wheels::{OutOfRange, WHEEL_COUNT};

/// The most models an instance lists, the built-in one included.
pub const MAX_MODELS: usize = 64;
/// The format every voicing model document declares, which is also the
/// item type's id.
pub const FORMAT: &str = "org.oscairn.organ.voicing";
/// The folder suffix of a voicing item and the name of its document.
pub const FOLDER_SUFFIX: &str = "ovoicing";
pub const DOCUMENT: &str = "voicing.json";
/// The format version this reader reads.
pub const VERSION: u64 = 1;
/// The largest file the reader opens. The biggest file the format allows (a
/// cycle of `MAX_CYCLE` samples on every wheel) is larger; files of that size
/// are refused rather than parsed.
pub const MAX_FILE_BYTES: usize = 1 << 20;
/// The longest single cycle a wheel's `wave` entry may have.
pub const MAX_CYCLE: usize = 4096;

/// Every field a file may have, in the order docs/models.md lists them.
pub const FIELDS: [&str; 20] = [
    "format",
    "version",
    "info",
    "wheel_level",
    "leakage",
    "key_taper",
    "wave",
    "noise_click",
    "combo",
    "out_of_range",
    "compartment_crosstalk",
    "perc_cancel_1ft",
    "perc_normal_drawbar_drop_db",
    "robbing_depth_db",
    "drawbar_law",
    "foldback_db_per_octave",
    "lowest_wheel",
    "key_click_model",
    "amp",
    "rotary",
];

/// The id of the built-in model, the one the plugin has without any file.
pub const BUILT_IN_ID: &str = "org.oscairn.organ.oscairn";
/// Its name.
pub const BUILT_IN_NAME: &str = "Oscairn";
/// Ids a saved state may still name the built-in model by: its id before it
/// was renamed.
pub const BUILT_IN_ALIASES: [&str; 1] = ["org.oscairn.organ.default"];

/// The members of a document's `info` block; every one is required.
const INFO_MEMBERS: [&str; 9] = [
    "id",
    "name",
    "description",
    "tags",
    "color",
    "revision",
    "parent",
    "hash",
    "origin",
];

/// The parameters a model gives a default to, one per field: Out of Range,
/// Robbing Depth, Percussion 1' Cancel, Percussion Drawbar Drop, Overdrive and
/// Rotary Speaker.
pub const MODEL_PARAMETERS: [usize; 6] = [
    OUT_OF_RANGE,
    ROBBING_DEPTH,
    PERC_CANCEL,
    PERC_DROP,
    OVERDRIVE,
    ROTARY_BYPASS,
];

/// Every parameter's default under `voicing`: the parameter table's, with the
/// six of `MODEL_PARAMETERS` from the voicing's fields.
pub fn parameter_defaults(voicing: &Voicing) -> [u32; PARAM_COUNT] {
    let mut d = INFO.map(|info| info.default);
    d[OUT_OF_RANGE] = (voicing.out_of_range == OutOfRange::Fold) as u32;
    d[ROBBING_DEPTH] = clamp_raw(ROBBING_DEPTH, voicing.robbing_depth_db as f64);
    d[PERC_CANCEL] = voicing.perc_cancel_1ft as u32;
    d[PERC_DROP] = clamp_raw(PERC_DROP, voicing.perc_normal_drawbar_drop_db as f64);
    d[OVERDRIVE] = clamp_raw(OVERDRIVE, voicing.amp.drive as f64);
    d[ROTARY_BYPASS] = voicing.rotary.enabled as u32;
    d
}

/// A model read from a file: its id and name, and the voicing the engine uses.
pub struct Model {
    pub id: String,
    pub name: String,
    pub voicing: Voicing<'static>,
}

impl Model {
    /// The built-in model: `Voicing::default()`.
    pub fn built_in() -> Model {
        Model {
            id: BUILT_IN_ID.into(),
            name: BUILT_IN_NAME.into(),
            voicing: Voicing::default(),
        }
    }
}

/// One model an instance lists: the built-in one (no path) or an item's.
pub struct Listed {
    pub id: String,
    pub name: String,
    /// The item's content hash as the host computed it; empty for the
    /// built-in model and for an item listed from a folder (no host).
    pub sha256: String,
    /// The item's document, or `None` for the built-in model.
    pub path: Option<PathBuf>,
}

impl Listed {
    pub fn built_in() -> Listed {
        Listed {
            id: BUILT_IN_ID.into(),
            name: BUILT_IN_NAME.into(),
            sha256: String::new(),
            path: None,
        }
    }
}

/// What a saved model resolves to among the listed ones.
#[derive(Debug, PartialEq)]
pub enum Resolved {
    /// The model the state named (or the same contents): nothing to report.
    Same(usize),
    /// An installed model with the same id and other contents: it plays and
    /// the change is reported.
    Changed(usize),
    /// None installed: the built-in model plays and the model is reported
    /// missing.
    Missing,
}

/// Which listed model a state's `id` and `sha256` name (oscairn RFC 0052,
/// "Which item a state gets"): the built-in model by its id or an alias; else
/// the first with that id and hash; else the first with that hash; else the
/// first with that id; else none. A state with no hash (older than state
/// version 9, or saved from an item listed without one) or an item listed
/// without one matches by id alone.
pub fn resolve(models: &[Listed], id: &str, sha256: &str) -> Resolved {
    if id.is_empty() || id == BUILT_IN_ID || BUILT_IN_ALIASES.contains(&id) {
        return Resolved::Same(0);
    }
    let first = |f: &dyn Fn(&Listed) -> bool| {
        models
            .iter()
            .enumerate()
            .skip(1)
            .find(|(_, m)| f(m))
            .map(|(i, _)| i)
    };
    let unknown = |m: &Listed| sha256.is_empty() || m.sha256.is_empty();
    if let Some(i) = first(&|m| m.id == id && (unknown(m) || m.sha256 == sha256)) {
        return Resolved::Same(i);
    }
    if let Some(i) = first(&|m| !sha256.is_empty() && m.sha256 == sha256) {
        return Resolved::Same(i);
    }
    match first(&|m| m.id == id) {
        Some(i) => Resolved::Changed(i),
        None => Resolved::Missing,
    }
}

/// The models in `folders`: the built-in one first, then each folder's
/// `<name>.ovoicing/voicing.json` items in folder-name order, the folders in
/// the order given, at most `MAX_MODELS` in all. An item the reader refuses,
/// or whose id an earlier model has (or the built-in model's), is left out
/// and its reason pushed to `refused`. A folder that does not exist is
/// skipped. Only this layout is read: a flat `.json` file is not an item.
pub fn list(folders: &[PathBuf], refused: &mut Vec<String>) -> Vec<Listed> {
    let mut out = vec![Listed::built_in()];
    for folder in folders {
        let Ok(entries) = std::fs::read_dir(folder) else {
            continue;
        };
        let mut items: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|x| x == FOLDER_SUFFIX) && p.is_dir())
            .collect();
        items.sort();
        for item in items {
            let path = item.join(DOCUMENT);
            if out.len() == MAX_MODELS {
                refused.push(format!("{}: more than {MAX_MODELS} voicing models; this one and any after it are left out", path.display()));
                return out;
            }
            match read(&path) {
                Ok(m)
                    if m.id == BUILT_IN_ID
                        || BUILT_IN_ALIASES.contains(&m.id.as_str())
                        || out.iter().any(|l| l.id == m.id) =>
                {
                    refused.push(format!(
                        "{}: id {} is already another model's; the first one is kept",
                        path.display(),
                        m.id
                    ))
                }
                Ok(m) => out.push(Listed {
                    id: m.id,
                    name: m.name,
                    sha256: String::new(),
                    path: Some(path),
                }),
                Err(e) => refused.push(e),
            }
        }
    }
    out
}

/// Read and check the model document at `path`. The error names the file and
/// what is wrong with it.
pub fn read(path: &Path) -> Result<Model, String> {
    let fail = |e: String| format!("{}: {e}", path.display());
    let mut text = String::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(MAX_FILE_BYTES as u64 + 1).read_to_string(&mut text))
        .map_err(|e| fail(e.to_string()))?;
    if text.len() > MAX_FILE_BYTES {
        return Err(fail(format!("larger than {MAX_FILE_BYTES} bytes")));
    }
    parse(&text).map_err(fail)
}

/// Check a model file's text and build its voicing.
pub fn parse(text: &str) -> Result<Model, String> {
    if text.len() > MAX_FILE_BYTES {
        return Err(format!("larger than {MAX_FILE_BYTES} bytes"));
    }
    let root: Value = serde_json::from_str(text).map_err(|e| format!("not valid JSON: {e}"))?;
    let obj = root.as_object().ok_or("not a JSON object")?;
    if let Some(key) = obj.keys().find(|k| !FIELDS.contains(&k.as_str())) {
        return Err(format!("unknown field `{key}`"));
    }
    match obj.get("format") {
        Some(Value::String(k)) if k == FORMAT => {}
        Some(other) => {
            return Err(format!(
                "format is {other}, not \"{FORMAT}\": not an organ voicing model"
            ))
        }
        None => {
            return Err(format!(
                "no `format`: an organ voicing model says \"format\": \"{FORMAT}\""
            ))
        }
    }
    match obj.get("version") {
        Some(v) if v.as_u64() == Some(VERSION) => {}
        Some(v) => return Err(format!("version {v}: this organ reads version {VERSION}")),
        None => return Err("no `version`".into()),
    }
    let (id, name) = info(obj.get("info").ok_or("no `info`")?)?;

    let mut v = Voicing::default();
    if let Some(x) = obj.get("wheel_level") {
        v.wheel_level = numbers(x, "wheel_level", 0.0, 4.0)?;
    }
    if let Some(x) = obj.get("leakage") {
        v.leakage = numbers(x, "leakage", 0.0, 1.0)?;
    }
    if let Some(x) = obj.get("key_taper") {
        v.key_taper = numbers(x, "key_taper", 0.0, 4.0)?;
    }
    if let Some(x) = obj.get("wave") {
        let entries = x.as_array().ok_or("`wave` is not an array")?;
        for (i, e) in entries.iter().enumerate() {
            let at = format!("wave[{i}]");
            let e = e.as_object().ok_or(format!("`{at}` is not an object"))?;
            only(e, &["wheel", "cycle"], &at)?;
            let wheel = e.get("wheel").ok_or(format!("`{at}` has no `wheel`"))?;
            let wheel = number(wheel, &format!("{at}.wheel"), 1.0, WHEEL_COUNT as f64)?;
            if wheel.fract() != 0.0 {
                return Err(format!("`{at}.wheel` {wheel} is not a whole number"));
            }
            let w = wheel as usize - 1;
            if matches!(v.wave[w], Wave::Cycle(_)) {
                return Err(format!("`{at}`: wheel {wheel} is listed twice"));
            }
            let cycle = e
                .get("cycle")
                .and_then(Value::as_array)
                .ok_or(format!("`{at}.cycle` is not an array"))?;
            if cycle.len() < 2 || cycle.len() > MAX_CYCLE {
                return Err(format!(
                    "`{at}.cycle` has {} samples: 2 to {MAX_CYCLE}",
                    cycle.len()
                ));
            }
            let samples = cycle
                .iter()
                .enumerate()
                .map(|(j, s)| number(s, &format!("{at}.cycle[{j}]"), -1.0, 1.0).map(|s| s as f32))
                .collect::<Result<Vec<f32>, String>>()?;
            v.wave[w] = Wave::Cycle(samples);
        }
    }
    if let Some(x) = obj.get("noise_click") {
        v.noise_click = number(x, "noise_click", 0.0, 4.0)? as f32;
    }
    if let Some(x) = obj.get("combo") {
        let entries = x.as_array().ok_or("`combo` is not an array")?;
        if entries.len() != 2 {
            return Err(format!(
                "`combo` has {} entries: it has two, Vox Continental then Farfisa Compact",
                entries.len()
            ));
        }
        for (i, e) in entries.iter().enumerate() {
            v.combo[i] = combo(e, &format!("combo[{i}]"))?;
        }
    }
    if let Some(x) = obj.get("out_of_range") {
        v.out_of_range = match x.as_str() {
            Some("extend") => OutOfRange::Extend,
            Some("fold") => OutOfRange::Fold,
            _ => return Err(format!("`out_of_range` is {x}: \"extend\" or \"fold\"")),
        };
    }
    if let Some(x) = obj.get("compartment_crosstalk") {
        v.compartment_crosstalk = number(x, "compartment_crosstalk", 0.0, 0.5)? as f32;
    }
    if let Some(x) = obj.get("perc_cancel_1ft") {
        v.perc_cancel_1ft = x
            .as_bool()
            .ok_or(format!("`perc_cancel_1ft` is {x}: true or false"))?;
    }
    // The two dB fields set parameters' defaults, so their ranges are the
    // parameters' (src/params.rs).
    if let Some(x) = obj.get("perc_normal_drawbar_drop_db") {
        v.perc_normal_drawbar_drop_db = number(x, "perc_normal_drawbar_drop_db", -6.0, 0.0)? as f32;
    }
    if let Some(x) = obj.get("robbing_depth_db") {
        v.robbing_depth_db = number(x, "robbing_depth_db", -12.0, 0.0)? as f32;
    }
    if let Some(x) = obj.get("drawbar_law") {
        v.drawbar_law = drawbar_law(x)?;
    }
    if let Some(x) = obj.get("foldback_db_per_octave") {
        v.foldback_db_per_octave = number(x, "foldback_db_per_octave", -12.0, 0.0)? as f32;
    }
    if let Some(x) = obj.get("lowest_wheel") {
        let wheel = number(x, "lowest_wheel", 1.0, 13.0)?;
        if wheel.fract() != 0.0 {
            return Err(format!("`lowest_wheel` {wheel} is not a whole number"));
        }
        v.lowest_wheel = wheel as u8;
    }
    if let Some(x) = obj.get("key_click_model") {
        v.key_click_model = parse_key_click_model(x)?;
    }
    if let Some(x) = obj.get("amp") {
        v.amp = parse_amp_model(x)?;
    }
    if let Some(x) = obj.get("rotary") {
        v.rotary = parse_rotary_model(x)?;
    }
    Ok(Model {
        id,
        name,
        voicing: v,
    })
}

/// Check a document's info block (RFC 0052, as a Performance's: every member
/// present) and return its id and name.
fn info(x: &Value) -> Result<(String, String), String> {
    let obj = x.as_object().ok_or("`info` is not an object")?;
    only(obj, &INFO_MEMBERS, "info")?;
    if let Some(key) = INFO_MEMBERS.iter().find(|k| !obj.contains_key(**k)) {
        return Err(format!("`info` has no `{key}`"));
    }
    let id = text_field(obj, "id", 64)?.ok_or("no `id`")?;
    if !id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
    {
        return Err(format!(
            "`info.id` {id:?} has a character other than A-Z, a-z, 0-9, '.', '-' and '_'"
        ));
    }
    let name = text_field(obj, "name", 256)?.ok_or("no `name`")?;
    text_or_empty(obj, "description", 4096)?;
    let tags = obj["tags"]
        .as_array()
        .ok_or("`info.tags` is not an array")?;
    if tags.len() > 32
        || tags
            .iter()
            .any(|t| !t.as_str().is_some_and(|t| (1..=64).contains(&t.len())))
    {
        return Err(
            "`info.tags` has more than 32 entries, or an entry that is not 1 to 64 bytes of text"
                .into(),
        );
    }
    match obj["color"].as_str() {
        Some(c)
            if c.is_empty()
                || (c.len() == 7
                    && c.starts_with('#')
                    && c[1..].bytes().all(|b| b.is_ascii_hexdigit())) => {}
        _ => return Err("`info.color` is not #rrggbb or empty".into()),
    }
    for key in ["revision", "parent", "hash"] {
        text_or_empty(obj, key, 128)?;
    }
    if !obj["origin"].is_null() && !obj["origin"].is_object() {
        return Err("`info.origin` is not null or an object".into());
    }
    Ok((id, name))
}

/// An info member that is text of at most `max` bytes, empty allowed;
/// only the description may hold control characters (line breaks).
fn text_or_empty(obj: &Map<String, Value>, key: &str, max: usize) -> Result<(), String> {
    let s = obj[key]
        .as_str()
        .ok_or(format!("`info.{key}` is not a string"))?;
    if s.len() > max || (key != "description" && s.chars().any(char::is_control)) {
        return Err(format!(
            "`info.{key}` is over {max} bytes or has a control character"
        ));
    }
    Ok(())
}

/// A string field of at most `max` bytes with no control characters, or
/// `None` when the object leaves it out.
fn text_field(obj: &Map<String, Value>, key: &str, max: usize) -> Result<Option<String>, String> {
    let Some(x) = obj.get(key) else {
        return Ok(None);
    };
    let s = x.as_str().ok_or(format!("`{key}` is not a string"))?;
    if s.is_empty() || s.len() > max {
        return Err(format!("`{key}` is {} bytes: 1 to {max}", s.len()));
    }
    if s.chars().any(char::is_control) {
        return Err(format!("`{key}` has a control character"));
    }
    Ok(Some(s.to_string()))
}

/// Refuse a member of `obj` not in `allowed`.
fn only(obj: &Map<String, Value>, allowed: &[&str], at: &str) -> Result<(), String> {
    match obj.keys().find(|k| !allowed.contains(&k.as_str())) {
        Some(key) => Err(format!("`{at}` has an unknown field `{key}`")),
        None => Ok(()),
    }
}

/// A finite number in `min..=max`.
fn number(x: &Value, at: &str, min: f64, max: f64) -> Result<f64, String> {
    let n = x.as_f64().ok_or(format!("`{at}` is {x}, not a number"))?;
    if !(min..=max).contains(&n) {
        return Err(format!("`{at}` is {n}: {min} to {max}"));
    }
    Ok(n)
}

/// An array of exactly `N` numbers, each in `min..=max`.
fn numbers<const N: usize>(x: &Value, at: &str, min: f64, max: f64) -> Result<[f32; N], String> {
    let a = x.as_array().ok_or(format!("`{at}` is not an array"))?;
    if a.len() != N {
        return Err(format!("`{at}` has {} entries: it has {N}", a.len()));
    }
    let mut out = [0.0f32; N];
    for (i, (o, n)) in out.iter_mut().zip(a).enumerate() {
        *o = number(n, &format!("{at}[{i}]"), min, max)? as f32;
    }
    Ok(out)
}

/// The drawbar law: the gain at each drawbar position 0..8 relative to
/// position 8. Nine numbers, each finite and in 0..=1, the first 0, the last
/// 1, and never decreasing.
fn drawbar_law(x: &Value) -> Result<[f32; 9], String> {
    let law = numbers::<9>(x, "drawbar_law", 0.0, 1.0)?;
    if law[0] != 0.0 {
        return Err(format!(
            "`drawbar_law` starts at {}: it starts at 0",
            law[0]
        ));
    }
    if law[8] != 1.0 {
        return Err(format!("`drawbar_law` ends at {}: it ends at 1", law[8]));
    }
    for i in 1..9 {
        if law[i] < law[i - 1] {
            return Err(format!(
                "`drawbar_law[{i}]` is {}: it is below `drawbar_law[{}]` ({})",
                law[i],
                i - 1,
                law[i - 1]
            ));
        }
    }
    Ok(law)
}

/// Per-busbar key-click contact bounce and matching-transformer sag.
fn parse_key_click_model(x: &Value) -> Result<KeyClickModel, String> {
    let e = x.as_object().ok_or("`key_click_model` is not an object")?;
    only(
        e,
        &[
            "contact_bounce",
            "bounce_spread_ms",
            "transformer_hz",
            "transformer_q",
            "transformer_sag",
        ],
        "key_click_model",
    )?;
    let mut m = KeyClickModel::default();
    if let Some(v) = e.get("contact_bounce") {
        m.contact_bounce = number(v, "key_click_model.contact_bounce", 0.0, 2.0)? as f32;
    }
    if let Some(v) = e.get("bounce_spread_ms") {
        m.bounce_spread_ms = number(v, "key_click_model.bounce_spread_ms", 0.1, 3.0)? as f32;
    }
    if let Some(v) = e.get("transformer_hz") {
        m.transformer_hz = number(v, "key_click_model.transformer_hz", 400.0, 6000.0)? as f32;
    }
    if let Some(v) = e.get("transformer_q") {
        m.transformer_q = number(v, "key_click_model.transformer_q", 0.3, 6.0)? as f32;
    }
    if let Some(v) = e.get("transformer_sag") {
        m.transformer_sag = number(v, "key_click_model.transformer_sag", 0.0, 0.5)? as f32;
    }
    Ok(m)
}

/// Tube amp (AO-28 / 6550) asymmetric overdrive and power-supply sag.
fn parse_amp_model(x: &Value) -> Result<AmpModel, String> {
    let e = x.as_object().ok_or("`amp` is not an object")?;
    only(
        e,
        &[
            "drive",
            "asymmetry",
            "sag",
            "pre_emphasis_hz",
            "tone_lpf_hz",
            "shaper_curve",
        ],
        "amp",
    )?;
    let mut m = AmpModel::default();
    if let Some(v) = e.get("drive") {
        m.drive = number(v, "amp.drive", 0.0, 1.0)? as f32;
    }
    if let Some(v) = e.get("asymmetry") {
        m.asymmetry = number(v, "amp.asymmetry", 0.0, 1.0)? as f32;
    }
    if let Some(v) = e.get("sag") {
        m.sag = number(v, "amp.sag", 0.0, 1.0)? as f32;
    }
    if let Some(v) = e.get("pre_emphasis_hz") {
        m.pre_emphasis_hz = number(v, "amp.pre_emphasis_hz", 100.0, 2000.0)? as f32;
    }
    if let Some(v) = e.get("tone_lpf_hz") {
        m.tone_lpf_hz = number(v, "amp.tone_lpf_hz", 1500.0, 12000.0)? as f32;
    }
    if let Some(v) = e.get("shaper_curve") {
        let curve = numbers::<9>(v, "amp.shaper_curve", 0.0, 1.0)?;
        for i in 1..9 {
            if curve[i] < curve[i - 1] {
                return Err(format!(
                    "`amp.shaper_curve[{i}]` is {}: below `amp.shaper_curve[{}]` ({})",
                    curve[i],
                    i - 1,
                    curve[i - 1]
                ));
            }
        }
        m.shaper_curve = curve;
    }
    Ok(m)
}

/// Leslie rotary speaker cabinet, crossover, polar pattern and dual-mic model.
fn parse_rotary_model(x: &Value) -> Result<RotaryModel, String> {
    let e = x.as_object().ok_or("`rotary` is not an object")?;
    only(
        e,
        &[
            "enabled",
            "crossover_hz",
            "horn_slow_hz",
            "horn_fast_hz",
            "drum_slow_hz",
            "drum_fast_hz",
            "horn_accel_s",
            "horn_decel_s",
            "drum_accel_s",
            "drum_decel_s",
            "horn_doppler",
            "drum_doppler",
            "horn_polar_curve",
            "horn_bright_hz",
            "horn_level",
            "drum_level",
            "mic_distance",
            "mic_angle_deg",
            "cabinet_resonance_hz",
            "cabinet_resonance_db",
            "cabinet_air",
        ],
        "rotary",
    )?;
    let mut m = RotaryModel::default();
    if let Some(v) = e.get("enabled") {
        m.enabled = v
            .as_bool()
            .ok_or(format!("`rotary.enabled` is {v}: true or false"))?;
    }
    if let Some(v) = e.get("crossover_hz") {
        m.crossover_hz = number(v, "rotary.crossover_hz", 200.0, 2000.0)? as f32;
    }
    if let Some(v) = e.get("horn_slow_hz") {
        m.horn_slow_hz = number(v, "rotary.horn_slow_hz", 0.2, 2.0)? as f32;
    }
    if let Some(v) = e.get("horn_fast_hz") {
        m.horn_fast_hz = number(v, "rotary.horn_fast_hz", 3.0, 10.0)? as f32;
    }
    if let Some(v) = e.get("drum_slow_hz") {
        m.drum_slow_hz = number(v, "rotary.drum_slow_hz", 0.2, 2.0)? as f32;
    }
    if let Some(v) = e.get("drum_fast_hz") {
        m.drum_fast_hz = number(v, "rotary.drum_fast_hz", 3.0, 10.0)? as f32;
    }
    if let Some(v) = e.get("horn_accel_s") {
        m.horn_accel_s = number(v, "rotary.horn_accel_s", 0.1, 5.0)? as f32;
    }
    if let Some(v) = e.get("horn_decel_s") {
        m.horn_decel_s = number(v, "rotary.horn_decel_s", 0.1, 5.0)? as f32;
    }
    if let Some(v) = e.get("drum_accel_s") {
        m.drum_accel_s = number(v, "rotary.drum_accel_s", 0.2, 8.0)? as f32;
    }
    if let Some(v) = e.get("drum_decel_s") {
        m.drum_decel_s = number(v, "rotary.drum_decel_s", 0.2, 8.0)? as f32;
    }
    if let Some(v) = e.get("horn_doppler") {
        m.horn_doppler = number(v, "rotary.horn_doppler", 0.0, 2.0)? as f32;
    }
    if let Some(v) = e.get("drum_doppler") {
        m.drum_doppler = number(v, "rotary.drum_doppler", 0.0, 2.0)? as f32;
    }
    if let Some(v) = e.get("horn_polar_curve") {
        m.horn_polar_curve = numbers::<8>(v, "rotary.horn_polar_curve", 0.0, 2.0)?;
    }
    if let Some(v) = e.get("horn_bright_hz") {
        m.horn_bright_hz = number(v, "rotary.horn_bright_hz", 1000.0, 8000.0)? as f32;
    }
    if let Some(v) = e.get("horn_level") {
        m.horn_level = number(v, "rotary.horn_level", 0.0, 2.0)? as f32;
    }
    if let Some(v) = e.get("drum_level") {
        m.drum_level = number(v, "rotary.drum_level", 0.0, 2.0)? as f32;
    }
    if let Some(v) = e.get("mic_distance") {
        m.mic_distance = number(v, "rotary.mic_distance", 0.1, 2.0)? as f32;
    }
    if let Some(v) = e.get("mic_angle_deg") {
        m.mic_angle_deg = number(v, "rotary.mic_angle_deg", 0.0, 180.0)? as f32;
    }
    if let Some(v) = e.get("cabinet_resonance_hz") {
        m.cabinet_resonance_hz = number(v, "rotary.cabinet_resonance_hz", 80.0, 400.0)? as f32;
    }
    if let Some(v) = e.get("cabinet_resonance_db") {
        m.cabinet_resonance_db = number(v, "rotary.cabinet_resonance_db", 0.0, 9.0)? as f32;
    }
    if let Some(v) = e.get("cabinet_air") {
        m.cabinet_air = number(v, "rotary.cabinet_air", 0.0, 1.0)? as f32;
    }
    Ok(m)
}

/// One transistor voicing: every member stated.
fn combo(x: &Value, at: &str) -> Result<ComboVoicing, String> {
    let e = x.as_object().ok_or(format!("`{at}` is not an object"))?;
    only(e, &["level", "pulse", "filter", "output"], at)?;
    let get = |k: &str| e.get(k).ok_or(format!("`{at}` has no `{k}`"));
    let f = get("filter")?
        .as_object()
        .ok_or(format!("`{at}.filter` is not an object"))?;
    let kind = f.get("type").and_then(Value::as_str).unwrap_or("");
    let filter = if kind == "bypass" {
        only(f, &["type"], &format!("{at}.filter"))?;
        FilterShape::Bypass
    } else {
        only(f, &["type", "hz", "q"], &format!("{at}.filter"))?;
        let hz = number(
            f.get("hz").unwrap_or(&Value::Null),
            &format!("{at}.filter.hz"),
            20.0,
            20000.0,
        )?;
        let q = number(
            f.get("q").unwrap_or(&Value::Null),
            &format!("{at}.filter.q"),
            0.1,
            20.0,
        )?;
        match kind {
            "lowpass" => FilterShape::Lowpass { hz, q },
            "highpass" => FilterShape::Highpass { hz, q },
            "bandpass" => FilterShape::Bandpass { hz, q },
            _ => {
                return Err(format!(
                    "`{at}.filter.type` is {kind:?}: bypass, lowpass, highpass or bandpass"
                ))
            }
        }
    };
    Ok(ComboVoicing {
        level: numbers::<FOOTAGES>(get("level")?, &format!("{at}.level"), 0.0, 1.0)?,
        pulse: numbers::<FOOTAGES>(get("pulse")?, &format!("{at}.pulse"), 0.01, 0.99)?,
        filter,
        output: number(get("output")?, &format!("{at}.output"), 0.0, 4.0)? as f32,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wheels::KEY_COUNT;

    const MINIMAL: &str = r#"{"format": "org.oscairn.organ.voicing", "version": 1, "info": {"id":"x.y","name":"X","description":"","tags":[],"color":"","revision":"","parent":"","hash":"","origin":null}}"#;

    /// `MINIMAL` with `extra` members added.
    fn with(extra: &str) -> String {
        format!("{}, {extra}}}", MINIMAL.strip_suffix('}').unwrap())
    }

    #[test]
    fn a_minimal_file_is_the_built_in_voicing() {
        let m = parse(MINIMAL).unwrap();
        let d = Voicing::default();
        assert_eq!((m.id.as_str(), m.name.as_str()), ("x.y", "X"));
        assert_eq!(m.voicing.key_taper, d.key_taper);
        assert_eq!(m.voicing.robbing_depth_db, d.robbing_depth_db);
        assert_eq!(
            m.voicing.perc_normal_drawbar_drop_db,
            d.perc_normal_drawbar_drop_db
        );
    }

    #[test]
    fn every_field_reads() {
        let taper = vec!["0.5"; KEY_COUNT].join(",");
        let level = vec!["0.9"; WHEEL_COUNT].join(",");
        let leak = vec!["0.01"; WHEEL_COUNT].join(",");
        let combo = r#"{"level": [1, 1, 1, 1], "pulse": [0.5, 0.5, 0.5, 0.5], "filter": {"type": "bypass"}, "output": 0.2}"#;
        let text = with(&format!(
            r#""wheel_level": [{level}], "leakage": [{leak}], "key_taper": [{taper}],
            "wave": [{{"wheel": 2, "cycle": [0, 1, 0, -1]}}], "noise_click": 0.5,
            "combo": [{combo}, {combo}], "out_of_range": "fold", "compartment_crosstalk": 0.01,
            "perc_cancel_1ft": false, "perc_normal_drawbar_drop_db": -4.5, "robbing_depth_db": -6"#
        ));
        let v = parse(&text).unwrap().voicing;
        assert_eq!(v.key_taper, [0.5; KEY_COUNT]);
        assert_eq!(v.wheel_level, [0.9; WHEEL_COUNT]);
        assert_eq!(v.leakage, [0.01; WHEEL_COUNT]);
        assert!(matches!(&v.wave[1], Wave::Cycle(c) if c == &[0.0, 1.0, 0.0, -1.0]));
        assert!(matches!(v.wave[0], Wave::Sine));
        assert_eq!(v.noise_click, 0.5);
        assert_eq!(v.combo[1].filter, FilterShape::Bypass);
        assert_eq!(v.combo[1].output, 0.2);
        assert_eq!(v.out_of_range, OutOfRange::Fold);
        assert_eq!(v.compartment_crosstalk, 0.01);
        assert!(!v.perc_cancel_1ft);
        assert_eq!(v.perc_normal_drawbar_drop_db, -4.5);
        assert_eq!(v.robbing_depth_db, -6.0);
    }

    #[test]
    fn a_bad_file_is_refused_saying_why() {
        let taper60 = vec!["1"; KEY_COUNT - 1].join(",");
        let cases = [
            ("[]".to_string(), "not a JSON object"),
            ("{".to_string(), "not valid JSON"),
            (MINIMAL.replace("org.oscairn.organ.voicing", "org.oscairn.va/model"), "not an organ voicing model"),
            (MINIMAL.replace(r#""format": "org.oscairn.organ.voicing", "#, ""), "no `format`"),
            (MINIMAL.replace(r#""org.oscairn.organ.voicing""#, r#""org.oscairn.organ/voicing""#), "not an organ voicing model"),
            (MINIMAL.replace(r#""info": {"id":"x.y","name":"X","description":"","tags":[],"color":"","revision":"","parent":"","hash":"","origin":null}"#, r#""info": 1"#), "`info` is not an object"),
            (MINIMAL.replace(r#""info": {"id":"x.y","name":"X","description":"","tags":[],"color":"","revision":"","parent":"","hash":"","origin":null}"#, "\"x\": 1"), "unknown field `x`"),
            (MINIMAL.replace(r#""id":"x.y","#, ""), "`info` has no `id`"),
            (MINIMAL.replace(r#""hash":"","#, ""), "`info` has no `hash`"),
            (MINIMAL.replace(r#""color":"""#, r#""color":"red""#), "`info.color`"),
            (MINIMAL.replace(r#""tags":[]"#, r#""tags":[1]"#), "`info.tags`"),
            (MINIMAL.replace(r#""origin":null"#, r#""origin":3"#), "`info.origin`"),
            (MINIMAL.replace(r#""id":"x.y""#, &format!(r#""id":"{}""#, "a".repeat(65))), "1 to 64"),
            (MINIMAL.replace(r#""info": {"#, r#""info": {"extra":1,"#), "unknown field `extra`"),
            (MINIMAL.replace(r#""version": 1"#, r#""version": 2"#), "reads version 1"),
                        (MINIMAL.replace("x.y", "x/y"), "has a character"),
            (with(r#""colour": 1"#), "unknown field `colour`"),
            (with(&format!(r#""key_taper": [{taper60}]"#)), "has 60 entries"),
            (with(r#""robbing_depth_db": -13"#), "-12 to 0"),
            (with(r#""perc_normal_drawbar_drop_db": 1"#), "-6 to 0"),
            (with(r#""noise_click": "loud""#), "not a number"),
            (with(r#""out_of_range": "wrap""#), "\"extend\" or \"fold\""),
            (with(r#""perc_cancel_1ft": 1"#), "true or false"),
            (with(r#""wave": [{"wheel": 92, "cycle": [0, 1]}]"#), "1 to 91"),
            (with(r#""wave": [{"wheel": 3, "cycle": [0]}]"#), "2 to 4096"),
            (with(r#""wave": [{"wheel": 3, "cycle": [0, 1]}, {"wheel": 3, "cycle": [0, 1]}]"#), "listed twice"),
            (with(r#""combo": []"#), "has 0 entries"),
        ];
        for (text, want) in &cases {
            match parse(text) {
                Ok(_) => panic!("accepted: {text}"),
                Err(e) => assert!(e.contains(want), "{text}: {e:?} does not say {want:?}"),
            }
        }
        let control = MINIMAL.replace(r#""name":"X""#, r#""name":"a\u0007b""#);
        assert!(parse(&control).err().unwrap().contains("control character"));
        let big = format!("{}{}", MINIMAL, " ".repeat(MAX_FILE_BYTES));
        assert!(parse(&big).err().unwrap().contains("larger than"));
    }

    #[test]
    fn the_built_in_model_gives_the_parameter_table_its_defaults() {
        // The parameter table's defaults are the built-in model's, so a fresh
        // instance and one that loaded the built-in model agree.
        assert_eq!(
            parameter_defaults(&Voicing::default()),
            INFO.map(|i| i.default)
        );
        let m = parse(&with(r#""out_of_range": "fold", "perc_cancel_1ft": false, "robbing_depth_db": 0, "perc_normal_drawbar_drop_db": -4.5"#)).unwrap();
        let d = parameter_defaults(&m.voicing);
        assert_eq!(
            (d[OUT_OF_RANGE], d[PERC_CANCEL], d[ROBBING_DEPTH]),
            (1, 0, 0)
        );
        assert_eq!(d[PERC_DROP], (-4_500_000i32) as u32);
    }

    fn listed(id: &str, sha256: &str) -> Listed {
        Listed {
            id: id.into(),
            name: id.into(),
            sha256: sha256.into(),
            path: Some(PathBuf::from(id)),
        }
    }

    #[test]
    fn a_saved_model_resolves_by_id_and_hash_then_the_same_id_then_the_built_in_model() {
        let models = [
            Listed::built_in(),
            listed("a", "h1"),
            listed("b", "h2"),
            listed("a", "h3"),
            listed("c", ""),
        ];
        // The built-in model, by its id and by its old one.
        assert_eq!(resolve(&models, BUILT_IN_ID, ""), Resolved::Same(0));
        assert_eq!(
            resolve(&models, "org.oscairn.organ.default", "x"),
            Resolved::Same(0)
        );
        // The exact item, the first of two with one id.
        assert_eq!(resolve(&models, "a", "h3"), Resolved::Same(3));
        assert_eq!(resolve(&models, "a", "h1"), Resolved::Same(1));
        // The same contents under another id: nothing to report.
        assert_eq!(resolve(&models, "gone", "h2"), Resolved::Same(2));
        // The same id and other contents: the first with that id plays, reported.
        assert_eq!(resolve(&models, "a", "other"), Resolved::Changed(1));
        // No hash on either side matches by id alone (a 0.1.x state; a folder listing).
        assert_eq!(resolve(&models, "b", ""), Resolved::Same(2));
        assert_eq!(resolve(&models, "c", "anything"), Resolved::Same(4));
        // Neither: missing.
        assert_eq!(resolve(&models, "gone", "nope"), Resolved::Missing);
        assert_eq!(resolve(&models[..1], "a", ""), Resolved::Missing);
    }

    #[test]
    fn only_the_item_layout_is_read() {
        let dir = std::env::temp_dir().join(format!("organ-list-{}", std::process::id()));
        let item = |name: &str, doc: &str, text: &str| {
            std::fs::create_dir_all(dir.join(name)).unwrap();
            std::fs::write(dir.join(name).join(doc), text).unwrap();
        };
        item("A.ovoicing", "voicing.json", MINIMAL);
        item("B.ovoicing", "model.json", MINIMAL); // the wrong document
        item("C.other", "voicing.json", &MINIMAL.replace("x.y", "x.z")); // the wrong suffix
        std::fs::write(dir.join("D.json"), MINIMAL.replace("x.y", "x.w")).unwrap(); // a flat file
        item(
            "E.ovoicing",
            "voicing.json",
            &MINIMAL.replace("x.y", BUILT_IN_ID),
        ); // takes the built-in model's id
        let mut refused = Vec::new();
        let ids: Vec<String> = list(std::slice::from_ref(&dir), &mut refused)
            .into_iter()
            .map(|l| l.id)
            .collect();
        assert_eq!(ids, [BUILT_IN_ID, "x.y"]);
        assert_eq!(refused.len(), 2, "{refused:?}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_filter_frequency_past_nyquist_stays_stable() {
        // A model may name 20 kHz; at 32 kHz that is past Nyquist.
        let f = FilterShape::Lowpass {
            hz: 20000.0,
            q: 0.7,
        }
        .at(32000.0);
        // A two-pole section is stable when |a2| < 1 and |a1| < 1 + a2.
        assert!(f.a2.abs() < 1.0 && f.a1.abs() < 1.0 + f.a2, "{f:?}");
    }
}
