//! A JSON Schema subset validator shared by the tests that check files
//! against a schema (tests/layout.rs, tests/models.rs).

use serde_json::Value;

/// A JSON Schema subset validator: the keywords `docs/layout-file.schema.json`
/// and `docs/voicing.schema.json` use (`$ref`, `const`, `enum`, `type`,
/// `required`, `properties`, `additionalProperties`, `items`, `minItems`,
/// `maxItems`, `minLength`, `maxLength`, `minimum`, `maximum`,
/// `exclusiveMinimum`, `oneOf`), applied to a node. `pattern` is not applied
/// (no regex dependency): src/model.rs checks the id's characters. Pushes the
/// problems found.
pub fn validate(root: &Value, schema: &Value, node: &Value, path: &str, out: &mut Vec<String>) {
    let Some(obj) = schema.as_object() else {
        return;
    };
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
        Some("null") => {
            if !node.is_null() {
                out.push(format!("{path}: expected null, got {node}"));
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
        Some("boolean") => {
            if !node.is_boolean() {
                out.push(format!("{path}: expected a boolean, got {node}"));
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
    if obj
        .get("exclusiveMinimum")
        .and_then(Value::as_f64)
        .is_some_and(|min| node.as_f64().is_some_and(|v| v <= min))
    {
        out.push(format!("{path}: {node} is not above the exclusive minimum"));
    }
    if let Some(min) = obj.get("minItems").and_then(Value::as_u64) {
        if node.as_array().is_some_and(|a| (a.len() as u64) < min) {
            out.push(format!("{path}: fewer than {min} items"));
        }
    }
    if let Some(max) = obj.get("maxItems").and_then(Value::as_u64) {
        if node.as_array().is_some_and(|a| (a.len() as u64) > max) {
            out.push(format!("{path}: more than {max} items"));
        }
    }
    if let Some(min) = obj.get("minLength").and_then(Value::as_u64) {
        if node
            .as_str()
            .is_some_and(|s| (s.chars().count() as u64) < min)
        {
            out.push(format!("{path}: shorter than {min} characters"));
        }
    }
    if let Some(max) = obj.get("maxLength").and_then(Value::as_u64) {
        if node
            .as_str()
            .is_some_and(|s| (s.chars().count() as u64) > max)
        {
            out.push(format!("{path}: longer than {max} characters"));
        }
    }
    if let Some(items) = obj.get("items") {
        if let Some(array) = node.as_array() {
            for (i, item) in array.iter().enumerate() {
                validate(root, items, item, &format!("{path}[{i}]"), out);
            }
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
}
