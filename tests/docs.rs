//! docs/parameters.md and docs/models.md agree with the code (oscairn/organ#2).
//!
//! Checked against the code: every parameter's id, name, min, max, default,
//! stepped flag and layout pages (against `params::INFO` and both layout
//! files); every field of `Voicing` and `ComboVoicing` (name and type, read from
//! `src/voicing.rs`) and the default of each scalar field (against
//! `Voicing::default()` and `ComboVoicing::default()`); every member of the
//! voicing model file (against `model::FIELDS` and `docs/voicing.schema.json`:
//! required, type and range); the worked example in docs/models.md, which
//! the organ's reader must accept; that the shipped-models table names every
//! voicing item in the repository once, with the item's id and name; and that no file in
//! `docs/` cites a path under `research/` or says "private". Not checked: the
//! "Unit / value labels", "Model default" and "What it does" columns, and the
//! defaults of the array and enum-with-data fields (free text in the docs).

use oscairn_organ::model::{self, FIELDS};
use oscairn_organ::params::{raw_value, INFO, PARAM_COUNT};
use oscairn_organ::voicing::{ComboVoicing, Voicing};
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

/// The cells of every table row of `path` whose first cell passes `keep`.
fn rows(path: &str, keep: impl Fn(&str) -> bool) -> Vec<Vec<String>> {
    fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("{path}: {e}"))
        .lines()
        .filter(|l| l.starts_with('|'))
        .map(|l| {
            l.trim()
                .trim_matches('|')
                .split('|')
                .map(|c| c.trim().replace('`', ""))
                .collect::<Vec<_>>()
        })
        .filter(|cells| keep(&cells[0]))
        .collect()
}

/// The page ids each parameter id appears on in a layout file, in page order.
fn layout_pages(path: &str) -> Vec<Vec<String>> {
    let layout: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    let mut pages = vec![Vec::new(); PARAM_COUNT];
    for page in layout["pages"].as_array().unwrap() {
        let page_id = page["id"].as_str().unwrap().to_string();
        for element in page["elements"].as_array().unwrap() {
            if let Some(id) = element["parameter"]["id"].as_u64() {
                let slot: &mut Vec<String> = &mut pages[id as usize];
                if !slot.contains(&page_id) {
                    slot.push(page_id.clone());
                }
            }
            if let Some(params) = element["parameters"].as_array() {
                for p in params {
                    if let Some(id) = p["id"].as_u64() {
                        let slot: &mut Vec<String> = &mut pages[id as usize];
                        if !slot.contains(&page_id) {
                            slot.push(page_id.clone());
                        }
                    }
                }
            }
        }
    }
    pages
}

#[test]
fn parameters_md_matches_the_parameter_list() {
    let doc = rows("docs/parameters.md", |c| c.parse::<u32>().is_ok());
    let layouts = ["Layouts/organ.json", "Layouts/organ-compact.json"].map(layout_pages);
    assert_eq!(layouts[0], layouts[1], "the two layout files put parameters on different pages: docs/parameters.md says they agree");
    let ids: Vec<u32> = doc.iter().map(|c| c[0].parse().unwrap()).collect();
    assert_eq!(
        ids,
        (0..PARAM_COUNT as u32).collect::<Vec<_>>(),
        "docs/parameters.md must list ids 0..{PARAM_COUNT} once, in order"
    );
    for (info, cells) in INFO.iter().zip(&doc) {
        let id = info.id as usize;
        assert!(
            cells.len() >= 10,
            "parameter {id}: the row has {} cells, expected 10",
            cells.len()
        );
        assert_eq!(cells[1], info.name, "parameter {id}: name");
        assert_eq!(
            cells[2],
            format!("{}", info.min),
            "parameter {id} ({}): min",
            info.name
        );
        assert_eq!(
            cells[3],
            format!("{}", info.max),
            "parameter {id} ({}): max",
            info.name
        );
        assert_eq!(
            cells[4],
            format!("{}", raw_value(id, info.default)),
            "parameter {id} ({}): default",
            info.name
        );
        assert_eq!(
            cells[5],
            if info.stepped { "yes" } else { "no" },
            "parameter {id} ({}): stepped",
            info.name
        );
        let pages = if layouts[0][id].is_empty() {
            "none".to_string()
        } else {
            layouts[0][id].join(", ")
        };
        assert_eq!(cells[7], pages, "parameter {id} ({}): pages", info.name);
    }
}

/// The `pub name: type,` fields of the struct that begins with `header`.
fn struct_fields(source: &str, header: &str) -> Vec<(String, String)> {
    let body = source
        .split(header)
        .nth(1)
        .unwrap_or_else(|| panic!("src/voicing.rs has no `{header}`"));
    let mut out = Vec::new();
    for line in body.lines().skip(1).map(str::trim) {
        if line == "}" {
            break;
        }
        if let Some(field) = line.strip_prefix("pub ") {
            let (name, ty) = field
                .split_once(':')
                .unwrap_or_else(|| panic!("unparsed field line: {line}"));
            out.push((
                name.trim().to_string(),
                ty.trim().trim_end_matches(',').to_string(),
            ));
        }
    }
    out
}

#[test]
fn models_md_matches_the_model_fields() {
    let source = fs::read_to_string("src/voicing.rs").unwrap();
    let mut code: Vec<(String, String)> = Vec::new();
    for (strukt, header) in [
        ("Voicing", "pub struct Voicing<'a> {"),
        ("ComboVoicing", "pub struct ComboVoicing {"),
    ] {
        for (name, ty) in struct_fields(&source, header) {
            code.push((format!("{strukt}.{name}"), ty));
        }
    }
    let doc = rows("docs/models.md", |c| {
        c.starts_with("Voicing.") || c.starts_with("ComboVoicing.")
    });
    let doc_names: BTreeSet<&str> = doc.iter().map(|c| c[0].as_str()).collect();
    let code_names: BTreeSet<&str> = code.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        doc.len(),
        doc_names.len(),
        "docs/models.md lists a field twice"
    );
    assert_eq!(
        doc_names, code_names,
        "docs/models.md's field table and the structs in src/voicing.rs list different fields \
         (left: the docs, right: the code)"
    );
    let (v, c) = (Voicing::default(), ComboVoicing::default());
    for (name, ty) in &code {
        let cells = doc.iter().find(|cells| &cells[0] == name).unwrap();
        assert!(
            cells.len() >= 7,
            "{name}: the row has {} cells, expected 7",
            cells.len()
        );
        assert_eq!(&cells[1], ty, "{name}: type");
        let default = match name.as_str() {
            "Voicing.noise_click" => Some(format!("{:?}", v.noise_click)),
            "Voicing.sample_click" => Some(format!("{:?}", v.sample_click)),
            "Voicing.out_of_range" => Some(format!("{:?}", v.out_of_range)),
            "Voicing.compartment_crosstalk" => Some(format!("{:?}", v.compartment_crosstalk)),
            "Voicing.perc_cancel_1ft" => Some(format!("{:?}", v.perc_cancel_1ft)),
            "Voicing.perc_normal_drawbar_drop_db" => {
                Some(format!("{:?}", v.perc_normal_drawbar_drop_db))
            }
            "Voicing.robbing_depth_db" => Some(format!("{:?}", v.robbing_depth_db)),
            "ComboVoicing.output" => Some(format!("{:?}", c.output)),
            _ => None,
        };
        if let Some(default) = default {
            // ComboVoicing.output is documented as "0.275 (Vox Continental)".
            assert_eq!(
                cells[2].split(' ').next().unwrap(),
                default,
                "{name}: default"
            );
        }
    }
    // Array fields: the first entry of the default is the number the docs open with.
    assert!(
        doc.iter().find(|c| c[0] == "Voicing.wheel_level").unwrap()[2]
            .starts_with(&format!("{:?}", v.wheel_level[0]))
    );
    assert!(doc.iter().find(|c| c[0] == "Voicing.leakage").unwrap()[2]
        .starts_with(&format!("{:?}", v.leakage[0])));
    assert!(doc.iter().find(|c| c[0] == "Voicing.key_taper").unwrap()[2]
        .starts_with(&format!("{:?}", v.key_taper[0])));
    let levels = c.level.map(|x| format!("{x:?}")).join(", ");
    assert!(
        doc.iter().find(|x| x[0] == "ComboVoicing.level").unwrap()[2].starts_with(&levels),
        "ComboVoicing.level default"
    );
    let pulses = c.pulse.map(|x| format!("{x:?}")).join(", ");
    assert!(
        doc.iter().find(|x| x[0] == "ComboVoicing.pulse").unwrap()[2].starts_with(&pulses),
        "ComboVoicing.pulse default"
    );
}

/// `{min} to {max}` for a schema node with a numeric range, or for its items'.
fn schema_range(node: &Value) -> Option<String> {
    let ranged = if node.get("minimum").is_some() {
        node
    } else {
        node.get("items")?
    };
    let (min, max) = (
        ranged.get("minimum")?.as_f64()?,
        ranged.get("maximum")?.as_f64()?,
    );
    Some(format!("{min} to {max}"))
}

#[test]
fn models_md_matches_the_file_format() {
    let schema: Value =
        serde_json::from_str(&fs::read_to_string("docs/voicing.schema.json").unwrap()).unwrap();
    let props = schema["properties"].as_object().unwrap();
    let required: Vec<&str> = schema["required"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let doc = rows("docs/models.md", |c| FIELDS.contains(&c));
    let names: Vec<&str> = doc.iter().map(|c| c[0].as_str()).collect();
    assert_eq!(
        names, FIELDS,
        "docs/models.md's member table must list model::FIELDS once, in order"
    );
    for cells in &doc {
        let name = cells[0].as_str();
        assert!(
            cells.len() >= 5,
            "{name}: the row has {} cells, expected 5",
            cells.len()
        );
        let node = &props[name];
        let ty = if node.get("const").is_some() {
            "const"
        } else if node.get("enum").is_some() {
            "enum"
        } else {
            node["type"].as_str().unwrap()
        };
        assert_eq!(cells[1], ty, "{name}: type");
        assert_eq!(
            cells[2],
            if required.contains(&name) {
                "yes"
            } else {
                "no"
            },
            "{name}: required"
        );
        if let Some(range) = schema_range(node) {
            assert!(
                cells[3].contains(&range),
                "{name}: the range {:?} does not say {range}",
                cells[3]
            );
        }
        if let Some(n) = node.get("minItems").and_then(Value::as_u64) {
            if node.get("maxItems").and_then(Value::as_u64) == Some(n) {
                assert!(
                    cells[3].starts_with(&format!("{n} ")),
                    "{name}: the range {:?} does not say {n} entries",
                    cells[3]
                );
            }
        }
        for key in ["minLength", "maxLength"] {
            if let Some(n) = node.get(key).and_then(Value::as_u64) {
                assert!(
                    cells[3].contains(&n.to_string()),
                    "{name}: the range {:?} does not say {key} {n}",
                    cells[3]
                );
            }
        }
    }
}

#[test]
fn the_worked_example_in_models_md_is_a_valid_model() {
    // A Windows checkout may have CRLF line ends.
    let text = fs::read_to_string("docs/models.md")
        .unwrap()
        .replace("\r\n", "\n");
    let after = text
        .split("## A complete model")
        .nth(1)
        .expect("docs/models.md has no \"A complete model\"");
    let block = after
        .split("```json\n")
        .nth(1)
        .and_then(|b| b.split("\n```").next())
        .expect("no json block");
    let m = model::parse(block).unwrap_or_else(|e| panic!("the worked example is refused: {e}"));
    assert_eq!(m.voicing.noise_click, 0.5);
}

/// Every voicing item in the repository has exactly one row in the
/// shipped-models table of docs/models.md, the row's Id and Name are the
/// item's, and no row names a document that does not exist.
#[test]
fn the_shipped_models_table_matches_the_voicing_files() {
    let mut files: Vec<String> = Vec::new();
    for folder in [
        "Voicings",
        "Models/hammond",
        "Models/korg",
        "Models/roland",
        "Models/nord",
    ] {
        for e in fs::read_dir(folder).unwrap_or_else(|e| panic!("{folder}/: {e}")) {
            files.push(format!(
                "{folder}/{}/voicing.json",
                e.unwrap().file_name().to_str().unwrap()
            ));
        }
    }
    files.sort();
    let doc = rows("docs/models.md", |c| c.ends_with(".ovoicing/voicing.json"));
    let mut listed: Vec<&str> = doc.iter().map(|c| c[0].as_str()).collect();
    listed.sort_unstable();
    assert_eq!(
        listed, files,
        "docs/models.md's shipped-models table and the voicing items name different documents"
    );
    for cells in &doc {
        assert!(
            cells.len() >= 3,
            "{}: the row has {} cells, expected 5",
            cells[0],
            cells.len()
        );
        let m = model::read(Path::new(&cells[0])).unwrap_or_else(|e| panic!("{}: {e}", cells[0]));
        assert_eq!(cells[1], m.id, "{}: id", cells[0]);
        assert_eq!(cells[2], m.name, "{}: name", cells[0]);
    }
}

/// No file in docs/ cites a path under research/ or says "private".
#[test]
fn docs_cite_no_private_research_paths() {
    let mut files = Vec::new();
    let mut stack = vec![std::path::PathBuf::from("docs")];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else {
                files.push(path);
            }
        }
    }
    files.sort();
    assert!(!files.is_empty(), "docs/ has no files");
    for path in files {
        let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let lower = text.to_lowercase();
        assert!(
            !lower.contains("research/"),
            "{}: cites a path under research/",
            path.display()
        );
        assert!(
            !lower.contains("private"),
            "{}: says private",
            path.display()
        );
    }
}

/// No file under src/ or docs/, and not README.md, names the private research
/// repository or an absolute path from a developer's machine.
#[test]
fn repo_carries_no_private_paths() {
    let mut files = vec![std::path::PathBuf::from("README.md")];
    for root in ["src", "docs"] {
        let mut stack = vec![std::path::PathBuf::from(root)];
        while let Some(dir) = stack.pop() {
            for entry in fs::read_dir(&dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    stack.push(path);
                } else {
                    files.push(path);
                }
            }
        }
    }
    for path in files {
        let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        for (i, line) in text.lines().enumerate() {
            for needle in ["clonewheel-research", "research/", "RevEng", "/Users/"] {
                if line.contains(needle) {
                    panic!("{}:{}: contains {needle:?}: {line}", path.display(), i + 1);
                }
            }
        }
    }
}

/// README.md must not name a voicing field that docs/models.md's field table
/// does not list. A backticked snake_case name in README that looks like a
/// voicing field (it is in the model's FIELDS list or names a `Voicing`/
/// `ComboVoicing` field in docs/models.md) must appear in that field table, so
/// the README cannot name a field the model has dropped.
#[test]
fn readme_names_no_missing_voicing_field() {
    let models = fs::read_to_string("docs/models.md").unwrap();
    // The field table's first cells: `Voicing.x` and `ComboVoicing.x` rows.
    let mut listed: BTreeSet<String> = BTreeSet::new();
    for line in models.lines().filter(|l| l.starts_with('|')) {
        let first = line
            .trim()
            .trim_matches('|')
            .split('|')
            .next()
            .unwrap()
            .trim()
            .replace('`', "");
        if first.starts_with("Voicing.") || first.starts_with("ComboVoicing.") {
            listed.insert(first);
        }
    }
    // A name the model's FIELDS list defines, or any snake_case name docs/models.md
    // uses, is a voicing-field candidate.
    let mut known: BTreeSet<String> = FIELDS.iter().map(|s| s.to_string()).collect();
    for tok in models.split('`').skip(1).step_by(2) {
        known.insert(tok.to_string());
    }
    let readme = fs::read_to_string("README.md").unwrap();
    // A backticked token of lowercase letters, digits and underscores.
    let is_field = |tok: &str| {
        !tok.is_empty()
            && tok
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            && tok.bytes().any(|b| b.is_ascii_lowercase())
            && tok.contains('_')
    };
    for (i, line) in readme.lines().enumerate() {
        let mut rest = line;
        while let Some(start) = rest.find('`') {
            let after = &rest[start + 1..];
            let Some(end) = after.find('`') else { break };
            let tok = &after[..end];
            if is_field(tok)
                && known.contains(tok)
                && !listed.contains(&format!("Voicing.{tok}"))
                && !listed.contains(&format!("ComboVoicing.{tok}"))
            {
                panic!("README.md:{} names voicing field `{tok}`, which docs/models.md's field table does not list", i + 1);
            }
            rest = &after[end + 1..];
        }
    }
}
