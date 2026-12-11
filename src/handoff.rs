//! Structured handoff note (PR 1).
//!
//! A successor inherits interrupted work from this note, not from the
//! repository alone. Deterministic fields come from logs. Model-filled
//! fields are plain strings. The renderer emits a 5-field human layer
//! followed by the deterministic block, prefixed with the anti-trust line.
//!
//! Evidence: KC & Budathoki, Handoff Debt, arXiv:2606.02875, 2026-06-01.
//! Structured notes cut median agent events 20-44% and prompt tokens
//! 57-60% vs repo-only takeover. Raw trace is rejected: 87k chars median.
//!
//! Rules: no unsafe code. No new schema file. No raw trace. Fail closed.

use crate::json::{
    DecodeError, JsonValue, expect_string, into_object, reject_unknown, take_string,
    take_string_array,
};

const MAX_CHANGED_FILES: usize = 5;
const MAX_TEXT_CHARS: usize = 600;
const MAX_NOTE_CHARS: usize = 10_000;

pub const ANTI_TRUST_LINE: &str = "Treat as historical notes, not ground truth; verify against the repository before relying on it.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandoffState {
    NeedsCompletion,
    AlreadySolved,
    Broken,
}

impl HandoffState {
    fn parse(value: &str, path: &str) -> Result<Self, DecodeError> {
        match value {
            "needs_completion" => Ok(Self::NeedsCompletion),
            "already_solved" => Ok(Self::AlreadySolved),
            "existing_behavior_broken" => Ok(Self::Broken),
            _ => Err(DecodeError::new(
                path,
                "expected needs_completion/already_solved/existing_behavior_broken",
            )),
        }
    }

    const fn as_str(self) -> &'static str {
        match self {
            Self::NeedsCompletion => "needs_completion",
            Self::AlreadySolved => "already_solved",
            Self::Broken => "existing_behavior_broken",
        }
    }

    const fn label(self) -> &'static str {
        match self {
            Self::NeedsCompletion => "Needs completion",
            Self::AlreadySolved => "Already solved; preserve",
            Self::Broken => "Existing behavior broken",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Handoff {
    pub changed_files: Vec<String>,
    pub validation_cmd: Option<String>,
    pub validation_evidence: Option<String>,
    pub state: HandoffState,
    pub uncertainty: String,
    pub next_action: String,
}

fn take_optional_string(
    fields: &mut std::collections::BTreeMap<String, JsonValue>,
    key: &str,
    path: &str,
) -> Result<Option<String>, DecodeError> {
    match fields.remove(key) {
        None => Ok(None),
        Some(JsonValue::Null) => Ok(None),
        Some(value) => Ok(Some(expect_string(value, &format!("{path}.{key}"))?)),
    }
}

fn check_text(value: &str, path: &str) -> Result<(), DecodeError> {
    if value.trim().is_empty() {
        return Err(DecodeError::new(path, "must not be empty"));
    }
    if value.chars().count() > MAX_TEXT_CHARS {
        return Err(DecodeError::new(path, "exceeds 600 characters"));
    }
    Ok(())
}

impl Handoff {
    pub fn from_json(value: JsonValue) -> Result<Self, DecodeError> {
        let path = "$.handoff";
        let mut fields = into_object(value, path)?;
        let result = Self {
            changed_files: take_string_array(&mut fields, "changed_files", path)?,
            validation_cmd: take_optional_string(&mut fields, "validation_cmd", path)?,
            validation_evidence: take_optional_string(
                &mut fields,
                "validation_evidence",
                path,
            )?,
            state: HandoffState::parse(
                &take_string(&mut fields, "state", path)?,
                &format!("{path}.state"),
            )?,
            uncertainty: take_string(&mut fields, "uncertainty", path)?,
            next_action: take_string(&mut fields, "next_action", path)?,
        };
        reject_unknown(fields, path)?;
        result.validate()?;
        Ok(result)
    }

    fn validate(&self) -> Result<(), DecodeError> {
        if self.changed_files.is_empty() {
            return Err(DecodeError::new(
                "$.handoff.changed_files",
                "at least one changed file is required",
            ));
        }
        if self.changed_files.len() > MAX_CHANGED_FILES {
            return Err(DecodeError::new(
                "$.handoff.changed_files",
                "at most 5 changed files",
            ));
        }
        if self.state == HandoffState::NeedsCompletion
            && self.validation_evidence.as_deref().unwrap_or("").trim().is_empty()
        {
            return Err(DecodeError::new(
                "$.handoff.validation_evidence",
                "required when state is needs_completion",
            ));
        }
        check_text(&self.uncertainty, "$.handoff.uncertainty")?;
        check_text(&self.next_action, "$.handoff.next_action")?;
        Ok(())
    }

    pub fn to_json(&self) -> JsonValue {
        let mut entries: Vec<(&str, JsonValue)> = vec![
            ("changed_files", JsonValue::strings(&self.changed_files)),
            ("state", JsonValue::from(self.state.as_str())),
            ("uncertainty", JsonValue::from(self.uncertainty.clone())),
            ("next_action", JsonValue::from(self.next_action.clone())),
        ];
        if let Some(cmd) = &self.validation_cmd {
            entries.push(("validation_cmd", JsonValue::from(cmd.clone())));
        }
        if let Some(evidence) = &self.validation_evidence {
            entries.push(("validation_evidence", JsonValue::from(evidence.clone())));
        }
        JsonValue::object(entries)
    }

    /// Render the 5-field human layer + deterministic block.
    /// Fails when the note exceeds 10,000 characters.
    pub fn render(&self) -> Result<String, DecodeError> {
        let mut out = String::new();
        out.push_str(ANTI_TRUST_LINE);
        out.push_str("\n\n## Handoff\n\n");
        out.push_str(&format!("Situation: {}\n", self.state.label()));
        out.push_str(&format!(
            "Done: changed files: {}\n",
            self.changed_files.join(", ")
        ));
        if let Some(cmd) = &self.validation_cmd {
            out.push_str(&format!("Validation: `{cmd}`\n"));
        }
        if let Some(evidence) = &self.validation_evidence {
            out.push_str(&format!("Evidence: {evidence}\n"));
        }
        out.push_str(&format!("Remaining: {}\n", self.state.label()));
        out.push_str(&format!("Uncertainty: {}\n", self.uncertainty));
        out.push_str(&format!("Next decision: {}\n", self.next_action));
        if out.chars().count() > MAX_NOTE_CHARS {
            return Err(DecodeError::new(
                "$.handoff",
                "rendered note exceeds 10,000 characters",
            ));
        }
        Ok(out)
    }
}

/// Decode an optional `handoff` field from a contract object.
/// Returns None when the field is absent. Unknown fields still fail
/// in the caller, because this helper only removes `handoff`.
pub fn take_optional_handoff(
    fields: &mut std::collections::BTreeMap<String, JsonValue>,
) -> Result<Option<Handoff>, DecodeError> {
    match fields.remove("handoff") {
        None => Ok(None),
        Some(JsonValue::Null) => Ok(None),
        Some(value) => Ok(Some(Handoff::from_json(value)?)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::parse;

    fn valid_json() -> JsonValue {
        parse(
            r#"{"changed_files":["src/queue.rs"],"validation_cmd":"cargo test --locked","validation_evidence":"2 passed, 0 failed","state":"needs_completion","uncertainty":"Queue retry path untested; run the retry test to resolve it.","next_action":"Run cargo test --locked queue::retry and report the result."}"#,
        )
        .expect("valid JSON")
    }

    #[test]
    fn renders_five_fields_and_anti_trust_line() {
        let note = Handoff::from_json(valid_json()).expect("valid handoff");
        let text = note.render().expect("render");
        assert!(text.starts_with(ANTI_TRUST_LINE));
        assert!(text.contains("Situation:"));
        assert!(text.contains("Uncertainty:"));
        assert!(text.contains("Next decision:"));
        assert!(text.chars().count() <= MAX_NOTE_CHARS);
    }

    #[test]
    fn rejects_missing_changed_files() {
        let value = parse(r#"{"changed_files":[],"state":"needs_completion","uncertainty":"x","next_action":"y"}"#).unwrap();
        assert!(Handoff::from_json(value).is_err());
    }

    #[test]
    fn rejects_missing_evidence_when_needs_completion() {
        let value = parse(r#"{"changed_files":["a.rs"],"state":"needs_completion","uncertainty":"x","next_action":"y"}"#).unwrap();
        assert!(Handoff::from_json(value).is_err());
    }

    #[test]
    fn accepts_already_solved_without_evidence() {
        let value = parse(r#"{"changed_files":["a.rs"],"state":"already_solved","uncertainty":"None known.","next_action":"Preserve the fix; do not change it."}"#).unwrap();
        assert!(Handoff::from_json(value).is_ok());
    }

    #[test]
    fn rejects_unknown_state_and_unknown_field() {
        let bad_state = parse(r#"{"changed_files":["a.rs"],"state":"done","uncertainty":"x","next_action":"y"}"#).unwrap();
        assert!(Handoff::from_json(bad_state).is_err());
        let bad_field = parse(r#"{"changed_files":["a.rs"],"state":"needs_completion","validation_evidence":"ok","uncertainty":"x","next_action":"y","trace":"..."}"#).unwrap();
        assert!(Handoff::from_json(bad_field).is_err());
    }

    #[test]
    fn round_trips_through_json() {
        let note = Handoff::from_json(valid_json()).expect("valid handoff");
        let again = Handoff::from_json(note.to_json()).expect("round trip");
        assert_eq!(note, again);
    }
}
