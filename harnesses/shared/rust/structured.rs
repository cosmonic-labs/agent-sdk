//! A run's schema (`run-options.schema`): how a harness asks the model for it
//! and how it reads the answer. Whether an answer satisfies the schema is the
//! driver's to judge, so an answer that does not parse is returned all the
//! same, with no structured value, rather than failing the run.

/// The instruction for a run with a schema. When the provider enforces the
/// schema as the response format (`native`), it already holds the schema,
/// so one line says what the answer is. Otherwise the schema itself goes in,
/// once and minified.
pub(crate) fn instruction(schema: &str, native: bool) -> String {
    if native {
        "Your final answer must be only the JSON value the response format asks for, with no \
         other text."
            .into()
    } else {
        format!(
            "Your final answer must be only a JSON value that satisfies this JSON Schema, with \
             no other text: {}",
            minified(schema)
        )
    }
}

/// The schema without the whitespace between tokens, keys in their order.
/// The schema was checked to be JSON when the run was accepted.
pub(crate) fn minified(schema: &str) -> String {
    let mut out = String::with_capacity(schema.len());
    let (mut in_string, mut escaped) = (false, false);
    for c in schema.chars() {
        if in_string {
            out.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
        } else if c == '"' {
            in_string = true;
            out.push(c);
        } else if !c.is_whitespace() {
            out.push(c);
        }
    }
    out
}

/// The answer as JSON, with a fenced code block around it taken off, or none
/// when it does not parse.
pub(crate) fn structured(answer: &str) -> Option<String> {
    let trimmed = answer.trim();
    let inner = trimmed
        .strip_prefix("```json")
        .or_else(|| trimmed.strip_prefix("```"))
        .and_then(|s| s.strip_suffix("```"))
        .unwrap_or(trimmed)
        .trim();
    serde_json::from_str::<serde_json::Value>(inner)
        .is_ok()
        .then(|| inner.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn structured_takes_off_a_code_fence() {
        assert_eq!(structured(" {\"a\": 1} ").as_deref(), Some("{\"a\": 1}"));
        assert_eq!(
            structured("```json\n[1, 2]\n```").as_deref(),
            Some("[1, 2]")
        );
        assert_eq!(structured("```\ntrue\n```").as_deref(), Some("true"));
        assert_eq!(structured("Sure! {\"a\": 1}"), None);
    }

    #[test]
    fn minified_keeps_strings_and_key_order() {
        let schema = "{\n  \"type\": \"object\",\n  \"properties\": {\"z a\": {\"enum\": [\"a \\\" b\"]}, \"a\": {}}\n}";
        assert_eq!(
            minified(schema),
            r#"{"type":"object","properties":{"z a":{"enum":["a \" b"]},"a":{}}}"#
        );
    }

    #[test]
    fn the_schema_goes_in_the_instructions_only_without_native_output() {
        let schema = "{ \"type\": \"object\" }";
        assert!(!instruction(schema, true).contains("object"));
        assert!(instruction(schema, false).ends_with(r#"{"type":"object"}"#));
    }
}
