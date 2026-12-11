use crate::json::JsonValue;

pub(crate) const COMPILER_ID: &str = "prompt-contract/6";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Diagnostic {
    pub(crate) code: String,
    pub(crate) path: String,
    pub(crate) message: String,
    pub(crate) hint: Option<String>,
}

impl Diagnostic {
    pub(crate) fn error(
        code: impl Into<String>,
        path: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            code: code.into(),
            path: path.into(),
            message: message.into(),
            hint: None,
        }
    }

    pub(crate) fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    pub(crate) fn to_json(&self) -> JsonValue {
        JsonValue::object([
            ("code", JsonValue::from(self.code.clone())),
            (
                "hint",
                self.hint
                    .as_ref()
                    .map_or(JsonValue::Null, |hint| JsonValue::from(hint.clone())),
            ),
            ("message", JsonValue::from(self.message.clone())),
            ("path", JsonValue::from(self.path.clone())),
        ])
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CompilationStatus {
    Valid,
    Invalid,
}

impl CompilationStatus {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Valid => "valid",
            Self::Invalid => "invalid",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CompilationOutcome {
    pub(crate) status: CompilationStatus,
    pub(crate) prompt: Option<String>,
    pub(crate) diagnostics: Vec<Diagnostic>,
    pub(crate) metadata: JsonValue,
}

impl CompilationOutcome {
    pub(crate) fn new(
        prompt: Option<String>,
        diagnostics: Vec<Diagnostic>,
        metadata: JsonValue,
    ) -> Self {
        let status = if diagnostics.is_empty() {
            CompilationStatus::Valid
        } else {
            CompilationStatus::Invalid
        };
        Self {
            status,
            prompt: if status == CompilationStatus::Valid {
                prompt
            } else {
                None
            },
            diagnostics,
            metadata,
        }
    }

    pub(crate) fn invalid(diagnostic: Diagnostic, metadata: JsonValue) -> Self {
        Self::new(None, vec![diagnostic], metadata)
    }

    pub(crate) fn is_valid(&self) -> bool {
        self.status == CompilationStatus::Valid
    }

    pub(crate) fn without_prompt(mut self) -> Self {
        self.prompt = None;
        self
    }

    pub(crate) fn to_json(&self) -> JsonValue {
        JsonValue::object([
            (
                "diagnostics",
                JsonValue::array(self.diagnostics.iter().map(Diagnostic::to_json)),
            ),
            ("metadata", self.metadata.clone()),
            (
                "prompt",
                self.prompt
                    .as_ref()
                    .map_or(JsonValue::Null, |prompt| JsonValue::from(prompt.clone())),
            ),
            ("status", JsonValue::from(self.status.as_str())),
        ])
    }

    pub(crate) fn to_text(&self) -> String {
        let mut output = String::new();
        if let Some(prompt) = &self.prompt {
            output.push_str(prompt);
            if !prompt.ends_with('\n') {
                output.push('\n');
            }
        }
        if !self.diagnostics.is_empty() {
            if !output.is_empty() {
                output.push('\n');
            }
            output.push_str("[diagnostics]\n");
            for diagnostic in &self.diagnostics {
                output.push_str(&format!(
                    "- {} {}: {}",
                    diagnostic.code, diagnostic.path, diagnostic.message
                ));
                if let Some(hint) = &diagnostic.hint {
                    output.push_str(&format!(" (hint: {hint})"));
                }
                output.push('\n');
            }
        }
        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnostics_make_outcome_invalid_and_remove_prompt() {
        let outcome = CompilationOutcome::new(
            Some("prompt".to_owned()),
            vec![Diagnostic::error("X", "$", "bad")],
            JsonValue::empty_object(),
        );
        assert!(!outcome.is_valid());
        assert!(outcome.prompt.is_none());
    }
}
