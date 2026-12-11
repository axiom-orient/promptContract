use crate::prompt_profile::{PromptCase, PromptOptions, previous_recipe};

pub(super) fn guidance(options: &PromptOptions, case: PromptCase) -> String {
    let recipe = previous_recipe();
    let key = case.key();
    let policies = recipe["policy"]
        .as_array()
        .expect("previous policy")
        .iter()
        .map(|item| item.as_str().expect("policy text"))
        .collect::<Vec<_>>()
        .join("\n");
    let steps = recipe["cases"][&key]["steps"]
        .as_array()
        .expect("previous case steps")
        .iter()
        .enumerate()
        .map(|(i, item)| format!("{}. {}", i + 1, item.as_str().expect("step")))
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        "## Target strategy\nConsumer: {}. Type: previous. Case: {}.\n{}\n\n## Observable workflow\n{}",
        options.target.model(),
        key,
        policies,
        steps
    )
}
