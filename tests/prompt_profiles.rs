use prompt_contract::compile_prompt;
use prompt_contract::prompt_profile::{PromptCase, PromptOptions, PromptTarget};
use prompt_contract::provider_protocol::ProviderRequest;
use serde_json::json;

fn contract() -> serde_json::Value {
    serde_json::from_str(include_str!("../examples/queue-repair.json")).unwrap()
}

#[test]
fn every_case_compiles_for_each_exact_type() {
    let source = contract();
    let cases = prompt_contract::prompt_profile::catalog()["cases"]
        .as_array()
        .unwrap()
        .clone();
    for target in [
        PromptTarget::Frontier,
        PromptTarget::Default,
        PromptTarget::Previous,
    ] {
        for item in &cases {
            let case: PromptCase = serde_json::from_value(item["id"].clone()).unwrap();
            let options = PromptOptions { target, case };
            let (prompt, metadata) = compile_prompt(&source, &options).unwrap();
            assert!(prompt.contains(&format!("Consumer: {}", target.model())));
            assert_eq!(metadata.target, target);
            assert_eq!(metadata.model, target.model());
            assert_eq!(metadata.resolved_case, case);
            assert_eq!(metadata.strategy, target.strategy());
            assert_eq!(metadata.qualification, "NOT_LIVE_EVALUATED");
            assert!(metadata.source_ids.len() >= 2);
            assert!(prompt.contains("A profile never grants tools or permissions."));
            assert_eq!(
                compile_prompt(&source, &options).unwrap(),
                (prompt, metadata)
            );
        }
    }
}

#[test]
fn strategies_are_model_specific_without_a_model_selector() {
    let source = contract();
    let (frontier, fmeta) = compile_prompt(
        &source,
        &PromptOptions {
            target: PromptTarget::Frontier,
            case: PromptCase::Debugging,
        },
    )
    .unwrap();
    let (default, dmeta) = compile_prompt(
        &source,
        &PromptOptions {
            target: PromptTarget::Default,
            case: PromptCase::Debugging,
        },
    )
    .unwrap();
    let (previous, pmeta) = compile_prompt(
        &source,
        &PromptOptions {
            target: PromptTarget::Previous,
            case: PromptCase::Debugging,
        },
    )
    .unwrap();
    assert!(frontier.contains("## Case focus"));
    assert!(default.contains("## Case focus"));
    assert!(previous.contains("## Observable workflow"));
    assert_eq!(fmeta.model, "gpt-6-astra");
    assert_eq!(dmeta.model, "gpt-5.6-sol");
    assert_eq!(pmeta.model, "gpt-4.1");
    assert_ne!(fmeta.profile_id, dmeta.profile_id);
    assert_ne!(dmeta.profile_id, pmeta.profile_id);
}

#[test]
fn profile_cannot_make_an_invalid_contract_valid() {
    let mut source = contract();
    source["task"] = json!("");
    for target in [
        PromptTarget::Frontier,
        PromptTarget::Default,
        PromptTarget::Previous,
    ] {
        assert!(
            compile_prompt(
                &source,
                &PromptOptions {
                    target,
                    case: PromptCase::Release
                }
            )
            .is_err()
        );
    }
}

#[test]
fn unrecognized_profile_options_fail_instead_of_falling_back() {
    for value in [
        json!({"target":{"type":"astra"}}),
        json!({"target":{"type":"previous","model":"gpt-4.1"}}),
        json!({"target":{"type":"future"}}),
        json!({"target":{"type":"default"},"extra":true}),
    ] {
        assert!(serde_json::from_value::<PromptOptions>(value).is_err());
    }
}

#[test]
fn provider_target_selects_rendering_only() {
    let mut request = ProviderRequest::from_simple_request("Fix queue recovery").unwrap();
    request.settings.prompt_options = PromptOptions {
        target: PromptTarget::Frontier,
        case: PromptCase::Debugging,
    };
    assert_eq!(
        request.settings.prompt_options.target.model(),
        "gpt-6-astra"
    );
    assert_eq!(
        request.settings.permission,
        prompt_contract::provider_protocol::PermissionPreference::Auto
    );
}
