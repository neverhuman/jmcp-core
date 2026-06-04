use serde_json::Value;

const JITUX_FRAME_SCHEMA: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../schemas/jitux/1.0.0/jitux-frame.schema.json"
));

pub(super) fn validate_against_embedded_schema(value: &Value) -> Result<(), String> {
    let schema: Value = serde_json::from_str(JITUX_FRAME_SCHEMA)
        .map_err(|err| format!("canonical JITUX schema does not parse: {err}"))?;
    validate_schema_node(&schema, value, &schema, "$")
}

fn validate_schema_node(
    schema: &Value,
    instance: &Value,
    root: &Value,
    path: &str,
) -> Result<(), String> {
    if let Some(reference) = schema.get("$ref").and_then(Value::as_str) {
        let target = resolve_schema_ref(root, reference)
            .ok_or_else(|| format!("{path}: unresolved $ref {reference}"))?;
        return validate_schema_node(target, instance, root, path);
    }
    if let Some(variants) = schema.get("oneOf").and_then(Value::as_array) {
        let matched = variants
            .iter()
            .filter(|variant| validate_schema_node(variant, instance, root, path).is_ok())
            .count();
        return if matched == 1 {
            Ok(())
        } else {
            Err(format!(
                "{path}: matched {matched} oneOf variants, expected exactly 1"
            ))
        };
    }
    if let Some(expected) = schema.get("const") {
        if instance != expected {
            return Err(format!("{path}: const mismatch (expected {expected})"));
        }
    }
    if let Some(choices) = schema.get("enum").and_then(Value::as_array) {
        if !choices.iter().any(|choice| choice == instance) {
            return Err(format!("{path}: {instance} is not an allowed enum value"));
        }
    }
    if let Some(declared) = schema.get("type") {
        if !schema_type_ok(declared, instance) {
            return Err(format!("{path}: type mismatch (expected {declared})"));
        }
    }
    validate_string_constraints(schema, instance, path)?;
    validate_number_constraints(schema, instance, path)?;
    validate_object_constraints(schema, instance, root, path)?;
    validate_array_constraints(schema, instance, root, path)?;
    Ok(())
}

fn validate_string_constraints(schema: &Value, instance: &Value, path: &str) -> Result<(), String> {
    let Some(text) = instance.as_str() else {
        return Ok(());
    };
    if let Some(min) = schema.get("minLength").and_then(Value::as_u64) {
        if (text.chars().count() as u64) < min {
            return Err(format!("{path}: shorter than minLength {min}"));
        }
    }
    Ok(())
}

fn validate_number_constraints(schema: &Value, instance: &Value, path: &str) -> Result<(), String> {
    let Some(number) = instance.as_f64() else {
        return Ok(());
    };
    if let Some(min) = schema.get("minimum").and_then(Value::as_f64) {
        if number < min {
            return Err(format!("{path}: {number} below minimum {min}"));
        }
    }
    if let Some(max) = schema.get("maximum").and_then(Value::as_f64) {
        if number > max {
            return Err(format!("{path}: {number} above maximum {max}"));
        }
    }
    Ok(())
}

fn validate_object_constraints(
    schema: &Value,
    instance: &Value,
    root: &Value,
    path: &str,
) -> Result<(), String> {
    let Some(object) = instance.as_object() else {
        return Ok(());
    };
    if let Some(required) = schema.get("required").and_then(Value::as_array) {
        for key in required.iter().filter_map(Value::as_str) {
            if !object.contains_key(key) {
                return Err(format!("{path}: missing required property '{key}'"));
            }
        }
    }
    let properties = schema.get("properties").and_then(Value::as_object);
    if let Some(properties) = properties {
        for (key, value) in object {
            if let Some(sub) = properties.get(key) {
                validate_schema_node(sub, value, root, &format!("{path}.{key}"))?;
            }
        }
    }
    if schema.get("additionalProperties") == Some(&Value::Bool(false)) {
        for key in object.keys() {
            let known = properties.is_some_and(|props| props.contains_key(key));
            if !known {
                return Err(format!("{path}: unexpected property '{key}'"));
            }
        }
    }
    Ok(())
}

fn validate_array_constraints(
    schema: &Value,
    instance: &Value,
    root: &Value,
    path: &str,
) -> Result<(), String> {
    let Some(array) = instance.as_array() else {
        return Ok(());
    };
    if let Some(items) = schema.get("items") {
        for (index, element) in array.iter().enumerate() {
            validate_schema_node(items, element, root, &format!("{path}[{index}]"))?;
        }
    }
    Ok(())
}

fn schema_type_ok(declared: &Value, instance: &Value) -> bool {
    let matches_one = |name: &str| match name {
        "object" => instance.is_object(),
        "array" => instance.is_array(),
        "string" => instance.is_string(),
        "boolean" => instance.is_boolean(),
        "number" => instance.is_number(),
        "integer" => {
            instance.is_i64()
                || instance.is_u64()
                || instance
                    .as_f64()
                    .is_some_and(|number| number.fract() == 0.0)
        }
        "null" => instance.is_null(),
        _ => true,
    };
    match declared {
        Value::String(name) => matches_one(name),
        Value::Array(names) => names.iter().filter_map(Value::as_str).any(matches_one),
        _ => true,
    }
}

fn resolve_schema_ref<'a>(root: &'a Value, reference: &str) -> Option<&'a Value> {
    let pointer = reference.strip_prefix("#/")?;
    let mut node = root;
    for segment in pointer.split('/') {
        node = node.get(segment)?;
    }
    Some(node)
}
