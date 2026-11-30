//! Text presentation operations for application bindings.
use serde_json::Value;

/// Select a string by JSON Pointer and prepend a caller-supplied label.
pub fn prefixed_json_text(
    document: String,
    pointer: &str,
    prefix: &str,
) -> Result<String, &'static str> {
    let value: Value = serde_json::from_str(&document).map_err(|_| "invalid JSON document")?;
    let text = value
        .pointer(pointer)
        .and_then(Value::as_str)
        .ok_or("expected a string at the selected pointer")?;
    Ok(format!("{prefix}{text}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_the_selected_value() {
        let input = r#"{"readings":["unselected",{"a/b":"21°C"}]}"#;
        assert_eq!(
            prefixed_json_text(input.into(), "/readings/1/a~1b", "Sensor "),
            Ok("Sensor 21°C".into())
        );
        assert_eq!(
            prefixed_json_text(r#""root""#.into(), "", ""),
            Ok("root".into())
        );
    }

    #[test]
    fn rejects_invalid_json_and_missing_or_non_string_values() {
        assert!(prefixed_json_text("{".into(), "", "").is_err());
        for pointer in ["/missing", "/count"] {
            assert!(prefixed_json_text(r#"{"count":2}"#.into(), pointer, "").is_err());
        }
    }
}
