//! The layout files are valid against the host's schema and name only real
//! parameters (oscairn/organ#2).
//!
//! `jsonschema` is not in the offline cargo cache, so the schema's own
//! constraints are checked by hand (tests/schema/mod.rs), against the real
//! `docs/layout-file.schema.json` (a copy in tests/), on every node of every
//! layout file.

use oscairn_organ::clap::VOICING_PICKER_ID;
use oscairn_organ::model;
use oscairn_organ::params::{INFO, PARAM_COUNT};
use serde_json::Value;

mod schema;
use schema::validate;

/// The host's schema: a copy of oscairn/oscairn `docs/layout-file.schema.json`
/// with the `drawbar` element (oscairn/oscairn#545), so the check runs in this
/// repo's CI. Copy it again when the host's schema changes.
const SCHEMA: &str = "tests/layout-file.schema.json";

/// The layout files the plugin ships.
const LAYOUTS: [&str; 2] = ["Layouts/organ.json", "Layouts/organ-compact.json"];

/// Every parameter a layout names, and every element that names one.
fn check_layout(name: &str, schema: &Value) -> Vec<String> {
    let text = std::fs::read_to_string(name).expect("layout file missing");
    let node: Value = serde_json::from_str(&text).expect("layout is not JSON");
    let mut out = Vec::new();
    validate(schema, schema, &node, name, &mut out);

    // The parameter ids the file names, and its item-picker elements.
    let mut named = std::collections::BTreeSet::new();
    let mut pickers = Vec::new();
    let pages = node
        .get("pages")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for (p, page) in pages.iter().enumerate() {
        let elements = page
            .get("elements")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for (e, element) in elements.iter().enumerate() {
            let path = format!("{name} page {p} element {e}");
            if element.get("element").and_then(Value::as_str) == Some("item-picker") {
                let id = element.get("id").and_then(Value::as_str).unwrap_or("");
                let ty = element.get("type").and_then(Value::as_str).unwrap_or("");
                let max_v = element.get("maxVersion").and_then(Value::as_u64);
                pickers.push((id.to_string(), ty.to_string(), max_v));
            }
            let mut refs: Vec<&Value> = [
                element.get("parameter"),
                element.get("visible").and_then(|v| v.get("parameter")),
            ]
            .into_iter()
            .flatten()
            .collect();
            if let Some(params) = element.get("parameters").and_then(Value::as_array) {
                refs.extend(params.iter());
            }
            for reference in refs {
                match reference.get("id").and_then(Value::as_u64) {
                    Some(id) => {
                        named.insert(id);
                        if id as usize >= PARAM_COUNT {
                            out.push(format!("{path}: parameter {id} is not in INFO"));
                        }
                    }
                    None => out.push(format!(
                        "{path}: parameter reference has no id: {reference}"
                    )),
                }
            }
        }
    }
    if pickers
        != [(
            VOICING_PICKER_ID.to_string(),
            model::FORMAT.to_string(),
            Some(model::VERSION),
        )]
    {
        out.push(format!(
            "{name}: expected one voicing item-picker, found {pickers:?}"
        ));
    }
    // Every visible parameter in INFO appears on some page; the hidden legacy
    // compatibility parameter (TONEWHEEL_MODEL) is replaced by the voicing
    // item-picker above and must not appear in Layouts/.
    for (i, info) in INFO.iter().enumerate() {
        if i == oscairn_organ::params::TONEWHEEL_MODEL {
            if named.contains(&(i as u64)) {
                out.push(format!(
                    "{name}: hidden parameter {i} ({}) must not be on a page",
                    info.name
                ));
            }
            continue;
        }
        if !named.contains(&(i as u64)) {
            out.push(format!(
                "{name}: parameter {i} ({}) is on no page",
                info.name
            ));
        }
    }
    out
}

#[test]
fn layouts_validate_against_the_schema_and_name_every_parameter() {
    let schema: Value = serde_json::from_str(
        &std::fs::read_to_string(SCHEMA).expect("tests/layout-file.schema.json missing"),
    )
    .expect("host schema is not JSON");
    let mut out = Vec::new();
    for name in LAYOUTS {
        out.extend(check_layout(name, &schema));
    }
    assert!(out.is_empty(), "layout problems:\n{}", out.join("\n"));
}
