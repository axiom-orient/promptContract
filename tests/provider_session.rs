#![forbid(unsafe_code)]

#[cfg(unix)]
#[test]
fn supervisor_executes_provider_as_owned_session_leader() {
    use std::os::unix::fs::PermissionsExt as _;

    let script = std::env::temp_dir().join(format!(
        "prompt-contract-session-provider-{}.py",
        std::process::id()
    ));
    std::fs::write(
        &script,
        "#!/usr/bin/python3\nimport json, os\nprint(json.dumps({'pid': os.getpid(), 'sid': os.getsid(0)}))\n",
    )
    .expect("write provider session fixture");
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))
        .expect("mark provider session fixture executable");

    let output = std::process::Command::new(env!("CARGO_BIN_EXE_prompt-contract-provider-session"))
        .arg(&script)
        .output()
        .expect("run provider session supervisor");
    let _ = std::fs::remove_file(&script);

    assert!(output.status.success(), "{:?}", output);
    let identity: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("parse provider identity");
    assert_eq!(identity["pid"], identity["sid"]);
}
