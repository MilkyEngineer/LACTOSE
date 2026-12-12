//! The JSON a source is written as (`README.md`, "Determinism"): objects whose keys are in the
//! order the generator gives them, no map type, and every number from an `f64`.

/// A JSON value, built in the order it is written.
#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Json {
    /// An unsigned integer, written in decimal.
    Integer(u64),
    /// A number, finite, written as the shortest decimal that reads back to it.
    Number(f64),
    /// `true` or `false`.
    Bool(bool),
    /// A string.
    String(String),
    /// An array.
    Array(Vec<Json>),
    /// An object, its keys written in this order.
    Object(Vec<(&'static str, Json)>),
}

impl Json {
    /// A 32-bit float, widened to the `f64` of the same value: its shortest decimal as an
    /// `f64` reads back, through an `f64`, to exactly this `f32`, where the `f32`'s own
    /// shortest decimal would be rounded twice.
    pub(crate) fn float(value: f32) -> Self {
        Self::Number(f64::from(value))
    }

    /// An integer.
    pub(crate) fn integer(value: impl Into<u64>) -> Self {
        Self::Integer(value.into())
    }

    /// A string.
    pub(crate) fn string(value: impl Into<String>) -> Self {
        Self::String(value.into())
    }

    /// The document's text: the value with no space between tokens, then one `\n`.
    pub(crate) fn text(&self) -> String {
        let mut out = String::new();
        self.write(&mut out);
        out.push('\n');
        out
    }

    /// Appends the value's text to `out`, with no space between tokens.
    pub(crate) fn write(&self, out: &mut String) {
        match self {
            Self::Integer(value) => out.push_str(&value.to_string()),
            Self::Number(value) => {
                assert!(value.is_finite(), "a source's number is finite");
                // `Display` of an `f64` is the shortest digits that read back to it, without
                // an exponent: core's own formatting, the same on every host.
                out.push_str(&value.to_string());
            }
            Self::Bool(value) => out.push_str(if *value { "true" } else { "false" }),
            Self::String(value) => string(value, out),
            Self::Array(values) => {
                out.push('[');
                for (at, value) in values.iter().enumerate() {
                    if at > 0 {
                        out.push(',');
                    }
                    value.write(out);
                }
                out.push(']');
            }
            Self::Object(entries) => {
                out.push('{');
                for (at, (key, value)) in entries.iter().enumerate() {
                    if at > 0 {
                        out.push(',');
                    }
                    string(key, out);
                    out.push(':');
                    value.write(out);
                }
                out.push('}');
            }
        }
    }
}

/// `value` as a JSON string: `"` and `\` escaped, and each control character as `\u` and
/// four hexadecimal digits.
fn string(value: &str, out: &mut String) {
    out.push('"');
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if u32::from(c) < 0x20 => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An `f32` is written as its `f64`'s shortest decimal, which reads back to the same
    /// bits through an `f64`, and never as the `f32`'s own shortest decimal.
    #[test]
    fn a_float_is_written_widened() {
        for (value, text) in [
            (0.1f32, "0.10000000149011612"),
            (0.025, "0.02500000037252903"),
            (1.0, "1"),
            (-0.0, "-0"),
            (16_777_217.0, "16777216"),
            (1.0e-7, "0.00000010000000116860974"),
        ] {
            let written = Json::float(value).text();
            assert_eq!(written, format!("{text}\n"), "{value}");
            let read: f64 = text.parse().unwrap();
            assert_eq!((read as f32).to_bits(), value.to_bits(), "{value}");
        }
    }

    #[test]
    fn keys_are_written_in_the_order_given() {
        let value = Json::Object(vec![
            ("b", Json::integer(1u32)),
            ("a", Json::Array(vec![Json::Bool(true), Json::string("x\"\\\n")])),
        ]);
        assert_eq!(value.text(), "{\"b\":1,\"a\":[true,\"x\\\"\\\\\\u000a\"]}\n");
    }

    #[test]
    #[should_panic(expected = "a source's number is finite")]
    fn a_number_that_is_not_finite_is_a_broken_invariant() {
        let _ = Json::Number(f64::NAN).text();
    }
}
