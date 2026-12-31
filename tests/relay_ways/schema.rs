//! A check of a real document of podnet against its schema of `docs/schema/`:
//! the keywords that these schemas use, and no key that the schema does not name.

use serde_json::Value;

/// Check `doc` against `docs/schema/NAME.schema.json`.
pub fn check(name: &str, doc: &Value) {
    let path = format!(
        "{}/docs/schema/{name}.schema.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let schema: Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{path}: {e}"));
    if let Err(why) = valid(doc, &schema, "") {
        panic!("{name}: {why}: {doc}");
    }
}

fn is_type(doc: &Value, name: &str) -> bool {
    match name {
        "object" => doc.is_object(),
        "array" => doc.is_array(),
        "string" => doc.is_string(),
        "boolean" => doc.is_boolean(),
        "integer" => doc.is_i64() || doc.is_u64(),
        "null" => doc.is_null(),
        other => panic!("the type {other} is not known here"),
    }
}

fn valid(doc: &Value, schema: &Value, at: &str) -> Result<(), String> {
    let rules = schema.as_object().unwrap();
    for (rule, want) in rules {
        let good = match rule.as_str() {
            "$schema" | "title" | "description" | "properties" => true,
            "type" => match want {
                Value::String(name) => is_type(doc, name),
                names => {
                    let mut names = names.as_array().unwrap().iter();
                    names.any(|name| is_type(doc, name.as_str().unwrap()))
                }
            },
            "const" => doc == want,
            "enum" => want.as_array().unwrap().contains(doc),
            "minimum" => doc.is_null() || doc.as_i64() >= want.as_i64(),
            "required" => {
                let mut keys = want.as_array().unwrap().iter();
                keys.all(|key| doc.get(key.as_str().unwrap()).is_some())
            }
            "items" => {
                for (n, item) in doc.as_array().into_iter().flatten().enumerate() {
                    valid(item, want, &format!("{at}/{n}"))?;
                }
                true
            }
            other => panic!("the keyword {other} is not known here"),
        };
        if !good {
            return Err(format!("{at}: {rule} {want}"));
        }
    }
    if let (Some(doc), Some(properties)) = (doc.as_object(), schema.get("properties")) {
        for (key, value) in doc {
            let Some(rule) = properties.get(key) else {
                return Err(format!("{at}: the schema has no key {key}"));
            };
            valid(value, rule, &format!("{at}/{key}"))?;
        }
    }
    Ok(())
}
