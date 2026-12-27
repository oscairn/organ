//! The shipped voicing model files read, validate against the schema and hold
//! the numbers their sources give; the schema and the reader agree
//! (oscairn/organ#2).

use std::collections::BTreeSet;
use std::path::Path;

use oscairn_organ::dsp::Engine;
use oscairn_organ::model::{self, Model, FIELDS};
use oscairn_organ::params::{
    Params, KEY_CLICK, OUT_OF_RANGE, PERC_CANCEL, PERC_DROP, ROBBING_DEPTH,
};
use oscairn_organ::voicing::{Voicing, Wave};
use oscairn_organ::wheels::{fold_octaves, key_wheel, OutOfRange, DRAWBAR_OFFSET};
use serde_json::Value;

mod schema;

const SCHEMA: &str = "docs/voicing.schema.json";

fn schema() -> Value {
    serde_json::from_str(&std::fs::read_to_string(SCHEMA).unwrap()).unwrap()
}

/// The problems the schema finds in `text`.
fn schema_problems(schema: &Value, text: &str) -> Vec<String> {
    let mut out = Vec::new();
    match serde_json::from_str::<Value>(text) {
        Ok(node) => schema::validate(schema, schema, &node, "model", &mut out),
        Err(e) => out.push(e.to_string()),
    }
    out
}

/// The folders voicing items are kept in: the organ's own part, then each maker's.
const FOLDERS: [&str; 5] = [
    "Voicings",
    "Models/hammond",
    "Models/korg",
    "Models/roland",
    "Models/nord",
];

/// Every item document in those folders, sorted by item name.
fn shipped() -> Vec<std::path::PathBuf> {
    let mut files: Vec<_> = FOLDERS
        .iter()
        .flat_map(|f| std::fs::read_dir(f).unwrap().map(|e| e.unwrap().path()))
        .map(|dir| {
            assert!(
                dir.extension().is_some_and(|x| x == "ovoicing") && dir.is_dir(),
                "{} is not an item folder",
                dir.display()
            );
            assert_eq!(
                std::fs::read_dir(&dir).unwrap().count(),
                1,
                "{}: an item folder holds only its document",
                dir.display()
            );
            dir.join("voicing.json")
        })
        .collect();
    files.sort_by_key(|p| p.parent().unwrap().file_name().unwrap().to_owned());
    files
}

/// The document of the model a test knows by its old file name.
fn path_of(name: &str) -> std::path::PathBuf {
    let (folder, item) = match name {
        "hammond-b3.json" => ("Models/hammond", "Hammond B-3"),
        "hammond-c3.json" => ("Models/hammond", "Hammond C-3"),
        "hammond-xk.json" => ("Models/hammond", "Hammond XK-SK"),
        "korg-cx3.json" => ("Models/korg", "Korg CX-3"),
        "korg-cx3-mellow.json" => ("Models/korg", "Korg CX-3 Mellow"),
        "roland-vtw.json" => ("Models/roland", "Roland VTW"),
        "nord-c2d.json" => ("Models/nord", "Nord C2D"),
        "nord-organ3.json" => ("Models/nord", "Nord Organ 3"),
        "setbfree.json" => ("Voicings", "setBfree"),
        _ => panic!("{name}"),
    };
    Path::new(folder).join(format!("{item}.ovoicing/voicing.json"))
}

fn load(name: &str) -> Model {
    model::read(&path_of(name)).unwrap()
}

/// Set `key` in `doc`; a key with a '/' names a member of an object ("info/id").
fn set(doc: &mut Value, key: &str, value: Value) {
    match key.split_once('/') {
        Some((a, b)) => doc[a][b] = value,
        None => doc[key] = value,
    }
}

#[test]
fn every_shipped_model_reads_and_validates_against_the_schema() {
    let schema = schema();
    let files = shipped();
    let names: Vec<_> = files
        .iter()
        .map(|f| {
            f.parent()
                .unwrap()
                .file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .to_string()
        })
        .collect();
    assert_eq!(
        names,
        [
            "1959 Vintage B-3 + Leslie 122.ovoicing",
            "60s Combo Organ.ovoicing",
            "Clean Studio A-100.ovoicing",
            "Hammond B-3.ovoicing",
            "Hammond C-3.ovoicing",
            "Hammond XK-SK.ovoicing",
            "Korg CX-3 Mellow.ovoicing",
            "Korg CX-3.ovoicing",
            "Nord C2D.ovoicing",
            "Nord Organ 3.ovoicing",
            "Rock C-3 + Leslie 147.ovoicing",
            "Roland VTW.ovoicing",
            "setBfree.ovoicing"
        ]
    );
    let mut ids = BTreeSet::new();
    for f in &files {
        let m = model::read(f).unwrap_or_else(|e| panic!("{e}"));
        assert!(
            ids.insert(m.id.clone()),
            "{}: id {} is used twice",
            f.display(),
            m.id
        );
        assert_ne!(m.id, model::BUILT_IN_ID);
        assert!(!model::BUILT_IN_ALIASES.contains(&m.id.as_str()));
        let problems = schema_problems(&schema, &std::fs::read_to_string(f).unwrap());
        assert!(problems.is_empty(), "{}: {problems:?}", f.display());
    }
}

/// setBfree's `dBToGain` (src/tonegen.c:338-342).
fn db_to_gain(db: f64) -> f32 {
    10.0f64.powf(db / 20.0) as f32
}

#[test]
fn the_shipped_models_hold_their_cited_numbers() {
    let d = Voicing::default();
    let b3 = load("hammond-b3.json").voicing;
    // The 8' bus column of setBfree's taper (src/tonegen.c:565-577), its dB
    // values (src/tonegen.c:132-137).
    for (k, &taper) in b3.key_taper[..61].iter().enumerate() {
        let db = if k < 17 {
            -7.0
        } else if k < 22 {
            -3.5
        } else if k < 37 {
            0.0
        } else if k < 49 {
            3.5
        } else {
            7.0
        };
        assert_eq!(taper, db_to_gain(db), "B-3 taper, key {k}");
    }
    assert_eq!(b3.compartment_crosstalk, 0.01);
    assert!(b3.perc_cancel_1ft);
    assert_eq!(b3.perc_normal_drawbar_drop_db, -3.0);
    assert_eq!(b3.robbing_depth_db, -9.0);
    assert_eq!(b3.wheel_level, d.wheel_level);
    assert_eq!(b3.leakage, d.leakage);
    assert_eq!(b3.noise_click, d.noise_click);

    // The C-3 is the B-3.
    let c3 = load("hammond-c3.json").voicing;
    assert_eq!(c3.key_taper, b3.key_taper);
    assert_eq!(c3.compartment_crosstalk, b3.compartment_crosstalk);
    assert_eq!(c3.perc_cancel_1ft, b3.perc_cancel_1ft);
    assert_eq!(
        c3.perc_normal_drawbar_drop_db,
        b3.perc_normal_drawbar_drop_db
    );
    assert_eq!(c3.robbing_depth_db, b3.robbing_depth_db);

    let s = load("setbfree.json").voicing;
    // percDrawbarNormalGain (src/tonegen.c:297) in dB.
    assert_eq!(
        s.perc_normal_drawbar_drop_db,
        (20.0 * 0.60512f64.log10()) as f32
    );
    assert!(s.perc_cancel_1ft);
    assert_eq!(s.robbing_depth_db, -9.0);
    assert_eq!(s.compartment_crosstalk, 0.01);
    assert_eq!(s.key_taper, d.key_taper);

    let x = load("hammond-xk.json").voicing;
    assert!(x.perc_cancel_1ft);
    assert_eq!(x.perc_normal_drawbar_drop_db, -3.0);
    assert_eq!(x.robbing_depth_db, 0.0);
    assert_eq!(x.compartment_crosstalk, d.compartment_crosstalk);
}

#[test]
fn the_b3_model_renders_differently_from_the_built_in_one() {
    let render = |v: &Voicing| {
        let mut e = Engine::new();
        e.activate(48000.0, v);
        // MIDI 36 is the manual's low C, where the B-3's taper is -7 dB.
        e.note_on(36, 1.0, 0);
        let (mut l, mut r) = ([0.0f32; 128], [0.0f32; 128]);
        e.render(&Params::new(), &mut l, &mut r);
        l
    };
    assert_ne!(
        render(&load("hammond-b3.json").voicing),
        render(&Voicing::default())
    );
}

#[test]
fn the_schema_and_the_reader_name_the_same_fields() {
    let schema = schema();
    let props: BTreeSet<&str> = schema["properties"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    let fields: BTreeSet<&str> = FIELDS.into_iter().collect();
    assert_eq!(
        props, fields,
        "docs/voicing.schema.json and model::FIELDS differ"
    );
}

#[test]
fn the_schema_and_the_reader_refuse_the_same_bad_files() {
    let schema = schema();
    let base = std::fs::read_to_string(path_of("hammond-b3.json")).unwrap();
    let good: Value = serde_json::from_str(&base).unwrap();
    assert!(model::parse(&base).is_ok() && schema_problems(&schema, &base).is_empty());
    let combo = serde_json::json!({"level": [1, 1, 1, 1], "pulse": [0.5, 0.5, 0.5, 0.5], "filter": {"type": "bypass"}, "output": 0.2});
    // Each case changes one member of a good file.
    let cases: Vec<(&str, Value)> = vec![
        ("format", "org.oscairn.va/model".into()),
        ("version", 2.into()),
        ("info", "x".into()),
        ("info/id", "".into()),
        ("info/id", "a".repeat(65).into()),
        ("info/name", "".into()),
        ("info/name", "x".repeat(257).into()),
        ("info/description", "x".repeat(4097).into()),
        ("info/tags", serde_json::json!([""])),
        ("info/origin", 1.into()),
        ("info/extra", 1.into()),
        ("wheel_level", serde_json::json!(vec![1.0; 90])),
        ("leakage", serde_json::json!(vec![2.0; 91])),
        ("key_taper", serde_json::json!(vec![-1.0; 61])),
        ("wave", serde_json::json!([{"wheel": 0, "cycle": [0, 1]}])),
        (
            "wave",
            serde_json::json!([{"wheel": 5, "cycle": [0, 1], "gain": 1}]),
        ),
        ("wave", serde_json::json!([{"wheel": 5, "cycle": [0, 2]}])),
        ("noise_click", 5.into()),
        ("combo", serde_json::json!([combo])),
        (
            "combo",
            serde_json::json!([combo, {"level": [1, 1, 1, 1], "pulse": [0.5, 0.5, 0.5, 0.5], "filter": {"type": "bypass", "hz": 100}, "output": 0.2}]),
        ),
        (
            "combo",
            serde_json::json!([combo, {"level": [1, 1, 1, 1], "pulse": [0.5, 0.5, 0.5, 1.0], "filter": {"type": "bypass"}, "output": 0.2}]),
        ),
        (
            "combo",
            serde_json::json!([combo, {"level": [1, 1, 1, 1], "pulse": [0.5, 0.5, 0.5, 0.5], "filter": {"type": "notch", "hz": 100, "q": 1}, "output": 0.2}]),
        ),
        ("out_of_range", "wrap".into()),
        ("compartment_crosstalk", 0.6.into()),
        ("perc_cancel_1ft", "yes".into()),
        ("perc_normal_drawbar_drop_db", (-7).into()),
        ("robbing_depth_db", 1.into()),
        ("foldback_db_per_octave", (-12.5).into()),
        ("foldback_db_per_octave", 0.5.into()),
        ("foldback_db_per_octave", "-3".into()),
        ("lowest_wheel", 0.into()),
        ("lowest_wheel", 14.into()),
        ("lowest_wheel", 1.5.into()),
        ("lowest_wheel", "13".into()),
        ("unknown_field", 1.into()),
    ];
    for (key, value) in cases {
        let mut doc = good.clone();
        set(&mut doc, key, value.clone());
        let text = doc.to_string();
        let reader = model::parse(&text);
        let schema_says = schema_problems(&schema, &text);
        assert!(reader.is_err(), "the reader accepted {key} = {value}");
        assert!(
            !schema_says.is_empty(),
            "the schema accepted {key} = {value}"
        );
    }
    // Leaving out a required member.
    for key in [
        "format",
        "version",
        "info",
        "info/id",
        "info/name",
        "info/description",
        "info/tags",
        "info/color",
        "info/revision",
        "info/parent",
        "info/hash",
        "info/origin",
    ] {
        let mut doc = good.clone();
        match key.split_once('/') {
            Some((a, b)) => doc[a].as_object_mut().unwrap().remove(b),
            None => doc.as_object_mut().unwrap().remove(key),
        };
        let text = doc.to_string();
        assert!(
            model::parse(&text).is_err(),
            "the reader accepted a file without {key}"
        );
        assert!(
            !schema_problems(&schema, &text).is_empty(),
            "the schema accepted a file without {key}"
        );
    }
}

/// The VTW model's description gives the drawbar law `D` and its dB, the only place
/// the format can carry it (there is no drawbar-law member).
fn vtw_drawbar_law(notes: &str) -> (Vec<i32>, Vec<f64>) {
    let ints = notes
        .split("D (0..8, of 127): ")
        .nth(1)
        .expect("the notes give D")
        .split(';')
        .next()
        .unwrap();
    let d: Vec<i32> = ints.split(',').map(|x| x.trim().parse().unwrap()).collect();
    let dbs = notes
        .split("dB re 127: ")
        .nth(1)
        .expect("the notes give the dB")
        .split(';')
        .next()
        .unwrap();
    let db: Vec<f64> = dbs
        .split(',')
        .map(|x| match x.trim() {
            "-inf" => f64::NEG_INFINITY,
            s => s.parse().unwrap(),
        })
        .collect();
    (d, db)
}

#[test]
fn the_vtw_model_sets_its_documented_parameter_defaults() {
    let m = load("roland-vtw.json");
    let defaults = model::parameter_defaults(&m.voicing);
    // The 1' bar is never switched, so the 1' cancel is off; with percussion
    // normal the bars drop by 20 log10(floor(127 * 70 / 256) / 63) = -5.36 dB
    // (the research's level rows at the initial percussion level 70, wheels
    // 36 and up); the research gives no value for the other two, so the
    // built-in defaults stay.
    assert_eq!(defaults[PERC_CANCEL], 0);
    assert_eq!(defaults[ROBBING_DEPTH], (-9_000_000i32) as u32);
    assert_eq!(defaults[PERC_DROP], (-5_360_000i32) as u32);
    assert_eq!(defaults[OUT_OF_RANGE], 0);
    assert!(!m.voicing.perc_cancel_1ft);
    assert_eq!(m.voicing.robbing_depth_db, -9.0);
    let drop = 20.0 * ((127 * 70 / 256) as f64 / 63.0).log10();
    assert!(
        (m.voicing.perc_normal_drawbar_drop_db as f64 - drop).abs() < 0.005,
        "{} against {drop}",
        m.voicing.perc_normal_drawbar_drop_db
    );
    assert_eq!(
        m.voicing.out_of_range,
        oscairn_organ::wheels::OutOfRange::Extend
    );
}

#[test]
fn the_vtw_drawbar_law_matches_the_research_table() {
    let text = std::fs::read_to_string(path_of("roland-vtw.json")).unwrap();
    let doc = serde_json::from_str::<Value>(&text).unwrap();
    let notes = doc["info"]["description"].as_str().unwrap();
    let (d, db) = vtw_drawbar_law(notes);
    assert_eq!(d, [0, 3, 6, 12, 21, 38, 63, 89, 127], "the notes' D");
    assert_eq!(db.len(), d.len(), "the notes' dB");
    for i in 0..d.len() {
        if d[i] == 0 {
            assert!(
                db[i].is_infinite() && db[i] < 0.0,
                "position {i}: {} is not -inf",
                db[i]
            );
        } else {
            let exact = 20.0 * (d[i] as f64 / 127.0).log10();
            assert!(
                (db[i] - exact).abs() < 0.1,
                "position {}: {} dB against {exact} dB",
                i,
                db[i]
            );
        }
    }
}

#[test]
fn the_vtw_model_uses_the_vk7wheel_levels() {
    let v = load("roland-vtw.json").voicing;
    // The VK7Wheel column of the research's per-wheel table: 0.00 dB for
    // wheels 1-12, -4.15 dB for wheels 13-91.
    for (w, &level) in v.wheel_level[..12].iter().enumerate() {
        assert_eq!(level, 1.0, "wheel {}", w + 1);
    }
    let upper = 10.0f64.powf(-4.15 / 20.0) as f32;
    for (w, &level) in v.wheel_level[12..91].iter().enumerate() {
        assert!(
            (level - upper).abs() < 1e-7,
            "wheel {}: {} against {upper}",
            w + 13,
            level
        );
    }
}

/// The mean of `gains`, in dB.
fn mean_db(gains: &[f32]) -> f64 {
    let sum: f64 = gains.iter().map(|&g| 20.0 * (g as f64).log10()).sum();
    sum / gains.len() as f64
}

#[test]
fn the_cx3_models_hold_their_documented_numbers() {
    let bright = load("korg-cx3.json").voicing;
    let mellow = load("korg-cx3-mellow.json").voicing;
    // The CX-3's drawbar steps; a step v above 0 gives the gain (v + 1) / 128.
    let steps = [0, 2, 5, 12, 20, 38, 65, 90, 127];
    for v in [&bright, &mellow] {
        for (i, &s) in steps.iter().enumerate() {
            let want = if s == 0 { 0.0 } else { (s + 1) as f32 / 128.0 };
            assert_eq!(v.drawbar_law[i], want, "position {i}");
        }
        assert_eq!(v.foldback_db_per_octave, 0.0);
        assert_eq!(v.compartment_crosstalk, 0.0048);
        assert!(v.perc_cancel_1ft);
        assert_eq!(v.robbing_depth_db, -6.3);
        // Not given by the source: the built-in default stays.
        assert_eq!(v.perc_normal_drawbar_drop_db, -3.0);
        // The fit is normalized: the wheels average 0 dB, and so do the 549
        // key and drawbar levels.
        assert!(mean_db(&v.wheel_level).abs() < 0.001);
        let taps: Vec<f32> = (0..61usize)
            .flat_map(|k| DRAWBAR_OFFSET.iter().map(move |&o| (k, o)))
            .map(|(k, o)| {
                let w = key_wheel(36 + k as u8, o, OutOfRange::Extend, 1);
                v.key_taper[k] * v.wheel_level[w]
            })
            .collect();
        assert!(mean_db(&taps).abs() < 0.001, "{}", mean_db(&taps));
    }
    // Mellow is the curve with the softer top octave.
    let top = |v: &Voicing| mean_db(&v.wheel_level[79..]);
    assert!(top(&mellow) < top(&bright) - 3.0);
}

/// `v` over its geometric mean.
fn over_geometric_mean(v: &[f64]) -> Vec<f64> {
    let mean = (v.iter().map(|x| x.ln()).sum::<f64>() / v.len() as f64).exp();
    v.iter().map(|x| x / mean).collect()
}

/// The amplitude of harmonic `k` of one cycle.
fn harmonic(cycle: &[f32], k: usize) -> f64 {
    let (mut re, mut im) = (0.0, 0.0);
    for (i, &x) in cycle.iter().enumerate() {
        let p = std::f64::consts::TAU * (k * i) as f64 / cycle.len() as f64;
        re += x as f64 * p.cos();
        im += x as f64 * p.sin();
    }
    2.0 * re.hypot(im) / cycle.len() as f64
}

#[test]
fn the_c2d_model_holds_its_cited_numbers() {
    // The C2D's level and loading of each wheel, and its 8' taper for C2 to C7.
    const LEVEL: [u8; 91] = [
        255, 240, 233, 225, 244, 224, 220, 226, 214, 206, 204, 186, 152, 157, 137, 144, 122, 140,
        130, 113, 125, 105, 118, 114, 105, 107, 105, 101, 109, 103, 104, 99, 102, 102, 102, 101,
        101, 97, 100, 115, 97, 141, 138, 114, 116, 117, 128, 123, 126, 132, 138, 138, 138, 142,
        131, 155, 155, 161, 180, 161, 172, 171, 173, 168, 185, 163, 183, 211, 185, 192, 194, 197,
        159, 236, 188, 255, 224, 198, 159, 229, 226, 234, 249, 239, 210, 213, 216, 236, 223, 181,
        226,
    ];
    const LOADING: [u8; 91] = [
        51, 54, 51, 67, 74, 72, 55, 55, 71, 64, 56, 59, 33, 50, 33, 46, 23, 49, 47, 37, 54, 31, 50,
        46, 44, 53, 54, 50, 62, 51, 56, 63, 64, 71, 69, 68, 137, 137, 138, 143, 129, 138, 140, 124,
        121, 126, 124, 119, 133, 141, 141, 139, 139, 141, 134, 138, 135, 137, 137, 136, 127, 134,
        128, 123, 131, 121, 124, 120, 128, 128, 131, 130, 129, 129, 108, 126, 127, 124, 128, 123,
        114, 115, 119, 122, 125, 122, 119, 130, 121, 122, 126,
    ];
    const TAPER_8FT: [u8; 61] = [
        66, 64, 65, 64, 65, 63, 63, 64, 62, 65, 63, 63, 65, 63, 63, 95, 92, 93, 92, 97, 97, 96, 97,
        137, 136, 144, 142, 136, 145, 143, 142, 153, 143, 142, 146, 141, 134, 153, 155, 149, 163,
        155, 178, 155, 163, 158, 159, 161, 165, 217, 215, 218, 194, 232, 216, 218, 209, 211, 208,
        210, 201,
    ];
    let v = load("nord-c2d.json").voicing;
    for (i, d) in [0, 3, 6, 13, 22, 39, 62, 87, 127].iter().enumerate() {
        assert!((v.drawbar_law[i] as f64 - *d as f64 / 127.0).abs() < 1e-6);
    }
    // One closed contact loads a wheel by 60 in 32640 for each unit of loading.
    let level: Vec<f64> = (0..91)
        .map(|w| LEVEL[w] as f64 * (32640.0 - 60.0 * LOADING[w] as f64))
        .collect();
    for (w, want) in over_geometric_mean(&level).iter().enumerate() {
        let got = v.wheel_level[w] as f64;
        assert!(
            (got - want).abs() < 1e-5,
            "wheel {}: {got} against {want}",
            w + 1
        );
    }
    let taper = TAPER_8FT.map(f64::from);
    for (k, want) in over_geometric_mean(&taper).iter().enumerate() {
        let got = v.key_taper[k] as f64;
        assert!((got - want).abs() < 1e-5, "key {k}: {got} against {want}");
    }
    // The four cycles: the wheels they cover, their fundamental, and their
    // second and third harmonics in dB below it.
    for (wheels, fundamental, second, third) in [
        (1..=12, 0.5117, -16.5, -5.6),
        (13..=17, 0.9028, -15.7, -31.5),
        (18..=24, 0.9128, -19.0, -36.9),
        (25..=91, 0.9825, -35.0, -55.0),
    ] {
        for w in wheels {
            let Wave::Cycle(cycle) = &v.wave[w - 1] else {
                panic!("wheel {w} has no cycle");
            };
            let first = harmonic(cycle, 1);
            assert!((first - fundamental).abs() < 2e-3, "wheel {w}: {first}");
            for (k, want) in [(2, second), (3, third)] {
                let db = 20.0 * (harmonic(cycle, k) / first).log10();
                assert!((db - want).abs() < 0.1, "wheel {w}, harmonic {k}: {db} dB");
            }
        }
    }
    assert!(!v.perc_cancel_1ft);
    assert_eq!(
        v.perc_normal_drawbar_drop_db,
        (20.0 * 0.7f64.log10()) as f32
    );
    // What the file leaves out stays the built-in model's.
    let d = Voicing::default();
    assert_eq!(v.leakage, d.leakage);
    assert_eq!(v.robbing_depth_db, d.robbing_depth_db);
    assert_eq!(v.compartment_crosstalk, d.compartment_crosstalk);
    assert_eq!(v.foldback_db_per_octave, d.foldback_db_per_octave);
    assert_eq!(v.lowest_wheel, 13);
}

/// The Organ 3 is the C2D but for wheel 17, which plays the 18-24 cycle.
#[test]
fn the_organ_3_model_is_the_c2d_but_for_wheel_17() {
    let c2d = load("nord-c2d.json").voicing;
    let v = load("nord-organ3.json").voicing;
    assert_eq!(v.drawbar_law, c2d.drawbar_law);
    assert_eq!(v.wheel_level, c2d.wheel_level);
    assert_eq!(v.key_taper, c2d.key_taper);
    assert_eq!(v.perc_cancel_1ft, c2d.perc_cancel_1ft);
    assert_eq!(
        v.perc_normal_drawbar_drop_db,
        c2d.perc_normal_drawbar_drop_db
    );
    assert_eq!(v.lowest_wheel, 13);
    let cycle = |v: &Voicing, w: usize| match &v.wave[w - 1] {
        Wave::Cycle(c) => c.clone(),
        Wave::Sine => panic!("wheel {w} has no cycle"),
    };
    for w in 1..=91 {
        let from = if w == 17 { 18 } else { w };
        assert_eq!(cycle(&v, w), cycle(&c2d, from), "wheel {w}");
    }
    assert_ne!(cycle(&v, 17), cycle(&c2d, 17));
}

/// `lowest_wheel` reaches the sound, at `activate` and when a voicing is taken
/// while a key is held: C2's 16' sounds wheel 13, an octave above wheel 1.
#[test]
fn lowest_wheel_folds_the_16ft_of_the_bottom_key() {
    use oscairn_organ::wheels::wheel_freq;
    let level = |x: &[f32], wheel: usize| {
        let w = std::f64::consts::TAU * wheel_freq(wheel) / 48000.0;
        let (mut re, mut im) = (0.0, 0.0);
        for (i, &s) in x.iter().enumerate() {
            re += s as f64 * (w * i as f64).cos();
            im += s as f64 * (w * i as f64).sin();
        }
        2.0 * re.hypot(im) / x.len() as f64
    };
    let whole = Voicing::default();
    let folded = Voicing {
        lowest_wheel: 13,
        ..Default::default()
    };
    let p = Params::new();
    for d in 0..9 {
        p.set(d, if d == 0 { 8 } else { 0 });
    }
    p.set(KEY_CLICK, 0);
    for (from, to, wheel) in [
        (&whole, None, 0),
        (&folded, None, 12),
        (&whole, Some(&folded), 12),
        (&folded, Some(&whole), 0),
    ] {
        let mut e = Box::new(Engine::new());
        e.activate(48000.0, from);
        e.note_on(36, 1.0, 0);
        let (mut l, mut r) = ([0.0f32; 128], [0.0f32; 128]);
        e.render(&p, &mut l, &mut r);
        if let Some(to) = to {
            let mut prepared = Box::new(Engine::new());
            prepared.activate(48000.0, to);
            e.take_voicing(&mut prepared);
        }
        let mut out = Vec::new();
        for _ in 0..400 {
            e.render(&p, &mut l, &mut r);
            out.extend_from_slice(&l);
        }
        let (on, off) = (level(&out[3200..], wheel), level(&out[3200..], 12 - wheel));
        assert!(
            on > 0.001 && off < on * 0.01,
            "wheel {}: {on} {off}",
            wheel + 1
        );
    }
}

/// The text in a shipped voicing file's `id`, `name` and `notes` that must not
/// be made public: a hex address, a filesystem path, the word "private", or a
/// line break or other control character (oscairn/organ#2). Plain byte and
/// char scanning, no new crate.
fn private_text_problems(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    // A hex address: 0x (either case) followed by four or more hex digits.
    let mut i = 0;
    while i + 2 < bytes.len() {
        if bytes[i] == b'0' && (bytes[i + 1] == b'x' || bytes[i + 1] == b'X') {
            let mut n = 0;
            while i + 2 + n < bytes.len() && bytes[i + 2 + n].is_ascii_hexdigit() {
                n += 1;
            }
            if n >= 4 {
                out.push(format!("hex address {}", &text[i..i + 2 + n]));
                i += 2 + n;
                continue;
            }
        }
        i += 1;
    }
    // A filesystem path.
    for path in ["/Users", "/home/", "C:\\", "research/"] {
        if text.contains(path) {
            out.push(format!("path {path}"));
        }
    }
    // The word "private", in any case.
    for i in 0..bytes.len().saturating_sub(6) {
        if bytes[i..i + 7].eq_ignore_ascii_case(b"private") {
            out.push("private".to_string());
            break;
        }
    }
    // A line break or other control character.
    for c in text.chars() {
        if c.is_control() {
            out.push(format!("control character U+{:04X}", c as u32));
            break;
        }
    }
    out
}

/// The voicing files ship publicly, so their `id`, `name` and `notes` carry no
/// private text, and every `notes` says where its values come from (non-empty,
/// at most 4096 characters).
#[test]
fn shipped_voicings_carry_no_private_text() {
    for f in shipped() {
        let text = std::fs::read_to_string(&f).unwrap();
        let doc: Value = serde_json::from_str(&text).unwrap();
        for key in ["id", "name", "description"] {
            let value = doc["info"][key]
                .as_str()
                .unwrap_or_else(|| panic!("{}: {key} is not a string", f.display()));
            let problems = private_text_problems(value);
            assert!(
                problems.is_empty(),
                "{}: {key} holds private text {problems:?}: {value}",
                f.display()
            );
        }
        let notes = doc["info"]["description"].as_str().unwrap();
        assert!(!notes.is_empty(), "{}: notes is empty", f.display());
        assert!(
            notes.chars().count() <= 4096,
            "{}: notes is {} characters",
            f.display(),
            notes.chars().count()
        );
    }
}
/// The RMS of `samples`, in dB.
fn rms_db(samples: &[f32]) -> f32 {
    let mean = samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32;
    20.0 * mean.sqrt().log10()
}

#[test]
fn the_vtw_drawbar_law_sets_the_tap_gains() {
    let v = load("roland-vtw.json").voicing;
    let law = v.drawbar_law;
    // The 8' drawbar is drawbar 2. Only it is out, at each position; the key
    // click is off so the render is the held tone alone.
    let render = |position: u32| {
        let mut e = Engine::new();
        e.activate(48000.0, &v);
        let p = Params::new();
        // Every drawbar starts at 8 (`Params::new`), so put them all in and
        // leave only the 8' drawbar out.
        for d in 0..9 {
            p.set(d, 0);
        }
        p.set(2, position);
        p.set(oscairn_organ::params::KEY_CLICK, 0);
        e.note_on(60, 1.0, 0);
        let (mut l, mut r) = (vec![0.0f32; 24000], vec![0.0f32; 24000]);
        for c in 0..187 {
            e.render(
                &p,
                &mut l[c * 128..(c + 1) * 128],
                &mut r[c * 128..(c + 1) * 128],
            );
        }
        l
    };
    // 0.2 s in, past the click and the contact transient.
    let full = render(8);
    let full_rms = rms_db(&full[9600..]);
    for position in 1..8 {
        let l = render(position);
        let db = rms_db(&l[9600..]) - full_rms;
        let want = 20.0 * (law[position as usize] / law[8]).log10();
        assert!(
            (db - want).abs() < 0.05,
            "position {position}: {db} dB against the law's {want} dB"
        );
    }
}

#[test]
fn the_reader_refuses_a_bad_drawbar_law() {
    let base = std::fs::read_to_string(path_of("hammond-b3.json")).unwrap();
    let good: Value = serde_json::from_str(&base).unwrap();
    let cases: Vec<(&str, Value)> = vec![
        (
            "eight values",
            serde_json::json!([0.0, 0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875]),
        ),
        (
            "ten values",
            serde_json::json!([0.0, 0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875, 1.0, 1.0]),
        ),
        (
            "a string",
            serde_json::json!("0, 0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875, 1"),
        ),
        (
            "a number above 1",
            serde_json::json!([0.0, 0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875, 1.0000001]),
        ),
        (
            "a decreasing pair",
            serde_json::json!([0.0, 0.5, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875, 1.0]),
        ),
        (
            "a first value of 0.1",
            serde_json::json!([0.1, 0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875, 1.0]),
        ),
        (
            "a last value of 0.9",
            serde_json::json!([0.0, 0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875, 0.9]),
        ),
    ];
    for (what, law) in cases {
        let mut doc = good.clone();
        doc["drawbar_law"] = law.clone();
        let text = doc.to_string();
        let e = match model::parse(&text) {
            Ok(_) => panic!("the reader accepted {what}"),
            Err(e) => e,
        };
        assert!(
            e.contains("drawbar_law"),
            "{what}: the error {e:?} does not name the field"
        );
    }
    // The law itself reads.
    let mut doc = good;
    doc["drawbar_law"] = serde_json::json!([0.0, 0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875, 1.0]);
    assert!(model::parse(&doc.to_string()).is_ok());
}

/// Key 84's 1' asks for MIDI 120, past the top wheel (114), and folds once;
/// its 8' asks for 84, inside the ladder. The two counts are in every failure
/// message, so a failure says which tap folded.
const FOLDED_KEY: u8 = 84;
const FOLDED_DRAWBAR: usize = 8;
const UNFOLDED_DRAWBAR: usize = 2;

/// Render `v` with only `drawbar` out, the key click off, and return the
/// samples; the steady stretch is `rms_db(&out[9600..])`.
fn render_one_drawbar(v: &Voicing, drawbar: usize) -> Vec<f32> {
    let mut e = Engine::new();
    e.activate(48000.0, v);
    let p = Params::new();
    for d in 0..9 {
        p.set(d, 0);
    }
    p.set(drawbar, 8);
    p.set(oscairn_organ::params::KEY_CLICK, 0);
    e.note_on(FOLDED_KEY, 1.0, 0);
    let (mut l, mut r) = (vec![0.0f32; 24000], vec![0.0f32; 24000]);
    for c in 0..187 {
        e.render(
            &p,
            &mut l[c * 128..(c + 1) * 128],
            &mut r[c * 128..(c + 1) * 128],
        );
    }
    l
}

#[test]
fn the_foldback_attenuates_the_folded_tap_and_leaves_the_unfolded_one() {
    let (folded, unfolded) = (
        fold_octaves(
            FOLDED_KEY,
            DRAWBAR_OFFSET[FOLDED_DRAWBAR],
            OutOfRange::Extend,
            1,
        ),
        fold_octaves(
            FOLDED_KEY,
            DRAWBAR_OFFSET[UNFOLDED_DRAWBAR],
            OutOfRange::Extend,
            1,
        ),
    );
    assert_eq!(
        (folded, unfolded),
        (1, 0),
        "key {FOLDED_KEY}: the 1' folds {folded} octaves, the 8' folds {unfolded}"
    );
    // The two voicings differ in this field alone: the built-in 0, and the
    // research's -3.0103 dB per octave.
    let flat = Voicing::default();
    assert_eq!(flat.foldback_db_per_octave, 0.0);
    let folded_v = Voicing {
        foldback_db_per_octave: -3.0103,
        ..Default::default()
    };
    // The folded tap drops by the field, within 0.05 dB.
    let flat_folded = render_one_drawbar(&flat, FOLDED_DRAWBAR);
    let folded_folded = render_one_drawbar(&folded_v, FOLDED_DRAWBAR);
    let db = rms_db(&folded_folded[9600..]) - rms_db(&flat_folded[9600..]);
    assert!(
        (db - -3.0103).abs() < 0.05,
        "the folded 1' of key {FOLDED_KEY} (folded {folded} octaves) changed {db} dB, not -3.0103"
    );
    // The unfolded tap does not change, within 0.01 dB.
    let flat_unfolded = render_one_drawbar(&flat, UNFOLDED_DRAWBAR);
    let folded_unfolded = render_one_drawbar(&folded_v, UNFOLDED_DRAWBAR);
    let db = rms_db(&folded_unfolded[9600..]) - rms_db(&flat_unfolded[9600..]);
    assert!(
        db.abs() < 0.01,
        "the unfolded 8' of key {FOLDED_KEY} (folded {unfolded} octaves) changed {db} dB"
    );
}

#[test]
fn the_reader_refuses_a_bad_foldback_db_per_octave() {
    let base = std::fs::read_to_string(path_of("hammond-b3.json")).unwrap();
    let good: Value = serde_json::from_str(&base).unwrap();
    for (what, value) in [
        ("below the range", serde_json::json!(-12.5)),
        ("above the range", serde_json::json!(0.5)),
        ("a string", serde_json::json!("-3")),
    ] {
        let mut doc = good.clone();
        doc["foldback_db_per_octave"] = value.clone();
        let e = match model::parse(&doc.to_string()) {
            Ok(_) => panic!("the reader accepted {what}"),
            Err(e) => e,
        };
        assert!(
            e.contains("foldback_db_per_octave"),
            "{what}: the error {e:?} does not name the field"
        );
    }
    // Both ends of the range read.
    for value in [-12.0, 0.0] {
        let mut doc = good.clone();
        doc["foldback_db_per_octave"] = serde_json::json!(value);
        assert!(model::parse(&doc.to_string()).is_ok());
    }
}
