//! Live-evaluation record + MCP pin (PR 5).
//!
//! Adds three fields to the existing RenderingMetadata, not a new
//! schema: prompt_sha256, mcp_protocol_version, and an evaluation
//! record. The evaluation level defaults to NotLiveEvaluated and
//! is never promoted without a live run.
//!
//! prompt_sha256 is validated as 64 lowercase hex characters. This
//! module does not compute the hash. The caller supplies it from
//! the rendered prompt bytes.
//!
//! Evidence: PULSE, arXiv:2510.09801. Yao et al, arXiv:2609.00296.
//! MCP protocol revision 2026-07-28, official blog.
//!
//! Rules: no unsafe code. No LLM judge. No new schema file.
//! Fail closed on a bad hash or a wrong MCP version.

use crate::json::{DecodeError, JsonValue, into_object, reject_unknown, take_string};

pub const MCP_PROTOCOL_VERSION: &str = "2026-07-28";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EvaluationLevel {
    NotLiveEvaluated,
    Synthetic,
    Live,
}

impl EvaluationLevel {
    fn parse(value: &str, path: &str) -> Result<Self, DecodeError> {
        match value {
            "not_live_evaluated" => Ok(Self::NotLiveEvaluated),
            "synthetic" => Ok(Self::Synthetic),
            "live" => Ok(Self::Live),
            _ => Err(DecodeError::new(
                path,
                "expected not_live_evaluated/synthetic/live",
            )),
        }
    }

    const fn as_str(self) -> &'static str {
        match self {
            Self::NotLiveEvaluated => "not_live_evaluated",
            Self::Synthetic => "synthetic",
            Self::Live => "live",
        }
    }
}

fn take_optional_u32(
    fields: &mut std::collections::BTreeMap<String, JsonValue>,
    key: &str,
    path: &str,
) -> Result<Option<u32>, DecodeError> {
    match fields.remove(key) {
        None => Ok(None),
        Some(JsonValue::Null) => Ok(None),
        Some(JsonValue::Number(text)) => text.parse::<u32>().map(Some).map_err(|_| {
            DecodeError::new(format!("{path}.{key}"), "expected a non-negative integer")
        }),
        Some(_) => Err(DecodeError::new(
            format!("{path}.{key}"),
            "expected a non-negative integer",
        )),
    }
}

fn take_optional_string(
    fields: &mut std::collections::BTreeMap<String, JsonValue>,
    key: &str,
    path: &str,
) -> Result<Option<String>, DecodeError> {
    match fields.remove(key) {
        None => Ok(None),
        Some(JsonValue::Null) => Ok(None),
        Some(JsonValue::String(text)) => Ok(Some(text)),
        Some(_) => Err(DecodeError::new(
            format!("{path}.{key}"),
            "expected string",
        )),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvalRecord {
    pub prompt_sha256: String,
    pub mcp_protocol_version: String,
    pub evaluation_level: EvaluationLevel,
    pub evaluation_date: Option<String>,
    pub n_runs: Option<u32>,
}

fn check_sha256(value: &str, path: &str) -> Result<(), DecodeError> {
    let ok = value.len() == 64
        && value
            .chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase());
    if !ok {
        return Err(DecodeError::new(
            path,
            "expected 64 lowercase hex characters",
        ));
    }
    Ok(())
}

impl EvalRecord {
    pub fn from_json(value: JsonValue) -> Result<Self, DecodeError> {
        let path = "$.eval_record";
        let mut fields = into_object(value, path)?;
        let prompt_sha256 = take_string(&mut fields, "prompt_sha256", path)?;
        check_sha256(&prompt_sha256, &format!("{path}.prompt_sha256"))?;
        let mcp_protocol_version =
            take_string(&mut fields, "mcp_protocol_version", path)?;
        if mcp_protocol_version != MCP_PROTOCOL_VERSION {
            return Err(DecodeError::new(
                format!("{path}.mcp_protocol_version"),
                "expected 2026-07-28",
            ));
        }
        let level = match take_optional_string(&mut fields, "evaluation_level", path)? {
            None => EvaluationLevel::NotLiveEvaluated,
            Some(text) => {
                EvaluationLevel::parse(&text, &format!("{path}.evaluation_level"))?
            }
        };
        let evaluation_date =
            take_optional_string(&mut fields, "evaluation_date", path)?;
        let n_runs = take_optional_u32(&mut fields, "n_runs", path)?;
        reject_unknown(fields, path)?;
        Ok(Self {
            prompt_sha256,
            mcp_protocol_version,
            evaluation_level: level,
            evaluation_date,
            n_runs,
        })
    }

    pub fn to_json(&self) -> JsonValue {
        let mut entries: Vec<(&str, JsonValue)> = vec![
            (
                "prompt_sha256",
                JsonValue::from(self.prompt_sha256.clone()),
            ),
            (
                "mcp_protocol_version",
                JsonValue::from(self.mcp_protocol_version.clone()),
            ),
            (
                "evaluation_level",
                JsonValue::from(self.evaluation_level.as_str()),
            ),
        ];
        if let Some(date) = &self.evaluation_date {
            entries.push(("evaluation_date", JsonValue::from(date.clone())));
        }
        if let Some(n_runs) = self.n_runs {
            entries.push(("n_runs", JsonValue::from(u64::from(n_runs))));
        }
        JsonValue::object(entries)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::parse;

    const HASH: &str =
        "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";

    fn valid_json() -> JsonValue {
        parse(&format!(
            r#"{{"prompt_sha256":"{HASH}","mcp_protocol_version":"2026-07-28","evaluation_level":"not_live_evaluated"}}"#
        ))
        .expect("valid JSON")
    }

    #[test]
    fn accepts_valid_record_and_defaults_to_not_live_evaluated() {
        let record = EvalRecord::from_json(valid_json()).expect("valid");
        assert_eq!(record.evaluation_level, EvaluationLevel::NotLiveEvaluated);
        assert_eq!(record.mcp_protocol_version, MCP_PROTOCOL_VERSION);
    }

    #[test]
    fn rejects_bad_hash() {
        let short = parse(
            r#"{"prompt_sha256":"abc","mcp_protocol_version":"2026-07-28"}"#,
        )
        .unwrap();
        assert!(EvalRecord::from_json(short).is_err());
        let upper = parse(&format!(
            r#"{{"prompt_sha256":"{}","mcp_protocol_version":"2026-07-28"}}"#,
            HASH.to_ascii_uppercase()
        ))
        .unwrap();
        assert!(EvalRecord::from_json(upper).is_err());
    }

    #[test]
    fn rejects_wrong_mcp_version() {
        let value = parse(&format!(
            r#"{{"prompt_sha256":"{HASH}","mcp_protocol_version":"2025-06-18"}}"#
        ))
        .unwrap();
        assert!(EvalRecord::from_json(value).is_err());
    }

    #[test]
    fn rejects_unknown_level_and_unknown_field() {
        let bad_level = parse(&format!(
            r#"{{"prompt_sha256":"{HASH}","mcp_protocol_version":"2026-07-28","evaluation_level":"proven"}}"#
        ))
        .unwrap();
        assert!(EvalRecord::from_json(bad_level).is_err());
        let bad_field = parse(&format!(
            r#"{{"prompt_sha256":"{HASH}","mcp_protocol_version":"2026-07-28","score":99}}"#
        ))
        .unwrap();
        assert!(EvalRecord::from_json(bad_field).is_err());
    }

    #[test]
    fn accepts_live_record_with_date_and_runs() {
        let value = parse(&format!(
            r#"{{"prompt_sha256":"{HASH}","mcp_protocol_version":"2026-07-28","evaluation_level":"live","evaluation_date":"2026-12-11","n_runs":3}}"#
        ))
        .unwrap();
        let record = EvalRecord::from_json(value).expect("valid live");
        assert_eq!(record.evaluation_level, EvaluationLevel::Live);
        assert_eq!(record.n_runs, Some(3));
    }

    #[test]
    fn round_trips_through_json() {
        let record = EvalRecord::from_json(valid_json()).expect("valid");
        let again = EvalRecord::from_json(record.to_json()).expect("round trip");
        assert_eq!(record, again);
    }
}
