use std::collections::BTreeMap;

use crate::json::{DecodeError, JsonValue, expect_string, reject_unknown, take_required};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PromptLanguage {
    Korean,
    English,
}

impl PromptLanguage {
    fn parse(value: &str, path: &str) -> Result<Self, DecodeError> {
        match value {
            "ko" => Ok(Self::Korean),
            "en" => Ok(Self::English),
            _ => Err(DecodeError::new(path, "expected one of: ko, en")),
        }
    }

    pub(super) const fn code(self) -> &'static str {
        match self {
            Self::Korean => "ko",
            Self::English => "en",
        }
    }
}

pub(super) fn take_language(
    fields: &mut BTreeMap<String, JsonValue>,
    path: &str,
) -> Result<PromptLanguage, DecodeError> {
    let value = take_required(fields, "language", path)?;
    let value = expect_string(value, &format!("{path}.language"))?;
    PromptLanguage::parse(&value, &format!("{path}.language"))
}

pub(super) fn take_object_array<T>(
    fields: &mut BTreeMap<String, JsonValue>,
    key: &str,
    path: &str,
    mut decode: impl FnMut(JsonValue, &str) -> Result<T, DecodeError>,
) -> Result<Vec<T>, DecodeError> {
    let value = take_required(fields, key, path)?;
    let values = match value {
        JsonValue::Array(values) => values,
        _ => return Err(DecodeError::new(format!("{path}.{key}"), "expected array")),
    };
    values
        .into_iter()
        .enumerate()
        .map(|(index, value)| decode(value, &format!("{path}.{key}[{index}]")))
        .collect()
}

pub(super) fn nonempty(value: &str) -> bool {
    !value.trim().is_empty()
}

/// Normalizes one user-owned scalar before inserting it into a compiler-owned
/// Markdown structure.
///
/// Typed fields carry instructions, but they must not be able to create new
/// top-level sections merely by containing a newline followed by `##`. Keeping
/// the complete token sequence while folding whitespace preserves semantics and
/// keeps section ownership with the compiler.
pub(super) fn prompt_text(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    for token in value.split_whitespace() {
        if !output.is_empty() {
            output.push(' ');
        }
        output.push_str(token);
    }
    output
}

pub(super) fn quote(value: &str) -> String {
    JsonValue::from(value.trim()).to_compact_string()
}

pub(super) fn finish_object(
    fields: BTreeMap<String, JsonValue>,
    path: &str,
) -> Result<(), DecodeError> {
    reject_unknown(fields, path)
}
