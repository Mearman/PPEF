//! JSON output that matches ECMAScript, so files written by this crate are byte-compatible with the 2.x TypeScript package.

use serde::Serialize;
use serde_json::Value;

/// Format a number as ECMAScript `String(number)` does; non-finite numbers become `null`, as in `JSON.stringify`.
pub fn format_number(value: f64) -> String {
    if !value.is_finite() {
        return "null".to_owned();
    }
    ryu_js::Buffer::new().format_finite(value).to_owned()
}

fn write_string(out: &mut String, text: &str) {
    // serde_json escapes exactly the set JSON.stringify escapes for valid UTF-8.
    out.push_str(&Value::String(text.to_owned()).to_string());
}

fn write_scalar(out: &mut String, value: &Value) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(flag) => out.push_str(if *flag { "true" } else { "false" }),
        Value::Number(number) => match number.as_f64() {
            Some(float) => out.push_str(&format_number(float)),
            None => out.push_str("null"),
        },
        Value::String(text) => write_string(out, text),
        Value::Array(_) | Value::Object(_) => {}
    }
}

fn write_value(out: &mut String, value: &Value, indent: &str, depth: usize) {
    let pretty = !indent.is_empty();
    let newline = |out: &mut String, level: usize| {
        if pretty {
            out.push('\n');
            for _ in 0..level {
                out.push_str(indent);
            }
        }
    };
    match value {
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                newline(out, depth + 1);
                write_value(out, item, indent, depth + 1);
            }
            if !items.is_empty() {
                newline(out, depth);
            }
            out.push(']');
        }
        Value::Object(map) => {
            out.push('{');
            for (index, (key, item)) in map.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                newline(out, depth + 1);
                write_string(out, key);
                out.push(':');
                if pretty {
                    out.push(' ');
                }
                write_value(out, item, indent, depth + 1);
            }
            if !map.is_empty() {
                newline(out, depth);
            }
            out.push('}');
        }
        scalar => write_scalar(out, scalar),
    }
}

/// Serialise like `JSON.stringify(value)`.
///
/// # Errors
/// Returns the serialisation error of `value`'s `Serialize` implementation.
pub fn to_string<T: Serialize + ?Sized>(value: &T) -> serde_json::Result<String> {
    let mut out = String::new();
    write_value(&mut out, &serde_json::to_value(value)?, "", 0);
    Ok(out)
}

/// Serialise like `JSON.stringify(value, null, indent)`.
///
/// # Errors
/// Returns the serialisation error of `value`'s `Serialize` implementation.
pub fn to_string_pretty<T: Serialize + ?Sized>(
    value: &T,
    indent: &str,
) -> serde_json::Result<String> {
    let mut out = String::new();
    write_value(&mut out, &serde_json::to_value(value)?, indent, 0);
    Ok(out)
}

/// RFC 8785 (JCS) canonical JSON: object keys sorted by UTF-16 code units, no whitespace.
pub fn canonicalize(value: &Value) -> String {
    let mut out = String::new();
    write_value(&mut out, &sorted(value), "", 0);
    out
}

fn sorted(value: &Value) -> Value {
    match value {
        Value::Array(items) => Value::Array(items.iter().map(sorted).collect()),
        Value::Object(map) => {
            let mut entries: Vec<(&String, &Value)> = map.iter().collect();
            entries.sort_by(|a, b| a.0.encode_utf16().cmp(b.0.encode_utf16()));
            Value::Object(
                entries
                    .into_iter()
                    .map(|(key, item)| (key.clone(), sorted(item)))
                    .collect(),
            )
        }
        scalar => scalar.clone(),
    }
}

/// A JSON object. Data types name it, rather than the map type behind it, so that their TypeScript declarations can refer to it.
pub type JsonObject = serde_json::Map<String, serde_json::Value>;
/// Named numbers, in insertion order.
pub type Numbers = indexmap::IndexMap<String, f64>;
/// Named strings, in insertion order.
pub type Texts = indexmap::IndexMap<String, String>;
/// Named values of one type, in insertion order.
pub type Table<T> = indexmap::IndexMap<String, T>;
