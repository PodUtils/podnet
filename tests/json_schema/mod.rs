//! A check of a document against a JSON schema of `docs/schema/`, for the keywords
//! that these files use. An unknown keyword fails the test.

use serde_json::Value;

/// The schema of the text `schema`, for [`check`].
pub fn read(schema: &str) -> Value {
    serde_json::from_str(schema).unwrap()
}

/// Panic when `value` does not fit `schema`.
pub fn check(value: &Value, schema: &Value) {
    if let Err(why) = fits(value, schema, schema, "$") {
        panic!("{why}\n{value:#}");
    }
}

fn has_type(value: &Value, name: &str) -> bool {
    match name {
        "string" => value.is_string(),
        "integer" => value.is_i64() || value.is_u64(),
        "boolean" => value.is_boolean(),
        "array" => value.is_array(),
        "null" => value.is_null(),
        "object" => value.is_object(),
        other => panic!("the test does not know the type {other}"),
    }
}

fn fits(value: &Value, rule: &Value, root: &Value, at: &str) -> Result<(), String> {
    for (word, arg) in rule.as_object().unwrap() {
        let good = match word.as_str() {
            "$schema" | "$id" | "$defs" | "title" | "description" => true,
            "$ref" => {
                let pointer = arg.as_str().unwrap().trim_start_matches('#');
                fits(value, root.pointer(pointer).unwrap(), root, at)?;
                true
            }
            "anyOf" => {
                let any = arg.as_array().unwrap();
                any.iter().any(|one| fits(value, one, root, at).is_ok())
            }
            "type" => match arg {
                Value::Array(names) => names.iter().any(|n| has_type(value, n.as_str().unwrap())),
                name => has_type(value, name.as_str().unwrap()),
            },
            "const" => value == arg,
            "enum" => arg.as_array().unwrap().contains(value),
            "minimum" => value.as_i64().is_none_or(|n| n >= arg.as_i64().unwrap()),
            "required" => {
                for key in arg.as_array().unwrap() {
                    if value.get(key.as_str().unwrap()).is_none() {
                        return Err(format!("{at}: no key {key}"));
                    }
                }
                true
            }
            "properties" => {
                for (key, rule) in arg.as_object().unwrap() {
                    if let Some(value) = value.get(key) {
                        fits(value, rule, root, &format!("{at}.{key}"))?;
                    }
                }
                true
            }
            "additionalProperties" => {
                let known = &rule["properties"];
                let keys = value.as_object().into_iter().flat_map(|o| o.keys());
                let mut new = keys.filter(|key| known.get(key.as_str()).is_none());
                *arg == Value::Bool(true) || new.next().is_none()
            }
            "items" => {
                for (n, item) in value.as_array().into_iter().flatten().enumerate() {
                    fits(item, arg, root, &format!("{at}[{n}]"))?;
                }
                true
            }
            other => panic!("the test does not know the keyword {other}"),
        };
        if !good {
            return Err(format!("{at}: {value} breaks {word}: {arg}"));
        }
    }
    Ok(())
}
