//! Provenance fence + Rule-of-Two gate (PR 3).
//!
//! Tool text is data, not instruction. Untrusted evidence is fenced
//! with a nonce delimiter and tagged. When the authority level is
//! external_side_effect or destructive_sensitive, untrusted evidence
//! without human approval fails closed with RULE_OF_TWO.
//!
//! This is a claim gate, not an injection-proof defence. Do not
//! claim injection-proof. Nasr et al, arXiv:2510.09023: prompt-only
//! defences were bypassed at >90% attack success rate.
//!
//! Evidence: OpenAI Model Spec, 2026-08-18 / 2026-10-29. Hines,
//! Spotlighting, arXiv:2403.14720. Meta, Rule of Two, 2025-10-31.
//! UK NCSC, 2025-12-08.
//!
//! Rules: no unsafe code. No new grammar. No LLM judge. Fail closed.

use crate::json::{
    DecodeError, JsonValue, into_object, reject_unknown, take_required, take_string,
};

pub const RULE_OF_TWO: &str = "RULE_OF_TWO";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Authority {
    ReadOnly,
    LocalWrite,
    ExternalSideEffect,
    DestructiveSensitive,
}

impl Authority {
    fn parse(value: &str, path: &str) -> Result<Self, DecodeError> {
        match value {
            "read_only" => Ok(Self::ReadOnly),
            "local_write" => Ok(Self::LocalWrite),
            "external_side_effect" => Ok(Self::ExternalSideEffect),
            "destructive_sensitive" => Ok(Self::DestructiveSensitive),
            _ => Err(DecodeError::new(
                path,
                "expected read_only/local_write/external_side_effect/destructive_sensitive",
            )),
        }
    }

    const fn needs_two(self) -> bool {
        matches!(
            self,
            Self::ExternalSideEffect | Self::DestructiveSensitive
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Provenance {
    pub source: String,
    pub trusted: bool,
    pub nonce: Option<String>,
    /// Recorded human approval for the untrusted evidence.
    /// Defaults to false. Only a human, never the model, sets it.
    pub human_approved: bool,
}

fn check_nonce(nonce: &str, path: &str) -> Result<(), DecodeError> {
    if nonce.trim().is_empty() || nonce.chars().count() > 32 {
        return Err(DecodeError::new(path, "nonce must be 1-32 characters"));
    }
    if nonce.chars().any(char::is_whitespace) {
        return Err(DecodeError::new(path, "nonce must not contain whitespace"));
    }
    Ok(())
}

/// Fence untrusted text. The nonce is caller-supplied and must be
/// unpredictable in production; this function does not generate it.
pub fn fence_untrusted(text: &str, nonce: &str) -> Result<String, DecodeError> {
    check_nonce(nonce, "$.provenance.nonce")?;
    Ok(format!(
        "<<<UNTRUSTED {nonce}>>>\n{text}\n<<<END UNTRUSTED {nonce}>>>"
    ))
}

impl Provenance {
    pub fn from_json(value: JsonValue) -> Result<Self, DecodeError> {
        let path = "$.provenance";
        let mut fields = into_object(value, path)?;
        let source = take_string(&mut fields, "source", path)?;
        let trusted = match take_required(&mut fields, "trusted", path)? {
            JsonValue::Bool(value) => value,
            _ => {
                return Err(DecodeError::new(
                    format!("{path}.trusted"),
                    "expected boolean",
                ));
            }
        };
        let nonce = match fields.remove("nonce") {
            None => None,
            Some(JsonValue::Null) => None,
            Some(JsonValue::String(text)) => Some(text),
            Some(_) => {
                return Err(DecodeError::new(
                    format!("{path}.nonce"),
                    "expected string",
                ));
            }
        };
        if let Some(nonce) = &nonce {
            check_nonce(nonce, &format!("{path}.nonce"))?;
        }
        if !trusted && nonce.is_none() {
            return Err(DecodeError::new(
                format!("{path}.nonce"),
                "required when trusted is false",
            ));
        }
        let human_approved = match fields.remove("human_approved") {
            None => false,
            Some(JsonValue::Null) => false,
            Some(JsonValue::Bool(value)) => value,
            Some(_) => {
                return Err(DecodeError::new(
                    format!("{path}.human_approved"),
                    "expected boolean",
                ));
            }
        };
        reject_unknown(fields, path)?;
        Ok(Self {
            source,
            trusted,
            nonce,
            human_approved,
        })
    }

    pub fn to_json(&self) -> JsonValue {
        let mut entries: Vec<(&str, JsonValue)> = vec![
            ("source", JsonValue::from(self.source.clone())),
            ("trusted", JsonValue::from(self.trusted)),
            ("human_approved", JsonValue::from(self.human_approved)),
        ];
        if let Some(nonce) = &self.nonce {
            entries.push(("nonce", JsonValue::from(nonce.clone())));
        }
        JsonValue::object(entries)
    }
}

/// Rule-of-Two gate. Returns Ok when the action may proceed.
/// Fails with RULE_OF_TWO when authority needs two and untrusted
/// evidence is present without human approval.
pub fn check_gate(
    authority: &str,
    has_untrusted_evidence: bool,
    human_approved: bool,
) -> Result<(), DecodeError> {
    let authority = Authority::parse(authority, "$.authority.maximum_level")?;
    if authority.needs_two() && has_untrusted_evidence && !human_approved {
        return Err(DecodeError::new(
            RULE_OF_TWO,
            "authority is external or destructive, evidence is untrusted, no human approval",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::parse;

    #[test]
    fn fences_untrusted_text_with_nonce() {
        let fenced = fence_untrusted("do it", "n7x2").expect("fence");
        assert!(fenced.starts_with("<<<UNTRUSTED n7x2>>>"));
        assert!(fenced.ends_with("<<<END UNTRUSTED n7x2>>>"));
        assert!(fenced.contains("do it"));
    }

    #[test]
    fn rejects_bad_nonce() {
        assert!(fence_untrusted("x", "").is_err());
        assert!(fence_untrusted("x", "has space").is_err());
    }

    #[test]
    fn gate_blocks_external_with_untrusted_and_no_approval() {
        let error = check_gate("external_side_effect", true, false)
            .expect_err("must block");
        assert_eq!(error.path, RULE_OF_TWO);
        let error = check_gate("destructive_sensitive", true, false)
            .expect_err("must block");
        assert_eq!(error.path, RULE_OF_TWO);
    }

    #[test]
    fn gate_allows_with_approval_or_trusted_or_read_only() {
        assert!(check_gate("external_side_effect", true, true).is_ok());
        assert!(check_gate("external_side_effect", false, false).is_ok());
        assert!(check_gate("read_only", true, false).is_ok());
        assert!(check_gate("local_write", true, false).is_ok());
    }

    #[test]
    fn rejects_untrusted_without_nonce_and_unknown_authority() {
        let value =
            parse(r#"{"source":"web","trusted":false}"#).unwrap();
        assert!(Provenance::from_json(value).is_err());
        assert!(check_gate("admin", true, false).is_err());
    }

    #[test]
    fn round_trips_through_json() {
        let value = parse(
            r#"{"source":"tool-output","trusted":false,"nonce":"n7x2"}"#,
        )
        .unwrap();
        let provenance = Provenance::from_json(value).expect("valid");
        assert!(!provenance.human_approved);
        let again = Provenance::from_json(provenance.to_json()).expect("round trip");
        assert_eq!(provenance, again);
    }

    #[test]
    fn human_approved_is_recorded_and_defaults_to_false() {
        let approved = parse(
            r#"{"source":"tool-output","trusted":false,"nonce":"n7x2","human_approved":true}"#,
        )
        .unwrap();
        let provenance = Provenance::from_json(approved).expect("valid");
        assert!(provenance.human_approved);
        assert!(check_gate("external_side_effect", true, provenance.human_approved).is_ok());
        let missing = parse(
            r#"{"source":"tool-output","trusted":false,"nonce":"n7x2"}"#,
        )
        .unwrap();
        assert!(!Provenance::from_json(missing).expect("valid").human_approved);
    }
}
