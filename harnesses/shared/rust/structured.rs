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

/// Size and range keywords a provider's constrained decoding often cannot
/// enforce.
const LIMITS: &[&str] = &[
    "minLength",
    "maxLength",
    "minimum",
    "maximum",
    "exclusiveMinimum",
    "exclusiveMaximum",
    "multipleOf",
    "minItems",
    "maxItems",
    "minProperties",
    "maxProperties",
];

/// Keywords whose removal can narrow a schema rather than widen it: an
/// omitted `minContains` means 1, so removing `"minContains": 0` would start
/// requiring a match. A schema that carries one is not stripped at all.
const UNSAFE: &[&str] = &["minContains", "maxContains"];

/// The schema, minified, without its size and range keywords, or none when
/// it has none to remove, carries a keyword whose removal could narrow it
/// (`UNSAFE`), or is not JSON. Every keyword removed only widens what the
/// schema accepts. Only keywords in a schema
/// position are removed: a property named `maxLength`, or a value inside
/// `enum`, `const` or `default`, stays. Every other token is kept as written,
/// numbers included. For a harness's own retry after `invalid-options`; the
/// driver still validates the full schema.
pub(crate) fn without_limits(schema: &str) -> Option<String> {
    let mut parser = Parser {
        s: schema.as_bytes(),
        at: 0,
    };
    let mut value = parser.value()?;
    parser.skip_ws();
    if parser.at != parser.s.len() {
        return None;
    }
    let (mut removed, mut unsafe_) = (false, false);
    strip(&mut value, schema, &mut removed, &mut unsafe_);
    (removed && !unsafe_).then(|| {
        let mut out = String::with_capacity(schema.len());
        value.write(schema, &mut out);
        out
    })
}

/// A JSON value as spans of the source text, so it is written back as it was.
enum Raw {
    Object(Vec<((usize, usize), Raw)>),
    Array(Vec<Raw>),
    Token(usize, usize),
}

impl Raw {
    fn write(&self, src: &str, out: &mut String) {
        match self {
            Raw::Token(a, b) => out.push_str(&src[*a..*b]),
            Raw::Array(items) => {
                out.push('[');
                for (n, item) in items.iter().enumerate() {
                    if n > 0 {
                        out.push(',');
                    }
                    item.write(src, out);
                }
                out.push(']');
            }
            Raw::Object(members) => {
                out.push('{');
                for (n, ((a, b), value)) in members.iter().enumerate() {
                    if n > 0 {
                        out.push(',');
                    }
                    out.push_str(&src[*a..*b]);
                    out.push(':');
                    value.write(src, out);
                }
                out.push('}');
            }
        }
    }
}

struct Parser<'a> {
    s: &'a [u8],
    at: usize,
}

impl Parser<'_> {
    fn skip_ws(&mut self) {
        while self
            .s
            .get(self.at)
            .is_some_and(|c| matches!(c, b' ' | b'\t' | b'\n' | b'\r'))
        {
            self.at += 1;
        }
    }

    fn string(&mut self) -> Option<(usize, usize)> {
        let start = self.at;
        if self.s.get(self.at) != Some(&b'"') {
            return None;
        }
        self.at += 1;
        loop {
            match self.s.get(self.at)? {
                b'\\' => self.at += 2,
                b'"' => {
                    self.at += 1;
                    return Some((start, self.at));
                }
                _ => self.at += 1,
            }
        }
    }

    fn value(&mut self) -> Option<Raw> {
        self.skip_ws();
        match self.s.get(self.at)? {
            b'{' => {
                self.at += 1;
                let mut members = Vec::new();
                self.skip_ws();
                if self.s.get(self.at) == Some(&b'}') {
                    self.at += 1;
                    return Some(Raw::Object(members));
                }
                loop {
                    self.skip_ws();
                    let key = self.string()?;
                    self.skip_ws();
                    if self.s.get(self.at) != Some(&b':') {
                        return None;
                    }
                    self.at += 1;
                    members.push((key, self.value()?));
                    self.skip_ws();
                    match self.s.get(self.at)? {
                        b',' => self.at += 1,
                        b'}' => {
                            self.at += 1;
                            return Some(Raw::Object(members));
                        }
                        _ => return None,
                    }
                }
            }
            b'[' => {
                self.at += 1;
                let mut items = Vec::new();
                self.skip_ws();
                if self.s.get(self.at) == Some(&b']') {
                    self.at += 1;
                    return Some(Raw::Array(items));
                }
                loop {
                    items.push(self.value()?);
                    self.skip_ws();
                    match self.s.get(self.at)? {
                        b',' => self.at += 1,
                        b']' => {
                            self.at += 1;
                            return Some(Raw::Array(items));
                        }
                        _ => return None,
                    }
                }
            }
            b'"' => self.string().map(|(a, b)| Raw::Token(a, b)),
            _ => {
                let start = self.at;
                while self.s.get(self.at).is_some_and(|c| {
                    !matches!(c, b',' | b']' | b'}' | b' ' | b'\t' | b'\n' | b'\r')
                }) {
                    self.at += 1;
                }
                (self.at > start).then_some(Raw::Token(start, self.at))
            }
        }
    }
}

/// Remove the limits from a schema and from the schemas inside it. Keys are
/// compared as written: a keyword spelled with escapes is left alone, and the
/// provider refuses it again.
fn strip(schema: &mut Raw, src: &str, removed: &mut bool, unsafe_: &mut bool) {
    let Raw::Object(members) = schema else { return };
    let name = |k: &(usize, usize)| &src[k.0 + 1..k.1 - 1];
    *unsafe_ |= members.iter().any(|(k, _)| UNSAFE.contains(&name(k)));
    let before = members.len();
    members.retain(|(k, _)| !LIMITS.contains(&name(k)));
    *removed |= members.len() != before;
    for (k, value) in members.iter_mut() {
        match name(k) {
            // A schema, or (`items` in older drafts) a list of them.
            "items"
            | "additionalItems"
            | "additionalProperties"
            | "unevaluatedItems"
            | "unevaluatedProperties"
            | "contains"
            | "propertyNames"
            | "not"
            | "if"
            | "then"
            | "else" => match value {
                Raw::Array(items) => items
                    .iter_mut()
                    .for_each(|s| strip(s, src, removed, unsafe_)),
                other => strip(other, src, removed, unsafe_),
            },
            // A list of schemas.
            "prefixItems" | "allOf" | "anyOf" | "oneOf" => {
                if let Raw::Array(items) = value {
                    items
                        .iter_mut()
                        .for_each(|s| strip(s, src, removed, unsafe_));
                }
            }
            // A map from names to schemas.
            "properties" | "patternProperties" | "$defs" | "definitions" | "dependentSchemas" => {
                if let Raw::Object(map) = value {
                    map.iter_mut()
                        .for_each(|(_, s)| strip(s, src, removed, unsafe_));
                }
            }
            // Anything else is data (`enum`, `const`, `default`, `examples`)
            // or a keyword whose value holds no schema.
            _ => {}
        }
    }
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
    fn without_limits_removes_size_and_range_keywords_only_where_they_are_keywords() {
        let schema = r#"{ "type": "object", "maxProperties": 3,
            "properties": {
                "maxLength": { "type": "string", "maxLength": 80, "enum": ["minimum"] },
                "n": { "type": "integer", "minimum": 0, "maximum": 9007199254740993, "const": 1.50 },
                "list": { "type": "array", "maxItems": 2, "items": { "type": "string", "minLength": 1 } }
            },
            "anyOf": [ { "required": ["n"], "minProperties": 1 } ]
        }"#;
        assert_eq!(
            without_limits(schema).as_deref(),
            Some(concat!(
                r#"{"type":"object","properties":{"maxLength":{"type":"string","enum":["minimum"]},"#,
                r#""n":{"type":"integer","const":1.50},"#,
                r#""list":{"type":"array","items":{"type":"string"}}},"anyOf":[{"required":["n"]}]}"#
            ))
        );
        assert_eq!(without_limits(r#"{"type":"object"}"#), None);
        // Removing these would turn "forbid 1" into "require 1".
        assert_eq!(
            without_limits(
                r#"{"type":"array","maxItems":3,"contains":{"const":1},"minContains":0,"maxContains":0}"#
            ),
            None
        );
        assert_eq!(without_limits("{not json"), None);
    }

    #[test]
    fn the_schema_goes_in_the_instructions_only_without_native_output() {
        let schema = "{ \"type\": \"object\" }";
        assert!(!instruction(schema, true).contains("object"));
        assert!(instruction(schema, false).ends_with(r#"{"type":"object"}"#));
    }
}
