//! Model-neutral target (PR 4).
//!
//! One `neutral` enum variant and renderer. No `gpt-*` string.
//! No new model name. No alias. This is a clean break in v8:
//! existing `frontier` / `default` / `previous` targets keep
//! their names, `neutral` is the fourth.
//!
//! The neutral renderer takes the canonical contract text and
//! returns it unchanged, except it fails closed when the output
//! would contain a model name. A neutral prompt must not name a
//! model, a provider, or a model-specific instruction.
//!
//! Evidence: ICLR 2026 prompt-translation paper. ClawShiftBench,
//! arXiv:2611.35510, 26 Nov 2026.
//!
//! Rules: no unsafe code. No new model taxonomy. No alias.
//! Fail closed on any model name in the output.

use crate::json::DecodeError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Frontier,
    Default,
    Previous,
    Neutral,
}

impl Target {
    pub fn parse(value: &str, path: &str) -> Result<Self, DecodeError> {
        match value {
            "frontier" => Ok(Self::Frontier),
            "default" => Ok(Self::Default),
            "previous" => Ok(Self::Previous),
            "neutral" => Ok(Self::Neutral),
            _ => Err(DecodeError::new(
                path,
                "expected frontier/default/previous/neutral",
            )),
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Frontier => "frontier",
            Self::Default => "default",
            Self::Previous => "previous",
            Self::Neutral => "neutral",
        }
    }
}

fn contains_model_name(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("gpt-")
        || lower.contains("gpt ")
        || lower.contains("claude")
        || lower.contains("gemini")
        || lower.contains("llama")
}

/// Render the canonical contract text for the neutral target.
/// Fails closed when the output would contain a model name.
pub fn render_neutral(canonical: &str) -> Result<String, DecodeError> {
    if canonical.trim().is_empty() {
        return Err(DecodeError::new(
            "$.target.neutral",
            "canonical prompt must not be empty",
        ));
    }
    if contains_model_name(canonical) {
        return Err(DecodeError::new(
            "$.target.neutral",
            "neutral render must not contain a model name",
        ));
    }
    Ok(canonical.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_neutral_and_existing_targets() {
        assert_eq!(
            Target::parse("neutral", "$.target").expect("neutral"),
            Target::Neutral
        );
        assert_eq!(Target::Neutral.as_str(), "neutral");
        assert!(Target::parse("frontier", "$.target").is_ok());
        assert!(Target::parse("default", "$.target").is_ok());
        assert!(Target::parse("previous", "$.target").is_ok());
    }

    #[test]
    fn rejects_unknown_target_and_alias() {
        assert!(Target::parse("gpt-6-astra", "$.target").is_err());
        assert!(Target::parse("GPT", "$.target").is_err());
        assert!(Target::parse("", "$.target").is_err());
    }

    #[test]
    fn renders_neutral_prompt_unchanged() {
        let text = "Complete one approved work unit and record verification.";
        assert_eq!(render_neutral(text).expect("neutral"), text);
    }

    #[test]
    fn fails_closed_on_model_name_in_output() {
        assert!(render_neutral("Ask gpt-6-astra to do it.").is_err());
        assert!(render_neutral("Use Claude for this.").is_err());
        assert!(render_neutral("").is_err());
    }

    #[test]
    fn case_insensitive_model_check() {
        assert!(render_neutral("Ask GPT-5 to do it.").is_err());
        assert!(render_neutral("Ask gpt 5 to do it.").is_err());
    }
}
