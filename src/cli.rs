use std::env;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::app::{
    EXAMPLE_JSON, MAX_INPUT_BYTES, compile_text, contract_schema, mental_model_catalog,
    outcome_schema, validate_text,
};
use crate::draft::{DraftResponse, draft};
use crate::experiment;
use crate::prompt_profile::{PromptCase, PromptOptions};
use crate::provider::CommandProvider;
use crate::provider_protocol::{
    MAX_MESSAGE_BYTES, MAX_PROVIDER_REQUEST_BYTES, PermissionPreference, ProviderRequest,
};
use crate::sdk_release::SdkReleaseChannel;
use crate::{mcp, stage_program, ui};

const EXIT_RUNTIME: u8 = 1;
const EXIT_INVALID: u8 = 2;
const EXIT_USAGE: u8 = 64;
const DEFAULT_BIND: &str = "127.0.0.1:37421";

#[derive(Clone, Debug, PartialEq, Eq)]
enum Command {
    Help,
    Version,
    Compile {
        input: PathBuf,
        json: bool,
        prompt_options: Option<PromptOptions>,
    },
    Validate {
        input: PathBuf,
        json: bool,
    },
    Draft {
        input: PathBuf,
        provider: Option<PathBuf>,
    },
    Ask {
        text: Vec<String>,
        json: bool,
        provider: Option<PathBuf>,
        permission: PermissionPreference,
        prompt_options: PromptOptions,
    },
    Stages {
        json: bool,
    },
    Stage {
        selector: String,
        sdk: Option<SdkReleaseChannel>,
        text: Vec<String>,
        json: bool,
        provider: Option<PathBuf>,
        permission: PermissionPreference,
        prompt_options: PromptOptions,
    },
    Schema {
        kind: SchemaKind,
    },
    Example,
    Models,
    Profiles,
    Experiment {
        action: ExperimentAction,
        input: PathBuf,
    },
    Mcp {
        provider: Option<PathBuf>,
    },
    Ui {
        bind: String,
        open_browser: bool,
        provider: Option<PathBuf>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SchemaKind {
    Contract,
    Outcome,
    Compilation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ExperimentAction {
    Compare,
    Fragments,
    Propose,
}

pub(crate) fn run() -> ExitCode {
    let command = match parse_args(env::args().skip(1)) {
        Ok(command) => command,
        Err(message) => {
            eprintln!("{message}\n\n{}", usage());
            return ExitCode::from(EXIT_USAGE);
        }
    };

    match execute(command) {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("prompt-contract: {error}");
            ExitCode::from(EXIT_RUNTIME)
        }
    }
}

fn execute(command: Command) -> io::Result<u8> {
    match command {
        Command::Help => {
            write_stdout(&usage())?;
            Ok(0)
        }
        Command::Version => {
            write_stdout(concat!(env!("CARGO_PKG_VERSION"), "\n"))?;
            Ok(0)
        }
        Command::Compile {
            input,
            json,
            prompt_options,
        } => {
            let source = read_input(&input, MAX_INPUT_BYTES)?;
            let source = match prompt_options {
                Some(options) => format!(
                    "{{\"contract\":{source},\"promptOptions\":{}}}",
                    serde_json::to_string(&options).map_err(io::Error::other)?
                ),
                None => source,
            };
            let outcome = compile_text(&source);
            if json {
                write_stdout(&outcome.to_json().to_pretty_string())?;
            } else {
                write_stdout(&outcome.to_text())?;
            }
            Ok(if outcome.is_valid() { 0 } else { EXIT_INVALID })
        }
        Command::Validate { input, json } => {
            let source = read_input(&input, MAX_INPUT_BYTES)?;
            let outcome = validate_text(&source);
            if json {
                write_stdout(&outcome.to_json().to_pretty_string())?;
            } else if outcome.is_valid() {
                write_stdout("VALID\n")?;
            } else {
                write_stdout(&outcome.to_text())?;
            }
            Ok(if outcome.is_valid() { 0 } else { EXIT_INVALID })
        }
        Command::Draft { input, provider } => {
            let source = read_input(&input, MAX_PROVIDER_REQUEST_BYTES)?;
            let request: ProviderRequest = serde_json::from_str(&source).map_err(|error| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("provider request JSON is invalid: {error}"),
                )
            })?;
            request.validate().map_err(|message| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("invalid request: {message}"),
                )
            })?;
            let provider = CommandProvider::resolve(provider)?;
            match draft(&provider, &request) {
                Ok(response) => {
                    let output = serde_json::to_string_pretty(&response)
                        .map_err(|error| io::Error::other(error.to_string()))?;
                    write_stdout(&(output + "\n"))?;
                    Ok(0)
                }
                Err(error) => {
                    let output = serde_json::to_string_pretty(&error.to_json())
                        .map_err(|serialize| io::Error::other(serialize.to_string()))?;
                    eprintln!("{output}");
                    Ok(EXIT_RUNTIME)
                }
            }
        }
        Command::Ask {
            text,
            json,
            provider,
            permission,
            prompt_options,
        } => {
            let source = if text.is_empty() {
                read_input(Path::new("-"), MAX_MESSAGE_BYTES)?
            } else {
                text.join(" ")
            };
            let mut request = ProviderRequest::from_simple_request(&source).map_err(|message| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("invalid simple request: {message}"),
                )
            })?;
            request.settings.permission = permission;
            request.settings.prompt_options = prompt_options;
            let provider = CommandProvider::resolve(provider)?;
            match draft(&provider, &request) {
                Ok(response) => write_draft_response(&response, json),
                Err(error) => {
                    let output = serde_json::to_string_pretty(&error.to_json())
                        .map_err(|serialize| io::Error::other(serialize.to_string()))?;
                    eprintln!("{output}");
                    Ok(EXIT_RUNTIME)
                }
            }
        }
        Command::Stages { json } => {
            let output = if json {
                stage_program::render_stage_list_json()
            } else {
                stage_program::render_stage_list_text()
            }
            .map_err(io::Error::other)?;
            write_stdout(&(output + if json { "\n" } else { "" }))?;
            Ok(0)
        }
        Command::Stage {
            selector,
            sdk,
            text,
            json,
            provider,
            permission,
            prompt_options,
        } => {
            let mut source = if text.is_empty() {
                read_input(Path::new("-"), MAX_MESSAGE_BYTES)?
            } else {
                text.join(" ")
            };
            if let Some(sdk) = sdk {
                let reference = sdk.lookup()?;
                source.push_str(&format!(
                    "\nCopy the SDK release reference value verbatim into source_of_truth. Check its applicability to the project pin.\nSDK release reference: {reference}"
                ));
            }
            let (stage, mut request) =
                stage_program::request_for(&selector, &source).map_err(|message| {
                    io::Error::new(
                        io::ErrorKind::InvalidInput,
                        format!("invalid stage request: {message}"),
                    )
                })?;
            request.settings.permission = permission;
            request.settings.prompt_options = prompt_options;
            let provider = CommandProvider::resolve(provider)?;
            match draft(&provider, &request) {
                Ok(response) => write_stage_response(stage, &response, json),
                Err(error) => {
                    let output = serde_json::to_string_pretty(&error.to_json())
                        .map_err(|serialize| io::Error::other(serialize.to_string()))?;
                    eprintln!("{output}");
                    Ok(EXIT_RUNTIME)
                }
            }
        }
        Command::Schema { kind } => {
            let schema = match kind {
                SchemaKind::Contract => contract_schema(),
                SchemaKind::Outcome => outcome_schema(),
                SchemaKind::Compilation => crate::app::compilation_schema(),
            };
            write_stdout(&schema.to_pretty_string())?;
            Ok(0)
        }
        Command::Example => {
            write_stdout(EXAMPLE_JSON)?;
            Ok(0)
        }
        Command::Profiles => {
            write_stdout(
                &(serde_json::to_string_pretty(&crate::prompt_profile::catalog())
                    .map_err(io::Error::other)?
                    + "\n"),
            )?;
            Ok(0)
        }
        Command::Models => {
            write_stdout(&mental_model_catalog().to_pretty_string())?;
            Ok(0)
        }
        Command::Experiment { action, input } => {
            let source = read_input(&input, MAX_INPUT_BYTES)?;
            let result = match action {
                ExperimentAction::Compare => experiment::compare_text(&source),
                ExperimentAction::Fragments => experiment::fragments_text(&source),
                ExperimentAction::Propose => experiment::propose_text(&source),
            };
            match result {
                Ok(output) => {
                    write_stdout(&output)?;
                    Ok(0)
                }
                Err(error) => {
                    eprintln!("prompt experiment: {error}");
                    Ok(EXIT_INVALID)
                }
            }
        }
        Command::Mcp { provider } => {
            mcp::run(CommandProvider::resolve(provider)?)?;
            Ok(0)
        }
        Command::Ui {
            bind,
            open_browser,
            provider,
        } => {
            ui::run(&bind, open_browser, CommandProvider::resolve(provider)?)?;
            Ok(0)
        }
    }
}

fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Command, String> {
    let mut args = args.into_iter();
    let Some(command) = args.next() else {
        return Ok(Command::Help);
    };

    match command.as_str() {
        "help" | "-h" | "--help" => ensure_empty(args).map(|()| Command::Help),
        "version" | "-V" | "--version" => ensure_empty(args).map(|()| Command::Version),
        "compile" => parse_contract_command(args, true),
        "validate" => parse_contract_command(args, false),
        "draft" => parse_provider_input_command(args),
        "ask" => parse_ask_command(args),
        "stages" => parse_stages_command(args),
        "stage" => parse_stage_command(args, false),
        "agent-stage" => parse_stage_command(args, true),
        "schema" => parse_schema(args),
        "example" => ensure_empty(args).map(|()| Command::Example),
        "models" => ensure_empty(args).map(|()| Command::Models),
        "profiles" => ensure_empty(args).map(|()| Command::Profiles),
        "experiment" => parse_experiment_command(args),
        "mcp" => parse_provider_only(args).map(|provider| Command::Mcp { provider }),
        "ui" => parse_ui(args),
        _ => Err(format!("unknown command: {command}")),
    }
}

fn parse_experiment_command(args: impl IntoIterator<Item = String>) -> Result<Command, String> {
    let mut args = args.into_iter();
    let action = match args.next().as_deref() {
        Some("compare") => ExperimentAction::Compare,
        Some("fragments") => ExperimentAction::Fragments,
        Some("propose") => ExperimentAction::Propose,
        Some(value) => {
            return Err(format!(
                "unknown experiment action {value:?}; expected compare/fragments/propose"
            ));
        }
        None => return Err("experiment requires compare, fragments, or propose".to_owned()),
    };
    let mut input = None;
    for argument in args {
        if argument.starts_with('-') && argument != "-" {
            return Err(format!("unknown experiment option: {argument}"));
        }
        if input.replace(PathBuf::from(argument)).is_some() {
            return Err("only one experiment input file may be supplied".to_owned());
        }
    }
    Ok(Command::Experiment {
        action,
        input: input.unwrap_or_else(|| PathBuf::from("-")),
    })
}

fn parse_contract_command(
    args: impl IntoIterator<Item = String>,
    compile: bool,
) -> Result<Command, String> {
    let mut args = args.into_iter();
    let mut input = None;
    let mut json = false;
    let (mut kind, mut case) = (None, None);
    while let Some(argument) = args.next() {
        match argument.as_str() {
            "--json" if !json => json = true,
            "--json" => return Err("--json was supplied more than once".to_owned()),
            "--type" if compile => set_string_option(&mut kind, &mut args, "--type")?,
            "--case" if compile => set_string_option(&mut case, &mut args, "--case")?,
            value if value.starts_with('-') && value != "-" => {
                return Err(format!("unknown option: {value}"));
            }
            value => {
                if input.replace(PathBuf::from(value)).is_some() {
                    return Err("only one input file may be supplied".to_owned());
                }
            }
        }
    }
    let input = input.unwrap_or_else(|| PathBuf::from("-"));
    Ok(if compile {
        let prompt_options = if kind.is_some() || case.is_some() {
            Some(PromptOptions::from_flags(kind.as_deref(), case.as_deref())?)
        } else {
            None
        };
        Command::Compile {
            input,
            json,
            prompt_options,
        }
    } else {
        Command::Validate { input, json }
    })
}

fn parse_provider_input_command(args: impl IntoIterator<Item = String>) -> Result<Command, String> {
    let mut args = args.into_iter();
    let mut input = None;
    let mut provider = None;
    while let Some(argument) = args.next() {
        match argument.as_str() {
            "--provider" => set_path_option(&mut provider, &mut args, "--provider")?,
            value if value.starts_with('-') && value != "-" => {
                return Err(format!("unknown draft option: {value}"));
            }
            value => {
                if input.replace(PathBuf::from(value)).is_some() {
                    return Err("only one draft input file may be supplied".to_owned());
                }
            }
        }
    }
    Ok(Command::Draft {
        input: input.unwrap_or_else(|| PathBuf::from("-")),
        provider,
    })
}

fn parse_ask_command(args: impl IntoIterator<Item = String>) -> Result<Command, String> {
    let mut args = args.into_iter();
    let mut text = Vec::new();
    let mut json = false;
    let mut provider = None;
    let mut permission = None;
    let (mut kind, mut case) = (None, None);
    let mut positional_only = false;
    while let Some(argument) = args.next() {
        if !positional_only && argument == "--" {
            positional_only = true;
            continue;
        }
        match argument.as_str() {
            "--json" if !positional_only => {
                if json {
                    return Err("--json was supplied more than once".to_owned());
                }
                json = true;
            }
            "--provider" if !positional_only => {
                set_path_option(&mut provider, &mut args, "--provider")?
            }
            "--type" if !positional_only => set_string_option(&mut kind, &mut args, "--type")?,
            "--case" if !positional_only => set_string_option(&mut case, &mut args, "--case")?,
            "--permission" if !positional_only => {
                if permission.is_some() {
                    return Err("--permission was supplied more than once".to_owned());
                }
                permission = Some(parse_permission_option(&mut args)?);
            }
            value if !positional_only && value.starts_with('-') => {
                return Err(format!("unknown ask option: {value}"));
            }
            value => text.push(value.to_owned()),
        }
    }
    Ok(Command::Ask {
        text,
        json,
        provider,
        permission: permission.unwrap_or(PermissionPreference::Auto),
        prompt_options: PromptOptions::from_flags(kind.as_deref(), case.as_deref())?,
    })
}

fn parse_stages_command(args: impl IntoIterator<Item = String>) -> Result<Command, String> {
    let mut json = false;
    for argument in args {
        match argument.as_str() {
            "--json" if !json => json = true,
            "--json" => return Err("--json was supplied more than once".to_owned()),
            value => return Err(format!("unknown stages option: {value}")),
        }
    }
    Ok(Command::Stages { json })
}

fn parse_stage_command(
    args: impl IntoIterator<Item = String>,
    lookup_sdk: bool,
) -> Result<Command, String> {
    let mut args = args.into_iter();
    let selector = args
        .next()
        .ok_or_else(|| "stage requires an explicit ID; see 'stages' or use 'ask'".to_owned())?;
    stage_program::require_stage(&selector)?;
    let sdk = if lookup_sdk {
        let name = args.next().ok_or("agent-stage requires an SDK channel")?;
        Some(SdkReleaseChannel::parse(&name)?)
    } else {
        None
    };
    let mut text = Vec::new();
    let mut json = false;
    let mut provider = None;
    let mut permission = None;
    let (mut kind, mut case) = (None, None);
    let mut positional_only = false;
    while let Some(argument) = args.next() {
        if !positional_only && argument == "--" {
            positional_only = true;
            continue;
        }
        match argument.as_str() {
            "--json" if !positional_only => {
                if json {
                    return Err("--json was supplied more than once".to_owned());
                }
                json = true;
            }
            "--provider" if !positional_only => {
                set_path_option(&mut provider, &mut args, "--provider")?
            }
            "--type" if !positional_only => set_string_option(&mut kind, &mut args, "--type")?,
            "--case" if !positional_only => set_string_option(&mut case, &mut args, "--case")?,
            "--permission" if !positional_only => {
                if permission.is_some() {
                    return Err("--permission was supplied more than once".to_owned());
                }
                permission = Some(parse_permission_option(&mut args)?);
            }
            value if !positional_only && value.starts_with('-') => {
                return Err(format!("unknown stage option: {value}"));
            }
            value => text.push(value.to_owned()),
        }
    }
    let mut prompt_options = PromptOptions::from_flags(kind.as_deref(), case.as_deref())?;
    if sdk.is_some() {
        if case.is_some() {
            return Err("agent-stage selects the agent_development case".to_owned());
        }
        if text.is_empty() || text.iter().all(|value| value.trim().is_empty()) {
            return Err("agent-stage requires a nonblank task".to_owned());
        }
        prompt_options.case = PromptCase::AgentDevelopment;
    }
    Ok(Command::Stage {
        selector,
        sdk,
        text,
        json,
        provider,
        permission: permission.unwrap_or(PermissionPreference::Auto),
        prompt_options,
    })
}

fn parse_permission_option(
    args: &mut impl Iterator<Item = String>,
) -> Result<PermissionPreference, String> {
    match args.next().as_deref() {
        Some("auto") => Ok(PermissionPreference::Auto),
        Some("read_only") => Ok(PermissionPreference::ReadOnly),
        Some("local_write") => Ok(PermissionPreference::LocalWrite),
        Some("external_side_effect") => Ok(PermissionPreference::ExternalSideEffect),
        Some(value) => Err(format!(
            "unknown permission {value:?}; expected auto/read_only/local_write/external_side_effect"
        )),
        None => Err("--permission requires a value".to_owned()),
    }
}

fn parse_provider_only(args: impl IntoIterator<Item = String>) -> Result<Option<PathBuf>, String> {
    let mut args = args.into_iter();
    let mut provider = None;
    while let Some(argument) = args.next() {
        match argument.as_str() {
            "--provider" => set_path_option(&mut provider, &mut args, "--provider")?,
            value => return Err(format!("unknown option: {value}")),
        }
    }
    Ok(provider)
}

fn parse_schema(args: impl IntoIterator<Item = String>) -> Result<Command, String> {
    let mut args = args.into_iter();
    let kind = match args.next().as_deref() {
        None | Some("contract") => SchemaKind::Contract,
        Some("outcome") => SchemaKind::Outcome,
        Some("compilation") => SchemaKind::Compilation,
        Some(value) => return Err(format!("unknown schema: {value}")),
    };
    ensure_empty(args)?;
    Ok(Command::Schema { kind })
}

fn parse_ui(args: impl IntoIterator<Item = String>) -> Result<Command, String> {
    let mut args = args.into_iter();
    let mut bind = None;
    let mut provider = None;
    let mut no_open = false;
    while let Some(argument) = args.next() {
        match argument.as_str() {
            "--bind" => set_string_option(&mut bind, &mut args, "--bind")?,
            "--provider" => set_path_option(&mut provider, &mut args, "--provider")?,
            "--no-open" => {
                if no_open {
                    return Err("--no-open was supplied more than once".to_owned());
                }
                no_open = true;
            }
            value => return Err(format!("unknown UI option: {value}")),
        }
    }
    Ok(Command::Ui {
        bind: bind.unwrap_or_else(|| DEFAULT_BIND.to_owned()),
        open_browser: !no_open,
        provider,
    })
}

fn set_path_option(
    target: &mut Option<PathBuf>,
    args: &mut impl Iterator<Item = String>,
    name: &str,
) -> Result<(), String> {
    if target.is_some() {
        return Err(format!("{name} was supplied more than once"));
    }
    let value = args
        .next()
        .ok_or_else(|| format!("{name} requires a value"))?;
    if value.starts_with('-') {
        return Err(format!("{name} requires a value, not another option"));
    }
    *target = Some(PathBuf::from(value));
    Ok(())
}

fn set_string_option(
    target: &mut Option<String>,
    args: &mut impl Iterator<Item = String>,
    name: &str,
) -> Result<(), String> {
    if target.is_some() {
        return Err(format!("{name} was supplied more than once"));
    }
    let value = args
        .next()
        .ok_or_else(|| format!("{name} requires a value"))?;
    if value.starts_with('-') {
        return Err(format!("{name} requires a value, not another option"));
    }
    *target = Some(value);
    Ok(())
}

fn ensure_empty(mut args: impl Iterator<Item = String>) -> Result<(), String> {
    match args.next() {
        Some(value) => Err(format!("unexpected argument: {value}")),
        None => Ok(()),
    }
}

fn read_input(path: &Path, maximum: usize) -> io::Result<String> {
    let bytes = if path == Path::new("-") {
        let mut bytes = Vec::new();
        io::stdin()
            .lock()
            .take((maximum + 1) as u64)
            .read_to_end(&mut bytes)?;
        bytes
    } else {
        let file = File::open(path)?;
        if file.metadata()?.len() > maximum as u64 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{} exceeds the {maximum}-byte input limit", path.display()),
            ));
        }
        let mut bytes = Vec::new();
        file.take((maximum + 1) as u64).read_to_end(&mut bytes)?;
        bytes
    };

    if bytes.len() > maximum {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("input exceeds the {maximum}-byte limit"),
        ));
    }
    String::from_utf8(bytes).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

fn write_stdout(value: &str) -> io::Result<()> {
    let mut stdout = io::stdout().lock();
    stdout.write_all(value.as_bytes())?;
    stdout.flush()
}

fn write_draft_response(response: &DraftResponse, json: bool) -> io::Result<u8> {
    if json {
        let output = serde_json::to_string_pretty(response)
            .map_err(|error| io::Error::other(error.to_string()))?;
        write_stdout(&(output + "\n"))?;
    } else {
        match response {
            DraftResponse::Question { question, .. } => write_stdout(&format!("{question}\n"))?,
            DraftResponse::Compiled { prompt, .. } => write_stdout(prompt)?,
        }
    }
    Ok(0)
}

fn write_stage_response(
    stage: &stage_program::StageRecipe,
    response: &DraftResponse,
    json: bool,
) -> io::Result<u8> {
    if !json {
        return write_draft_response(response, false);
    }

    #[derive(serde::Serialize)]
    struct StageOutput<'a> {
        stage: &'a stage_program::StageRecipe,
        #[serde(flatten)]
        response: &'a DraftResponse,
    }

    let output = serde_json::to_string_pretty(&StageOutput { stage, response })
        .map_err(|error| io::Error::other(error.to_string()))?;
    write_stdout(&(output + "\n"))?;
    Ok(0)
}

fn usage() -> String {
    format!(
        "EXPERIMENT:\n  prompt-contract experiment compare [EXPERIMENT.json|-]\n  prompt-contract experiment fragments [CORPUS.json|-]\n  prompt-contract experiment propose [CORPUS.json|-]\n\nprompt-contract {}\n\n\
Provider-backed compiler for evidence-driven development work contracts.\n\n\
USAGE:\n  prompt-contract stages [--json]\n  prompt-contract agent-stage <ID> <openai-python|openai-js> TASK [--json] [--permission LEVEL]\n  prompt-contract stage <ID> [TEXT...] [--json] [--provider PATH] [--permission LEVEL]\n  prompt-contract ask [TEXT...] [--json] [--provider PATH] [--permission LEVEL]\n  prompt-contract ui [--bind {DEFAULT_BIND}] [--provider PATH] [--no-open]\n\n\
STAGES:\n  stages lists available work stages and when to use them.\n  Start at any named stage, or use ask to draft from the request.\n  stage accepts natural language from TEXT or stdin.\n  --json includes stage metadata and provider/compiler output.\n\n\
ASK:\n  If TEXT is omitted, ask reads one natural-language request from stdin.\n  It prints only the question or compiled Markdown by default; --json is structured output.\n\n\
PERMISSION:\n  auto and local_write never authorize external effects.\n  Use external_side_effect only for an explicitly approved external task.\n\n\
TARGET OUTPUT:\n  --type default (default), --type frontier, --type previous, or --type neutral\n  default -> gpt-5.6-sol; frontier -> gpt-6-astra; previous -> gpt-4.1; neutral -> none (no model).\n  --case CASE selects a case; auto uses the validated contract classification.\n  These flags apply to ask, stage and compile; they never select the generator model.\n  compile accepts a raw contract plus flags OR a compilation envelope, not both.\n  prompt-contract profiles lists supported types and cases as JSON.\n\n\
ADVANCED:\n  prompt-contract draft [REQUEST.json|-] [--provider PATH]\n  prompt-contract compile [CONTRACT.json|-] [--json]\n  prompt-contract validate [CONTRACT.json|-] [--json]\n  prompt-contract mcp [--provider PATH]\n  prompt-contract schema [contract|outcome|compilation]\n  prompt-contract example\n  prompt-contract models\n  prompt-contract help\n\n\
PROVIDER:\n  --provider PATH or PROMPT_CONTRACT_PROVIDER selects the command adapter.\n  Without either, the sibling prompt-contract-vergerail binary is used.\n  Provider failure is explicit; the compiler never falls back to browser heuristics.\n\n\
EXIT STATUS:\n  0  success or valid contract\n  1  I/O, provider, or runtime failure\n  2  invalid contract\n  64 command usage error\n",
        env!("CARGO_PKG_VERSION")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(values: &[&str]) -> Result<Command, String> {
        parse_args(values.iter().map(|value| (*value).to_owned()))
    }

    #[test]
    fn no_arguments_show_help() {
        assert_eq!(parse(&[]), Ok(Command::Help));
        assert!(usage().ends_with('\n'));
    }

    #[test]
    fn compile_defaults_to_stdin() {
        assert_eq!(
            parse(&["compile"]),
            Ok(Command::Compile {
                input: PathBuf::from("-"),
                json: false,
                prompt_options: None,
            })
        );
    }

    #[test]
    fn experiment_actions_accept_one_input() {
        assert_eq!(
            parse(&["experiment", "fragments", "corpus.json"]),
            Ok(Command::Experiment {
                action: ExperimentAction::Fragments,
                input: PathBuf::from("corpus.json"),
            })
        );
        assert!(parse(&["experiment", "compare", "a.json", "b.json"]).is_err());
    }

    #[test]
    fn draft_accepts_replaceable_provider() {
        assert_eq!(
            parse(&["draft", "request.json", "--provider", "adapter"]),
            Ok(Command::Draft {
                input: PathBuf::from("request.json"),
                provider: Some(PathBuf::from("adapter")),
            })
        );
    }

    #[test]
    fn ask_accepts_words_and_explicit_structured_output() {
        assert_eq!(
            parse(&[
                "ask",
                "Fix",
                "the",
                "queue",
                "--json",
                "--provider",
                "adapter",
            ]),
            Ok(Command::Ask {
                text: vec!["Fix".to_owned(), "the".to_owned(), "queue".to_owned()],
                json: true,
                provider: Some(PathBuf::from("adapter")),
                permission: PermissionPreference::Auto,
                prompt_options: PromptOptions::default(),
            })
        );
    }

    #[test]
    fn ask_without_text_reads_stdin_at_execution_time() {
        assert_eq!(
            parse(&["ask"]),
            Ok(Command::Ask {
                text: Vec::new(),
                json: false,
                provider: None,
                permission: PermissionPreference::Auto,
                prompt_options: PromptOptions::default(),
            })
        );
    }

    #[test]
    fn stages_accepts_json_and_rejects_unknown_options() {
        assert_eq!(
            parse(&["stages", "--json"]),
            Ok(Command::Stages { json: true })
        );
        assert!(parse(&["stages", "--unknown"]).is_err());
    }

    #[test]
    fn stage_accepts_explicit_id_text_json_and_provider() {
        assert_eq!(
            parse(&[
                "stage",
                "build",
                "Implement",
                "the",
                "slice",
                "--json",
                "--provider",
                "fixture",
                "--permission",
                "external_side_effect",
            ]),
            Ok(Command::Stage {
                selector: "build".to_owned(),
                sdk: None,
                text: vec!["Implement".to_owned(), "the".to_owned(), "slice".to_owned()],
                json: true,
                provider: Some(PathBuf::from("fixture")),
                permission: PermissionPreference::ExternalSideEffect,
                prompt_options: PromptOptions::default(),
            })
        );
        assert!(
            parse(&[
                "stage",
                "release",
                "--permission",
                "external_side_effect",
                "--permission",
                "external_side_effect",
            ])
            .is_err()
        );
    }

    #[test]
    fn agent_stage_requires_a_channel_and_selects_agent_development() {
        let command = parse(&["agent-stage", "design", "openai-js", "Design the agent"])
            .expect("agent stage command");
        assert!(matches!(
            command,
            Command::Stage {
                sdk: Some(SdkReleaseChannel::OpenAiJavaScript),
                prompt_options: PromptOptions {
                    case: PromptCase::AgentDevelopment,
                    ..
                },
                ..
            }
        ));
        assert!(parse(&["agent-stage", "design", "unknown", "Design the agent"]).is_err());
        assert!(parse(&["agent-stage", "design", "openai-js"]).is_err());
        assert!(
            parse(&[
                "agent-stage",
                "design",
                "openai-js",
                "Task",
                "--case",
                "auto"
            ])
            .is_err()
        );
    }

    #[test]
    fn stage_stdin_form_starts_at_the_explicit_stage() {
        assert_eq!(
            parse(&["stage", "diagnose"]),
            Ok(Command::Stage {
                selector: "diagnose".to_owned(),
                sdk: None,
                text: Vec::new(),
                json: false,
                provider: None,
                permission: PermissionPreference::Auto,
                prompt_options: PromptOptions::default(),
            })
        );
        assert!(parse(&["stage", "G0"]).is_err());
        assert!(parse(&["stage", "auto"]).is_err());
        assert!(parse(&["stage"]).is_err());
    }

    #[test]
    fn build_request_carries_outcome_and_branch_conditions() {
        let (_, request) = stage_program::request_for("build", "Implement the slice.").unwrap();
        let context: serde_json::Value =
            serde_json::from_str(request.settings.extra_context.as_deref().unwrap()).unwrap();
        assert_eq!(context["stageId"], "build");
        let requirement = context["stageRequirement"].as_str().unwrap();
        assert!(requirement.contains("→ verify"));
        assert!(requirement.contains("→ diagnose"));
        assert_eq!(context["mentalModelHints"][0]["id"], "dora-small-batches");
    }

    #[test]
    fn ui_defaults_to_loopback_and_sibling_provider() {
        assert_eq!(
            parse(&["ui", "--no-open"]),
            Ok(Command::Ui {
                bind: DEFAULT_BIND.to_owned(),
                open_browser: false,
                provider: None,
            })
        );
    }

    #[test]
    fn duplicate_provider_is_rejected() {
        assert!(parse(&["mcp", "--provider", "a", "--provider", "b"]).is_err());
    }

    #[test]
    fn output_flags_are_strict_and_independent_of_provider() {
        let selected = PromptOptions::from_flags(Some("previous"), Some("debugging")).unwrap();
        assert_eq!(
            parse(&[
                "compile",
                "input.json",
                "--type",
                "previous",
                "--case",
                "debugging"
            ]),
            Ok(Command::Compile {
                input: PathBuf::from("input.json"),
                json: false,
                prompt_options: Some(selected)
            })
        );
        assert!(parse(&["ask", "fix", "--type", "previous"]).is_ok());
        for args in [
            vec!["compile", "--type", "astra"],
            vec!["compile", "--model", "gpt-4.1"],
            vec!["compile", "--case", "debugging", "--case", "review"],
            vec!["compile", "--type", "future"],
            vec!["compile", "--case", "unknown"],
        ] {
            assert!(parse(&args).is_err());
        }
        assert_eq!(parse(&["profiles"]), Ok(Command::Profiles));
    }
}
