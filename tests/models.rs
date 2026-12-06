//! The shipped voicing model files read, validate against the schema and hold
//! the numbers their sources give; the schema and the reader agree
//! (oscairn/organ#2).

use std::collections::BTreeSet;
use std::path::Path;

use oscairn_organ::dsp::Engine;
use oscairn_organ::model::{self, Model, FIELDS};
use oscairn_organ::params::Params;
use oscairn_organ::voicing::Voicing;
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

/// Every file in Voicings/.
fn shipped() -> Vec<std::path::PathBuf> {
    let mut files: Vec<_> = std::fs::read_dir("Voicings").unwrap().map(|e| e.unwrap().path()).collect();
    files.sort();
    files
}

fn load(name: &str) -> Model {
    model::read(Path::new("Voicings").join(name).as_path()).unwrap()
}

#[test]
fn every_shipped_model_reads_and_validates_against_the_schema() {
    let schema = schema();
    let files = shipped();
    let names: Vec<_> = files.iter().map(|f| f.file_name().unwrap().to_str().unwrap().to_string()).collect();
    assert_eq!(names, ["hammond-b3.json", "hammond-c3.json", "hammond-xk.json", "setbfree.json"]);
    let mut ids = BTreeSet::new();
    for f in &files {
        let m = model::read(f).unwrap_or_else(|e| panic!("{e}"));
        assert!(ids.insert(m.id.clone()), "{}: id {} is used twice", f.display(), m.id);
        assert_ne!(m.id, model::BUILT_IN_ID);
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
    for k in 0..61 {
        let db = if k < 17 { -7.0 } else if k < 22 { -3.5 } else if k < 37 { 0.0 } else if k < 49 { 3.5 } else { 7.0 };
        assert_eq!(b3.key_taper[k], db_to_gain(db), "B-3 taper, key {k}");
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
    assert_eq!(c3.perc_normal_drawbar_drop_db, b3.perc_normal_drawbar_drop_db);
    assert_eq!(c3.robbing_depth_db, b3.robbing_depth_db);

    let s = load("setbfree.json").voicing;
    // percDrawbarNormalGain (src/tonegen.c:297) in dB.
    assert_eq!(s.perc_normal_drawbar_drop_db, (20.0 * 0.60512f64.log10()) as f32);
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
    assert_ne!(render(&load("hammond-b3.json").voicing), render(&Voicing::default()));
}

#[test]
fn the_schema_and_the_reader_name_the_same_fields() {
    let schema = schema();
    let props: BTreeSet<&str> = schema["properties"].as_object().unwrap().keys().map(String::as_str).collect();
    let fields: BTreeSet<&str> = FIELDS.into_iter().collect();
    assert_eq!(props, fields, "docs/voicing.schema.json and model::FIELDS differ");
}

#[test]
fn the_schema_and_the_reader_refuse_the_same_bad_files() {
    let schema = schema();
    let base = std::fs::read_to_string("Voicings/hammond-b3.json").unwrap();
    let good: Value = serde_json::from_str(&base).unwrap();
    assert!(model::parse(&base).is_ok() && schema_problems(&schema, &base).is_empty());
    let combo = serde_json::json!({"level": [1, 1, 1, 1], "pulse": [0.5, 0.5, 0.5, 0.5], "filter": {"type": "bypass"}, "output": 0.2});
    // Each case changes one member of a good file.
    let cases: Vec<(&str, Value)> = vec![
        ("kind", "org.oscairn.va/model".into()),
        ("version", 2.into()),
        ("id", "".into()),
        ("name", "x".repeat(65).into()),
        ("notes", "".into()),
        ("wheel_level", serde_json::json!(vec![1.0; 90])),
        ("leakage", serde_json::json!(vec![2.0; 91])),
        ("key_taper", serde_json::json!(vec![-1.0; 61])),
        ("wave", serde_json::json!([{"wheel": 0, "cycle": [0, 1]}])),
        ("wave", serde_json::json!([{"wheel": 5, "cycle": [0, 1], "gain": 1}])),
        ("wave", serde_json::json!([{"wheel": 5, "cycle": [0, 2]}])),
        ("noise_click", 5.into()),
        ("combo", serde_json::json!([combo])),
        ("combo", serde_json::json!([combo, {"level": [1, 1, 1, 1], "pulse": [0.5, 0.5, 0.5, 0.5], "filter": {"type": "bypass", "hz": 100}, "output": 0.2}])),
        ("combo", serde_json::json!([combo, {"level": [1, 1, 1, 1], "pulse": [0.5, 0.5, 0.5, 1.0], "filter": {"type": "bypass"}, "output": 0.2}])),
        ("combo", serde_json::json!([combo, {"level": [1, 1, 1, 1], "pulse": [0.5, 0.5, 0.5, 0.5], "filter": {"type": "notch", "hz": 100, "q": 1}, "output": 0.2}])),
        ("out_of_range", "wrap".into()),
        ("compartment_crosstalk", 0.6.into()),
        ("perc_cancel_1ft", "yes".into()),
        ("perc_normal_drawbar_drop_db", (-7).into()),
        ("robbing_depth_db", 1.into()),
        ("unknown_field", 1.into()),
    ];
    for (key, value) in cases {
        let mut doc = good.clone();
        doc[key] = value.clone();
        let text = doc.to_string();
        let reader = model::parse(&text);
        let schema_says = schema_problems(&schema, &text);
        assert!(reader.is_err(), "the reader accepted {key} = {value}");
        assert!(!schema_says.is_empty(), "the schema accepted {key} = {value}");
    }
    // Leaving out a required member.
    for key in ["kind", "version", "id", "name"] {
        let mut doc = good.clone();
        doc.as_object_mut().unwrap().remove(key);
        let text = doc.to_string();
        assert!(model::parse(&text).is_err(), "the reader accepted a file without {key}");
        assert!(!schema_problems(&schema, &text).is_empty(), "the schema accepted a file without {key}");
    }
}
