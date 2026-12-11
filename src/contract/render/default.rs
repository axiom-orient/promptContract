use crate::prompt_profile::{PromptCase, PromptOptions, default_recipe};

pub(super) fn guidance(options: &PromptOptions, case: PromptCase) -> String {
    let recipe = default_recipe();
    let key = case.key();
    let policies = recipe["policy"]
        .as_array()
        .expect("default policy")
        .iter()
        .map(|item| item.as_str().expect("policy text"))
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        "## Target strategy\nConsumer: {}. Type: default. Case: {}.\n{}\n\n## Case focus\n{}",
        options.target.model(),
        key,
        policies,
        recipe["cases"][&key]["focus"]
            .as_str()
            .expect("default case")
    )
}
