//! The layout files are valid against the host's schema and name only real
//! parameters (oscairn/organ#2).
//!
//! `jsonschema` is not in the offline cargo cache, so the schema's own
//! constraints are checked by hand here, against the real
//! `docs/layout-file.schema.json` (a copy in tests/): every keyword
//! that file uses (`$ref`, `const`, `enum`, `type`, `required`, `properties`,
//! `additionalProperties`, `items`, `minItems`, `minimum`, `maximum`,
//! `exclusiveMinimum`, `oneOf`) is applied to every node of every layout file.

use oscairn_organ::params::{INFO, PARAM_COUNT};
use serde_json::Value;

/// The host's schema: a copy of oscairn/oscairn `docs/layout-file.schema.json`
/// at 68db53f0, so the check runs in this repo's CI. Copy it again when the
/// host's schema changes.
const SCHEMA: &str = "tests/layout-file.schema.json";

/// The layout files the plugin ships.
const LAYOUTS: [&str; 2] = ["Layouts/organ.json", "Layouts/organ-compact.json"];

/// A JSON Schema subset validator: the keywords `docs/layout-file.schema.json`
/// uses, applied to a node. Returns the problems found.
fn validate(root: &Value, schema: &Value, node: &Value, path: &str, out: &mut Vec<String>) {
    let Some(obj) = schema.as_object() else { return };
    if let Some(reference) = obj.get("$ref").and_then(Value::as_str) {
        let Some(rest) = reference.strip_prefix("#/") else {
            out.push(format!("{path}: $ref {reference} is not local"));
            return;
        };
        let mut target = root;
        for part in rest.split('/') {
            let Some(next) = target.get(part) else {
                out.push(format!("{path}: $ref {reference} does not resolve"));
                return;
            };
            target = next;
        }
        validate(root, target, node, path, out);
        return;
    }
    if let Some(expected) = obj.get("const") {
        if node != expected {
            out.push(format!("{path}: expected const {expected}, got {node}"));
        }
    }
    if let Some(allowed) = obj.get("enum").and_then(Value::as_array) {
        if !allowed.contains(node) {
            out.push(format!("{path}: {node} is not one of {allowed:?}"));
        }
    }
    match obj.get("type").and_then(Value::as_str) {
        Some("object") => {
            if !node.is_object() {
                out.push(format!("{path}: expected an object, got {node}"));
                return;
            }
        }
        Some("array") => {
            if !node.is_array() {
                out.push(format!("{path}: expected an array, got {node}"));
                return;
            }
        }
        Some("string") => {
            if !node.is_string() {
                out.push(format!("{path}: expected a string, got {node}"));
                return;
            }
        }
        Some("integer") => {
            if !node.is_i64() && !node.is_u64() {
                out.push(format!("{path}: expected an integer, got {node}"));
                return;
            }
        }
        Some("number") => {
            if !node.is_number() {
                out.push(format!("{path}: expected a number, got {node}"));
                return;
            }
        }
        _ => {}
    }
    if let Some(min) = obj.get("minimum").and_then(Value::as_f64) {
        if node.as_f64().is_some_and(|v| v < min) {
            out.push(format!("{path}: {node} is below the minimum {min}"));
        }
    }
    if let Some(max) = obj.get("maximum").and_then(Value::as_f64) {
        if node.as_f64().is_some_and(|v| v > max) {
            out.push(format!("{path}: {node} is above the maximum {max}"));
        }
    }
    if obj.get("exclusiveMinimum").and_then(Value::as_f64).is_some_and(|min| node.as_f64().is_some_and(|v| v <= min)) {
        out.push(format!("{path}: {node} is not above the exclusive minimum"));
    }
    if let Some(min) = obj.get("minItems").and_then(Value::as_u64) {
        if node.as_array().is_some_and(|a| (a.len() as u64) < min) {
            out.push(format!("{path}: fewer than {min} items"));
        }
    }
    if let Some(items) = obj.get("items") {
        if let Some(array) = node.as_array() {
            for (i, item) in array.iter().enumerate() {
                validate(root, items, item, &format!("{path}[{i}]"), out);
            }
        }
    }
    let Some(map) = node.as_object() else { return };
    if let Some(required) = obj.get("required").and_then(Value::as_array) {
        for key in required.iter().filter_map(Value::as_str) {
            if !map.contains_key(key) {
                out.push(format!("{path}: missing required field {key}"));
            }
        }
    }
    let props = obj.get("properties").and_then(Value::as_object);
    if obj.get("additionalProperties").and_then(Value::as_bool) == Some(false) {
        for key in map.keys() {
            if !props.is_some_and(|p| p.contains_key(key)) {
                out.push(format!("{path}: field {key} is not defined"));
            }
        }
    }
    for (key, sub) in props.into_iter().flatten() {
        if let Some(value) = map.get(key) {
            validate(root, sub, value, &format!("{path}.{key}"), out);
        }
    }
    // oneOf: exactly one branch must match. The branches differ at the top
    // level, so a branch that produces no problem is a match.
    if let Some(branches) = obj.get("oneOf").and_then(Value::as_array) {
        let matched = branches
            .iter()
            .filter(|branch| {
                let mut probe = Vec::new();
                validate(root, branch, node, path, &mut probe);
                probe.is_empty()
            })
            .count();
        if matched != 1 {
            out.push(format!("{path}: {matched} oneOf branches match"));
        }
    }
}

/// Every parameter a layout names, and every element that names one.
fn check_layout(name: &str, schema: &Value) -> Vec<String> {
    let text = std::fs::read_to_string(name).expect("layout file missing");
    let node: Value = serde_json::from_str(&text).expect("layout is not JSON");
    let mut out = Vec::new();
    validate(schema, schema, &node, name, &mut out);

    // The parameter ids the file names.
    let mut named = std::collections::BTreeSet::new();
    let pages = node.get("pages").and_then(Value::as_array).cloned().unwrap_or_default();
    for (p, page) in pages.iter().enumerate() {
        let elements = page.get("elements").and_then(Value::as_array).cloned().unwrap_or_default();
        for (e, element) in elements.iter().enumerate() {
            let path = format!("{name} page {p} element {e}");
            for reference in [element.get("parameter"), element.get("visible").and_then(|v| v.get("parameter"))].into_iter().flatten() {
                match reference.get("id").and_then(Value::as_u64) {
                    Some(id) => {
                        named.insert(id);
                        if id as usize >= PARAM_COUNT {
                            out.push(format!("{path}: parameter {id} is not in INFO"));
                        }
                    }
                    None => out.push(format!("{path}: parameter reference has no id: {reference}")),
                }
            }
        }
    }
    // Every parameter in INFO appears on some page.
    for (i, info) in INFO.iter().enumerate() {
        if !named.contains(&(i as u64)) {
            out.push(format!("{name}: parameter {i} ({}) is on no page", info.name));
        }
    }
    out
}

#[test]
fn layouts_validate_against_the_schema_and_name_every_parameter() {
    let schema: Value = serde_json::from_str(&std::fs::read_to_string(SCHEMA).expect("tests/layout-file.schema.json missing"))
        .expect("host schema is not JSON");
    let mut out = Vec::new();
    for name in LAYOUTS {
        out.extend(check_layout(name, &schema));
    }
    assert!(out.is_empty(), "layout problems:\n{}", out.join("\n"));
}