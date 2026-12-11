#![forbid(unsafe_code)]

#[cfg(unix)]
fn main() {
    use std::os::unix::process::CommandExt as _;

    let mut args = std::env::args_os().skip(1);
    let Some(provider) = args.next() else {
        eprintln!("prompt-contract-provider-session: provider executable is required");
        std::process::exit(64);
    };
    if args.next().is_some() {
        eprintln!("prompt-contract-provider-session: exactly one provider executable is allowed");
        std::process::exit(64);
    }
    if let Err(error) = rustix::process::setsid() {
        eprintln!("prompt-contract-provider-session: could not create owned session: {error}");
        std::process::exit(70);
    }

    let error = std::process::Command::new(provider).exec();
    eprintln!("prompt-contract-provider-session: could not start provider: {error}");
    std::process::exit(70);
}

#[cfg(not(unix))]
fn main() {
    eprintln!("prompt-contract-provider-session: this build requires a Unix process model");
    std::process::exit(70);
}
