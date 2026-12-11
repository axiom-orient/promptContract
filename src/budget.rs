//! Context / token budget, fail-closed (PR 2).
//!
//! A rendered prompt can grow until the model silently degrades, and
//! nothing in the contract notices. This module adds the one integer
//! pair that notices: `context_budget_tokens`, plus a reserve for
//! output. When the rendered prompt does not fit, rendering fails
//! with CONTEXT_BUDGET_EXCEEDED. It never truncates and never
//! summarises silently. The contract field is optional in this
//! release so existing contracts still compile; v8 makes it
//! required.
//!
//! Token counting is chars/4, ceiling, documented as an
//! approximation. Do not add a tokenizer dependency for this.
//! The most recent tail (last validation + last decision) is never
//! dropped to make room: if the tail alone does not fit, fail.
//!
//! Evidence: Anthropic, Effective context engineering, 2025-09-29.
//! Chroma, Context Rot, 2025-07. Xia et al., arXiv:2606.29718,
//! 2026-06-29. Martin & Roger, arXiv:2605.12366, 2026-05-12.
//!
//! Rules: no unsafe code. No summariser. No truncation. Fail closed.

use crate::json::{
    DecodeError, JsonValue, into_object, reject_unknown, take_required,
};

fn take_u32(
    fields: &mut std::collections::BTreeMap<String, JsonValue>,
    key: &str,
    path: &str,
) -> Result<u32, DecodeError> {
    let value = take_required(fields, key, path)?;
    match value {
        JsonValue::Number(text) => text.parse::<u32>().map_err(|_| {
            DecodeError::new(format!("{path}.{key}"), "expected a non-negative integer")
        }),
        _ => Err(DecodeError::new(
            format!("{path}.{key}"),
            "expected a non-negative integer",
        )),
    }
}

pub const BUDGET_EXCEEDED: &str = "CONTEXT_BUDGET_EXCEEDED";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContextBudget {
    pub context_budget_tokens: u32,
    pub reserve_output_tokens: u32,
}

/// Approximate token count: ceil(chars / 4). Documented approximation,
/// not a tokenizer. Deliberately conservative in one direction only:
/// it never claims a prompt is smaller than chars/4.
pub fn estimate_tokens(text: &str) -> u32 {
    let chars = text.chars().count() as u64;
    let tokens = chars.div_ceil(4);
    u32::try_from(tokens).unwrap_or(u32::MAX)
}

impl ContextBudget {
    pub fn from_json(value: JsonValue) -> Result<Self, DecodeError> {
        let path = "$.context_budget";
        let mut fields = into_object(value, path)?;
        let result = Self {
            context_budget_tokens: take_u32(
                &mut fields,
                "context_budget_tokens",
                path,
            )?,
            reserve_output_tokens: take_u32(
                &mut fields,
                "reserve_output_tokens",
                path,
            )?,
        };
        reject_unknown(fields, path)?;
        result.validate()?;
        Ok(result)
    }

    fn validate(&self) -> Result<(), DecodeError> {
        if self.context_budget_tokens == 0 {
            return Err(DecodeError::new(
                "$.context_budget.context_budget_tokens",
                "must be greater than 0",
            ));
        }
        if self.reserve_output_tokens >= self.context_budget_tokens {
            return Err(DecodeError::new(
                "$.context_budget.reserve_output_tokens",
                "must be less than context_budget_tokens, or no room is left for the prompt",
            ));
        }
        Ok(())
    }

    /// Tokens left for the rendered prompt after the output reserve.
    pub const fn available_tokens(self) -> u32 {
        self.context_budget_tokens - self.reserve_output_tokens
    }

    pub fn to_json(self) -> JsonValue {
        JsonValue::object(vec![
            (
                "context_budget_tokens",
                JsonValue::from(u64::from(self.context_budget_tokens)),
            ),
            (
                "reserve_output_tokens",
                JsonValue::from(u64::from(self.reserve_output_tokens)),
            ),
        ])
    }
}

/// Fail closed when the rendered prompt, or its tail alone, does not
/// fit the budget minus the reserve. Returns Ok(()) only when the
/// prompt fits whole. Never returns a truncated prompt.
pub fn check_budget(
    budget: ContextBudget,
    rendered: &str,
    tail: &str,
) -> Result<(), DecodeError> {
    let available = budget.available_tokens();
    let tail_tokens = estimate_tokens(tail);
    if tail_tokens > available {
        return Err(DecodeError::new(
            "$.context_budget",
            &format!(
                "{BUDGET_EXCEEDED}: tail alone is {tail_tokens} tokens, budget allows {available} (budget {} minus reserve {})",
                budget.context_budget_tokens, budget.reserve_output_tokens,
            ),
        ));
    }
    let total_tokens = estimate_tokens(rendered);
    if total_tokens > available {
        return Err(DecodeError::new(
            "$.context_budget",
            &format!(
                "{BUDGET_EXCEEDED}: rendered prompt is {total_tokens} tokens, budget allows {available} (budget {} minus reserve {})",
                budget.context_budget_tokens, budget.reserve_output_tokens,
            ),
        ));
    }
    Ok(())
}

/// Render gate: returns the prompt unchanged when it fits, or the
/// CONTEXT_BUDGET_EXCEEDED error. The caller must not fall back to a
/// truncated or summarised prompt on error.
pub fn render_checked(
    budget: ContextBudget,
    rendered: &str,
    tail: &str,
) -> Result<String, DecodeError> {
    check_budget(budget, rendered, tail)?;
    Ok(rendered.to_string())
}

/// Decode the required `context_budget` field from a contract object.
/// Missing budget fails: there is no unbudgeted contract in v8.
pub fn take_required_budget(
    fields: &mut std::collections::BTreeMap<String, JsonValue>,
) -> Result<ContextBudget, DecodeError> {
    match fields.remove("context_budget") {
        None => Err(DecodeError::new(
            "$.context_budget",
            "required: context_budget_tokens and reserve_output_tokens must be declared",
        )),
        Some(JsonValue::Null) => Err(DecodeError::new(
            "$.context_budget",
            "required: context_budget must not be null",
        )),
        Some(value) => ContextBudget::from_json(value),
    }
}

/// Decode an optional `context_budget` field from a contract object.
/// Returns None when the field is absent. The field is optional in
/// this release so existing contracts still compile; v8 makes it
/// required and `take_required_budget` is the decode path then.
pub fn take_optional_budget(
    fields: &mut std::collections::BTreeMap<String, JsonValue>,
) -> Result<Option<ContextBudget>, DecodeError> {
    match fields.remove("context_budget") {
        None => Ok(None),
        Some(JsonValue::Null) => Ok(None),
        Some(value) => Ok(Some(ContextBudget::from_json(value)?)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::parse;

    fn valid_json() -> JsonValue {
        parse(r#"{"context_budget_tokens":1000,"reserve_output_tokens":200}"#)
            .expect("valid JSON")
    }

    fn budget() -> ContextBudget {
        ContextBudget::from_json(valid_json()).expect("valid budget")
    }

    #[test]
    fn accepts_valid_budget_and_reports_available() {
        let b = budget();
        assert_eq!(b.available_tokens(), 800);
        assert_eq!(estimate_tokens("abcd"), 1);
        assert_eq!(estimate_tokens("abcde"), 2);
    }

    #[test]
    fn rejects_missing_budget_field() {
        let value = parse(r#"{"reserve_output_tokens":200}"#).unwrap();
        assert!(ContextBudget::from_json(value).is_err());
        let mut fields = std::collections::BTreeMap::new();
        assert!(take_required_budget(&mut fields).is_err());
    }

    #[test]
    fn rejects_reserve_not_less_than_budget() {
        let equal = parse(r#"{"context_budget_tokens":1000,"reserve_output_tokens":1000}"#).unwrap();
        assert!(ContextBudget::from_json(equal).is_err());
        let over = parse(r#"{"context_budget_tokens":1000,"reserve_output_tokens":1001}"#).unwrap();
        assert!(ContextBudget::from_json(over).is_err());
        let zero = parse(r#"{"context_budget_tokens":0,"reserve_output_tokens":0}"#).unwrap();
        assert!(ContextBudget::from_json(zero).is_err());
    }

    #[test]
    fn rejects_unknown_field() {
        let value = parse(r#"{"context_budget_tokens":1000,"reserve_output_tokens":200,"summarise":true}"#).unwrap();
        assert!(ContextBudget::from_json(value).is_err());
    }

    #[test]
    fn passes_fitting_prompt_unchanged() {
        let prompt = "Short prompt.";
        let tail = "Last decision: keep it.";
        let out = render_checked(budget(), prompt, tail).expect("fits");
        assert_eq!(out, prompt);
    }

    #[test]
    fn fails_oversize_with_budget_exceeded_and_no_truncation() {
        // 200k-char evidence dump: ~50,000 estimated tokens, far over 800.
        let dump = "x".repeat(200_000);
        let err = render_checked(budget(), &dump, "Last decision: keep it.")
            .expect_err("must fail");
        assert!(format!("{err:?}").contains(BUDGET_EXCEEDED));
        // Tail alone over budget also fails, instead of dropping the tail.
        let big_tail = "y".repeat(10_000);
        let err = render_checked(budget(), "Short prompt.", &big_tail)
            .expect_err("tail must never be dropped to fit");
        assert!(format!("{err:?}").contains(BUDGET_EXCEEDED));
    }

    #[test]
    fn round_trips_through_json() {
        let b = budget();
        let again = ContextBudget::from_json(b.to_json()).expect("round trip");
        assert_eq!(b, again);
    }
}
